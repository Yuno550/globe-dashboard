//! Earthquakes from the USGS feed (public domain, no key).

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, https_only, s, valid_lat_lon};
use globe_core::model::Event;
use serde_json::Value;

pub const URL: &str = "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson";

/// How loud a quake is: by magnitude, raised by USGS PAGER's impact alert
/// (yellow, orange, red), which estimates deaths and damage.
pub fn level(mag: f64, pager: &str) -> u8 {
    let by_mag = if mag >= 7.0 {
        3
    } else if mag >= 6.0 {
        2
    } else if mag >= 5.0 {
        1
    } else {
        0
    };
    let by_pager = match pager {
        "red" | "orange" => 3,
        "yellow" => 2,
        _ => 0,
    };
    by_mag.max(by_pager)
}

/// "12 km NNE of Hilo, Hawaii" -> "Hilo, Hawaii"
fn trim_place(p: &str) -> String {
    if let Some(i) = p.find(" of ") {
        let head = &p[..i];
        if head.contains("km") && head.split_whitespace().count() <= 3 {
            return p[i + 4..].trim().to_string();
        }
    }
    p.trim().to_string()
}

pub fn parse(raw: &Value, min: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(raw, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            let c = ft.get("geometry")?.get("coordinates")?.as_array()?;
            let (lon, lat) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            let depth = c.get(2).and_then(Value::as_f64).unwrap_or(0.0);
            let mag = (f(p, "mag")? * 10.0).round() / 10.0;
            if mag < min || !valid_lat_lon(lat, lon) {
                return None;
            }
            // USGS sets "tsunami" to 1 for any large quake in an ocean region. It is not
            // a warning (USGS says so in its feed docs); real warnings come from the
            // tsunami centers, in the Tsunami messages layer.
            let ocean = f(p, "tsunami") == Some(1.0);
            let pager = s(p, "alert").to_ascii_lowercase();
            let place_full = s(p, "place");
            let place = if place_full.is_empty() { "Unknown place".to_string() } else { trim_place(&place_full) };
            let lv = level(mag, &pager);
            let impact = match pager.as_str() {
                "red" | "orange" | "yellow" => format!(" USGS PAGER impact alert: {pager}."),
                _ => String::new(),
            };
            let sea = if ocean { " In an ocean region; any tsunami warning comes from the tsunami centers." } else { "" };
            let felt = f(p, "felt").map(|n| format!(" {} people reported feeling it.", n as i64)).unwrap_or_default();
            Some(Event {
                id: format!("quake-{}", s(ft, "id")),
                raw: crate::util::raw_json(ft),
                kind: "quake".into(),
                mood: "bad".into(),
                level: lv,
                title: format!("M{mag:.1} earthquake"),
                place,
                lat,
                lon,
                t: f(p, "time").unwrap_or(0.0),
                source: "USGS".into(),
                link: https_only(&s(p, "url")),
                why: match pager.as_str() {
                    "red" | "orange" | "yellow" => format!("Magnitude {mag:.1}, {pager} impact alert"),
                    _ => format!("Magnitude {mag:.1}"),
                },
                detail: format!(
                    "{}. Depth {} km.{felt}{impact}{sea}",
                    if place_full.is_empty() { "Unknown place" } else { &place_full },
                    depth.round() as i64
                ),
                value: Some(mag),
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
    out.truncate(30);
    out
}

pub async fn fetch(fx: &Fetcher, c: &Config) -> Result<Out, String> {
    Ok(Out { events: parse(&fx.json_from(&[URL], crate::http::has_list("features")).await?.0, c.quake_min), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usgs() {
        let raw = serde_json::json!({"features": [
            {"id": "us1", "properties": {"mag": 6.24, "place": "12 km NNE of Hilo, Hawaii", "time": 1797328800000_i64, "url": "https://earthquake.usgs.gov/x", "tsunami": 0, "felt": 40},
             "geometry": {"coordinates": [-155.0, 19.8, 10.2]}},
            {"id": "us2", "properties": {"mag": 4.0, "place": "x", "time": 1}, "geometry": {"coordinates": [0.0, 0.0, 1.0]}},
            {"id": "us3", "properties": {"mag": 7.1, "place": "Off the coast", "time": 2, "tsunami": 1, "url": "javascript:x"}, "geometry": {"coordinates": [140.0, 35.0, 30.0]}},
            {"id": "us7000u6me", "properties": {"mag": 5.7, "place": "Rat Islands, Aleutian Islands, Alaska", "time": 3, "tsunami": 1, "alert": "green"},
             "geometry": {"coordinates": [178.2, 52.3539, 146]}},
            {"id": "us5", "properties": {"mag": 5.4, "place": "x", "time": 4, "alert": "orange"}, "geometry": {"coordinates": [10.0, 10.0, 5.0]}}
        ]});
        let ev = parse(&raw, 4.5);
        assert_eq!(ev.len(), 4);
        // The ocean flag is not a warning: no "tsunami alert" title and no red level.
        let rat = ev.iter().find(|e| e.id == "quake-us7000u6me").unwrap();
        assert_eq!(rat.title, "M5.7 earthquake");
        assert_eq!(rat.level, 1);
        assert!(rat.detail.contains("ocean region"));
        let pager = ev.iter().find(|e| e.id == "quake-us5").unwrap();
        assert_eq!(pager.level, 3, "PAGER orange raises a mid-size quake");
        assert!(pager.why.contains("orange impact alert"));
        let ev: Vec<_> = ev.into_iter().filter(|e| e.id != "quake-us7000u6me" && e.id != "quake-us5").collect();
        assert_eq!(ev[0].id, "quake-us3");
        assert_eq!(ev[0].level, 3);
        assert_eq!(ev[0].link, "");
        assert_eq!(ev[1].place, "Hilo, Hawaii");
        assert_eq!(ev[1].title, "M6.2 earthquake");
        assert_eq!(ev[1].source, "USGS");
    }
}
