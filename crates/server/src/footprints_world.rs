//! More official building footprints that carry heights, read one box at a time
//! from each publisher's own API and stood up as simple blocks (round 6), the
//! same way as New York and San Francisco (footprints.rs):
//!
//! - France (all of metropolitan France, Corsica and the overseas regions):
//!   IGN's BD TOPO® "batiment" layer from the Géoplateforme WFS (data.geopf.fr),
//!   with each building's lowest ground altitude and its height (ground to
//!   gutter), or its highest roof altitude where IGN records one. Licence
//!   Ouverte / Open Licence 2.0 (Etalab), as stated by IGN on data.gouv.fr. The
//!   licence asks for the source and the date of the data, so the credit names
//!   IGN, BD TOPO and the day the square was fetched.
//! - Melbourne, Australia: the City of Melbourne's "2023 Building Footprints"
//!   from its Opendatasoft portal, CC BY 4.0. Each footprint is one part of a
//!   building (a podium, a tower, a setback), with the top of the part and the
//!   lowest ground of the whole building in metres AHD; every part stands from
//!   that ground, so towers sit on their podiums.
//! - Boston: the City of Boston Planning Department's "Boston Buildings with
//!   Roof Breaks" (building roofprints split at roof breaks, with ground and
//!   roof elevations in feet), from its ArcGIS feature service, listed on
//!   Analyze Boston under the ODC Public Domain Dedication and License 1.0.
//! - Edmonton, Canada: the City of Edmonton's "Rooflines (as of 2019)" on its
//!   Socrata portal, with ground and rooftop elevations in metres, under the
//!   City of Edmonton Open Data Terms of Use (any lawful purpose, commercial
//!   included; credit welcome, not required).

use crate::citymodels::Building;
use crate::footprints::{extrude, num, polygons};
use crate::opencity::Provider;
use serde_json::Value;

pub const IGN_WFS: &str = "https://data.geopf.fr/wfs/ows?";
pub const MEL_EXPORT: &str =
    "https://data.melbourne.vic.gov.au/api/explore/v2.1/catalog/datasets/2023-building-footprints/exports/geojson?";
pub const BOS_QUERY: &str = "https://gis.bostonplans.org/hosting/rest/services/Boston_Building_Roofprints/FeatureServer/15/query?";
pub const EDM_ITEMS: &str = "https://data.edmonton.ca/resource/jpxi-a9a5.geojson?";

const FT: f64 = 0.3048;

/// How many buildings one page asks for; a page with fewer is the last.
pub fn page_size(p: Provider) -> usize {
    match p {
        // The WFS's own default and largest page.
        Provider::France | Provider::Edmonton => 5000,
        // The feature service's largest page.
        Provider::Boston => 2000,
        // The export sends every match in one answer.
        _ => usize::MAX,
    }
}

/// Whether another page follows one that held `n` features from `offset` on. Each
/// service says so its own way: ArcGIS flags a cut answer, the WFS counts every match,
/// and Socrata sends a full page.
pub fn more(p: Provider, v: &Value, n: usize, offset: usize) -> bool {
    if n == 0 {
        return false;
    }
    match p {
        // At the top of an ArcGIS GeoJSON answer, or in its properties.
        Provider::Boston => [v.get("exceededTransferLimit"), v.pointer("/properties/exceededTransferLimit")]
            .into_iter()
            .flatten()
            .any(|x| x.as_bool() == Some(true)),
        Provider::France => match v.get("numberMatched").and_then(Value::as_u64) {
            Some(m) => ((offset + n) as u64) < m,
            None => n >= page_size(p),
        },
        Provider::Edmonton => n >= page_size(p),
        // Round 7 (footprints_eu.rs).
        _ if crate::footprints_eu::handles(p) => crate::footprints_eu::more(p, v, n, offset),
        // Round 11 (footprints_south.rs).
        _ if crate::footprints_south::handles(p) => crate::footprints_south::more(p, v, n, offset),
        _ => false,
    }
}

