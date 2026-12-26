//! Today's severe thunderstorm outlook for the US from NOAA's Storm Prediction Center
//! (US public domain), and the reader for GeoJSON areas that nws.rs shares.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, parse_time, s, valid_lat_lon};
use globe_core::hazmap::Zone;
use serde_json::Value;

/// Each category's own area, the higher ones cut out of the lower.
pub const URL: &str = "https://www.spc.noaa.gov/products/outlook/day1otlk_cat.nolyr.geojson";

/// Twice a ring's area in square degrees; the sign tells which way it runs.
fn turn(r: &[[f64; 2]]) -> f64 {
    r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| a[1] * b[0] - b[1] * a[0]).sum()
}

/// Every ring of a shape, holes running the other way from outlines so that they stay
/// empty when the shape is filled. Outlines smaller than `min` degrees across are left out
/// (coasts have hundreds of islets), unless nothing else is there.
pub fn rings(g: &Value, min: f64) -> Vec<Vec<[f64; 2]>> {
    let coords = arr(g, "coordinates");
    let polygons: Vec<&[Value]> = match s(g, "type").as_str() {
        "Polygon" => vec![coords],
        "MultiPolygon" => coords.iter().filter_map(Value::as_array).map(Vec::as_slice).collect(),
        _ => vec![],
    };
    let mut out: Vec<(f64, Vec<Vec<[f64; 2]>>)> = vec![];
    for p in polygons {
        let mut parts = vec![];
        let mut wide = 0.0;
        for (n, r) in p.iter().enumerate() {
            let mut ring: Vec<[f64; 2]> = r
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|q| {
                    let (lon, lat) = (q.get(0)?.as_f64()?, q.get(1)?.as_f64()?);
                    valid_lat_lon(lat, lon).then_some([(lat * 1000.0).round() / 1000.0, (lon * 1000.0).round() / 1000.0])
                })
                .collect();
            ring.dedup();
            if ring.len() < 3 {
                if n == 0 {
                    break;
                }
                continue;
            }
            if (turn(&ring) > 0.0) != (n == 0) {
                ring.reverse();
            }
            if n == 0 {
                let span = |i: usize| {
                    let (lo, hi) = ring.iter().fold((f64::MAX, f64::MIN), |m, q| (m.0.min(q[i]), m.1.max(q[i])));
                    hi - lo
                };
                wide = span(0).max(span(1));
            }
            parts.push(ring);
        }
        if !parts.is_empty() {
            out.push((wide, parts));
        }
    }
    // The largest first: the card points at it.
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().enumerate().filter(|(n, p)| *n == 0 || p.0 >= min).flat_map(|(_, p)| p.1).collect()
}

fn level(label: &str) -> Option<(u8, &'static str)> {
    Some(match label {
        "TSTM" => (1, "Thunderstorms, not severe"),
        "MRGL" => (2, "Marginal risk of severe storms (1 of 5)"),
        "SLGT" => (3, "Slight risk of severe storms (2 of 5)"),
        "ENH" => (4, "Enhanced risk of severe storms (3 of 5)"),
        "MDT" => (5, "Moderate risk of severe storms (4 of 5)"),
        "HIGH" => (6, "High risk of severe storms (5 of 5)"),
        _ => return None,
    })
}

/// The forecaster's name, which the file carries, is not read.
pub fn parse(v: &Value) -> Vec<Zone> {
    arr(v, "features")
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            let code = s(p, "LABEL");
            let (level, name) = level(&code)?;
            let rings = rings(x.get("geometry")?, 0.0);
            (!rings.is_empty()).then(|| Zone {
                id: format!("day1-{code}"),
                code,
                name: name.into(),
                office: "NOAA Storm Prediction Center".into(),
                level,
                from: parse_time(&s(p, "VALID_ISO")).unwrap_or(0.0),
                until: parse_time(&s(p, "EXPIRE_ISO")).unwrap_or(0.0),
                rings,
            })
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json_from(&[URL], crate::http::has_list("features")).await?.0;
    let zones = parse(&raw);
    let note = match zones.iter().max_by_key(|z| z.level) {
        Some(z) => format!("Highest today: {}", z.name),
        None => "No thunderstorm areas in today's outlook".to_string(),
    };
    Ok(Out { zones, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::hazmap::inside;

    /// Fields as the center sent them on 26 Dec 2026, with a short shape.
    #[test]
    fn outlook_as_sent() {
        let v = serde_json::json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "geometry": {"type": "MultiPolygon", "coordinates": [
                [[[-81.0, 30.0], [-81.1, 30.0], [-81.1, 30.1], [-81.0, 30.0]]],
                [[[-90.0, 30.0], [-90.0, 40.0], [-80.0, 40.0], [-80.0, 30.0], [-90.0, 30.0]], [[-86.0, 34.0], [-86.0, 36.0], [-84.0, 36.0], [-84.0, 34.0], [-86.0, 34.0]]]]},
             "properties": {"DN": 2, "VALID_ISO": "2026-12-26T12:00:00+00:00", "EXPIRE_ISO": "2026-12-27T12:00:00+00:00", "FORECASTER": "Somebody",
                "LABEL": "TSTM", "LABEL2": "General Thunderstorms Risk", "stroke": "#55BB55", "fill": "#C1E9C1"}},
            {"type": "Feature", "geometry": {"type": "Polygon", "coordinates": [[[-86.0, 34.0], [-86.0, 36.0], [-84.0, 36.0], [-84.0, 34.0], [-86.0, 34.0]]]},
             "properties": {"LABEL": "MRGL"}},
            {"type": "Feature", "geometry": {"type": "GeometryCollection", "geometries": []}, "properties": {"LABEL": "", "LABEL2": ""}}
        ]});
        let z = parse(&v);
        assert_eq!(z.len(), 2);
        assert_eq!((z[0].code.as_str(), z[0].level, z[1].level), ("TSTM", 1, 2));
        assert_eq!(z[0].until - z[0].from, 86_400_000.0);
        assert!(!serde_json::to_string(&z).unwrap().contains("Somebody"));
        assert!(inside(&z[0].rings, 32.0, -85.0) && !inside(&z[0].rings, 35.0, -85.0) && inside(&z[1].rings, 35.0, -85.0));
        // The large outline comes first, and its hole runs the other way.
        assert!(turn(&z[0].rings[0]) > 0.0 && turn(&z[0].rings[1]) < 0.0 && z[0].rings.len() == 3);
        let g = v["features"][0]["geometry"].clone();
        assert_eq!(rings(&g, 0.5).len(), 2, "islets go");
        assert!(rings(&serde_json::json!({"type": "Point", "coordinates": [1, 2]}), 0.0).is_empty());
    }
}
