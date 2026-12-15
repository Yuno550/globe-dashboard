//! Earthquakes from the USGS feed (public domain, no key).

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, https_only, s, valid_lat_lon};
use globe_core::model::Event;
use serde_json::Value;

pub const URL: &str = "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson";

pub fn level(mag: f64, tsunami: bool) -> u8 {
    if tsunami || mag >= 7.0 {
        3
    } else if mag >= 6.0 {
        2
    } else if mag >= 5.0 {
        1
    } else {
        0
    }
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
            let tsunami = f(p, "tsunami") == Some(1.0);
            let place_full = s(p, "place");
            let place = if place_full.is_empty() { "Unknown place".to_string() } else { trim_place(&place_full) };
            let lv = level(mag, tsunami);
            let felt = f(p, "felt").map(|n| format!(" {} people reported feeling it.", n as i64)).unwrap_or_default();
            Some(Event {
                id: format!("quake-{}", s(ft, "id")),
                raw: crate::util::raw_json(ft),
                kind: "quake".into(),
                mood: "bad".into(),
                level: lv,
                title: format!("M{mag:.1} earthquake{}", if tsunami { ", tsunami alert" } else { "" }),
                place,
                lat,
                lon,
                t: f(p, "time").unwrap_or(0.0),
                source: "USGS".into(),
                link: https_only(&s(p, "url")),
                why: format!("Magnitude {mag:.1}{}", if tsunami { " with a tsunami alert" } else { "" }),
                detail: format!(
                    "{}. Depth {} km.{felt}",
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
            {"id": "us3", "properties": {"mag": 7.1, "place": "Off the coast", "time": 2, "tsunami": 1, "url": "javascript:x"}, "geometry": {"coordinates": [140.0, 35.0, 30.0]}}
        ]});
        let ev = parse(&raw, 4.5);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].id, "quake-us3");
        assert_eq!(ev[0].level, 3);
        assert_eq!(ev[0].link, "");
        assert_eq!(ev[1].place, "Hilo, Hawaii");
        assert_eq!(ev[1].title, "M6.2 earthquake");
        assert_eq!(ev[1].source, "USGS");
    }
}