/// The day of the newest change among a French page's buildings ("2025-10-12"), from
/// BD TOPO's own `date_modification` (or `date_creation` where a building never changed):
/// the date of the data's last update that Licence Ouverte asks the credit to name.
pub fn newest_change(p: Provider, v: &Value) -> Option<String> {
    if p != Provider::France {
        return None;
    }
    v.get("features")?
        .as_array()?
        .iter()
        .filter_map(|f| {
            let pr = f.get("properties")?;
            ["date_modification", "date_creation"].iter().find_map(|k| pr.get(*k).and_then(Value::as_str))
        })
        .filter_map(|d| {
            let d = d.get(..10)?;
            let ok = d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
            ok.then(|| d.to_string())
        })
        .max()
}

/// One page of buildings in a box (south, west, north, east).
pub fn url(p: Provider, s: f64, w: f64, n: f64, e: f64, offset: usize) -> Option<String> {
    match p {
        Provider::France => Some(format!(
            "{IGN_WFS}SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&outputFormat=application/json&srsName=EPSG:4326\
             &BBOX={w:.6},{s:.6},{e:.6},{n:.6},urn:ogc:def:crs:OGC:1.3:CRS84&PROPERTYNAME=cleabs,hauteur,altitude_minimale_sol,altitude_maximale_toit,etat_de_l_objet,date_creation,date_modification,geometrie\
             &SORTBY=cleabs&COUNT=5000&STARTINDEX={offset}"
        )),
        // Any two corners make the box; the point is each part's centre.
        Provider::Melbourne if offset == 0 => Some(format!(
            "{MEL_EXPORT}select=objectid,structure_id,footprint_type,footprint_max_elevation,structure_min_elevation,footprint_min_elevation,geo_shape\
             &where=in_bbox(geo_point_2d,{s:.6},{w:.6},{n:.6},{e:.6})"
        )),
        Provider::Boston => Some(format!(
            "{BOS_QUERY}where=1%3D1&geometry={w:.6},{s:.6},{e:.6},{n:.6}&geometryType=esriGeometryEnvelope&inSR=4326\
             &spatialRel=esriSpatialRelEnvelopeIntersects&outFields=OBJECTID,Gnd_Elev_Ft,Roof_Elev_Ft,Status&returnZ=false\
             &outSR=4326&orderByFields=OBJECTID&resultOffset={offset}&resultRecordCount=2000&f=geojson"
        )),
        Provider::Edmonton => Some(format!(
            "{EDM_ITEMS}$select=the_geom,layer,elevation_ground,elevation_rooftop&$where=within_box(the_geom,{n:.6},{w:.6},{s:.6},{e:.6})\
             &$order=:id&$limit=5000&$offset={offset}"
        )),
        _ if crate::footprints_eu::handles(p) => crate::footprints_eu::url(p, s, w, n, e, offset),
        _ if crate::footprints_south::handles(p) => crate::footprints_south::url(p, s, w, n, e, offset),
        _ => None,
    }
}

/// Ground and roof in metres for one Boston roof part (the service gives feet), or None
/// for a part that is gone or not built yet.
pub fn boston_heights(p: &Value) -> Option<(f64, f64)> {
    if let Some(st) = p.get("Status").and_then(Value::as_str) {
        let st = st.to_ascii_lowercase();
        if ["demolish", "propos", "planned", "removed"].iter().any(|w| st.contains(w)) {
            return None;
        }
    }
    let g = num(p.get("Gnd_Elev_Ft")).filter(|g| (-100.0..1000.0).contains(g))?;
    let r = num(p.get("Roof_Elev_Ft")).filter(|r| (-100.0..2000.0).contains(r))?;
    (r - g > 2.0 && r - g < 1500.0).then_some((g * FT, r * FT))
}

/// Ground and rooftop in metres for one Edmonton roofline.
pub fn edmonton_heights(p: &Value) -> Option<(f64, f64)> {
    let g = num(p.get("elevation_ground")).filter(|g| (300.0..1500.0).contains(g))?;
    let r = num(p.get("elevation_rooftop")).filter(|r| (300.0..2000.0).contains(r))?;
    (r - g > 0.5 && r - g < 400.0).then_some((g, r))
}

