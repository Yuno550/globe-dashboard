//! Active hurricanes and tropical storms from NOAA's National Hurricane Center
//! (public domain, no key). Covers the Atlantic and eastern/central Pacific.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, parse_time, s, valid_lat_lon};
use globe_core::model::{Cone, Event};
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

/// Each storm's forecast cone file (KMZ), if the NHC lists one: (storm id, name, link).
pub fn cone_links(raw: &Value) -> Vec<(String, String, String)> {
    arr(raw, "activeStorms")
        .iter()
        .filter_map(|st| {
            let link = st.get("trackCone").map(|c| s(c, "kmzFile")).unwrap_or_default();
            (link.starts_with("https://www.nhc.noaa.gov/")).then(|| (format!("storm-{}", s(st, "id")), s(st, "name"), link))
        })
        .take(8)
        .collect()
}

/// The first outline in a KML file: [lat, lon] points.
pub fn kml_ring(kml: &str) -> Vec<[f64; 2]> {
    let Some(start) = kml.find("<coordinates>") else { return vec![] };
    let rest = &kml[start + 13..];
    let body = rest.split("</coordinates>").next().unwrap_or("");
    body.split_whitespace()
        .filter_map(|p| {
            let mut it = p.split(',');
            let lon: f64 = it.next()?.parse().ok()?;
            let lat: f64 = it.next()?.parse().ok()?;
            valid_lat_lon(lat, lon).then_some([lat, lon])
        })
        .take(2000)
        .collect()
}

/// The KML inside a KMZ (a zip file).
pub fn kmz_text(bytes: &[u8]) -> Option<String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).ok()?;
        if f.name().to_ascii_lowercase().ends_with(".kml") && f.size() < 8 * 1024 * 1024 {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).ok()?;
            return Some(s);
        }
    }
    None
}

/// The storms listed, or a failure when the NHC lists some and none could be read: that isn't
/// "no active storms".
fn checked(raw: &Value) -> Result<Vec<Event>, String> {
    let (events, listed) = (parse(raw), arr(raw, "activeStorms").len());
    if events.is_empty() && listed > 0 {
        return Err(format!("the NHC lists {listed} active storms, but none could be read"));
    }
    Ok(events)
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json_from(&[URL], crate::http::has_list("activeStorms")).await?.0;
    let events = checked(&raw)?;
    let mut cones = Vec::new();
    for (storm, name, link) in cone_links(&raw) {
        if let Ok(b) = fx.bytes(&link, "application/vnd.google-earth.kmz", 4 * 1024 * 1024).await {
            let ring = kmz_text(&b).map(|k| kml_ring(&k)).unwrap_or_default();
            if ring.len() >= 3 {
                cones.push(Cone { storm, name, ring });
            }
        }
    }
    let note = if events.is_empty() { "No active storms right now.".to_string() } else { format!("{} forecast cones", cones.len()) };
    Ok(Out { events, cones, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storms_that_cant_be_read_are_a_failure() {
        assert!(checked(&serde_json::json!({"activeStorms": []})).unwrap().is_empty());
        assert!(checked(&serde_json::json!({"activeStorms": [{"id": "al012026", "lat": "somewhere"}]})).is_err());
    }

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

    #[test]
    fn cones() {
        let raw = serde_json::json!({"activeStorms": [
            {"id": "al092026", "name": "Ida", "trackCone": {"kmzFile": "https://www.nhc.noaa.gov/storm_graphics/api/AL092026_CONE_latest.kmz"}},
            {"id": "al102026", "name": "X", "trackCone": {"kmzFile": "http://example.com/x.kmz"}}
        ]});
        let l = cone_links(&raw);
        assert_eq!(l.len(), 1, "only https links from the NHC");
        assert_eq!(l[0].0, "storm-al092026");
        let kml = "<kml><Polygon><coordinates>-80.1,25.0,0 -81.0,26.5,0 -79.0,27.0,0 -80.1,25.0,0</coordinates></Polygon></kml>";
        let r = kml_ring(kml);
        assert_eq!(r.len(), 4);
        assert_eq!(r[1], [26.5, -81.0]);
        // A real zip with the KML inside.
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file("cone.kml", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, kml.as_bytes()).unwrap();
            w.finish().unwrap();
        }
        assert_eq!(kmz_text(buf.get_ref()).as_deref(), Some(kml));
        assert!(kmz_text(b"nope").is_none());
    }
}
