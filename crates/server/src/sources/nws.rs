//! Active National Weather Service alerts for home (free, US only).
//! Ported from the World Dashboard.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, https_only, parse_time, s};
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
}
