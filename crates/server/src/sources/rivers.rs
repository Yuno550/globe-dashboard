//! Rivers in flood, from two official services with no key:
//! - United States: river gauges at minor, moderate or major flood stage from
//!   the National Weather Service's National Water Prediction Service gauge
//!   map service (US public domain).
//! - England: flood warnings and alerts in force from the Environment Agency's
//!   real-time flood-monitoring API (Open Government Licence v3.0). "This uses
//!   Environment Agency flood and river level data from the real-time data API (Beta)".

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, https_only, now_ms, parse_time, raw_json, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, hash_id};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

pub const US_URL: &str = "https://mapservices.weather.noaa.gov/eventdriven/rest/services/water/riv_gauges/MapServer/0/query?where=status%20IN%20(%27major%27,%27moderate%27,%27minor%27)&outFields=gaugelid,status,location,waterbody,state,obstime,url,observed,units,flood,moderate,major,latitude,longitude&returnGeometry=false&f=json";
pub const US_PAGE: &str = "https://water.noaa.gov/";
pub const UK_URL: &str = "https://environment.data.gov.uk/flood-monitoring/id/floods";
pub const UK_AREA: &str = "https://environment.data.gov.uk/flood-monitoring/id/floodAreas/";
pub const UK_DOCS: &str = "https://environment.data.gov.uk/flood-monitoring/doc/reference";
pub const OGL: &str = "https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/";
/// New flood areas looked up per fetch; the rest wait for the next one.
const AREA_LOOKUPS: usize = 30;
/// No new lookup starts after this, so a slow day still ends inside the registry's limit.
const LOOKUP_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Flood area code -> (lat, lon). Areas never move, so they're kept for the run.
static AREAS: Mutex<Option<HashMap<String, (f64, f64)>>> = Mutex::new(None);

