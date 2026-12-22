//! More official building footprints with heights, read one box at a time from the
//! publisher's own service and stood up as simple blocks (round 7), the same way as
//! New York (footprints.rs) and France (footprints_world.rs):
//!
//! - Vienna, Austria: the City of Vienna's "Baukörpermodell (LOD0.4) Grunddaten aus der
//!   Flächen-MZK" (building parts of the city's digital base map, MA 41 Stadtvermessung),
//!   layer `ogdwien:FMZKBKMOGD` on the city's own GeoServer WFS (data.wien.gv.at, GeoJSON,
//!   no key). Each building part carries the absolute height of its eaves (`O_KOTE`) and the
//!   lowest point of the ground along its edges (`T_KOTE`), in metres above the city's own
//!   height datum, Wiener Null, which the City puts at 156.68 m above the Adriatic zero
//!   (MA 41's Gebäudehöhenplan). Both are moved up by that much here, so the ground height
//!   the page falls back on without a terrain tile is metres above sea level like every other
//!   city's. CC BY 4.0, "Datenquelle: Stadt Wien – data.wien.gv.at",
//!   as stated in the dataset's record on data.gv.at. Eaves heights make pitched roofs come
//!   out a little low (a flat block at the eaves).

use crate::citymodels::Building;
use crate::footprints::{extrude, num, polygons};
use crate::opencity::Provider;
use serde_json::Value;

pub const VIE_WFS: &str = "https://data.wien.gv.at/daten/geo?";

/// Wiener Null, the City of Vienna's height datum, in metres above the Adriatic zero
/// ("Wiener Null (156.68 Meter über Adria Null)", MA 41 Stadtvermessung).
pub const WIENER_NULL: f64 = 156.68;

/// How many building parts one Vienna page asks for.
pub const VIE_PAGE: usize = 5000;

/// Whether this file reads the provider's pages.
pub fn handles(p: Provider) -> bool {
    p == Provider::Vienna
}

/// One page of building parts in a box (south, west, north, east). The WFS 2.0 box in
/// EPSG:4326 is latitude first; the GeoJSON it sends back is longitude first. Pages are
/// sorted by the row id, so the next page starts where the last one stopped.
pub fn url(p: Provider, s: f64, w: f64, n: f64, e: f64, offset: usize) -> Option<String> {
    match p {
        Provider::Vienna => Some(format!(
            "{VIE_WFS}service=WFS&version=2.0.0&request=GetFeature&typeNames=ogdwien:FMZKBKMOGD&outputFormat=json&srsName=EPSG:4326\
             &bbox={s:.6},{w:.6},{n:.6},{e:.6},urn:ogc:def:crs:EPSG::4326&sortBy=SE_SDO_ROWID&count={VIE_PAGE}&startIndex={offset}"
        )),
        _ => None,
    }
}

/// Whether another page follows one that held `n` features from `offset` on: GeoServer
/// counts every match (`numberMatched`).
pub fn more(p: Provider, v: &Value, n: usize, offset: usize) -> bool {
    if n == 0 || p != Provider::Vienna {
        return false;
    }
    match v.get("numberMatched").and_then(Value::as_u64) {
        Some(m) => ((offset + n) as u64) < m,
        None => n >= VIE_PAGE,
    }
}

/// Ground and eaves in metres above the Adriatic (the data's Wiener Null heights plus
/// `WIENER_NULL`) for one Vienna building part, or None for
/// parts that don't stand on the ground or have no height. Kept: buildings (F_KLASSE 11),
/// glasshouses (14) and other building areas (19). Left out: built-over passages and
/// skyways (12), which float over a street, open roofs on posts (13) and bridge piers (16).
pub fn vienna_heights(p: &Value) -> Option<(f64, f64)> {
    let class = num(p.get("F_KLASSE"))? as i64;
    if !matches!(class, 11 | 14 | 19) {
        return None;
    }
    let top = num(p.get("O_KOTE")).filter(|t| (-50.0..700.0).contains(t))?;
    let g = num(p.get("T_KOTE")).or_else(|| num(p.get("HOEHE_DGM"))).filter(|g| (-50.0..600.0).contains(g))?;
    (top - g > 0.5 && top - g < 400.0).then_some((g + WIENER_NULL, top + WIENER_NULL))
}

