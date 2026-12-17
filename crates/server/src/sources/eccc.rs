//! Weather alerts across Canada from Environment and Climate Change Canada
//! (MSC GeoMet OGC API, `weather-alerts` collection). No key.
//! Licence: ECCC Data Services End-use Licence, commercial use allowed with the
//! credit "Data Source: Environment and Climate Change Canada".
//! One pin per forecast region that has an alert, at the middle of its area.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, now_ms, parse_time, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, hash_id, strip_tags};
use serde_json::Value;

pub const URL: &str = "https://api.weather.gc.ca/collections/weather-alerts/items?f=json&lang=en&limit=1000";
pub const LICENCE: &str = "https://eccc-msc.github.io/open-data/licence/readme_en";
pub const CREDIT: &str = "Data Source: Environment and Climate Change Canada";
/// ECCC's own public page for current alerts.
const PAGE: &str = "https://weather.gc.ca/warnings/index_e.html";
const MAX_PINS: usize = 300;

/// Level from ECCC's risk colour, then from the alert type.
pub fn level(colour: &str, kind: &str) -> u8 {
    match colour.to_ascii_lowercase().as_str() {
        "red" => 3,
        "orange" => 2,
        "yellow" => 1,
        _ => match kind {
            "warning" => 1,
            _ => 0,
        },
    }
}

/// The middle of the box around every point in a Polygon or MultiPolygon.
pub fn centre(geom: &Value) -> Option<(f64, f64)> {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    fn walk(v: &Value, b: &mut (f64, f64, f64, f64)) {
        let Some(a) = v.as_array() else { return };
        if a.len() >= 2 && a[0].is_number() && a[1].is_number() {
            let (lon, lat) = (a[0].as_f64().unwrap_or(f64::NAN), a[1].as_f64().unwrap_or(f64::NAN));
            if valid_lat_lon(lat, lon) {
                b.0 = b.0.min(lat);
                b.1 = b.1.min(lon);
                b.2 = b.2.max(lat);
                b.3 = b.3.max(lon);
            }
            return;
        }
        for x in a {
            walk(x, b);
        }
    }
    walk(geom.get("coordinates")?, &mut b);
    (b.0 <= b.2).then(|| ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0))
}