/// Letters and digits only ("031WAF114"), so a code is safe in an address.
fn plain_code(c: &str) -> bool {
    !c.is_empty() && c.len() <= 20 && c.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn us_level(status: &str) -> Option<u8> {
    match status {
        "major" => Some(3),
        "moderate" => Some(2),
        "minor" => Some(1),
        _ => None,
    }
}

/// US gauges in flood. `now` stands in for the time, since the service gives
/// its observation time without a time zone.
pub fn parse_us(v: &Value, now: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(v, "features")
        .iter()
        .filter_map(|ft| {
            let a = ft.get("attributes")?;
            let status = s(a, "status").to_ascii_lowercase();
            let lv = us_level(&status)?;
            let (lat, lon) = (f(a, "latitude")?, f(a, "longitude")?);
            let id = s(a, "gaugelid");
            if !valid_lat_lon(lat, lon) || !plain_code(&id) {
                return None;
            }
            let (river, place, state) = (s(a, "waterbody"), s(a, "location"), s(a, "state"));
            let units = s(a, "units");
            let mut detail = format!("{} flood stage at {place}, {state}.", cap_first(&status));
            if let Some(o) = f(a, "observed") {
                detail.push_str(&format!(" Water level {o} {units}"));
                if let Some(fl) = f(a, "flood") {
                    detail.push_str(&format!(" (flood stage {fl} {units})"));
                }
                detail.push('.');
            }
            let at = s(a, "obstime");
            if !at.is_empty() {
                detail.push_str(&format!(" Reading of {at}."));
            }
            let link = https_only(&s(a, "url"));
            Some(Event {
                id: format!("river-us-{}", id.to_ascii_lowercase()),
                raw: raw_json(a),
                kind: "river".into(),
                mood: "bad".into(),
                level: lv,
                title: format!("{river}: {status} flooding"),
                place: format!("{place}, {state}"),
                lat,
                lon,
                t: now,
                source: "NOAA NWS (NWPS)".into(),
                link: if link.is_empty() { US_PAGE.into() } else { link },
                why: format!("River at {status} flood stage"),
                detail: clip(&detail, 600),
                value: f(a, "observed"),
                unit: units,
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| b.level.cmp(&a.level));
    out.truncate(300);
    out
}

fn cap_first(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// One English flood warning before it has a place: (code, level, item).
pub fn uk_warnings(v: &Value) -> Vec<(String, u8, &Value)> {
    arr(v, "items")
        .iter()
        .filter_map(|it| {
            let code = s(it, "floodAreaID");
            let lv = match f(it, "severityLevel")? as i64 {
                1 => 3,
                2 => 2,
                3 => 1,
                _ => return None,
            };
            plain_code(&code).then_some((code, lv, it))
        })
        .collect()
}

/// (lat, lon) of one flood area from /id/floodAreas/<code>.
pub fn parse_area(v: &Value) -> Option<(f64, f64)> {
    let it = v.get("items")?;
    let it = if it.is_array() { it.get(0)? } else { it };
    let (lat, lon) = (f(it, "lat")?, f(it, "long")?);
    valid_lat_lon(lat, lon).then_some((lat, lon))
}

fn known_areas() -> HashMap<String, (f64, f64)> {
    AREAS.lock().ok().and_then(|m| m.clone()).unwrap_or_default()
}

fn keep_area(code: &str, at: (f64, f64)) {
    if let Ok(mut g) = AREAS.lock() {
        g.get_or_insert_with(HashMap::new).insert(code.to_string(), at);
    }
}

pub fn uk_event(code: &str, lv: u8, it: &Value, at: (f64, f64)) -> Event {
    let severity = s(it, "severity");
    let area = s(it, "description");
    let county = it.pointer("/floodArea/county").and_then(Value::as_str).unwrap_or("").to_string();
    let river = it.pointer("/floodArea/riverOrSea").and_then(Value::as_str).unwrap_or("").to_string();
    let msg = s(it, "message").split_whitespace().collect::<Vec<_>>().join(" ");
    let t = parse_time(&format!("{}Z", s(it, "timeMessageChanged"))).unwrap_or(0.0);
    Event {
        id: format!("river-uk-{}", hash_id(&[code])),
        raw: raw_json(it),
        kind: "river".into(),
        mood: "bad".into(),
        level: lv,
        title: format!("{severity}: {area}"),
        place: [area.as_str(), county.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(", "),
        lat: at.0,
        lon: at.1,
        t,
        source: "Environment Agency (England)".into(),
        link: format!("https://check-for-flooding.service.gov.uk/target-area/{code}"),
        why: severity.clone(),
        detail: clip(&if river.is_empty() { msg } else { format!("{river}. {msg}") }, 900),
        ..Default::default()
    }
}

pub async fn fetch_us(fx: &Fetcher) -> Result<Out, String> {
    let v = fx.json(US_URL).await?;
    if v.get("error").is_some() {
        return Err("the NWS gauge service sent an error".into());
    }
    crate::http::has_list("features")(&v)?;
    let events = parse_us(&v, now_ms());
    Ok(Out { note: format!("{} US river gauges in flood", events.len()), events, ..Default::default() })
}

pub async fn fetch_uk(fx: &Fetcher) -> Result<Out, String> {
    let v = fx.json(UK_URL).await?;
    crate::http::has_list("items")(&v)?;
    let warnings = uk_warnings(&v);
    let known = known_areas();
    let end = tokio::time::Instant::now() + LOOKUP_WAIT;
    for (code, _, _) in warnings.iter().filter(|w| !known.contains_key(&w.0)).take(AREA_LOOKUPS) {
        if tokio::time::Instant::now() >= end {
            break;
        }
        if let Some(p) = fx.json(&format!("{UK_AREA}{code}")).await.ok().as_ref().and_then(parse_area) {
            // Kept at once: if this fetch is cut off, the next one goes on from here.
            keep_area(code, p);
        }
    }
    let known = known_areas();
    let events: Vec<Event> = warnings
        .iter()
        .filter_map(|(code, lv, it)| {
            let at = known.get(code)?;
            Some(uk_event(code, *lv, it, *at))
        })
        .collect();
    let waiting = warnings.len() - events.len();
    let mut note = format!("{} flood warnings and alerts in England", events.len());
    if waiting > 0 {
        note.push_str(&format!(" ({waiting} still being placed)"));
    }
    Ok(Out { note, events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_area_is_kept_as_soon_as_it_is_found() {
        keep_area("TEST1", (51.5, -0.1));
        keep_area("TEST2", (52.5, -1.1));
        let known = known_areas();
        assert_eq!((known.get("TEST1"), known.get("TEST2")), (Some(&(51.5, -0.1)), Some(&(52.5, -1.1))));
        assert!(LOOKUP_WAIT + std::time::Duration::from_secs(60) < crate::registry::FETCH_LIMIT, "ends before the fetch is cut off");
    }

    #[test]
    fn us_gauges() {
        // Trimmed from the NWS riv_gauges map service (layer 0, Observed River Stages).
        let v = serde_json::json!({"features":[
            {"attributes":{"gaugelid":"ABAG1","status":"minor","location":"GA Highway 203 near Blackshear","waterbody":"Alabaha River",
                           "state":"GA","obstime":"2026-12-17 04:30:00","url":"https://water.noaa.gov/gauges/abag1",
                           "observed":"9.81","units":"ft","flood":"9","moderate":"12","major":"14","latitude":31.375278,"longitude":-82.288889}},
            {"attributes":{"gaugelid":"XXXX1","status":"no_flooding","latitude":31.0,"longitude":-82.0}}
        ]});
        let e = parse_us(&v, 5.0);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].title, "Alabaha River: minor flooding");
        assert_eq!(e[0].level, 1);
        assert_eq!(e[0].link, "https://water.noaa.gov/gauges/abag1");
        assert!(e[0].detail.contains("Water level 9.81 ft (flood stage 9 ft)"));
        assert_eq!(e[0].id, "river-us-abag1");
    }

    #[test]
    fn english_warnings() {
        // Trimmed from /flood-monitoring/id/floods and /id/floodAreas/031WAF114.
        let v = serde_json::json!({"items":[
            {"@id":"http://environment.data.gov.uk/flood-monitoring/id/floods/031WAF114","description":"Severn Vyrnwy confluence",
             "eaAreaName":"West Midlands","floodArea":{"county":"Shropshire","notation":"031WAF114","riverOrSea":"River Severn, River Vyrnwy"},
             "floodAreaID":"031WAF114","isTidal":false,"message":"Rising river levels overnight may lead to flooding.\nFlooding is possible.",
             "severity":"Flood alert","severityLevel":3,"timeMessageChanged":"2026-12-15T16:06:00","timeRaised":"2026-12-15T16:06:22"},
            {"floodAreaID":"../x","severityLevel":1},
            {"floodAreaID":"061FWF23Old","severityLevel":4}
        ]});
        let w = uk_warnings(&v);
        assert_eq!(w.len(), 1, "odd codes and warnings no longer in force are left off");
        let area = serde_json::json!({"items":{"county":"Shropshire","lat":52.7687,"long":-2.9956,"notation":"031WAF114"}});
        let at = parse_area(&area).unwrap();
        let e = uk_event(&w[0].0, w[0].1, w[0].2, at);
        assert_eq!(e.title, "Flood alert: Severn Vyrnwy confluence");
        assert_eq!(e.place, "Severn Vyrnwy confluence, Shropshire");
        assert_eq!(e.level, 1);
        assert_eq!(e.link, "https://check-for-flooding.service.gov.uk/target-area/031WAF114");
        assert!(e.detail.starts_with("River Severn, River Vyrnwy. Rising river levels overnight"));
        assert!(!e.detail.contains('\n'));
        assert!((e.lat - 52.7687).abs() < 1e-9 && e.t > 0.0);
    }
}
