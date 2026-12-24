//! Buildings from official building footprints that carry a ground height and a
//! roof height for each building (New York City and San Francisco), read through
//! the cities' own Socrata open data APIs one box at a time and stood up as
//! simple blocks: the footprint at the roof height, with straight walls down to
//! the ground. These are block models (like LoD1), not roof shapes.
//!
//! - New York City: "BUILDING" (building footprints, dataset 5zhs-2jue) from the
//!   NYC Office of Technology and Innovation on NYC Open Data. Roof height in
//!   feet above the ground, ground elevation in feet (NAVD88). NYC Admin. Code
//!   § 23-502(d): public data sets are made available without any restrictions
//!   on their use; the source, version and changes are named in the credit.
//! - San Francisco: "Building Footprints" (dataset ynuv-fyni) from DataSF, the
//!   City and County of San Francisco, with LiDAR heights: lowest ground in
//!   metres (NAVD88) and heights above it. A block stands at the median height,
//!   a tower at its highest point (see `sf_heights`). ODC PDDL 1.0.

use crate::citymodels::Building;
use crate::opencity::Provider;
use serde_json::Value;

const FT: f64 = 0.3048;

pub const NYC_ITEMS: &str = "https://data.cityofnewyork.us/resource/5zhs-2jue.geojson?";
pub const SF_ITEMS: &str = "https://data.sf.gov/resource/ynuv-fyni.geojson?";

/// How many rows one page asks for.
pub const PAGE: usize = 5000;

/// Degrees added on each side of a square's box, so a building on its edge is whole.
pub const PAD: f64 = 0.002;

/// One page of footprints whose shapes lie in a box (south, west, north, east).
pub fn url(p: Provider, s: f64, w: f64, n: f64, e: f64, offset: usize) -> Option<String> {
    let (base, select, geom, order) = match p {
        Provider::Nyc => (NYC_ITEMS, "the_geom,doitt_id,height_roof,ground_elevation,feature_code", "the_geom", "doitt_id"),
        Provider::Sf => {
            (SF_ITEMS, "shape,sf16_bldgid,gnd_min_m,hgt_median_m,hgt_maxcm,p2010_zminn88ft,p2010_zmaxn88ft", "shape", "sf16_bldgid")
        }
        _ => return None,
    };
    Some(format!(
        "{base}$select={select}&$where=within_box({geom},{n:.6},{w:.6},{s:.6},{e:.6})&$order={order}&$limit={PAGE}&$offset={offset}"
    ))
}

/// A number that Socrata may send as text ("100.04") or as a number.
pub(crate) fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|x: &f64| x.is_finite())
}

/// Ground and roof height in metres for a New York building, or None when it
/// has no roof height, or doesn't stand on the ground (canopies, placeholders, skybridges).
pub fn nyc_heights(p: &Value) -> Option<(f64, f64)> {
    let code = num(p.get("feature_code")).unwrap_or(2100.0) as i64;
    if matches!(code, 1001 | 1003 | 2110) {
        return None;
    }
    let h = num(p.get("height_roof")).filter(|h| *h > 1.0 && *h < 2000.0)?;
    let g = num(p.get("ground_elevation")).filter(|g| (-50.0..1000.0).contains(g)).unwrap_or(0.0);
    Some((g * FT, (g + h) * FT))
}

/// A San Francisco building whose median height reaches this many metres is a tower.
const SF_TOWER: f64 = 50.0;

/// Ground and roof height in metres for a San Francisco building.
///
/// Most stand at the LiDAR median height, which trees and taller neighbours don't
/// lift. On a tower that tapers or steps back the median is far below its top (68 m
/// on the Transamerica Pyramid), so a tower stands at its highest LiDAR point
/// (258 m) when two things rule out a stray one: half of the footprint is above
/// 50 m, so it isn't a low roof brushed by the tower next door, and the city's
/// separate 2010 aerial model of the building is as tall, within a tenth.
pub fn sf_heights(p: &Value) -> Option<(f64, f64)> {
    let ok = |h: &f64| *h > 0.5 && *h < 600.0;
    let median = num(p.get("hgt_median_m")).filter(ok)?;
    let g = num(p.get("gnd_min_m")).filter(|g| (-20.0..400.0).contains(g)).unwrap_or(0.0);
    let top = num(p.get("hgt_maxcm")).map(|cm| cm / 100.0).filter(ok);
    let model = num(p.get("p2010_zmaxn88ft")).zip(num(p.get("p2010_zminn88ft"))).map(|(hi, lo)| (hi - lo) * FT);
    let h = match (top, model) {
        (Some(t), Some(m)) if median >= SF_TOWER && t > median && (t - m).abs() <= 0.1 * t => t,
        _ => median,
    };
    Some((g, g + h))
}

