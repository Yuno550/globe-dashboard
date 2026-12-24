//! Planes from adsb.lol (open data, ODbL 1.0, no key). Its API answers one
//! circle at a time (up to 250 nautical miles), so this asks for a circle
//! around home plus a few busy air hubs, spaced out to be polite.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, raw_json, s, valid_lat_lon};
use globe_core::model::{squawk_meaning, Event, Plane};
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

/// How long one circle may take; the busiest ones are a few megabytes.
pub const WAIT: Duration = Duration::from_secs(45);

/// No new circle is started after this, so the last one (and its one smaller
/// retry) still ends inside the registry's own limit.
pub const ALL_WAIT: Duration = Duration::from_secs(140);

/// The radius to ask for once after a full circle failed: half, if that is still 60 nm or more.
pub fn retry_radius(r: u32) -> Option<u32> {
    (r >= 120).then_some(r / 2)
}

pub fn url(lat: f64, lon: f64, radius_nm: u32) -> String {
    format!("https://api.adsb.lol/v2/point/{lat:.3}/{lon:.3}/{}", radius_nm.min(MAX_RADIUS_NM))
}

/// Knots to metres a second, feet to metres.
const KT: f64 = 0.514_444;
const FT: f64 = 0.3048;

/// A plane that is signalling trouble: its emergency squawk code or its ADS-B
/// emergency status. Returns the alert level and what it means in plain words.
pub fn trouble(sqk: &str, emergency: &str) -> Option<(u8, &'static str)> {
    let by_status = match emergency {
        "general" => Some((3, "general emergency")),
        "unlawful" => Some((3, "unlawful interference")),
        "downed" => Some((3, "aircraft down")),
        "minfuel" => Some((2, "low fuel")),
        "nordo" => Some((2, "radio failure")),
        "lifeguard" => Some((1, "medical flight")),
        _ => None,
    };
    let by_code = squawk_meaning(sqk).map(|m| (if sqk == "7600" { 2 } else { 3 }, m));
    match (by_code, by_status) {
        (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// The pin for a plane in trouble. The words say only what the plane's own signal says.
pub fn trouble_event(pl: &Plane, level: u8, what: &str, near: &str, now: f64, raw: String) -> Event {
    let who = if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() };
    let code = if squawk_meaning(&pl.sqk).is_some() { format!("squawking {}, ", pl.sqk) } else { String::new() };
    Event {
        id: format!("squawk-{}", pl.id),
        kind: "squawk".into(),
        mood: "bad".into(),
        level,
        title: format!("{who} {code}{what}"),
        place: format!("Within 250 nm of {near}"),
        lat: pl.lat,
        lon: pl.lon,
        t: now,
        source: "adsb.lol".into(),
        link: format!("https://adsb.lol/?icao={}", pl.id),
        why: format!("The plane's own transponder reports: {what}."),
        detail: format!(
            "Altitude {} m, ground speed {} m/s. The crew sets this code or status; it is sometimes set by mistake, and most such flights land safely.",
            pl.alt_m, pl.speed_ms
        ),
        raw,
        ..Default::default()
    }
}

/// The navigation accuracy a plane reported itself. The feed lists the fields it worked
/// out on the ground instead (MLAT, TIS-B); a figure listed there is not the plane's.
fn own_nac_p(a: &Value) -> Option<u8> {
    let derived = ["mlat", "tisb"].iter().filter_map(|k| a.get(*k)?.as_array()).flatten().any(|v| v.as_str() == Some("nac_p"));
    globe_core::gnss::nac_p(&s(a, "type"), f(a, "version"), f(a, "nac_p")).filter(|_| !derived)
}

pub fn parse(
    raw: &Value,
    near: &str,
    now: f64,
    seen: &mut HashSet<String>,
    rawmap: &mut BTreeMap<String, String>,
    events: &mut Vec<Event>,
) -> Vec<Plane> {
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
            let rj = raw_json(a);
            rawmap.insert(format!("plane-{hex}"), rj.clone());
            let pl = Plane {
                cs: s(a, "flight").chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect(),
                country: s(a, "r").chars().take(20).collect(),
                lat,
                lon,
                alt_m: (alt_ft * FT).round(),
                speed_ms: (f(a, "gs").unwrap_or(0.0) * KT).round(),
                hdg: f(a, "track").or_else(|| f(a, "true_heading")).unwrap_or(0.0).round(),
                sqk: s(a, "squawk").chars().filter(char::is_ascii_digit).take(4).collect(),
                mil: f(a, "dbFlags").is_some_and(|v| (v as u64) & 1 == 1),
                typ: s(a, "t").chars().filter(|c| c.is_ascii_alphanumeric()).take(4).collect(),
                cat: s(a, "category").chars().filter(|c| c.is_ascii_alphanumeric()).take(2).collect(),
                nac_p: own_nac_p(a),
                id: hex,
            };
            let status: String = s(a, "emergency").chars().filter(char::is_ascii_lowercase).take(12).collect();
            if let Some((level, what)) = trouble(&pl.sqk, &status).filter(|_| events.len() < 20) {
                events.push(trouble_event(&pl, level, what, near, now, rj));
            }
            Some(pl)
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
    let mut events = Vec::new();
    let mut failed = Vec::new();
    let mut smaller = Vec::new();
    let now = crate::util::now_ms();
    let pts = points(c);
    let end = tokio::time::Instant::now() + ALL_WAIT;
    for (i, (name, lat, lon)) in pts.iter().enumerate() {
        if tokio::time::Instant::now() >= end {
            failed.push(name.clone());
            continue;
        }
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        // A busy area's full circle is a big answer that adsb.lol sometimes can't
        // finish in time; a smaller circle around the same spot usually comes back.
        let mut radius = c.adsb_radius_nm;
        loop {
            match fx.json_slow(&url(*lat, *lon, radius), WAIT).await {
                Ok(v) if v.get("ac").is_some_and(Value::is_array) => {
                    planes.extend(parse(&v, name, now, &mut seen, &mut raw, &mut events));
                    if radius < c.adsb_radius_nm {
                        smaller.push(format!("{name} {radius} nm"));
                    }
                }
                Ok(_) => failed.push(name.clone()),
                Err(e) => {
                    eprintln!("adsb.lol {name} ({radius} nm): {e}");
                    if let Some(r) = retry_radius(radius).filter(|_| radius == c.adsb_radius_nm) {
                        radius = r;
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                        continue;
                    }
                    failed.push(name.clone());
                }
            }
            break;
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
    if !smaller.is_empty() {
        note.push_str(&format!(" · smaller circle: {}", smaller.join(", ")));
    }
    if !failed.is_empty() {
        note.push_str(&format!(" · missing: {}", failed.join(", ")));
    }
    if !events.is_empty() {
        note.push_str(&format!(" · {} signalling trouble", events.len()));
    }
    Ok(Out { planes, events, raw, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_circle_is_asked_again_smaller_within_the_time_limit() {
        assert_eq!(retry_radius(250), Some(125));
        assert_eq!(retry_radius(120), Some(60));
        assert_eq!(retry_radius(100), None);
        assert!(url(40.7128, -74.006, 125).ends_with("/40.713/-74.006/125"));
        // Two tries of the home circle plus the wait for the rest still end
        // before the registry stops the whole fetch.
        assert!(ALL_WAIT + WAIT * 2 + Duration::from_secs(5) < crate::registry::FETCH_LIMIT);
    }

    #[test]
    fn parses_adsb_lol_and_skips_ground_and_repeats() {
        let raw = serde_json::json!({"ac": [
            {"hex": "a1b2c3", "flight": "DAL123  ", "r": "N123DL", "t": "B738", "category": "A3", "lat": 40.6, "lon": -73.8, "alt_baro": 10000, "gs": 400.0, "track": 90.0},
            {"hex": "a1b2c3", "flight": "DAL123", "lat": 40.6, "lon": -73.8, "alt_baro": 10000},
            {"hex": "dddddd", "flight": "GND1", "lat": 40.6, "lon": -73.8, "alt_baro": "ground"},
            {"hex": "eeeeee", "lat": 95.0, "lon": 0.0, "alt_baro": 1000}
        ]});
        let mut seen = HashSet::new();
        let mut rawmap = BTreeMap::new();
        let mut evs = Vec::new();
        let p = parse(&raw, "Home", 1.0, &mut seen, &mut rawmap, &mut evs);
        assert!(evs.is_empty());
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].cs.as_str(), p[0].id.as_str(), p[0].hdg), ("DAL123", "a1b2c3", 90.0));
        assert_eq!(p[0].alt_m, 3048.0);
        assert_eq!(p[0].speed_ms, 206.0);
        assert_eq!((p[0].typ.as_str(), p[0].cat.as_str()), ("B738", "A3"));
        assert!(rawmap["plane-a1b2c3"].contains("N123DL"));
        assert_eq!(url(40.7, -73.9, 999), "https://api.adsb.lol/v2/point/40.700/-73.900/250");
    }

    #[test]
    fn navigation_accuracy_as_adsb_lol_sends_it() {
        // Fields as adsb.lol sent them on 2026-12-24 (the rest of each record left out).
        let good = serde_json::json!({"type": "adsb_icao", "version": 2, "nac_p": 10, "nic": 8, "rc": 186, "sil": 3, "t": "B38M", "mlat": [], "tisb": []});
        assert_eq!(own_nac_p(&good), Some(10));
        let poor = serde_json::json!({"type": "adsb_icao", "version": 2, "nac_p": 0, "nic": 0, "rc": 0, "sil": 0, "t": "A359", "mlat": [], "tisb": []});
        assert_eq!(own_nac_p(&poor), Some(0));
        // No usable GPS: placed from the ground, its accuracy still its own.
        let mlat = serde_json::json!({"type": "mlat", "version": 2, "nac_p": 0, "nic": 0, "rc": 0, "sil": 0, "t": "B77W", "mlat": ["lat", "lon", "nic", "rc"], "tisb": []});
        assert_eq!(own_nac_p(&mlat), Some(0));
        // An old transponder (version 0), and a radar target relayed by TIS-B.
        let old = serde_json::json!({"type": "adsb_icao", "version": 0, "nac_p": 7, "nic": 7, "rc": 371, "sil": 2, "t": "A320"});
        assert_eq!(own_nac_p(&old), None);
        let radar = serde_json::json!({"type": "tisb_trackfile", "nac_p": 0, "nic": 0, "rc": 0, "sil": 0});
        assert_eq!(own_nac_p(&radar), None);
        let listed = serde_json::json!({"type": "mlat", "version": 2, "nac_p": 0, "mlat": ["lat", "lon", "nac_p"]});
        assert_eq!(own_nac_p(&listed), None);
    }

    #[test]
    fn planes_in_trouble_become_pins() {
        let raw = serde_json::json!({"ac": [
            {"hex": "abc123", "flight": "UAL9", "lat": 51.4, "lon": -0.4, "alt_baro": 8000, "squawk": "7700", "dbFlags": 0},
            {"hex": "def456", "flight": "RCH1", "lat": 51.5, "lon": -0.3, "alt_baro": 30000, "squawk": "1200", "dbFlags": 1},
            {"hex": "fff000", "flight": "BAW2", "lat": 51.6, "lon": -0.2, "alt_baro": 9000, "squawk": "2000", "emergency": "minfuel"}
        ]});
        let (mut seen, mut rawmap, mut evs) = (HashSet::new(), BTreeMap::new(), Vec::new());
        let p = parse(&raw, "London", 5.0, &mut seen, &mut rawmap, &mut evs);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].sqk, "7700");
        assert!(!p[0].mil && p[1].mil);
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].id, "squawk-abc123");
        assert_eq!(evs[0].kind, "squawk");
        assert_eq!(evs[0].level, 3);
        assert_eq!(evs[0].title, "UAL9 squawking 7700, general emergency");
        assert_eq!(evs[0].link, "https://adsb.lol/?icao=abc123");
        assert_eq!(evs[1].title, "BAW2 low fuel");
        assert_eq!(evs[1].level, 2);
        assert_eq!(trouble("7500", "none"), Some((3, "hijack code")));
        assert_eq!(trouble("7600", ""), Some((2, "radio failure")));
        assert_eq!(trouble("7600", "general"), Some((3, "general emergency")));
        assert_eq!(trouble("1200", "lifeguard"), Some((1, "medical flight")));
        assert_eq!(trouble("1234", "none"), None);
    }
}
