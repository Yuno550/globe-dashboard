//! Flood mapping activations from the Copernicus Emergency Management Service
//! (EU). Free to reuse with the source named; see CREDITS.md.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, s, valid_lat_lon};
use globe_core::model::Event;
use serde_json::Value;

pub const URL: &str = "https://rapidmapping.emergency.copernicus.eu/backend/dashboard-api/public-activations-info/?limit=100";
pub const PAGE: &str = "https://rapidmapping.emergency.copernicus.eu/";

/// "POINT (12.5 41.9)" -> (lat, lon)
pub fn point(wkt: &str) -> Option<(f64, f64)> {
    let inner = wkt.trim().strip_prefix("POINT")?.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut it = inner.split_whitespace();
    let lon: f64 = it.next()?.parse().ok()?;
    let lat: f64 = it.next()?.parse().ok()?;
    valid_lat_lon(lat, lon).then_some((lat, lon))
}

fn iso_ms(t: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(t).ok().map(|d| d.timestamp_millis() as f64).or_else(|| {
        chrono::NaiveDateTime::parse_from_str(t.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S")
            .ok()
            .map(|d| d.and_utc().timestamp_millis() as f64)
    })
}

/// Open flood activations, plus closed ones from the last 30 days.
pub fn parse(raw: &Value, now: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(raw, "results")
        .iter()
        .filter_map(|a| {
            let cat = format!("{} {}", s(a, "category"), s(a, "subCategory")).to_lowercase();
            if !cat.contains("flood") {
                return None;
            }
            let code = s(a, "code");
            if code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            let (lat, lon) = point(&s(a, "centroid"))?;
            let closed = a.get("closed").and_then(Value::as_bool).unwrap_or(false);
            let t = iso_ms(&s(a, "eventTime")).or_else(|| iso_ms(&s(a, "activationTime"))).unwrap_or(0.0);
            if closed && now - t > 30.0 * 86_400_000.0 {
                return None;
            }
            let countries: Vec<String> = a
                .get("countries")
                .and_then(Value::as_array)
                .map(|v| {
                    v.iter()
                        .filter_map(|c| c.as_str().map(String::from).or_else(|| c.get("name").and_then(Value::as_str).map(String::from)))
                        .collect()
                })
                .unwrap_or_default();
            let name = s(a, "name");
            let maps = a.get("n_products").and_then(Value::as_f64).unwrap_or(0.0) as i64;
            Some(Event {
                id: format!("flood-{code}"),
                raw: crate::util::raw_json(a),
                kind: "flood".into(),
                mood: "bad".into(),
                level: if closed { 1 } else { 2 },
                title: format!("Flood mapping {code}{}", if closed { " (closed)" } else { "" }),
                place: if countries.is_empty() { name.clone() } else { countries.join(", ") },
                lat,
                lon,
                t,
                source: "Copernicus EMS".into(),
                link: format!("{PAGE}{code}"),
                why: if closed { "Recent flood mapping, now closed".into() } else { "Satellite flood maps being made now".into() },
                detail: format!("{name}. {maps} map products so far."),
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal));
    out.truncate(25);
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json_from(&[URL], crate::http::has_list("results")).await?.0;
    let events = parse(&raw, crate::util::now_ms());
    let note = format!("{} flood activations", events.len());
    Ok(Out { events, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_open_floods_only() {
        let now = 1_765_000_000_000.0;
        let raw = serde_json::json!({"results": [
            {"code": "EMSR800", "name": "Flood in Valencia", "countries": ["Spain"], "category": "Flood", "centroid": "POINT (-0.37 39.47)",
             "eventTime": "2025-12-01T10:00:00Z", "closed": false, "n_products": 12},
            {"code": "EMSR801", "name": "Fire", "category": "Wildfire", "centroid": "POINT (1 1)", "eventTime": "2025-12-01T10:00:00Z"},
            {"code": "EMSR700", "name": "Old flood", "category": "Flood", "centroid": "POINT (1 1)", "eventTime": "2024-01-01T00:00:00Z", "closed": true},
            {"code": "<b>", "category": "Flood", "centroid": "POINT (1 1)"}
        ]});
        let e = parse(&raw, now);
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].lat, e[0].lon), (39.47, -0.37));
        assert_eq!(e[0].link, "https://rapidmapping.emergency.copernicus.eu/EMSR800");
        assert_eq!(e[0].place, "Spain");
        assert!(point("POINT (200 1)").is_none());
    }
}
