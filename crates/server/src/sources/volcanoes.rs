//! US volcanoes above normal, from the USGS Volcano Hazards Program's public
//! volcano API (US public domain, no key): every volcano at yellow, orange or
//! red, with its alert level and the observatory's latest notice.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, https_only, raw_json, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, hash_id};
use serde_json::Value;

pub const URL: &str = "https://volcanoes.usgs.gov/vsc/api/volcanoApi/elevated";
pub const PAGE: &str = "https://www.usgs.gov/programs/VHP";

/// The observatory's full name from its short code.
fn observatory(code: &str) -> &'static str {
    match code.to_ascii_lowercase().as_str() {
        "avo" => "Alaska Volcano Observatory",
        "hvo" => "Hawaiian Volcano Observatory",
        "cvo" => "Cascades Volcano Observatory",
        "calvo" => "California Volcano Observatory",
        "yvo" => "Yellowstone Volcano Observatory",
        _ => "USGS volcano observatory",
    }
}

/// "2026-05-04 20:04:43" (UTC) as milliseconds.
fn utc(t: &str) -> f64 {
    chrono::NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%d %H:%M:%S").map(|d| d.and_utc().timestamp_millis() as f64).unwrap_or(0.0)
}

pub fn level(alert: &str, color: &str) -> u8 {
    match (alert.to_ascii_uppercase().as_str(), color.to_ascii_uppercase().as_str()) {
        ("WARNING", _) | (_, "RED") => 3,
        ("WATCH", _) | (_, "ORANGE") => 2,
        ("ADVISORY", _) | (_, "YELLOW") => 1,
        _ => 0,
    }
}

pub fn parse(v: &Value) -> Vec<Event> {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| {
            let (lat, lon) = (f(x, "lat")?, f(x, "long")?);
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let name = s(x, "vName");
            let (alert, color) = (s(x, "alertLevel"), s(x, "colorCode"));
            let lv = level(&alert, &color);
            if name.is_empty() || lv == 0 {
                return None;
            }
            let obs = observatory(&s(x, "obs"));
            let prev = s(x, "alertLevelPrev");
            let threat = s(x, "nvewsThreat");
            let mut detail = s(x, "noticeSynopsis");
            // The level before may have been the higher one.
            match level(&prev, "").cmp(&level(&alert, "")) {
                _ if prev.is_empty() => {}
                std::cmp::Ordering::Less => detail.push_str(&format!(" Raised from {prev}.")),
                std::cmp::Ordering::Greater => detail.push_str(&format!(" Lowered from {prev}.")),
                std::cmp::Ordering::Equal => {}
            }
            if !threat.is_empty() {
                detail.push_str(&format!(" USGS threat rating: {threat}."));
            }
            detail.push_str(&format!(" From the {obs}."));
            let link = https_only(&s(x, "noticeUrl"));
            Some(Event {
                id: format!("usgs-v-{}", hash_id(&[&s(x, "vnum"), &name])),
                raw: raw_json(x),
                kind: "volcano".into(),
                mood: "bad".into(),
                level: lv,
                title: format!("{name}: {} / {}", alert.to_uppercase(), color.to_uppercase()),
                place: name.clone(),
                lat,
                lon,
                t: utc(&s(x, "sentUtc")),
                source: "USGS Volcano Hazards Program".into(),
                link: if link.is_empty() { PAGE.into() } else { link },
                why: format!("Volcano alert level {}", alert.to_lowercase()),
                detail: clip(detail.trim(), 900),
                value: Some(lv as f64),
                ..Default::default()
            })
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let v = fx.json(URL).await?;
    if !v.is_array() {
        return Err("the USGS volcano API sent no list".into());
    }
    let events = parse(&v);
    Ok(Out { note: format!("{} US volcanoes above normal", events.len()), events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_volcanoes() {
        // Trimmed from volcanoes.usgs.gov/vsc/api/volcanoApi/elevated.
        let v = serde_json::json!([
            {"noticeId":"DOI-USGS-AVO-2026-05-04T20:00:55+00:00","vName":"Great Sitkin","vnum":"311120","volcanoCd":"ak111",
             "nvewsThreat":"High Threat","lat":52.0765,"long":-176.1109,
             "noticeSynopsis":"AVO Great Sitkin ORANGE/WATCH - Slow eruption of lava within the summit crater continues.",
             "obs":"avo","alertLevel":"WATCH","colorCode":"ORANGE","sentUtc":"2026-05-04 20:04:43",
             "alertLevelPrev":"ADVISORY","colorCodePrev":"YELLOW",
             "noticeUrl":"https://volcanoes.usgs.gov/hans2/view/notice/DOI-USGS-AVO-2026-05-04T20:00:55+00:00"},
            {"vName":"Shishaldin","vnum":"311360","lat":54.7554,"long":-163.9711,"obs":"avo",
             "alertLevel":"ADVISORY","colorCode":"YELLOW","sentUtc":"2026-05-04 20:04:43","noticeUrl":"javascript:alert(1)"},
            {"vName":"Nowhere","lat":95.0,"long":0.0,"alertLevel":"WATCH","colorCode":"ORANGE"}
        ]);
        let e = parse(&v);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].title, "Great Sitkin: WATCH / ORANGE");
        assert_eq!(e[0].level, 2);
        assert!(e[0].detail.contains("Alaska Volcano Observatory"));
        assert!(e[0].detail.contains("Raised from ADVISORY"));
        assert!(e[0].link.starts_with("https://volcanoes.usgs.gov/hans2/view/notice/"));
        assert!(e[0].t > 0.0);
        assert_eq!((e[1].level, e[1].link.as_str()), (1, PAGE), "a non-https notice link falls back to the program page");
    }

    #[test]
    fn a_lowered_alert_doesnt_read_as_raised() {
        let one = |now: &str, before: &str| {
            let v = serde_json::json!([{"vName": "Great Sitkin", "lat": 52.0765, "long": -176.1109, "obs": "avo",
                "alertLevel": now, "colorCode": "YELLOW", "alertLevelPrev": before}]);
            parse(&v)[0].detail.clone()
        };
        assert!(one("ADVISORY", "WATCH").contains("Lowered from WATCH"));
        assert!(one("WATCH", "NORMAL").contains("Raised from NORMAL"));
        let same = one("ADVISORY", "ADVISORY");
        assert!(!same.contains("Raised") && !same.contains("Lowered"), "{same}");
    }

    #[test]
    fn levels() {
        assert_eq!(level("WARNING", "RED"), 3);
        assert_eq!(level("NORMAL", "GREEN"), 0);
        assert_eq!(level("", "ORANGE"), 2);
    }
}
