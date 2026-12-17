//! Wildfires, storms, volcanoes and floods from NASA EONET (open, no key).

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, https_only, parse_time, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::hash_id;
use serde_json::Value;

pub const URL: &str = "https://eonet.gsfc.nasa.gov/api/v3/events?status=open&days=14&limit=120";

fn kind(cat: &str) -> Option<(&'static str, u8)> {
    Some(match cat {
        "severeStorms" => ("Storm", 2),
        "volcanoes" => ("Volcano", 2),
        "floods" => ("Flood", 2),
        "wildfires" => ("Wildfire", 1),
        "landslides" => ("Landslide", 1),
        "dustHaze" => ("Dust and haze", 0),
        _ => return None,
    })
}

/// A point, or the middle of a polygon's outer ring, as (lon, lat).
fn centre(g: &Value) -> Option<(f64, f64)> {
    let c = g.get("coordinates")?.as_array()?;
    if s(g, "type") == "Point" {
        return Some((c.first()?.as_f64()?, c.get(1)?.as_f64()?));
    }
    let ring = c.first()?.as_array()?;
    let pts: Vec<(f64, f64)> = ring
        .iter()
        .filter_map(|p| {
            let p = p.as_array()?;
            Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
        })
        .collect();
    // A closed ring repeats its first point at the end; count it once.
    let pts = match (pts.first(), pts.last()) {
        (Some(a), Some(b)) if pts.len() > 1 && a == b => &pts[..pts.len() - 1],
        _ => &pts[..],
    };
    if pts.is_empty() {
        return None;
    }
    // Longitudes are taken relative to the first point, so a fire area that
    // crosses the 180° line centres there and not on the far side of the world.
    let lon0 = pts[0].0;
    let n = pts.len() as f64;
    let dlon = pts.iter().map(|p| (p.0 - lon0 + 540.0).rem_euclid(360.0) - 180.0).sum::<f64>() / n;
    let lon = (lon0 + dlon + 540.0).rem_euclid(360.0) - 180.0;
    Some((lon, pts.iter().map(|p| p.1).sum::<f64>() / n))
}

pub fn parse(raw: &Value) -> Vec<Event> {
    let mut out: Vec<Event> = arr(raw, "events")
        .iter()
        .filter_map(|ev| {
            let cat = s(arr(ev, "categories").first()?, "id");
            let (label, lv) = kind(&cat)?;
            let last = arr(ev, "geometry").last()?;
            let (lon, lat) = centre(last)?;
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let link = arr(ev, "sources").iter().map(|x| https_only(&s(x, "url"))).find(|u| !u.is_empty()).unwrap_or_default();
            let mag = f(last, "magnitudeValue").map(|m| format!(" {m} {}.", s(last, "magnitudeUnit"))).unwrap_or_default();
            Some(Event {
                id: format!("hazard-{}", hash_id(&[&s(ev, "id")])),
                raw: crate::util::raw_json(ev),
                kind: "hazard".into(),
                mood: "bad".into(),
                level: lv,
                title: s(ev, "title"),
                place: label.into(),
                lat,
                lon,
                t: parse_time(&s(last, "date")).unwrap_or(0.0),
                source: "NASA EONET".into(),
                link,
                why: if lv >= 2 { format!("Active {} tracked by NASA", label.to_lowercase()) } else { String::new() },
                detail: format!("{label} still open in NASA's natural event tracker.{mag}"),
                ..Default::default()
            })
        })
        .collect();
    out.sort_by(|a, b| b.level.cmp(&a.level).then(b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal)));
    out.truncate(40);
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    Ok(Out { events: parse(&fx.json_from(&[URL], crate::http::has_list("events")).await?.0), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_eonet() {
        let raw = serde_json::json!({"events": [
            {"id": "EONET_1", "title": "Wildfire in Chile", "categories": [{"id": "wildfires"}],
             "sources": [{"url": "https://inciweb.example/1"}],
             "geometry": [{"type": "Point", "date": "2026-12-14T00:00:00Z", "coordinates": [-71.0, -36.0]}]},
            {"id": "EONET_2", "title": "Etna", "categories": [{"id": "volcanoes"}], "sources": [],
             "geometry": [{"type": "Polygon", "date": "2026-12-15T00:00:00Z", "coordinates": [[[15.0, 37.7], [15.2, 37.7], [15.2, 37.8], [15.0, 37.8]]]}]},
            {"id": "EONET_3", "title": "Sea ice", "categories": [{"id": "seaLakeIce"}], "geometry": []}
        ]});
        let ev = parse(&raw);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].title, "Etna");
        assert!((ev[0].lat - 37.75).abs() < 1e-9);
        assert_eq!(ev[1].link, "https://inciweb.example/1");
        assert_eq!(ev[1].source, "NASA EONET");
        assert!((ev[0].lon - 15.1).abs() < 1e-9);
    }

    #[test]
    fn area_across_the_date_line_centres_there() {
        let g = serde_json::json!({"type": "Polygon", "coordinates": [[[179.0, -17.0], [-179.0, -17.0], [-179.0, -16.0], [179.0, -16.0], [179.0, -17.0]]]});
        let (lon, lat) = centre(&g).unwrap();
        assert!((lon.abs() - 180.0).abs() < 1e-9, "{lon}");
        assert!((lat + 16.5).abs() < 1e-9, "the closing point is counted once: {lat}");
    }
}