/// Twice the signed area of a ring in longitude, latitude (positive when anticlockwise).
fn area2(r: &[[f64; 2]]) -> f64 {
    r.iter().zip(r.iter().cycle().skip(1)).map(|(p, q)| p[0] * q[1] - q[0] * p[1]).sum()
}

/// A footprint (rings of longitude, latitude; outer ring first) stood up as a
/// block from `ground` to `top` metres: the roof, and one wall per edge. The
/// outer ring is turned anticlockwise and holes clockwise (both cities send
/// clockwise outer rings), so the roof faces up and every wall faces out; a
/// roof facing down is dropped by the converter as a ground face.
pub fn extrude(rings: &[Vec<[f64; 2]>], ground: f64, top: f64) -> Option<Building> {
    let tall = top - ground;
    if tall.is_nan() || tall <= 0.3 {
        return None;
    }
    let rings: Vec<Vec<[f64; 2]>> = rings
        .iter()
        .map(|r| {
            let mut r: Vec<[f64; 2]> = r.iter().copied().filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
            r.dedup();
            // GeoJSON rings repeat the first corner at the end.
            if r.len() > 1 && r.first() == r.last() {
                r.pop();
            }
            r
        })
        .filter(|r| r.len() >= 3)
        .enumerate()
        .map(|(k, mut r)| {
            // Keep the first corner first; turn the rest around when the ring runs the wrong way.
            if (k == 0) != (area2(&r) > 0.0) {
                r[1..].reverse();
            }
            r
        })
        .collect();
    if rings.is_empty() {
        return None;
    }
    let mut polys: Vec<Vec<Vec<[f64; 3]>>> = Vec::new();
    polys.push(rings.iter().map(|r| r.iter().map(|p| [p[1], p[0], top]).collect()).collect());
    for r in &rings {
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if a == b {
                continue;
            }
            polys.push(vec![vec![[a[1], a[0], ground], [b[1], b[0], ground], [b[1], b[0], top], [a[1], a[0], top]]]);
        }
    }
    Some(Building { polys })
}

fn ring(v: &Value) -> Vec<[f64; 2]> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let p = p.as_array()?;
                    Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every polygon (rings of longitude, latitude) of a GeoJSON Polygon or MultiPolygon.
pub(crate) fn polygons(g: &Value) -> Vec<Vec<Vec<[f64; 2]>>> {
    let c = g.get("coordinates");
    let polys: Vec<&Value> = match g.get("type").and_then(Value::as_str) {
        Some("Polygon") => c.into_iter().collect(),
        Some("MultiPolygon") => c.and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default(),
        _ => vec![],
    };
    polys.into_iter().filter_map(|p| p.as_array().map(|rs| rs.iter().map(ring).collect())).collect()
}