/// One page: its buildings and how many features it held.
pub fn parse(p: Provider, v: &Value) -> (Vec<(String, Building)>, usize) {
    let feats = v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    if p != Provider::Vienna {
        return (out, feats.len());
    }
    for (k, f) in feats.iter().enumerate() {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let Some((ground, top)) = vienna_heights(props) else { continue };
        let id = match props.get("SE_SDO_ROWID").or_else(|| props.get("FMZK_ID")) {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) => s.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect(),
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

    // Two real building parts from the City of Vienna's answer for a box by St. Stephen's
    // Cathedral (Dec 2026): one Polygon, and one MultiPolygon with its holes cut to one.
    const VIE: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","id":"FMZKBKMOGD.24790908","geometry":{"type":"Polygon","coordinates":[[[16.37316009,48.20973467],[16.37313372,48.20974666],[16.37312147,48.20973812],[16.37279333,48.20950953],[16.37281678,48.20949551],[16.37316009,48.20973467]]]},"geometry_name":"SHAPE","properties":{"FMZK_ID":4003647266,"F_KLASSE":11,"LAYER":"Gebäude","BEZUG":"000158","H_KLASSE":8,"KLASSE_SUB":0,"O_KOTE":39.5,"U_KOTE":null,"HOEHE_DGM":14.6,"T_KOTE":14.404,"BW_GEB_ID":5389361,"BW_BRK_ID":null,"BW_SON_ID":null,"SE_SDO_ROWID":24790908,"SE_ANNO_CAD_DATA":null}},{"type":"Feature","id":"FMZKBKMOGD.24790914","geometry":{"type":"MultiPolygon","coordinates":[[[[16.37320958,48.20971201],[16.37317637,48.20972722],[16.37283127,48.20948682],[16.37285938,48.20947001],[16.37287297,48.20948014],[16.37287024,48.2094816],[16.37288892,48.20949708],[16.37294088,48.20946904],[16.37293536,48.20946448],[16.37295837,48.20945206],[16.37297252,48.20944443],[16.37293968,48.20941723],[16.37292553,48.20942487],[16.37296574,48.20939089],[16.3733023,48.20966959],[16.37324711,48.20969482],[16.37320958,48.20971201]],[[16.37301383,48.20956582],[16.37311294,48.20963486],[16.37316341,48.20960763],[16.37307384,48.20953346],[16.37301383,48.20956582]]]]},"geometry_name":"SHAPE","properties":{"FMZK_ID":4003647273,"F_KLASSE":11,"LAYER":"Gebäude","O_KOTE":45.3,"U_KOTE":null,"HOEHE_DGM":14.5,"T_KOTE":14.376,"SE_SDO_ROWID":24790914}}],"totalFeatures":3988,"numberMatched":3988,"numberReturned":2,"crs":{"type":"name","properties":{"name":"urn:ogc:def:crs:EPSG::4326"}}}"#;

    fn z_range(b: &Building) -> (f64, f64) {
        let zs: Vec<f64> = b.polys.iter().flatten().flatten().map(|p| p[2]).collect();
        (zs.iter().copied().fold(f64::MAX, f64::min), zs.iter().copied().fold(f64::MIN, f64::max))
    }

    #[test]
    fn vienna_parts_stand_from_lowest_ground_to_eaves() {
        let v: Value = serde_json::from_str(VIE).unwrap();
        let (b, n) = parse(Provider::Vienna, &v);
        assert_eq!((b.len(), n), (2, 2));
        assert_eq!(b[0].0, "24790908-0");
        let (lo, hi) = z_range(&b[0].1);
        // Wiener Null heights moved to metres above the Adriatic: Stephansplatz is about 171 m.
        assert!((lo - (14.404 + WIENER_NULL)).abs() < 1e-9 && (hi - (39.5 + WIENER_NULL)).abs() < 1e-9, "{lo} {hi}");
        assert!((165.0..180.0).contains(&lo), "{lo}");
        // Latitude first in the block's points, and the roof runs anticlockwise (faces up).
        let roof = &b[0].1.polys[0][0];
        assert!((roof[0][0] - 48.20973467).abs() < 1e-9 && (roof[0][1] - 16.37316009).abs() < 1e-9, "{:?}", roof[0]);
        // The courtyard building keeps its hole: two rings in the roof.
        assert_eq!(b[1].1.polys[0].len(), 2);
        let sh = crate::citymodels::shape(&b[1].1, 48.2096, 16.373).expect("a mesh");
        assert!((sh.base - (14.376 + WIENER_NULL)).abs() < 1e-6);
        let top = sh.pts.iter().map(|p| p[2]).fold(0.0f32, f32::max);
        assert!((top as f64 - (45.3 - 14.376)).abs() < 0.01, "{top}");
        let up: Vec<f32> = sh
            .tris
            .iter()
            .map(|t| t.map(|i| sh.pts[i as usize]))
            .filter(|p| p.iter().all(|q| (q[2] - top).abs() < 1e-3))
            .map(|[a, b, c]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
            .collect();
        assert!(!up.is_empty() && up.iter().all(|z| *z > 0.0), "{up:?}");
        assert!(!more(Provider::Vienna, &v, 3988, 0) && more(Provider::Vienna, &v, 2000, 0));
        assert!(!more(Provider::Vienna, &v, 1988, 2000) && !more(Provider::Vienna, &v, 0, 0));
    }

    #[test]
    fn vienna_keeps_only_parts_that_stand_on_the_ground() {
        let part = |class: i64| serde_json::json!({"F_KLASSE": class, "O_KOTE": 20.0, "U_KOTE": 8.0, "HOEHE_DGM": 2.1, "T_KOTE": 1.9});
        let near = |got: Option<(f64, f64)>, g: f64, t: f64| {
            got.is_some_and(|(a, b)| (a - g - WIENER_NULL).abs() < 1e-9 && (b - t - WIENER_NULL).abs() < 1e-9)
        };
        assert!(near(vienna_heights(&part(11)), 1.9, 20.0));
        assert!(near(vienna_heights(&part(14)), 1.9, 20.0));
        assert!(near(vienna_heights(&part(19)), 1.9, 20.0));
        for class in [12, 13, 16, 21, 0] {
            assert!(vienna_heights(&part(class)).is_none(), "{class}");
        }
        // No lowest ground point: the ground height under it is used.
        assert!(near(vienna_heights(&serde_json::json!({"F_KLASSE": 11, "O_KOTE": 4.7, "HOEHE_DGM": 1.6})), 1.6, 4.7));
        assert!(vienna_heights(&serde_json::json!({"F_KLASSE": 11, "O_KOTE": null, "T_KOTE": 1.3})).is_none());
        assert!(vienna_heights(&serde_json::json!({"F_KLASSE": 11, "O_KOTE": 1.5, "T_KOTE": 1.3})).is_none());
    }

    #[test]
    fn vienna_addresses_stay_on_the_city_host() {
        let u = url(Provider::Vienna, 48.2, 16.36, 48.21, 16.38, 5000).unwrap();
        assert!(u.starts_with(VIE_WFS), "{u}");
        assert!(u.contains("&bbox=48.200000,16.360000,48.210000,16.380000,urn:ogc:def:crs:EPSG::4326&"), "{u}");
        assert!(u.ends_with("&count=5000&startIndex=5000"), "{u}");
        assert!(!u.contains(' ') && !u.contains('\n'));
        assert!(url(Provider::France, 0.0, 0.0, 1.0, 1.0, 0).is_none());
        assert!(handles(Provider::Vienna) && !handles(Provider::Boston));
    }

    #[test]
    fn landmark_squares_are_the_ones_the_ci_probe_asks_for() {
        // The probe (tools/ci/probe-b11-cities.sh) must ask for exactly the pages the app asks for.
        let probe = include_str!("../../../tools/ci/probe-b11-cities.sh");
        let (la, lo, code, p) = (48.2085, 16.3731, "E1658515709", Provider::Vienna);
        assert_eq!(crate::opencity::square_code(la, lo).as_deref(), Some(code));
        assert_eq!(crate::opencity::providers_for(code), vec![p]);
        let (s, w, dh, dw) = crate::opencity::square_box(code).unwrap();
        let pad = crate::footprints::PAD;
        let u = url(p, s - pad, w - pad, s + dh + pad, w + dw + pad, 0).unwrap();
        assert!(probe.contains(&u), "the probe lacks {u}");
    }
}
