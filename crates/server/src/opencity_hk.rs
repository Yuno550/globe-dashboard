//! Hong Kong's buildings from the Lands Department's "Building" dataset on the
//! Common Spatial Data Infrastructure (CSDI) Portal, read through the portal's
//! public WFS as GeoJSON, with no key.
//!
//! Each building is a footprint with a base height and a top height (metres
//! above the Hong Kong Principal Datum), so this app raises each footprint
//! from its base to its top: a plain block (like an LoD1 model), not the real
//! roof shape. The data is free for commercial and non-commercial use under
//! the CSDI Portal's terms, which ask that the Government and the CSDI Portal
//! are named as the source and that the Government's ownership is acknowledged.

use crate::citymodels::Building;
use serde_json::Value;

/// The dataset's WFS (CSDI dataset landsd_rcd_1637211194312_35158, layer csdi:Building).
pub const WFS: &str = "https://portal.csdi.gov.hk/server/services/common/landsd_rcd_1637211194312_35158/MapServer/WFSServer";
/// Buildings asked for per page (the service's own cap is 10,000).
pub const PAGE: usize = 2000;
/// The tallest building in Hong Kong is under 500 m; anything far above is a data slip.
const MAX_TOP_M: f64 = 700.0;

/// One page of buildings in a box (degrees), as GeoJSON in longitude, latitude.
/// WFS 2.0 boxes in EPSG:4326 are written latitude first.
pub fn url(s: f64, w: f64, n: f64, e: f64, start: usize) -> String {
    format!(
        "{WFS}?service=WFS&version=2.0.0&request=GetFeature&typeNames=csdi:Building&outputFormat=GeoJSON&srsName=EPSG:4326\
         &bbox={s:.6},{w:.6},{n:.6},{e:.6},urn:ogc:def:crs:EPSG::4326&count={PAGE}&startIndex={start}"
    )
}

