//! Upcoming rocket launches from Launch Library 2 by The Space Devs, one pin per
//! launch pad. No key: 15 requests an hour, so one request is kept for four hours.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, parse_time, raw_json, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::clip;
use serde_json::Value;

pub const URL: &str = "https://ll.thespacedevs.com/2.3.0/launches/upcoming/?limit=40&hide_recent_previous=true";
pub const TERMS: &str = "https://github.com/TheSpaceDevs/Tutorials/blob/main/faqs/faq_TSD.md";
const PAGE: &str = "https://thespacedevs.com/llapi";

/// `Event::unit` of a launch whose day is set but whose hour is not.
pub const DAY_ONLY: &str = "day";

/// How exact the liftoff time is: Some(true) to the hour or better, Some(false)
/// when only the day is set, None when not even that (a month, a quarter).
fn exact(precision: &str) -> Option<bool> {
    match precision {
        "Second" | "Minute" | "Hour" => Some(true),
        "Morning" | "Afternoon" | "Day" => Some(false),
        _ => None,
    }
}

fn name_of(v: &Value, key: &str) -> String {
    v.get(key).map(|x| s(x, "name")).unwrap_or_default()
}

/// "2026-12-24 19:47 UTC", or the date alone when only the day is set.
fn when(net: f64, timed: bool) -> String {
    let form = if timed { "%Y-%m-%d %H:%M UTC" } else { "%Y-%m-%d, time not set" };
    chrono::DateTime::from_timestamp_millis(net as i64).map(|d| d.format(form).to_string()).unwrap_or_default()
}