/// Ground and top in metres for one French building, or None when it has no
/// height or isn't standing (planned, demolished).
pub fn france_heights(p: &Value) -> Option<(f64, f64)> {
    if let Some(state) = p.get("etat_de_l_objet").and_then(Value::as_str) {
        if state != "En service" {
            return None;
        }
    }
    let g = num(p.get("altitude_minimale_sol")).filter(|g| (-100.0..5000.0).contains(g)).unwrap_or(0.0);
    let h = num(p.get("hauteur")).filter(|h| *h > 0.5 && *h < 400.0);
    let roof = num(p.get("altitude_maximale_toit")).filter(|t| *t > g + 0.5 && *t < g + 400.0);
    match (roof, h) {
        (Some(t), _) => Some((g, t)),
        (None, Some(h)) => Some((g, g + h)),
        _ => None,
    }
}

/// Ground and top in metres AHD for one part of a Melbourne building; bridges are left out.
pub fn melbourne_heights(p: &Value) -> Option<(f64, f64)> {
    if p.get("footprint_type").and_then(Value::as_str).is_some_and(|t| t.eq_ignore_ascii_case("bridge")) {
        return None;
    }
    let top = num(p.get("footprint_max_elevation")).filter(|t| (-50.0..1000.0).contains(t))?;
    let g =
        num(p.get("structure_min_elevation")).or_else(|| num(p.get("footprint_min_elevation"))).filter(|g| (-50.0..1000.0).contains(g))?;
    (top - g > 0.5 && top - g < 400.0).then_some((g, top))
}

