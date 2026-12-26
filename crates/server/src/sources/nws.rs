//! Active National Weather Service alerts for home (free, US only), and the areas of every
//! alert in the US for the map (public domain).
//! Ported from the World Dashboard.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, https_only, parse_time, s};
use globe_core::hazmap::Zone;
use globe_core::model::{Event, Home, SideItem};
use globe_core::text::clip;
use serde_json::Value;

pub fn level(severity: &str) -> u8 {
    match severity {
        "Extreme" => 3,
        "Severe" => 2,
        "Moderate" => 1,
        _ => 0,
    }
}

pub fn parse(raw: &Value, home: &Home) -> (Vec<Event>, Vec<SideItem>) {
    let mut events = Vec::new();
    let mut side = Vec::new();
    for ft in arr(raw, "features").iter().take(20) {
        let Some(p) = ft.get("properties") else { continue };
        let lv = level(&s(p, "severity"));
        let id = format!("nws-{}", globe_core::text::hash_id(&[&s(p, "id")]));
        let title = if s(p, "event").is_empty() { "Weather alert".to_string() } else { s(p, "event") };
        let link = {
            let l = https_only(&s(p, "@id"));
            if l.is_empty() {
                "https://www.weather.gov/".to_string()
            } else {
                l
            }
        };
        let t = parse_time(&s(p, "sent")).or_else(|| parse_time(&s(p, "effective"))).unwrap_or(0.0);
        let text = clip(&format!("{} {}", s(p, "description"), s(p, "instruction")), 900);
        let headline = s(p, "headline");
        let sub = clip(if headline.is_empty() { s(p, "areaDesc") } else { headline }.as_str(), 140);
        side.push(SideItem {
            id: id.clone(),
            kind: "alert".into(),
            level: lv,
            title: title.clone(),
            sub: sub.clone(),
            t,
            source: "National Weather Service".into(),
            link: link.clone(),
            detail: text.clone(),
            ..Default::default()
        });
        events.push(Event {
            id,
            raw: crate::util::raw_json(ft),
            kind: "alert".into(),
            mood: "bad".into(),
            level: lv,
            title,
            place: home.name.clone(),
            lat: home.lat,
            lon: home.lon,
            t,
            source: "National Weather Service".into(),
            link,
            why: format!("{} alert for home", s(p, "severity")),
            detail: if text.is_empty() { sub } else { text },
            home: true,
            ..Default::default()
        });
    }
    (events, side)
}

pub async fn fetch(fx: &Fetcher, c: &Config) -> Result<Out, String> {
    let url = format!("https://api.weather.gov/alerts/active?point={:.4},{:.4}", c.home.lat, c.home.lon);
    let (raw, _) = fx.json_from(&[url.as_str()], crate::http::has_list("features")).await?;
    let (events, side) = parse(&raw, &c.home);
    let note = if events.is_empty() { "No weather alerts at home.".to_string() } else { String::new() };
    Ok(Out { events, side, note, ..Default::default() })
}

/// NOAA's own map of watches, warnings and advisories: the areas already as shapes (the alerts
/// API gives most only as zone numbers), thinned to about 3 km by the server.
pub const US_URL: &str = "https://mapservices.weather.noaa.gov/eventdriven/rest/services/WWA/watch_warn_adv/MapServer/1/query?where=1%3D1&outFields=prod_type,sig,wfo,onset,ends,expiration,cap_id&outSR=4326&geometryPrecision=3&maxAllowableOffset=0.03&f=geojson";

/// One zone for each area on the map; an alert for five counties is five areas.
pub fn parse_us(raw: &Value, now: f64) -> Vec<Zone> {
    let mut seen: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    arr(raw, "features")
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            let name = clip(&s(p, "prod_type"), 60);
            let until = parse_time(&s(p, "ends")).or_else(|| parse_time(&s(p, "expiration"))).unwrap_or(0.0);
            let rings = super::spc::rings(x.get("geometry")?, 0.08);
            if name.is_empty() || rings.is_empty() || (until > 0.0 && until < now) {
                return None;
            }
            let (code, level) = match s(p, "sig").as_str() {
                "W" => ("W", 3),
                "A" => ("A", 2),
                "Y" => ("Y", 1),
                _ => ("S", 0),
            };
            let cap = s(p, "cap_id");
            let n = seen.entry(cap.clone()).and_modify(|n| *n += 1).or_insert(0);
            let wfo = s(p, "wfo");
            Some(Zone {
                id: globe_core::text::hash_id(&[&cap, &n.to_string()]),
                code: code.into(),
                name,
                office: if wfo.is_empty() { String::new() } else { format!("NWS office {}", clip(&wfo, 8)) },
                level,
                from: parse_time(&s(p, "onset")).unwrap_or(0.0),
                until,
                rings,
            })
        })
        .collect()
}

pub async fn fetch_us(fx: &Fetcher) -> Result<Out, String> {
    let (raw, _) = fx.json_from(&[US_URL], crate::http::has_list("features")).await?;
    let zones = parse_us(&raw, crate::util::now_ms());
    let warnings = zones.iter().filter(|z| z.level == 3).count();
    Ok(Out { note: format!("{} areas, {warnings} of them under a warning", zones.len()), zones, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_alerts() {
        let home = Home { name: "Home".into(), lat: 40.0, lon: -73.0, ..Default::default() };
        let raw = serde_json::json!({"features": [{"properties": {"id": "urn:1", "event": "Winter Storm Warning", "severity": "Severe",
            "headline": "Winter Storm Warning until Wed", "description": "Heavy snow.", "instruction": "Stay off roads.",
            "sent": "2026-12-15T10:00:00-05:00", "@id": "https://api.weather.gov/alerts/urn:1"}}]});
        let (ev, side) = parse(&raw, &home);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].level, 2);
        assert_eq!(side[0].source, "National Weather Service");
        assert!(side[0].detail.contains("Stay off roads"));
    }

    /// Fields as NOAA's map sent them on 26 Dec 2026, with a short shape.
    #[test]
    fn areas_across_the_us() {
        let area = |kind: &str, sig: &str, ends: &str| {
            serde_json::json!({"type": "Feature", "geometry": {"type": "Polygon", "coordinates": [[[-84.0, 30.0], [-84.0, 31.0], [-83.0, 31.0], [-84.0, 30.0]]]},
                "properties": {"prod_type": kind, "sig": sig, "wfo": "KTAE", "onset": "2026-12-26T02:17:00-05:00", "ends": ends,
                    "expiration": "2026-12-26T14:30:00-05:00", "cap_id": "urn:oid:2.49.0.1.840.0.720d.004.1"}})
        };
        let raw = serde_json::json!({"features": [
            area("Flood Warning", "W", "2026-12-30T16:00:00-05:00"),
            area("Flood Warning", "W", "2026-12-30T16:00:00-05:00"),
            area("Special Weather Statement", " ", ""),
            area("Wind Advisory", "Y", "2026-12-26T03:00:00-05:00"),
            {"type": "Feature", "geometry": null, "properties": {"prod_type": "Gale Watch"}}
        ]});
        let now = parse_time("2026-12-26T10:00:00Z").unwrap();
        let z = parse_us(&raw, now);
        assert_eq!(z.iter().map(|z| z.level).collect::<Vec<_>>(), [3, 3, 0], "what is over is left out");
        assert_ne!(z[0].id, z[1].id, "two areas of one alert are two items");
        assert_eq!((z[0].name.as_str(), z[0].office.as_str()), ("Flood Warning", "NWS office KTAE"));
        assert_eq!(z[2].until, parse_time("2026-12-26T19:30:00Z").unwrap());
    }
}
