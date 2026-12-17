//! New Zealand from GeoNet (Earth Sciences New Zealand, CC BY 3.0 NZ, no key):
//! - felt earthquakes (MMI 3 and up) from the quake API, so New Zealand's
//!   smaller shakes show beside USGS's world list;
//! - the volcanic alert level of every New Zealand volcano.
//!
//! GeoNet asks for this acknowledgement, shown in the Credits panel:
//! "We acknowledge the New Zealand GeoNet programme and its sponsors NHC,
//! Earth Sciences NZ, LINZ, NEMA and MBIE for providing data used here."

use crate::http::{parse_json, Fetcher};
use crate::sources::Out;
use crate::util::{arr, f, parse_time, raw_json, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, hash_id};
use serde_json::Value;

pub const QUAKES: &str = "https://api.geonet.org.nz/quake?MMI=3";
pub const VOLCANOES: &str = "https://api.geonet.org.nz/volcano/val";
pub const POLICY: &str = "https://geonet.org.nz/policy";
const ACCEPT: &str = "application/vnd.geo+json;version=2";

/// (lon, lat) of a GeoJSON point.
fn point(feature: &Value) -> Option<(f64, f64)> {
    let c = feature.pointer("/geometry/coordinates")?.as_array()?;
    Some((c.first()?.as_f64()?, c.get(1)?.as_f64()?))
}

/// Letters, digits and dashes only, so an id is safe in a link.
fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Felt quakes. Those at or above `skip_from` are left to USGS, which already
/// pins them, so one quake doesn't show twice.
pub fn parse_quakes(v: &Value, skip_from: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(v, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            let (lon, lat) = point(ft)?;
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let id = s(p, "publicID");
            let mag = f(p, "magnitude")?;
            if !plain_id(&id) || mag >= skip_from {
                return None;
            }
            let mmi = f(p, "mmi").unwrap_or(-1.0);
            let depth = f(p, "depth").map(|d| format!(", {d:.0} km deep")).unwrap_or_default();
            let place = s(p, "locality");
            Some(Event {
                id: format!("geonet-q-{}", hash_id(&[&id])),
                raw: raw_json(ft),
                kind: "quake".into(),
                mood: "bad".into(),
                level: match mmi as i64 {
                    i64::MIN..=3 => 0,
                    4 => 1,
                    5 => 2,
                    _ => 3,
                },
                title: format!("M{mag:.1} earthquake"),
                place: place.clone(),
                lat,
                lon,
                t: parse_time(&s(p, "time")).unwrap_or(0.0),
                source: "GeoNet (NZ)".into(),
                link: format!("https://www.geonet.org.nz/earthquake/{id}"),
                why: if mmi >= 4.0 { format!("Felt strongly nearby (MMI {mmi:.0})") } else { String::new() },
                detail: clip(
                    &format!(
                        "{place}. Magnitude {mag:.1}{depth}. Shaking intensity MMI {} ({}). GeoNet quality: {}.",
                        if mmi >= 0.0 { format!("{mmi:.0}") } else { "not worked out".into() },
                        mmi_words(mmi),
                        s(p, "quality")
                    ),
                    600,
                ),
                value: Some(mag),
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| b.t.total_cmp(&a.t));
    out.truncate(40);
    out
}

/// GeoNet's own words for shaking intensity.
pub fn mmi_words(mmi: f64) -> &'static str {
    match mmi as i64 {
        i64::MIN..=2 => "unnoticeable or weak",
        3 => "weak",
        4 => "light",
        5 => "moderate",
        6 => "strong",
        7 => "severe",
        _ => "extreme",
    }
}

/// Every volcano with its alert level (0 no unrest .. 5 major eruption).
/// Level 0 is pinned quiet so the map still shows where they are.
pub fn parse_volcanoes(v: &Value) -> Vec<Event> {
    arr(v, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            let (lon, lat) = point(ft)?;
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let id = s(p, "volcanoID");
            if !plain_id(&id) {
                return None;
            }
            let lv = f(p, "level").unwrap_or(0.0).clamp(0.0, 5.0) as u8;
            let name = s(p, "volcanoTitle");
            let activity = s(p, "activity");
            Some(Event {
                id: format!("geonet-v-{id}"),
                raw: raw_json(ft),
                kind: "volcano".into(),
                mood: "bad".into(),
                level: match lv {
                    0 => 0,
                    1 => 1,
                    2 | 3 => 2,
                    _ => 3,
                },
                title: format!("{name}: volcanic alert level {lv}"),
                place: format!("{name}, New Zealand"),
                lat,
                lon,
                t: 0.0,
                source: "GeoNet (NZ)".into(),
                link: format!("https://www.geonet.org.nz/volcano/{id}"),
                why: if lv >= 1 { activity.clone() } else { String::new() },
                detail: clip(
                    &format!("{activity}. Aviation colour code {}. Hazards: {}.", s(p, "acc"), s(p, "hazards")).replace("..", "."),
                    600,
                ),
                value: Some(lv as f64),
                ..Default::default()
            })
        })
        .collect()
}