/// Soonest launch first; a pad's later launches are listed on its one pin.
pub fn parse(v: &Value, now: f64) -> Vec<Event> {
    let mut list: Vec<(f64, bool, &Value)> = crate::util::arr(v, "results")
        .iter()
        .filter_map(|x| {
            let timed = exact(&name_of(x, "net_precision"))?;
            let net = parse_time(&s(x, "net"))?;
            // A date with no hour stands for that whole day.
            let over = if timed { net } else { net + 86_400_000.0 };
            (over > now).then_some((net, timed, x))
        })
        .collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Event> = Vec::new();
    for (net, timed, x) in list {
        let Some(pad) = x.get("pad") else { continue };
        let (Some(lat), Some(lon)) = (f(pad, "latitude"), f(pad, "longitude")) else { continue };
        let (id, title) = (format!("ll2-pad-{}", s(pad, "id")), clip(&s(x, "name"), 120));
        if !valid_lat_lon(lat, lon) || title.is_empty() {
            continue;
        }
        if let Some(first) = out.iter_mut().find(|e| e.id == id) {
            first.detail.push_str(&format!(" Next from this pad: {title}, {}.", when(net, timed)));
            continue;
        }
        let (site, status, who) = (name_of(pad, "location"), name_of(x, "status"), name_of(x, "launch_service_provider"));
        let mut detail = format!("Planned liftoff {}.", when(net, timed));
        if !status.is_empty() {
            detail.push_str(&format!(" Status: {status}."));
        }
        if !who.is_empty() {
            detail.push_str(&format!(" Launched by {who}."));
        }
        let about = x.get("mission").map(|m| s(m, "description")).unwrap_or_default();
        if !about.is_empty() {
            detail.push_str(&format!(" {}", clip(&about, 400)));
        }
        out.push(Event {
            id,
            raw: raw_json(x),
            kind: "launch".into(),
            mood: "neutral".into(),
            title,
            place: if site.is_empty() { s(pad, "name") } else { format!("{}, {site}", s(pad, "name")) },
            lat,
            lon,
            t: net,
            source: "The Space Devs, Launch Library 2".into(),
            link: PAGE.into(),
            why: "Upcoming rocket launch".into(),
            detail,
            unit: if timed { String::new() } else { DAY_ONLY.into() },
            ..Default::default()
        });
    }
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json_from(&[URL], crate::http::has_list("results")).await?.0;
    let events = parse(&raw, crate::util::now_ms());
    Ok(Out { note: format!("next launch at {} pads", events.len()), events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(name: &str, net: &str, precision: &str, status: &str, pad: Value) -> Value {
        serde_json::json!({"name": name, "net": net, "net_precision": {"name": precision}, "status": {"name": status},
            "launch_service_provider": {"id": 121, "name": "SpaceX"}, "mission": {"name": "x", "description": ""}, "pad": pad})
    }

    #[test]
    fn one_pin_per_pad_with_the_next_launch() {
        // Trimmed from ll.thespacedevs.com/2.3.0/launches/upcoming on 23 December 2026.
        let slc4e = serde_json::json!({"id": 16, "name": "Space Launch Complex 4E", "latitude": 34.632, "longitude": -120.611,
            "location": {"id": 11, "name": "Vandenberg SFB, CA, USA"}});
        let plesetsk = serde_json::json!({"id": 48, "name": "Unknown Pad", "latitude": 62.925556, "longitude": 40.577778,
            "location": {"name": "Plesetsk Cosmodrome, Russian Federation"}});
        let mahia = serde_json::json!({"id": 210, "name": "Unknown Pad", "latitude": -39.260881, "longitude": 177.865826,
            "location": {"name": "Rocket Lab Launch Complex 1, Mahia Peninsula, New Zealand"}});
        let v = serde_json::json!({"count": 470, "results": [
            launch("Falcon 9 Block 5 | USSF-494", "2026-12-28T01:48:00Z", "Minute", "Go for Launch", slc4e.clone()),
            launch("Falcon 9 Block 5 | Starlink Group 15-21", "2026-12-24T19:47:00Z", "Second", "Go for Launch", slc4e.clone()),
            launch("Electron | LOX'd & Loaded (LOXSAT 1)", "2026-12-23T05:16:00Z", "Minute", "Launch Successful", mahia.clone()),
            launch("Electron | BlackSky Gen-3 7", "2026-12-26T12:45:00Z", "Day", "Go for Launch", mahia),
            launch("Soyuz 2.1b/Fregat | Kosmos (EKS 7/Tundra 7?)", "2026-12-31T00:00:00Z", "Month", "To Be Determined", plesetsk)
        ]});
        let now = parse_time("2026-12-24T03:00:00Z").unwrap();
        let e = parse(&v, now);
        assert_eq!(
            e.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["ll2-pad-16", "ll2-pad-210"],
            "no pin for a launch with no set day"
        );
        assert_eq!(e[0].title, "Falcon 9 Block 5 | Starlink Group 15-21");
        assert_eq!(e[0].place, "Space Launch Complex 4E, Vandenberg SFB, CA, USA");
        assert_eq!(e[0].t, parse_time("2026-12-24T19:47:00Z").unwrap());
        assert!(
            e[0].detail.contains("Planned liftoff 2026-12-24 19:47 UTC. Status: Go for Launch. Launched by SpaceX."),
            "{}",
            e[0].detail
        );
        assert!(e[0].detail.contains("Next from this pad: Falcon 9 Block 5 | USSF-494, 2026-12-28 01:48 UTC."), "{}", e[0].detail);
        assert_eq!(e[1].title, "Electron | BlackSky Gen-3 7", "the launch that already flew is left out");
        assert_eq!(e[1].unit, DAY_ONLY);
        assert!(e[1].detail.contains("2026-12-26, time not set"), "{}", e[1].detail);
        assert!(e.iter().all(|e| e.level == 0 && e.value.is_none()));
    }

    #[test]
    fn a_day_only_launch_stays_through_its_day() {
        let pad = serde_json::json!({"id": 1, "name": "P", "latitude": 1.0, "longitude": 2.0});
        let v = serde_json::json!({"results": [launch("A", "2026-12-26T00:00:00Z", "Day", "", pad)]});
        assert_eq!(parse(&v, parse_time("2026-12-26T20:00:00Z").unwrap()).len(), 1);
        assert!(parse(&v, parse_time("2026-12-27T00:00:01Z").unwrap()).is_empty());
    }
}