/// One GeoJSON page: its buildings and how many features it held (a short page is the last).
pub fn parse(p: Provider, v: &Value) -> (Vec<(String, Building)>, usize) {
    let feats = v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for (k, f) in feats.iter().enumerate() {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let (id_key, hs) = match p {
            Provider::Nyc => ("doitt_id", nyc_heights(props)),
            Provider::Sf => ("sf16_bldgid", sf_heights(props)),
            _ => continue,
        };
        let Some((ground, top)) = hs else { continue };
        let id = match props.get(id_key) {
            Some(Value::String(s)) => s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').take(40).collect(),
            Some(Value::Number(n)) => n.to_string(),
            _ => format!("row{k}"),
        };
        for (j, rings) in polygons(f.get("geometry").unwrap_or(&Value::Null)).iter().enumerate() {
            if let Some(b) = extrude(rings, ground, top) {
                out.push((format!("{id}-{j}"), b));
            }
        }
    }
    (out, feats.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two real rows from NYC Open Data's answer for a box by Herald Square (Dec 2026).
    const NYC: &str = r#"{ "type": "FeatureCollection", "features": [{"type":"Feature","geometry":{"type":"MultiPolygon","coordinates":[[[[-73.986671441211,40.749769822594],[-73.986741091412,40.749673635858],[-73.986824236705,40.749558811045],[-73.986906075957,40.749593084637],[-73.986807844756,40.749728743694],[-73.986781199936,40.749765540726],[-73.986753281828,40.749804096294],[-73.986671441211,40.749769822594]]]]},"properties":{"name":null,"ground_elevation":"50","feature_code":"2100","height_roof":"100.04","doitt_id":"256508"}},{"type":"Feature","geometry":{"type":"MultiPolygon","coordinates":[[[[-73.986689372301,40.74918176979],[-73.986834074336,40.748982764626],[-73.986855989443,40.748952625382],[-73.986934058116,40.748985456816],[-73.986893449522,40.749041305205],[-73.986763945953,40.749219406937],[-73.986685877089,40.749186575388],[-73.986689372301,40.74918176979]]]]},"properties":{"name":null,"ground_elevation":"48","feature_code":"2100","height_roof":"57.76","doitt_id":"498980"}}], "crs" : { "type": "name", "properties": { "name": "urn:ogc:def:crs:OGC:1.3:CRS84" } } }"#;

    // One real row from DataSF's answer for a box in the Financial District (Dec 2026).
    const SF: &str = r#"{ "type": "FeatureCollection", "features": [{"type":"Feature","geometry":{"type":"MultiPolygon","coordinates":[[[[-122.402555989,37.795508258],[-122.402545243,37.795455286],[-122.402526012,37.795457805],[-122.402424519,37.794968221],[-122.403031817,37.794897558],[-122.403129772,37.795378731],[-122.402619655,37.795445541],[-122.40263125,37.795498172],[-122.402555989,37.795508258]]]]},"properties":{"sf16_bldgid":"201006.0000687","gnd_min_m":"3.3100000000000001","hgt_median_m":"67.780000000000001","hgt_maxcm":"25849","p2010_zminn88ft":"14.6028","p2010_zmaxn88ft":"867.18050000000005"}}], "crs" : { "type": "name", "properties": { "name": "urn:ogc:def:crs:OGC:1.3:CRS84" } } }"#;

    #[test]
    fn nyc_rows_become_blocks_in_metres() {
        let v: Value = serde_json::from_str(NYC).unwrap();
        let (b, n) = parse(Provider::Nyc, &v);
        assert_eq!(n, 2);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].0, "256508-0");
        // Seven corners: a roof and seven walls.
        assert_eq!(b[0].1.polys.len(), 8);
        let roof = &b[0].1.polys[0][0];
        assert_eq!(roof.len(), 7, "the closing corner is dropped");
        assert!((roof[0][0] - 40.749769822594).abs() < 1e-12 && (roof[0][1] + 73.986671441211).abs() < 1e-12);
        assert!((roof[0][2] - 150.04 * FT).abs() < 1e-9, "{:?}", roof[0]);
        let low = b[0].1.polys.iter().flatten().flatten().map(|p| p[2]).fold(f64::MAX, f64::min);
        assert!((low - 50.0 * FT).abs() < 1e-9);
        // The converter turns them into meshes that stand on their ground.
        let sh = crate::citymodels::shape(&b[1].1, 40.749, -73.9868).expect("a mesh");
        assert!((sh.base - 48.0 * FT).abs() < 1e-6);
        let top = sh.pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
        assert!((top as f64 - 57.76 * FT).abs() < 0.01, "{top}");
        // NYC sends clockwise rings: the roof must still face up (a face pointing down is
        // dropped as a ground face, which left the blocks roofless and hollow).
        let roof_tris = sh.tris.iter().filter(|t| t.iter().all(|&i| (sh.pts[i as usize][2] as f64 - 57.76 * FT).abs() < 0.01)).count();
        assert!(roof_tris >= 5, "the roof is drawn: {roof_tris} triangles at the top");
        let r = &b[0].1.polys[0][0];
        let lonlat: Vec<[f64; 2]> = r.iter().map(|p| [p[1], p[0]]).collect();
        assert!(area2(&lonlat) > 0.0, "the roof runs anticlockwise");
        assert!(crate::opencity::centred_in(&b[0].1, 40.74, -73.99, 0.0125, 0.0125));
    }

    #[test]
    fn the_transamerica_pyramid_stands_at_its_top() {
        let v: Value = serde_json::from_str(SF).unwrap();
        let (b, n) = parse(Provider::Sf, &v);
        assert_eq!((b.len(), n), (1, 1));
        assert_eq!(b[0].0, "201006.0000687-0");
        let hs: Vec<f64> = b[0].1.polys.iter().flatten().flatten().map(|p| p[2]).collect();
        let (lo, hi) = (hs.iter().copied().fold(f64::MAX, f64::min), hs.iter().copied().fold(f64::MIN, f64::max));
        assert!((lo - 3.31).abs() < 1e-9 && (hi - (3.31 + 258.49)).abs() < 1e-9, "{lo} {hi}");
    }

    #[test]
    fn san_francisco_heights_use_the_top_only_for_corroborated_towers() {
        // Real values from DataSF (Dec 24, 2026): median, highest (cm), 2010 model low and high (ft).
        let h = |m: &str, top: &str, lo: &str, hi: &str| {
            let p =
                serde_json::json!({"gnd_min_m": "0", "hgt_median_m": m, "hgt_maxcm": top, "p2010_zminn88ft": lo, "p2010_zmaxn88ft": hi});
            sf_heights(&p).unwrap().1
        };
        // 201006.0000769 and 0000518: a tower with a flat top and one that steps back.
        assert!((h("218.40000000000001", "24123", "36.040100000000002", "836.40359999999998") - 241.23).abs() < 1e-9);
        assert!((h("84.700000000000003", "20706", "13.444699999999999", "733.87890000000004") - 207.06).abs() < 1e-9);
        // 0002272: a 14 m building beside a tower. Its highest cell (172 m) and its 2010 model are the tower's.
        assert!((h("14.1", "17180", "23.3826", "607.94809999999995") - 14.1).abs() < 1e-9);
        // 0001082: the 2010 model is only 51 m tall, so the highest cell has nothing to back it.
        assert!((h("150.41999999999999", "16569", "13.969900000000001", "181.5975") - 150.42).abs() < 1e-9);
        // 0001168: built after 2010 (no model).
        assert!((h("106.34", "17334", "0", "0") - 106.34).abs() < 1e-9);
        // Rows without the extra fields keep the median.
        assert_eq!(sf_heights(&serde_json::json!({"hgt_median_m": "120"})), Some((0.0, 120.0)));
    }

    #[test]
    fn rows_without_height_or_ground_contact_are_skipped() {
        let v = serde_json::json!({"features": [
            {"geometry": {"type": "Polygon", "coordinates": [[[-74.0, 40.7], [-74.0001, 40.7], [-74.0001, 40.7001], [-74.0, 40.7]]]},
             "properties": {"doitt_id": "1", "height_roof": "0", "ground_elevation": "10", "feature_code": "2100"}},
            {"geometry": {"type": "Polygon", "coordinates": [[[-74.0, 40.7], [-74.0001, 40.7], [-74.0001, 40.7001], [-74.0, 40.7]]]},
             "properties": {"doitt_id": "2", "height_roof": "30", "ground_elevation": "10", "feature_code": "2110"}},
            {"geometry": {"type": "Polygon", "coordinates": [[[-74.0, 40.7], [-74.0001, 40.7], [-74.0001, 40.7001], [-74.0, 40.7]]]},
             "properties": {"doitt_id": 3, "height_roof": 30, "feature_code": 2100}},
            {"geometry": {"type": "Point", "coordinates": [-74.0, 40.7]}, "properties": {"doitt_id": "4", "height_roof": "30"}}
        ]});
        let (b, n) = parse(Provider::Nyc, &v);
        assert_eq!(n, 4);
        assert_eq!(b.len(), 1, "only the third: no roof height, a skybridge and a point are skipped");
        assert_eq!(b[0].0, "3-0");
        assert!(extrude(&[vec![[0.0, 0.0], [1.0, 0.0]]], 0.0, 10.0).is_none());
        assert!(extrude(&[vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]], 10.0, 10.0).is_none());
    }

    #[test]
    fn landmark_squares_are_the_ones_the_ci_probe_asks_for() {
        // The probe (tools/ci/probe-b2-cities.sh) must ask for exactly the pages the app asks for.
        let probe = include_str!("../../../tools/ci/probe-b2-cities.sh");
        for (la, lo, code, p) in [(40.7484, -73.9857, "E1568908481", Provider::Nyc), (37.7952, -122.4028, "E1533504607", Provider::Sf)] {
            assert_eq!(crate::opencity::square_code(la, lo).as_deref(), Some(code));
            let (s, w, dh, dw) = crate::opencity::square_box(code).unwrap();
            let u = url(p, s - PAD, w - PAD, s + dh + PAD, w + dw + PAD, 0).unwrap();
            assert!(probe.contains(&u), "the probe lacks {u}");
        }
    }

    #[test]
    fn page_addresses_stay_on_the_city_hosts() {
        let u = url(Provider::Nyc, 40.74, -73.99, 40.75, -73.98, 5000).unwrap();
        assert!(u.starts_with(NYC_ITEMS), "{u}");
        assert!(u.contains("within_box(the_geom,40.750000,-73.990000,40.740000,-73.980000)") && u.ends_with("&$offset=5000"), "{u}");
        let u = url(Provider::Sf, 37.79, -122.41, 37.80, -122.40, 0).unwrap();
        assert!(u.starts_with(SF_ITEMS) && u.contains("within_box(shape,"), "{u}");
        assert!(url(Provider::Nrw, 0.0, 0.0, 1.0, 1.0, 0).is_none());
    }
}