async fn geojson(fx: &Fetcher, url: &str) -> Result<Value, String> {
    let b = fx.bytes(url, ACCEPT, 4 * 1024 * 1024).await?;
    let v = parse_json(&b, "api.geonet.org.nz")?;
    crate::http::has_list("features")(&v)?;
    Ok(v)
}

pub async fn fetch_quakes(fx: &Fetcher, skip_from: f64) -> Result<Out, String> {
    let events = parse_quakes(&geojson(fx, QUAKES).await?, skip_from);
    Ok(Out { note: format!("{} felt quakes in New Zealand", events.len()), events, ..Default::default() })
}

pub async fn fetch_volcanoes(fx: &Fetcher) -> Result<Out, String> {
    let events = parse_volcanoes(&geojson(fx, VOLCANOES).await?);
    let up = events.iter().filter(|e| e.value.unwrap_or(0.0) >= 1.0).count();
    Ok(Out { note: format!("{} volcanoes, {up} above level 0", events.len()), events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn felt_quakes() {
        // Trimmed from api.geonet.org.nz/quake?MMI=3.
        let v = serde_json::json!({"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Point","coordinates":[178.4,-37.85]},
             "properties":{"publicID":"2026p943202","time":"2026-12-15T23:38:31.685Z","depth":10.184889793395996,
                           "magnitude":2.6029947874464296,"mmi":3,"locality":"10 km east of Ruatoria","quality":"best"}},
            {"type":"Feature","geometry":{"type":"Point","coordinates":[176.0,-39.0]},
             "properties":{"publicID":"2026p900001","time":"2026-12-14T10:00:00.000Z","depth":30.0,
                           "magnitude":5.1,"mmi":5,"locality":"20 km north of Taupo","quality":"best"}},
            {"type":"Feature","geometry":{"type":"Point","coordinates":[176.0,-39.0]},
             "properties":{"publicID":"bad id/../x","time":"2026-12-14T10:00:00.000Z","magnitude":3.0,"mmi":3}}
        ]});
        let q = parse_quakes(&v, 4.5);
        assert_eq!(q.len(), 1, "M5.1 is left to USGS; a strange id is dropped");
        assert_eq!(q[0].title, "M2.6 earthquake");
        assert_eq!(q[0].link, "https://www.geonet.org.nz/earthquake/2026p943202");
        assert_eq!(q[0].kind, "quake");
        assert!((q[0].lat + 37.85).abs() < 1e-9);
        let all = parse_quakes(&v, 10.0);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].level, 0);
        assert_eq!(all[1].level, 2, "MMI 5 is a heads-up");
    }

    #[test]
    fn volcano_levels() {
        // Trimmed from api.geonet.org.nz/volcano/val.
        let v = serde_json::json!({"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Point","coordinates":[175.896,-38.784]},
             "properties":{"acc":"Green","activity":"No volcanic unrest.","hazards":"Volcanic unrest hazards.","level":0,"volcanoID":"taupo","volcanoTitle":"Taupo"}},
            {"type":"Feature","geometry":{"type":"Point","coordinates":[177.183,-37.521]},
             "properties":{"acc":"Yellow","activity":"Moderate to heightened volcanic unrest.","hazards":"Volcanic unrest hazards, potential for eruption hazards.","level":2,"volcanoID":"whiteisland","volcanoTitle":"White Island"}}
        ]});
        let e = parse_volcanoes(&v);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].level, 0);
        assert_eq!(e[1].title, "White Island: volcanic alert level 2");
        assert_eq!(e[1].level, 2);
        assert_eq!(e[1].link, "https://www.geonet.org.nz/volcano/whiteisland");
        assert!(e[1].detail.contains("Yellow"));
        assert!(!e[1].detail.contains(".."));
    }
}
