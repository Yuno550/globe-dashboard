//! Active hurricanes and tropical storms from NOAA's National Hurricane Center
//! (public domain, no key). Covers the Atlantic and eastern/central Pacific.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, parse_time, s, valid_lat_lon};
use globe_core::model::Event;
use serde_json::Value;

pub const URL: &str = "https://www.nhc.noaa.gov/CurrentStorms.json";

fn class_name(c: &str) -> &'static str {
    match c {
        "HU" => "Hurricane",
        "MH" => "Major hurricane",
        "TS" => "Tropical storm",
        "TD" => "Tropical depression",
        "STS" => "Subtropical storm",
        "STD" => "Subtropical depression",
        "PTC" => "Potential tropical cyclone",
        "PC" => "Post-tropical cyclone",
        _ => "Storm",
    }
}

pub fn parse(raw: &Value) -> Vec<Event> {
    arr(raw, "activeStorms")
        .iter()
        .take(32)
        .filter_map(|st| {
            let id = s(st, "id");
            let (lat, lon) = (f(st, "latitudeNumeric")?, f(st, "longitudeNumeric")?);
            if id.is_empty() || !valid_lat_lon(lat, lon) {
                return None;
            }
            let class = s(st, "classification");
            let kind = class_name(&class);
            let wind_kt = f(st, "intensity").unwrap_or(0.0);
            let level = match class.as_str() {
                "MH" => 3,
                "HU" => {
                    if wind_kt >= 96.0 {
                        3
                    } else {
                        2
                    }
                }
                "TS" | "STS" => 2,
                _ => 1,
            };
            let mph = (wind_kt * 1.15078).round();
            let moving = match (f(st, "movementDir"), f(st, "movementSpeed")) {
                (Some(d), Some(sp)) => format!(" Moving toward {d:.0}° at {sp:.0} mph."),
                _ => String::new(),
            };
            Some(Event {
                id: format!("storm-{id}"),
                raw: crate::util::raw_json(st),
                kind: "storm".into(),
                mood: "bad".into(),
                level,
                title: format!("{kind} {}", s(st, "name")),
                place: format!("{} basin", id.get(..2).unwrap_or("").to_uppercase()),
                lat,
                lon,
                t: parse_time(&s(st, "lastUpdate")).unwrap_or(0.0),
                source: "NOAA NHC".into(),
                link: "https://www.nhc.noaa.gov/".into(),
                why: format!("{kind}, winds {mph} mph"),
                detail: format!(
                    "Winds {mph} mph, pressure {} mb.{moving}",
                    f(st, "pressure").map(|p| p.round().to_string()).unwrap_or("?".into())
                ),
                value: Some(mph),
                ..Default::default()
            })
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let events = parse(&fx.json_from(&[URL], crate::http::has_list("activeStorms")).await?.0);
    let note = if events.is_empty() { "No active storms right now.".to_string() } else { String::new() };
    Ok(Out { events, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nhc() {
        let raw = serde_json::json!({"activeStorms": [
            {"id": "al092026", "name": "Ida", "classification": "HU", "intensity": "120", "pressure": "950",
             "latitudeNumeric": 25.1, "longitudeNumeric": -80.2, "movementDir": 315, "movementSpeed": 12, "lastUpdate": "2026-09-01T12:00:00.000Z"}
        ]});
        let ev = parse(&raw);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "Hurricane Ida");
        assert_eq!(ev[0].level, 3);
        assert_eq!(ev[0].why, "Hurricane, winds 138 mph");
        assert!(parse(&serde_json::json!({"activeStorms": []})).is_empty());
    }
}
