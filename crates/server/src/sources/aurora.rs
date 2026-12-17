//! Aurora from NOAA's Space Weather Prediction Center (US public domain, no
//! key): the OVATION 30-minute forecast of where the northern and southern
//! lights may be seen, and the planetary Kp index of how stirred up Earth's
//! magnetic field is right now.
//!
//! OVATION is a 1-degree grid of chances (0-100%). The globe gets one pin per
//! 15 degrees of longitude in each hemisphere, at the cell with the best
//! chance, so the oval shows without thousands of dots.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, parse_time, s};
use globe_core::model::Event;
use serde_json::Value;

pub const OVATION: &str = "https://services.swpc.noaa.gov/json/ovation_aurora_latest.json";
pub const KP: &str = "https://services.swpc.noaa.gov/json/planetary_k_index_1m.json";
pub const PAGE: &str = "https://www.swpc.noaa.gov/products/aurora-30-minute-forecast";
/// NOAA's open-data statement for SWPC data.
pub const LICENSE_URL: &str = "https://registry.opendata.aws/noaa-space-weather/";
/// Chances below this aren't pinned.
pub const MIN_CHANCE: f64 = 10.0;
const BAND_DEG: usize = 15;

/// The latest estimated Kp from the 1-minute list.
pub fn latest_kp(v: &Value) -> Option<f64> {
    v.as_array()?.iter().rev().find_map(|x| f(x, "estimated_kp").or_else(|| f(x, "kp_index")))
}

/// NOAA's geomagnetic storm scale from Kp: G1 at 5 up to G5 at 9.
pub fn storm_scale(kp: f64) -> Option<u8> {
    (kp >= 5.0).then(|| ((kp.floor() as u8).saturating_sub(4)).min(5))
}

pub fn parse(v: &Value, kp: Option<f64>) -> Vec<Event> {
    let forecast = s(v, "Forecast Time");
    let t = parse_time(&forecast).or_else(|| parse_time(&s(v, "Observation Time"))).unwrap_or(0.0);
    // Best cell per (hemisphere, band): (chance, lat, lon).
    let bands = 360 / BAND_DEG;
    let mut best = vec![(0.0_f64, 0.0_f64, 0.0_f64); bands * 2];
    for c in arr(v, "coordinates") {
        let Some(c) = c.as_array() else { continue };
        let (Some(lon), Some(lat), Some(p)) =
            (c.first().and_then(Value::as_f64), c.get(1).and_then(Value::as_f64), c.get(2).and_then(Value::as_f64))
        else {
            continue;
        };
        if !(lat.is_finite() && lon.is_finite() && p.is_finite()) || lat.abs() > 90.0 || lat == 0.0 {
            continue;
        }
        let lon = lon.rem_euclid(360.0);
        let band = ((lon as usize) / BAND_DEG).min(bands - 1);
        let slot = band + if lat > 0.0 { 0 } else { bands };
        if p > best[slot].0 {
            best[slot] = (p, lat, if lon > 180.0 { lon - 360.0 } else { lon });
        }
    }
    let storm = kp.and_then(storm_scale);
    let kp_words = match (kp, storm) {
        (Some(k), Some(g)) => format!(" Planetary Kp is {k:.1}: a G{g} geomagnetic storm."),
        (Some(k), None) => format!(" Planetary Kp is {k:.1}."),
        _ => String::new(),
    };
    best.iter()
        .enumerate()
        .filter(|(_, b)| b.0 >= MIN_CHANCE)
        .map(|(i, &(p, lat, lon))| {
            let north = i < bands;
            let base: u8 = if p >= 50.0 {
                2
            } else if p >= 30.0 {
                1
            } else {
                0
            };
            let lights = if north { "Northern lights" } else { "Southern lights" };
            Event {
                id: format!("aurora-{}-{}", if north { "n" } else { "s" }, i % bands),
                kind: "aurora".into(),
                mood: "neutral".into(),
                level: (base + u8::from(storm.is_some_and(|g| g >= 2))).min(3),
                title: format!("{lights}: {p:.0}% chance"),
                place: lights.into(),
                lat,
                lon,
                t,
                source: "NOAA SWPC".into(),
                link: PAGE.into(),
                why: match storm {
                    Some(g) => format!("G{g} geomagnetic storm"),
                    None => String::new(),
                },
                detail: format!(
                    "NOAA's OVATION model gives a {p:.0}% chance of aurora overhead here (best spot in this {BAND_DEG}-degree slice), forecast for {forecast}.{kp_words}"
                ),
                value: Some(p),
                unit: "%".into(),
                ..Default::default()
            }
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let kp = fx.json(KP).await.ok().and_then(|v| latest_kp(&v));
    let v = fx.json(OVATION).await?;
    crate::http::has_list("coordinates")(&v)?;
    let events = parse(&v, kp);
    let note = match kp {
        Some(k) => format!("{} aurora spots, Kp {k:.1}", events.len()),
        None => format!("{} aurora spots (Kp not read)", events.len()),
    };
    Ok(Out { note, events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oval_to_pins() {
        let v = serde_json::json!({
            "Observation Time": "2026-12-16T12:12:00Z",
            "Forecast Time": "2026-12-16T13:19:00Z",
            "Data Format": "[Longitude, Latitude, Aurora]",
            "coordinates": [[0, -90, 4], [0, -89, 0], [0, -88, 5], [3, 67, 12], [5, 66, 34], [200, 65, 55], [355, -70, 9], [350, -68, 22]]
        });
        let e = parse(&v, Some(1.33));
        assert_eq!(e.len(), 3, "one pin per slice, none under 10%");
        assert_eq!(e[0].id, "aurora-n-0");
        assert_eq!((e[0].lat, e[0].lon, e[0].value), (66.0, 5.0, Some(34.0)));
        assert_eq!(e[0].level, 1);
        assert_eq!(e[1].lon, -160.0, "longitudes past 180 wrap to the west");
        assert_eq!(e[1].level, 2);
        assert_eq!(e[2].place, "Southern lights");
        assert!(e[2].detail.contains("Kp is 1.3"));
        assert!(e[0].t > 0.0);
    }

    #[test]
    fn kp_and_storms() {
        let v = serde_json::json!([
            {"time_tag":"2026-12-16T19:50:00","kp_index":1,"estimated_kp":1.33,"kp":"1P"},
            {"time_tag":"2026-12-16T19:51:00","kp_index":1,"estimated_kp":1.00,"kp":"1Z"}
        ]);
        assert_eq!(latest_kp(&v), Some(1.0));
        assert_eq!(storm_scale(4.67), None);
        assert_eq!(storm_scale(5.0), Some(1));
        assert_eq!(storm_scale(7.33), Some(3));
        assert_eq!(storm_scale(9.0), Some(5));
        let e = parse(&serde_json::json!({"Forecast Time": "2026-12-16T13:19:00Z", "coordinates": [[10, 60, 20]]}), Some(7.0));
        assert_eq!(e[0].level, 1, "a G3 storm lifts every spot one level");
        assert_eq!(e[0].why, "G3 geomagnetic storm");
    }
}