fn first_upper(t: &str) -> String {
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub fn parse(raw: &Value, now: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(raw, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            let status = s(p, "status_en").to_ascii_lowercase();
            if status.contains("ended") || status.contains("cancel") || s(p, "display_status") == "contour" {
                return None;
            }
            if parse_time(&s(p, "event_end_datetime")).is_some_and(|end| end < now) {
                return None;
            }
            let (lat, lon) = centre(ft.get("geometry")?)?;
            let kind = s(p, "alert_type").to_ascii_lowercase();
            let lv = level(&s(p, "risk_colour_en"), &kind);
            let name = strip_tags(&s(p, "alert_name_en"));
            let title = if name.is_empty() { "Weather alert".to_string() } else { first_upper(&name) };
            let region = strip_tags(&s(p, "feature_name_en"));
            let prov = s(p, "province");
            let place = match (region.is_empty(), prov.is_empty()) {
                (false, false) => format!("{region}, {prov}"),
                (false, true) => region,
                _ => "Canada".to_string(),
            };
            let colour = s(p, "risk_colour_en");
            let mut why = first_upper(if kind.is_empty() { "alert" } else { kind.as_str() });
            if !colour.is_empty() {
                why = format!("{why}, {} risk", colour.to_lowercase());
            }
            let impact = s(p, "impact_en");
            let conf = s(p, "confidence_en");
            let mut extra = Vec::new();
            if !impact.is_empty() {
                extra.push(format!("Impact: {impact}."));
            }
            if !conf.is_empty() {
                extra.push(format!("Confidence: {conf}."));
            }
            let text = strip_tags(&s(p, "alert_text_en"));
            let detail = clip(&format!("{} {} {CREDIT}.", text, extra.join(" ")).replace("  ", " "), 1100);
            let fid = s(ft, "id");
            let fid = if fid.is_empty() { s(p, "id") } else { fid };
            Some(Event {
                id: format!("ca-alert-{}", hash_id(&[&fid, &s(p, "feature_id"), &s(p, "alert_code")])),
                raw: crate::util::raw_json(p),
                kind: "wxalert".into(),
                mood: "weather".into(),
                level: lv,
                title,
                place,
                lat,
                lon,
                t: parse_time(&s(p, "publication_datetime")).unwrap_or(0.0),
                source: "Environment and Climate Change Canada".into(),
                link: PAGE.into(),
                why,
                detail,
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| b.level.cmp(&a.level).then(b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal)));
    let mut seen = std::collections::HashSet::new();
    out.retain(|e| seen.insert(e.id.clone()));
    out.truncate(MAX_PINS);
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let (raw, _) = fx.json_from(&[URL], crate::http::has_list("features")).await?;
    let events = parse(&raw, now_ms());
    let note = if events.is_empty() {
        "No weather alerts in Canada right now.".to_string()
    } else {
        format!("{} regions with alerts. {CREDIT}.", events.len())
    };
    Ok(Out { events, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_eccc_alerts() {
        // Property values as ECCC sent them (weather-alerts, 31 Oct 2026; two of that
        // day's features, cut down). The geometry is the box from ECCC's own filter
        // example in its GeoMet alerts docs.
        let bx = serde_json::json!({"type": "Polygon", "coordinates": [[[-56.0, 47.0], [-55.0, 47.0], [-55.0, 48.0], [-56.0, 48.0], [-56.0, 47.0]]]});
        let raw = serde_json::json!({"type": "FeatureCollection", "features": [
            {"id": "700460001437647014202610310502_fea1-2388", "type": "Feature", "geometry": bx,
             "properties": {"alert_code": "SFW", "alert_type": "warning", "alert_name_en": "snowfall warning",
                "risk_colour_en": "yellow", "publication_datetime": "2026-10-31T23:45:51.493Z",
                "expiration_datetime": "2026-11-01T00:45:51.493Z", "event_end_datetime": "2026-11-01T21:00:00.000Z",
                "alert_text_en": "Snow at times heavy will continue through the weekend at Pangnirtung, with total accumulation in the 25-40 cm range by Sunday evening.\n\nVisibility will likely be reduced at times."}},
            {"id": "b", "type": "Feature", "geometry": bx,
             "properties": {"confidence_en": "High", "impact_en": "Moderate", "feature_name_en": "100 Mile", "province": "BC", "status_en": "issued"}},
            {"id": "c", "type": "Feature", "geometry": bx,
             "properties": {"feature_name_en": "100 Mile", "province": "BC", "status_en": "ended"}}
        ]});
        let now = parse_time("2026-11-01T00:00:00Z").unwrap();
        let ev = parse(&raw, now);
        assert_eq!(ev.len(), 2, "ended alerts are dropped");
        let e = &ev[0];
        assert_eq!(e.title, "Snowfall warning");
        assert_eq!(e.place, "Canada");
        assert_eq!(e.level, 1);
        assert_eq!(e.kind, "wxalert");
        assert_eq!((e.lat, e.lon), (47.5, -55.5));
        assert_eq!(e.why, "Warning, yellow risk");
        assert!(e.detail.contains("25-40 cm") && e.detail.contains(CREDIT));
        assert!(e.link.starts_with("https://"));
        let b = &ev[1];
        assert_eq!(b.place, "100 Mile, BC");
        assert_eq!(b.title, "Weather alert");
        assert!(b.detail.contains("Impact: Moderate.") && b.detail.contains("Confidence: High."));
        // After the event ends it no longer shows.
        assert_eq!(parse(&raw, parse_time("2026-11-02T00:00:00Z").unwrap()).len(), 1);
        assert_eq!(level("Red", "warning"), 3);
        assert_eq!(level("", "statement"), 0);
    }
}