/// One page: its buildings and how many features it held.
pub fn parse(p: Provider, v: &Value) -> (Vec<(String, Building)>, usize) {
    if crate::footprints_eu::handles(p) {
        return crate::footprints_eu::parse(p, v);
    }
    if crate::footprints_south::handles(p) {
        return crate::footprints_south::parse(p, v);
    }
    let feats = v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for (k, f) in feats.iter().enumerate() {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let (id, hs) = match p {
            Provider::France => (props.get("cleabs"), france_heights(props)),
            Provider::Melbourne => (props.get("objectid"), melbourne_heights(props)),
            Provider::Boston => (props.get("OBJECTID"), boston_heights(props)),
            Provider::Edmonton => (None, edmonton_heights(props)),
            _ => continue,
        };
        let Some((ground, top)) = hs else { continue };
        let polys = polygons(f.get("geometry").unwrap_or(&Value::Null));
        let id: String = match id {
            Some(Value::String(s)) => s.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect(),
            Some(Value::Number(n)) => n.to_string(),
            // No id in the answer (Edmonton): every corner and the rooftop name it, the same on
            // every page; two roof parts of one building can start at the same corner.
            _ if polys.is_empty() => format!("row{k}"),
            _ => {
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                let corners = polys.iter().flatten().flatten().flat_map(|c| [c[0], c[1]]);
                for x in corners.chain([top]) {
                    for b in ((x * 1e7).round() as i64).to_le_bytes() {
                        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
                    }
                }
                format!("{h:016x}")
            }
        };
        for (j, rings) in polys.iter().enumerate() {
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

    // One real building from IGN's answer for a box by the Eiffel Tower (Dec 2026), its
    // inner ring left out and its properties cut to the ones the app reads, and one real
    // Melbourne footprint part (Dec 2026).
    const FR: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","id":"batiment.21143005","geometry":{"type":"MultiPolygon","coordinates":[[[[2.29445014,48.85785306,95.9],[2.29451339,48.85781207,96],[2.29518735,48.85826751,96],[2.29510902,48.85831472,96],[2.2950238,48.85836818,96],[2.29455096,48.85866128,96],[2.29449873,48.85869335,95.9],[2.29383555,48.85824695,95.9],[2.29389467,48.85820953,95.9],[2.2940088,48.85813556,95.9],[2.29445014,48.85785306,95.9]]]]},"geometry_name":"geometrie","properties":{"cleabs":"BATIMENT0000000000162158","etat_de_l_objet":"En service","hauteur":62,"altitude_minimale_sol":34}}],"numberMatched":1,"numberReturned":1}"#;

    const MEL: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"coordinates":[[[144.9628773081,-37.8159186281],[144.9628526377,-37.8158652581],[144.962917996,-37.8158462449],[144.9628395964,-37.8156766381],[144.9626769223,-37.8157239028],[144.962781211,-37.8159465836],[144.9628773081,-37.8159186281]]],"type":"Polygon"},"properties":{"objectid":"22848","structure_id":"802927","footprint_type":"Structure","footprint_max_elevation":53.0,"footprint_min_elevation":49.0,"structure_min_elevation":8.5}}]}"#;

    fn z_range(b: &Building) -> (f64, f64) {
        let zs: Vec<f64> = b.polys.iter().flatten().flatten().map(|p| p[2]).collect();
        (zs.iter().copied().fold(f64::MAX, f64::min), zs.iter().copied().fold(f64::MIN, f64::max))
    }

    #[test]
    fn french_buildings_stand_from_ground_to_height() {
        let v: Value = serde_json::from_str(FR).unwrap();
        let (b, n) = parse(Provider::France, &v);
        assert_eq!((b.len(), n), (1, 1));
        assert_eq!(b[0].0, "BATIMENT0000000000162158-0");
        let (lo, hi) = z_range(&b[0].1);
        assert!((lo - 34.0).abs() < 1e-9 && (hi - 96.0).abs() < 1e-9, "{lo} {hi}");
        // Latitude first in the block's points, and the roof runs anticlockwise (faces up).
        let roof = &b[0].1.polys[0][0];
        assert!((roof[0][0] - 48.85785306).abs() < 1e-9 && (roof[0][1] - 2.29445014).abs() < 1e-9);
        let sh = crate::citymodels::shape(&b[0].1, 48.858, 2.2945).expect("a mesh");
        assert!((sh.base - 34.0).abs() < 1e-6);
        // A recorded highest roof wins over ground plus gutter height.
        let p = serde_json::json!({"hauteur": 10.0, "altitude_minimale_sol": 30.0, "altitude_maximale_toit": 44.5});
        assert_eq!(france_heights(&p), Some((30.0, 44.5)));
        // Planned or ruined buildings, and buildings with no height, are left out.
        assert!(france_heights(&serde_json::json!({"hauteur": 10.0, "etat_de_l_objet": "En projet"})).is_none());
        assert!(france_heights(&serde_json::json!({"hauteur": null, "altitude_minimale_sol": 30.0})).is_none());
        assert_eq!(france_heights(&serde_json::json!({"hauteur": 6.5})), Some((0.0, 6.5)));
    }

    #[test]
    fn melbourne_parts_stand_on_the_building_ground() {
        let v: Value = serde_json::from_str(MEL).unwrap();
        let (b, n) = parse(Provider::Melbourne, &v);
        assert_eq!((b.len(), n), (1, 1));
        assert_eq!(b[0].0, "22848-0");
        let (lo, hi) = z_range(&b[0].1);
        assert!((lo - 8.5).abs() < 1e-9 && (hi - 53.0).abs() < 1e-9, "{lo} {hi}");
        assert!(melbourne_heights(
            &serde_json::json!({"footprint_type": "Bridge", "footprint_max_elevation": 20.0, "structure_min_elevation": 5.0})
        )
        .is_none());
        assert_eq!(
            melbourne_heights(&serde_json::json!({"footprint_max_elevation": 20.0, "footprint_min_elevation": 5.0})),
            Some((5.0, 20.0))
        );
        assert!(melbourne_heights(&serde_json::json!({"footprint_max_elevation": 5.2, "structure_min_elevation": 5.0})).is_none());
    }

    #[test]
    fn boston_feet_and_edmonton_metres() {
        // A real Boston roof part (Dec 2026), with the cut flag its page carried: feet in, metres out.
        const BOS: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","id":301756,"geometry":{"type":"Polygon","coordinates":[[[-71.0618145579072,42.367015668369014],[-71.0619259706022,42.36695662056721],[-71.06138432341861,42.36656924619466],[-71.0618145579072,42.367015668369014]]]},"properties":{"OBJECTID":301756,"Gnd_Elev_Ft":7.61305237,"Roof_Elev_Ft":128.84448944,"Status":"Existing"}}],"exceededTransferLimit":true}"#;
        let v: Value = serde_json::from_str(BOS).unwrap();
        let (b, n) = parse(Provider::Boston, &v);
        assert_eq!((b.len(), n), (1, 1));
        assert_eq!(b[0].0, "301756-0");
        let (lo, hi) = z_range(&b[0].1);
        assert!((lo - 7.61305237 * 0.3048).abs() < 1e-9 && (hi - 128.84448944 * 0.3048).abs() < 1e-9, "{lo} {hi}");
        assert!(more(Provider::Boston, &v, n, 0));
        let p = &v["features"][0]["properties"];
        let mut gone = p.clone();
        gone["Status"] = Value::from("Demolished");
        assert!(boston_heights(&gone).is_none());
        assert!(boston_heights(&serde_json::json!({"Gnd_Elev_Ft": 20.0})).is_none());
        // Two real Edmonton rooflines (Dec 2026); Socrata sends numbers as text.
        assert_eq!(
            edmonton_heights(
                &serde_json::json!({"area": "9.88", "building_height": "3.12", "elevation_rooftop": "675.46", "layer": "Building", "elevation_ground": "672.33"})
            ),
            Some((672.33, 675.46))
        );
        assert!(edmonton_heights(&serde_json::json!({"elevation_rooftop": "675.46"})).is_none());
        // Edmonton's answer has no id: the corners and the rooftop name each roofline. A real
        // roofline from the answer for the downtown square (Dec 2026), 84 m tall.
        const EDM: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"MultiPolygon","coordinates":[[[[-113.4908844398448,53.543193950830684],[-113.49081604144376,53.542827337373964],[-113.49218950892501,53.542736414889696],[-113.49226625442608,53.54314760371913],[-113.4909561251878,53.54323433535233],[-113.4908844398448,53.543193950830684]]]]},"properties":{"layer":"Building","elevation_ground":"667.1","elevation_rooftop":"751.13"}}]}"#;
        let v: Value = serde_json::from_str(EDM).unwrap();
        let (b, n) = parse(Provider::Edmonton, &v);
        assert_eq!((b.len(), n), (1, 1));
        assert!(b[0].0.len() == 18 && b[0].0.ends_with("-0"), "{}", b[0].0);
        assert_eq!(parse(Provider::Edmonton, &v).0[0].0, b[0].0, "the same name on every page");
        let (lo, hi) = z_range(&b[0].1);
        assert!((lo - 667.1).abs() < 1e-9 && (hi - 751.13).abs() < 1e-9, "{lo} {hi}");
        let sh = crate::citymodels::shape(&b[0].1, 53.543, -113.4915).expect("a mesh");
        let top = sh.pts.iter().map(|p| p[2]).fold(0.0f32, f32::max);
        assert!((top - 84.03).abs() < 0.01, "{top}");
        // Edmonton's outer ring runs clockwise: the roof must still face up, and every
        // triangle at the top is a roof facing up.
        let up: Vec<f32> = sh
            .tris
            .iter()
            .map(|t| t.map(|i| sh.pts[i as usize]))
            .filter(|p| p.iter().all(|q| (q[2] - top).abs() < 1e-3))
            .map(|[a, b, c]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
            .collect();
        assert!(!up.is_empty() && up.iter().all(|z| *z > 0.0), "{up:?}");
        // The same outline with another rooftop is another roof part, with another name.
        let mut v2 = v.clone();
        v2["features"][0]["properties"]["elevation_rooftop"] = Value::from("700.0");
        assert_ne!(parse(Provider::Edmonton, &v2).0[0].0, b[0].0);
    }

    #[test]
    fn landmark_squares_are_the_ones_the_ci_probe_asks_for() {
        // The probe (tools/ci/probe-b5-cities.sh) must ask for exactly the pages the app asks for.
        let probe = include_str!("../../../tools/ci/probe-b5-cities.sh");
        for (la, lo, code, p) in [
            (48.853, 2.3499, "E1666214587", Provider::France),
            (-37.8136, 144.9631, "E0626225997", Provider::Melbourne),
            (42.3601, -71.0589, "E1588308715", Provider::Boston),
            (53.5444, -113.4909, "E1722505320", Provider::Edmonton),
        ] {
            assert_eq!(crate::opencity::square_code(la, lo).as_deref(), Some(code));
            assert_eq!(crate::opencity::providers_for(code), vec![p]);
            let (s, w, dh, dw) = crate::opencity::square_box(code).unwrap();
            let pad = crate::footprints::PAD;
            let u = url(p, s - pad, w - pad, s + dh + pad, w + dw + pad, 0).unwrap();
            assert!(probe.contains(&u), "the probe lacks {u}");
        }
    }

    #[test]
    fn france_names_the_newest_change() {
        // The newest date_modification and date_creation in the Paris square (Dec 2026).
        let v = serde_json::json!({"features": [
            {"properties": {"date_creation": "2006-05-22T11:18:11.781Z", "date_modification": "2025-10-12T12:10:50.125Z"}},
            {"properties": {"date_creation": "2025-11-29T18:38:13.694Z", "date_modification": null}},
            {"properties": {"date_creation": "2010-11-23T07:55:11.427Z", "date_modification": "not a date"}}
        ]});
        assert_eq!(newest_change(Provider::France, &v).as_deref(), Some("2025-11-29"));
        assert_eq!(newest_change(Provider::Boston, &v), None);
        assert_eq!(newest_change(Provider::France, &serde_json::json!({"features": []})), None);
    }

    #[test]
    fn each_service_says_when_another_page_follows() {
        // The Boston City Hall square's first page (Dec 2026): 1986 features and the cut flag,
        // fewer than the 2000 asked, so "fewer than asked" can't mean "the last page".
        let bos = serde_json::json!({"type": "FeatureCollection", "features": [], "exceededTransferLimit": true});
        assert!(more(Provider::Boston, &bos, 1986, 0));
        assert!(!more(Provider::Boston, &serde_json::json!({"type": "FeatureCollection", "features": []}), 1986, 0));
        assert!(more(Provider::Boston, &serde_json::json!({"properties": {"exceededTransferLimit": true}}), 10, 0));
        assert!(!more(Provider::Boston, &bos, 0, 2000), "an empty page ends it");
        // The Paris square (Dec 2026): IGN counts every match.
        let fr = serde_json::json!({"type": "FeatureCollection", "features": [], "numberMatched": 2936, "numberReturned": 2936});
        assert!(!more(Provider::France, &fr, 2936, 0));
        assert!(more(Provider::France, &fr, 1000, 0), "a server cap of 1000 still pages on");
        assert!(!more(Provider::France, &fr, 936, 2000));
        assert!(more(Provider::Edmonton, &Value::Null, 5000, 0) && !more(Provider::Edmonton, &Value::Null, 393, 0));
        assert!(!more(Provider::Melbourne, &Value::Null, 3446, 0));
    }

    #[test]
    fn page_addresses_stay_on_the_publishers_hosts() {
        let u = url(Provider::France, 48.85, 2.33, 48.86, 2.35, 5000).unwrap();
        assert!(u.starts_with(IGN_WFS), "{u}");
        assert!(
            u.contains("&BBOX=2.330000,48.850000,2.350000,48.860000,urn:ogc:def:crs:OGC:1.3:CRS84") && u.ends_with("&STARTINDEX=5000"),
            "{u}"
        );
        let u = url(Provider::Melbourne, -37.82, 144.95, -37.81, 144.96, 0).unwrap();
        assert!(u.starts_with(MEL_EXPORT) && u.contains("in_bbox(geo_point_2d,-37.820000,144.950000,-37.810000,144.960000)"), "{u}");
        // Melbourne's export sends everything at once: there is no second page.
        assert!(url(Provider::Melbourne, -37.82, 144.95, -37.81, 144.96, 10).is_none());
        assert!(url(Provider::Nyc, 0.0, 0.0, 1.0, 1.0, 0).is_none());
        let b = url(Provider::Boston, 42.35, -71.07, 42.36, -71.05, 2000).unwrap();
        assert!(b.starts_with(BOS_QUERY) && b.contains("&resultOffset=2000&") && b.ends_with("&f=geojson"), "{b}");
        let e = url(Provider::Edmonton, 53.54, -113.5, 53.55, -113.48, 5000).unwrap();
        assert!(e.starts_with(EDM_ITEMS) && e.contains("within_box(the_geom,53.550000,-113.500000,53.540000,-113.480000)"), "{e}");
        for x in [&b, &e] {
            assert!(!x.contains(' ') && !x.contains('\n'), "{x}");
        }
        assert!(!u.contains(' ') && !u.contains('\n'));
    }
}
