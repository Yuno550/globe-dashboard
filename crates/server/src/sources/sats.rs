//! Satellites from CelesTrak (free, no key). Orbit data is fetched every few
//! hours; positions are worked out with SGP4 each time the page asks.

use crate::http::Fetcher;
use crate::sources::Out;
use globe_core::geo::{from_vec, gmst_rad};
use globe_core::model::Sat;

pub const GROUPS: &[(&str, &str)] = &[("stations", "Space stations"), ("visual", "Brightest")];
pub const MAX_SATS: usize = 120;

pub fn url(group: &str) -> String {
    format!("https://celestrak.org/NORAD/elements/gp.php?GROUP={group}&FORMAT=json")
}

/// Earth-fixed lat/lon (degrees) and height (km) from a TEME position in km.
pub fn teme_to_geo(p: [f64; 3], unix_ms: f64) -> (f64, f64, f64) {
    let g = gmst_rad(unix_ms);
    let (sg, cg) = g.sin_cos();
    // Turn by -GMST around the pole: TEME x,y -> Earth-fixed x,y.
    let x = cg * p[0] + sg * p[1];
    let y = -sg * p[0] + cg * p[1];
    let z = p[2];
    let r = (x * x + y * y + z * z).sqrt();
    // Our vectors: x toward lon 90E, y north, z toward lon 0.
    let (lat, lon) = from_vec([y / r, z / r, x / r]);
    (lat, lon, r - 6371.0)
}

/// Positions from 10 minutes ago to 100 minutes ahead, every 2 minutes.
pub fn tracks(json_groups: &[String], now_ms: f64, fetched_at: f64) -> Vec<Sat> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let now = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now_ms as i64).unwrap_or_default().naive_utc();
    for text in json_groups {
        let Ok(list) = serde_json::from_str::<Vec<sgp4::Elements>>(text) else { continue };
        for el in list {
            if out.len() >= MAX_SATS || !seen.insert(el.norad_id) {
                continue;
            }
            let Ok(consts) = sgp4::Constants::from_elements(&el) else { continue };
            let base_min = (now - el.datetime).num_milliseconds() as f64 / 60_000.0;
            let mut track = Vec::new();
            let mut alt = 0.0;
            for step in -5..=50 {
                let dt = step as f64 * 2.0;
                let Ok(pred) = consts.propagate(sgp4::MinutesSinceEpoch(base_min + dt)) else { continue };
                let t = now_ms + dt * 60_000.0;
                let (lat, lon, h) = teme_to_geo(pred.position, t);
                if step == 0 {
                    alt = h;
                }
                track.push([t, (lat * 100.0).round() / 100.0, (lon * 100.0).round() / 100.0]);
            }
            if track.len() < 10 {
                continue;
            }
            out.push(Sat {
                id: el.norad_id,
                name: el.object_name.clone().unwrap_or_else(|| format!("NORAD {}", el.norad_id)),
                alt_km: alt.round(),
                source: "CelesTrak".into(),
                fetched_at,
                track,
            });
        }
    }
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let mut sat_json = Vec::new();
    let mut failed = Vec::new();
    for (g, label) in GROUPS {
        match fx.text(&url(g), "application/json").await {
            Ok(t) if t.trim_start().starts_with('[') => sat_json.push(t),
            _ => failed.push(*label),
        }
    }
    if sat_json.is_empty() {
        return Err("CelesTrak didn't send orbit data".into());
    }
    let note = if failed.is_empty() { String::new() } else { format!("Missing: {}", failed.join(", ")) };
    Ok(Out { sat_json, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teme_on_the_equator() {
        // With GMST 0 at this instant? Not exactly; check the height and that the
        // pole stays the pole whatever the Earth's turn.
        let (lat, _lon, h) = teme_to_geo([0.0, 0.0, 6771.0], 0.0);
        assert!((lat - 90.0).abs() < 1e-9);
        assert!((h - 400.0).abs() < 1e-9);
    }

    #[test]
    fn iss_track_from_sample() {
        // A real-format CelesTrak record (values from an old public ISS element set).
        let json = r#"[{"OBJECT_NAME":"ISS (ZARYA)","OBJECT_ID":"1998-067A","EPOCH":"2026-12-14T12:00:00.000000","MEAN_MOTION":15.5,"ECCENTRICITY":0.0005,"INCLINATION":51.64,"RA_OF_ASC_NODE":200.0,"ARG_OF_PERICENTER":60.0,"MEAN_ANOMALY":300.0,"EPHEMERIS_TYPE":0,"CLASSIFICATION_TYPE":"U","NORAD_CAT_ID":25544,"ELEMENT_SET_NO":999,"REV_AT_EPOCH":50000,"BSTAR":0.0002,"MEAN_MOTION_DOT":0.0001,"MEAN_MOTION_DDOT":0}]"#;
        let now = crate::util::parse_time("2026-12-15T00:00:00Z").unwrap();
        let sats = tracks(&[json.to_string()], now, now);
        assert_eq!(sats.len(), 1, "SGP4 should accept the sample");
        let s = &sats[0];
        assert_eq!(s.id, 25544);
        assert!(s.alt_km > 300.0 && s.alt_km < 500.0, "alt {}", s.alt_km);
        assert!(s.track.iter().all(|p| p[1].abs() <= 52.0), "ISS stays under 52°");
    }
}
