//! Outlines of current US wildfires from NIFC's Wildland Fire Interagency Geospatial
//! Services (WFIGS), a public ArcGIS layer of the National Interagency Fire Center.
//! Opt-in (FIRE_PERIMETERS): the layer itself states no license.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::valid_lat_lon;
use globe_core::model::Cone;
use serde_json::Value;

/// The largest 300 fires, their outlines thinned to about 200 m by the server.
pub const URL: &str = "https://services3.arcgis.com/T4QMspbfLg3qTGWY/arcgis/rest/services/WFIGS_Interagency_Perimeters_Current/FeatureServer/0/query?where=1%3D1&outFields=poly_IncidentName,poly_GISAcres,attr_PercentContained&orderByFields=poly_GISAcres+DESC&resultRecordCount=300&outSR=4326&geometryPrecision=4&maxAllowableOffset=0.002&f=geojson";
pub const TERMS: &str = "https://data-nifc.opendata.arcgis.com/datasets/nifc::wfigs-current-interagency-fire-perimeters/about";

/// A fire in many pieces shows its largest few; slivers add nothing on a globe.
const MAX_PARTS: usize = 6;
const MAX_POINTS: usize = 2000;

fn ring(v: &Value) -> Vec<[f64; 2]> {
    let all: Vec<[f64; 2]> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let (lon, lat) = (p.get(0)?.as_f64()?, p.get(1)?.as_f64()?);
            valid_lat_lon(lat, lon).then_some([lat, lon])
        })
        .collect();
    let step = all.len().div_ceil(MAX_POINTS).max(1);
    all.into_iter().step_by(step).collect()
}

/// A ring's size in square degrees, enough to rank the pieces of one fire.
fn size(ring: &[[f64; 2]]) -> f64 {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a[1] * b[0] - b[1] * a[0]).sum::<f64>().abs() / 2.0
}

/// Outer rings only; unburned holes are left out.
pub fn parse(v: &Value) -> Vec<Cone> {
    let mut out = Vec::new();
    for f in crate::util::arr(v, "features") {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let name = globe_core::text::clip(&crate::util::s(props, "poly_IncidentName"), 60);
        let mut label = if name.is_empty() { "Fire".to_string() } else { format!("{name} fire") };
        if let Some(a) = crate::util::f(props, "poly_GISAcres").filter(|a| *a >= 1.0) {
            label.push_str(&format!(" · {a:.0} acres"));
        }
        if let Some(c) = crate::util::f(props, "attr_PercentContained").filter(|c| (0.0..=100.0).contains(c)) {
            label.push_str(&format!(" · {c:.0}% contained"));
        }
        let Some(g) = f.get("geometry") else { continue };
        let coords = g.get("coordinates").and_then(Value::as_array);
        let outers: Vec<&Value> = match g.get("type").and_then(Value::as_str) {
            Some("Polygon") => coords.and_then(|c| c.first()).into_iter().collect(),
            Some("MultiPolygon") => coords.into_iter().flatten().filter_map(|p| p.get(0)).collect(),
            _ => continue,
        };
        // A fire in several pieces is named once, on its largest: the source lists them in no order.
        let mut rings: Vec<_> = outers.into_iter().map(ring).filter(|r| r.len() >= 3).collect();
        rings.sort_by(|a, b| size(b).total_cmp(&size(a)));
        for ring in rings.into_iter().take(MAX_PARTS) {
            out.push(Cone { storm: String::new(), name: std::mem::take(&mut label), ring });
        }
    }
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json_from(&[URL], crate::http::has_list("features")).await?.0;
    let perimeters = parse(&raw);
    let note =
        if perimeters.is_empty() { "No mapped US fires right now.".to_string() } else { format!("{} fire outlines", perimeters.len()) };
    Ok(Out { perimeters, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_from_polygons_and_multipolygons() {
        let v = serde_json::json!({"features": [
            {"properties": {"poly_IncidentName": "Test", "poly_GISAcres": 1200.4, "attr_PercentContained": 40},
             "geometry": {"type": "Polygon", "coordinates": [[[-120.0, 38.0], [-120.1, 38.0], [-120.1, 38.1], [-120.0, 38.0]]]}},
            {"properties": {},
             "geometry": {"type": "MultiPolygon", "coordinates": [[[[-110.0, 40.0], [-110.1, 40.0], [-110.1, 40.1]]], [[[0.0, 0.0]]]]}},
            {"properties": {}, "geometry": null}
        ]});
        let p = parse(&v);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "Test fire · 1200 acres · 40% contained");
        assert_eq!(p[0].ring[0], [38.0, -120.0]);
        assert_eq!(p[1].name, "Fire");
    }

    #[test]
    fn a_fire_in_many_pieces_keeps_and_names_its_largest() {
        let square = |lon: f64, side: f64| {
            serde_json::json!([[[lon, 38.0], [lon + side, 38.0], [lon + side, 38.0 + side], [lon, 38.0 + side], [lon, 38.0]]])
        };
        // Eight specks, then the main body last.
        let mut parts: Vec<Value> = (0..8).map(|i| square(-105.0 + i as f64 * 0.01, 0.001)).collect();
        parts.push(square(-105.3, 0.2));
        let v = serde_json::json!({"features": [{"properties": {"poly_IncidentName": "Big"}, "geometry": {"type": "MultiPolygon", "coordinates": parts}}]});
        let p = parse(&v);
        assert_eq!(p.len(), MAX_PARTS);
        assert_eq!((p[0].name.as_str(), p[0].ring[0]), ("Big fire", [38.0, -105.3]));
        assert!(p[1..].iter().all(|c| c.name.is_empty()));
    }
}
