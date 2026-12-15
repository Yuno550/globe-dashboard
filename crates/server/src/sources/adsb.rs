//! Planes from adsb.lol (open data, ODbL 1.0, no key). Its API answers one
//! circle at a time (up to 250 nautical miles), so this asks for a circle
//! around home plus a few busy air hubs, spaced out to be polite.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, raw_json, s, valid_lat_lon};
use globe_core::model::Plane;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

pub const MAX_PLANES: usize = 1500;
pub const MAX_RADIUS_NM: u32 = 250;

/// Busy air hubs, so the globe shows traffic beyond home. Change with ADSB_POINTS.
pub const HUBS: &[(&str, f64, f64)] = &[
    ("London", 51.47, -0.45),
    ("Frankfurt", 50.03, 8.56),
    ("Dubai", 25.25, 55.36),
    ("Delhi", 28.56, 77.1),
    ("Singapore", 1.36, 103.99),
    ("Tokyo", 35.55, 139.78),
    ("Los Angeles", 33.94, -118.41),
    ("Sao Paulo", -23.43, -46.47),
];

pub fn url(lat: f64, lon: f64, radius_nm: u32) -> String {
    format!("https://api.adsb.lol/v2/point/{lat:.3}/{lon:.3}/{}", radius_nm.min(MAX_RADIUS_NM))
}

/// Knots to metres a second, feet to metres.
const KT: f64 = 0.514_444;
const FT: f64 = 0.3048;

pub fn parse(raw: &Value, seen: &mut HashSet<String>, rawmap: &mut BTreeMap<String, String>) -> Vec<Plane> {
    let list = raw.get("ac").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    list.iter()
        .filter_map(|a| {
            let hex: String = s(a, "hex").chars().filter(|c| c.is_ascii_hexdigit()).take(8).collect();
            let (lat, lon) = (f(a, "lat")?, f(a, "lon")?);
            // "ground" in alt_baro means the plane is on the ground.
            let alt_ft = f(a, "alt_baro")?;
            if hex.is_empty() || !valid_lat_lon(lat, lon) || !seen.insert(hex.clone()) {
                return None;
            }
            rawmap.insert(format!("plane-{hex}"), raw_json(a));
            Some(Plane {
                cs: s(a, "flight").chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect(),
                country: s(a, "r").chars().take(20).collect(),
                lat,
                lon,
                alt_m: (alt_ft * FT).round(),
                speed_ms: (f(a, "gs").unwrap_or(0.0) * KT).round(),
                hdg: f(a, "track").or_else(|| f(a, "true_heading")).unwrap_or(0.0).round(),
                id: hex,
            })
        })
        .collect()
}

pub fn points(c: &Config) -> Vec<(String, f64, f64)> {
    let mut v = vec![(c.home.name.clone(), c.home.lat, c.home.lon)];
    v.extend(c.adsb_points.iter().cloned());
    v
}

pub async fn fetch(fx: &Fetcher, c: &Config) -> Result<Out, String> {
    let mut seen = HashSet::new();
    let mut raw = BTreeMap::new();
    let mut planes = Vec::new();
    let mut failed = Vec::new();
    let pts = points(c);
    for (i, (name, lat, lon)) in pts.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        match fx.json(&url(*lat, *lon, c.adsb_radius_nm)).await {
            Ok(v) if v.get("ac").is_some_and(Value::is_array) => planes.extend(parse(&v, &mut seen, &mut raw)),
            Ok(_) => failed.push(name.clone()),
            Err(e) => {
                eprintln!("adsb.lol {name}: {e}");
                failed.push(name.clone());
            }
        }
        if planes.len() >= MAX_PLANES {
            break;
        }
    }
    if planes.is_empty() && failed.len() == pts.len() {
        return Err(format!("adsb.lol didn't answer for {}", failed.join(", ")));
    }
    planes.truncate(MAX_PLANES);
    let mut note = format!("{} planes within {} nm of home and {} hubs", planes.len(), c.adsb_radius_nm, pts.len() - 1);
    if !failed.is_empty() {
        note.push_str(&format!(" · missing: {}", failed.join(", ")));
    }
    Ok(Out { planes, raw, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adsb_lol_and_skips_ground_and_repeats() {
        let raw = serde_json::json!({"ac": [
            {"hex": "a1b2c3", "flight": "DAL123  ", "r": "N123DL", "lat": 40.6, "lon": -73.8, "alt_baro": 10000, "gs": 400.0, "track": 90.0},
            {"hex": "a1b2c3", "flight": "DAL123", "lat": 40.6, "lon": -73.8, "alt_baro": 10000},
            {"hex": "dddddd", "flight": "GND1", "lat": 40.6, "lon": -73.8, "alt_baro": "ground"},
            {"hex": "eeeeee", "lat": 95.0, "lon": 0.0, "alt_baro": 1000}
        ]});
        let mut seen = HashSet::new();
        let mut rawmap = BTreeMap::new();
        let p = parse(&raw, &mut seen, &mut rawmap);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].cs.as_str(), p[0].id.as_str(), p[0].hdg), ("DAL123", "a1b2c3", 90.0));
        assert_eq!(p[0].alt_m, 3048.0);
        assert_eq!(p[0].speed_ms, 206.0);
        assert!(rawmap["plane-a1b2c3"].contains("N123DL"));
        assert_eq!(url(40.7, -73.9, 999), "https://api.adsb.lol/v2/point/40.700/-73.900/250");
    }
}