/// Twice the signed area of a ring in longitude, latitude (positive when anticlockwise).
fn area2(r: &[[f64; 2]]) -> f64 {
    r.iter().zip(r.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum()
}

/// A GeoJSON ring ([[lon, lat], …]) without its closing point; None when it has
/// fewer than three points or a bad number.
fn ring(v: &Value) -> Option<Vec<[f64; 2]>> {
    let mut pts: Vec<[f64; 2]> = v
        .as_array()?
        .iter()
        .map(|p| {
            let p = p.as_array()?;
            let (lon, lat) = (p.first()?.as_f64()?, p.get(1)?.as_f64()?);
            ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some([lon, lat])
        })
        .collect::<Option<_>>()?;
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    (pts.len() >= 3).then_some(pts)
}

/// A footprint (outer ring, then holes, in longitude and latitude) raised from
/// `base` to `top` metres: one roof face and one wall per edge. The outer ring
/// is turned anticlockwise and holes clockwise, so every face points outward.
pub fn extrude(polygons: &[Vec<Vec<[f64; 2]>>], base: f64, top: f64) -> Building {
    let mut polys = Vec::new();
    for rings in polygons {
        let mut roof = Vec::new();
        for (k, r) in rings.iter().enumerate() {
            let mut r = r.clone();
            let ccw = area2(&r) > 0.0;
            if (k == 0) != ccw {
                r.reverse();
            }
            for (&a, &b) in r.iter().zip(r.iter().cycle().skip(1)) {
                if a == b {
                    continue;
                }
                polys.push(vec![vec![[a[1], a[0], base], [b[1], b[0], base], [b[1], b[0], top], [a[1], a[0], top]]]);
            }
            roof.push(r.iter().map(|p| [p[1], p[0], top]).collect());
        }
        polys.push(roof);
    }
    Building { polys }
}

/// One page of the WFS answer: the buildings that have both heights, and how
/// many features the page held (to know when the last page has come).
pub fn parse(v: &Value) -> (Vec<(String, Building)>, usize) {
    let feats = v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for f in feats {
        let Some(p) = f.get("properties") else { continue };
        let status = p.get("Status").and_then(Value::as_str).unwrap_or("");
        if !status.is_empty() && !status.eq_ignore_ascii_case("Active") {
            continue;
        }
        // Only the heights the Lands Department measured; a building without them is left to the map.
        let (Some(base), Some(top)) = (p.get("BaseHeight").and_then(Value::as_f64), p.get("TopHeight").and_then(Value::as_f64)) else {
            continue;
        };
        if !(base.is_finite() && top.is_finite()) || top - base < 1.0 || top > MAX_TOP_M || base < -50.0 {
            continue;
        }
        let Some(g) = f.get("geometry") else { continue };
        let coords = g.get("coordinates");
        let polys: Vec<&Value> = match g.get("type").and_then(Value::as_str) {
            Some("Polygon") => coords.into_iter().collect(),
            Some("MultiPolygon") => coords.and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default(),
            _ => continue,
        };
        let shapes: Vec<Vec<Vec<[f64; 2]>>> = polys
            .iter()
            .filter_map(|pg| {
                let all = pg.as_array()?;
                // The outer ring must be good; a bad hole is just left out.
                let mut rings = vec![ring(all.first()?)?];
                rings.extend(all.iter().skip(1).filter_map(ring));
                Some(rings)
            })
            .collect();
        if shapes.is_empty() {
            continue;
        }
        let id = match p.get("OBJECTID").and_then(Value::as_i64) {
            Some(n) => n.to_string(),
            None => f.get("id").and_then(Value::as_str).unwrap_or("").chars().take(40).collect(),
        };
        if id.is_empty() {
            continue;
        }
        out.push((id, extrude(&shapes, base, top)));
    }
    (out, feats.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opencity::{centred_in, providers_for, square_code, Provider};

    /// Two features as the CSDI WFS sent them on 2026-12-17 (Prince's Building
    /// in Central, its ring shortened to five points), plus one without heights.
    fn sample() -> Value {
        serde_json::json!({
            "type": "FeatureCollection",
            "crs": {"type": "name", "properties": {"name": "EPSG:4326"}},
            "features": [
                {"type": "Feature", "id": "Building.11",
                 "geometry": {"type": "MultiPolygon", "coordinates": [[[
                    [114.15949812, 22.28146753], [114.15901351, 22.28159462], [114.15890000, 22.28120000],
                    [114.15940000, 22.28105000], [114.15949812, 22.28146753]]]]},
                 "properties": {"OBJECTID": 11, "BuildingBlockType": "Tower", "Status": "Active",
                    "BuildingNameEN": "Prince's Building", "BaseHeight": 3.7, "TopHeight": 84.1, "Storeys": 28}},
                {"type": "Feature", "id": "Building.12",
                 "geometry": {"type": "MultiPolygon", "coordinates": [[[
                    [114.1586, 22.2807], [114.1587, 22.2807], [114.1587, 22.2808], [114.1586, 22.2807]]]]},
                 "properties": {"OBJECTID": 12, "Status": "Active", "BaseHeight": null, "TopHeight": null}}
            ]
        })
    }

    #[test]
    fn footprints_become_blocks_with_their_heights() {
        let (b, n) = parse(&sample());
        assert_eq!(n, 2);
        assert_eq!(b.len(), 1, "a building without heights is left to the map");
        let (id, bl) = &b[0];
        assert_eq!(id, "11");
        // Four walls and a roof.
        assert_eq!(bl.polys.len(), 5);
        let hs: Vec<f64> = bl.polys.iter().flatten().flatten().map(|p| p[2]).collect();
        assert!(hs.iter().all(|h| (*h - 3.7).abs() < 1e-9 || (*h - 84.1).abs() < 1e-9));
        let roof = &bl.polys[4][0];
        assert!(roof.iter().all(|p| (p[2] - 84.1).abs() < 1e-9));
        assert!((roof[0][0] - 22.28).abs() < 0.01 && (roof[0][1] - 114.159).abs() < 0.01, "latitude first: {:?}", roof[0]);
        assert!(area2(&roof.iter().map(|p| [p[1], p[0]]).collect::<Vec<_>>()) > 0.0, "the roof faces up");
        let (s, w, dh, dw) = crate::opencity::square_box(&square_code(22.2814, 114.1592).unwrap()).unwrap();
        assert!(centred_in(bl, s, w, dh, dw));
    }

    #[test]
    fn walls_face_out_and_holes_turn_the_other_way() {
        // A clockwise square with a clockwise hole: the outer ring is turned, the hole kept.
        let outer = vec![[0.0, 0.0], [0.0, 1e-4], [1e-4, 1e-4], [1e-4, 0.0]];
        let hole = vec![[3e-5, 3e-5], [3e-5, 6e-5], [6e-5, 6e-5], [6e-5, 3e-5]];
        let b = extrude(&[vec![outer, hole]], 0.0, 10.0);
        assert_eq!(b.polys.len(), 9);
        let roof = &b.polys[8];
        let r0: Vec<[f64; 2]> = roof[0].iter().map(|p| [p[1], p[0]]).collect();
        let r1: Vec<[f64; 2]> = roof[1].iter().map(|p| [p[1], p[0]]).collect();
        assert!(area2(&r0) > 0.0 && area2(&r1) < 0.0);
        // The first wall runs along an anticlockwise edge, so its outward side is to the right.
        let w = &b.polys[0][0];
        assert_eq!(w.len(), 4);
        assert!(w[0][2] == 0.0 && w[2][2] == 10.0);
    }

    #[test]
    fn hong_kong_squares_ask_the_lands_department() {
        for (la, lo) in [(22.2814, 114.1592), (22.3193, 114.1694), (22.3964, 113.9729), (22.4445, 114.0222)] {
            let c = square_code(la, lo).expect("a Hong Kong square");
            assert_eq!(providers_for(&c), vec![Provider::Hk], "{la},{lo}");
        }
        assert!(square_code(22.1987, 113.5439).is_none(), "Macau is outside");
        let u = url(22.28, 114.15, 22.29, 114.16, 0);
        assert!(u.starts_with(WFS) && u.contains("bbox=22.280000,114.150000,22.290000,114.160000,urn:ogc:def:crs:EPSG::4326"), "{u}");
        assert!(u.starts_with("https://"));
    }

    #[test]
    fn removed_and_odd_buildings_are_skipped() {
        let v = serde_json::json!({"features": [
            {"geometry": {"type": "Polygon", "coordinates": [[[114.1, 22.3], [114.1001, 22.3], [114.1001, 22.3001]]]},
             "properties": {"OBJECTID": 1, "Status": "Demolished", "BaseHeight": 5.0, "TopHeight": 20.0}},
            {"geometry": {"type": "Polygon", "coordinates": [[[114.1, 22.3], [114.1001, 22.3], [114.1001, 22.3001]]]},
             "properties": {"OBJECTID": 2, "Status": "Active", "BaseHeight": 5.0, "TopHeight": 5.2}},
            {"geometry": {"type": "Polygon", "coordinates": [[[114.1, 22.3], [114.1001, 22.3], [114.1001, 22.3001]]]},
             "properties": {"OBJECTID": 3, "Status": "Active", "BaseHeight": 5.0, "TopHeight": 25.0}}
        ]});
        let (b, n) = parse(&v);
        assert_eq!(n, 3);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].0, "3");
        assert_eq!(b[0].1.polys.len(), 4, "three walls and a roof");
    }
}
