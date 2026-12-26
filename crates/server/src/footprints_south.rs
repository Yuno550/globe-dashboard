//! Official building footprints with heights in South America, read one box at a time from
//! the publisher's own service and stood up as simple blocks (round 11), the same way as
//! New York (footprints.rs), France (footprints_world.rs) and Vienna (footprints_eu.rs):
//!
//! - Belo Horizonte, Brazil: the city's "Edificação" layer (Prefeitura de Belo Horizonte and
//!   Prodabel, from the 2015 aerial survey), `ide_bhgeo:EDIFICACAO` on the city's own BHMAP
//!   WFS (GeoJSON, no key). Each building carries the lowest ground under it
//!   (`COTA_MIN_MDT`, metres above the sea) and two estimated heights above that ground:
//!   to the highest surface point over the footprint (`ALT_EST_MAXMDE_MINMDT`) and to the
//!   most common one (`ALT_EST_MODAMDE_MINMDT`). The second is used: the highest point is
//!   often the edge of the tower next door (a low house would come out 100 m tall). So a
//!   slim tower on a wide podium comes out at its podium. The layer says nothing about where
//!   on the podium the tower stands or how wide it is, so it can't be drawn from this data
//!   (downtown, December 2026: 124 of 3,454 buildings have a mean height 5 m or more above
//!   the one drawn, and for none do the figures show that half the footprint is that tall;
//!   tools/ci/probe-r13-buildings.sh prints them). "Creative Commons Attribution"
//!   (the portal's licence "cc-by", no version named), as stated in the dataset's record on
//!   dados.pbh.gov.br.

use crate::citymodels::Building;
use crate::footprints::{extrude, num, polygons};
use crate::opencity::Provider;
use serde_json::Value;

pub const BH_WFS: &str = "https://bhmap.pbh.gov.br/v2/api/idebhgeo/wfs?";

/// How many buildings one Belo Horizonte page asks for.
pub const BH_PAGE: usize = 2000;

/// Whether this file reads the provider's pages.
pub fn handles(p: Provider) -> bool {
    p == Provider::BeloHorizonte
}

/// One page of buildings in a box (south, west, north, east). The WFS 2.0 box in EPSG:4326
/// is latitude first; the GeoJSON it sends back is longitude first. Pages are sorted by the
/// building's id, so the next page starts where the last one stopped.
pub fn url(p: Provider, s: f64, w: f64, n: f64, e: f64, offset: usize) -> Option<String> {
    handles(p).then(|| {
        format!(
            "{BH_WFS}service=WFS&version=2.0.0&request=GetFeature&typeNames=ide_bhgeo:EDIFICACAO&outputFormat=application/json&srsName=EPSG:4326\
             &sortBy=ID_EDIF&count={BH_PAGE}&startIndex={offset}&bbox={s:.6},{w:.6},{n:.6},{e:.6},urn:ogc:def:crs:EPSG::4326"
        )
    })
}

/// Whether another page follows one that held `n` features from `offset` on: the city's
/// GeoServer counts every match (`numberMatched`).
pub fn more(p: Provider, v: &Value, n: usize, offset: usize) -> bool {
    if n == 0 || !handles(p) {
        return false;
    }
    match v.get("numberMatched").and_then(Value::as_u64) {
        Some(m) => ((offset + n) as u64) < m,
        None => n >= BH_PAGE,
    }
}

/// Ground and top in metres above the sea for one Belo Horizonte building, or None where the
/// city itself notes that the height is imprecise or that the building was still going up
/// when the survey was flown, and where a height is missing (the city writes 0).
pub fn bh_heights(p: &Value) -> Option<(f64, f64)> {
    if p.get("OBSERVACAO_MODAMDE_MINMDT").and_then(Value::as_str).is_some_and(|o| !o.trim().is_empty()) {
        return None;
    }
    // The city lies between about 670 and 1,510 m.
    let g = num(p.get("COTA_MIN_MDT")).filter(|g| (500.0..1700.0).contains(g))?;
    let h = num(p.get("ALT_EST_MODAMDE_MINMDT")).filter(|h| (0.5..300.0).contains(h))?;
    Some((g, g + h))
}

/// One page: its buildings and how many features it held.
pub fn parse(p: Provider, v: &Value) -> (Vec<(String, Building)>, usize) {
    let feats = v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    if !handles(p) {
        return (out, feats.len());
    }
    for (k, f) in feats.iter().enumerate() {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let Some((ground, top)) = bh_heights(props) else { continue };
        let id = match props.get("ID_EDIF") {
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

    // Three real buildings from the city's answer for the downtown square (Dec 2026): a tower
    // by Praça Sete, a block around a courtyard, and one whose height the city calls imprecise.
    const BH: &str = r#"{"type":"FeatureCollection","features":[{"type": "Feature", "id": "EDIFICACAO.2337031", "geometry": {"type": "MultiPolygon", "coordinates": [[[[-43.93928931, -19.9185282], [-43.93930288, -19.91853587], [-43.93936928, -19.9185734], [-43.93933892, -19.91862507], [-43.93944998, -19.91868608], [-43.93940202, -19.91876683], [-43.93920824, -19.91865862], [-43.93928931, -19.9185282]]]]}, "geometry_name": "GEOMETRIA", "properties": {"ID_EDIF": 2337031, "AREA": 303.31, "COTA_MAX_MDE": 948.58, "COTA_MAX_MDT": 853.86, "COTA_MIN_MDE": 895.55, "COTA_MIN_MDT": 853.25, "DESVIO_PADRAO_MDE": 4.58, "DESVIO_PADRAO_MDT": 0.15, "ID_LOTE_CTM": 10140, "MEDIA_MDE": 942.8, "MEDIA_MDT": 853.54, "MODA_MDE": 946, "MODA_MDT": 854, "ALT_EST_MAXMDE_MINMDT": 95.33, "ALT_EST_MODAMDE_MINMDT": 92.75, "OBSERVACAO_MAXMDE_MINMDT": null, "OBSERVACAO_MODAMDE_MINMDT": null}},{"type": "Feature", "id": "EDIFICACAO.2317582", "geometry": {"type": "MultiPolygon", "coordinates": [[[[-43.94387386, -19.92131205], [-43.94387891, -19.92131091], [-43.94401204, -19.9212762], [-43.94404476, -19.92139121], [-43.94405353, -19.9214218], [-43.94400997, -19.92143283], [-43.94401952, -19.92146649], [-43.94406324, -19.92145546], [-43.94410751, -19.92160921], [-43.94396681, -19.92164541], [-43.94396435, -19.92163663], [-43.94392364, -19.92149049], [-43.9439676, -19.92147892], [-43.94395814, -19.92144427], [-43.94391364, -19.92145511], [-43.94387386, -19.92131205]], [[-43.9439886, -19.92136621], [-43.94398268, -19.92134396], [-43.94393605, -19.92135497], [-43.94394196, -19.92137723], [-43.9439886, -19.92136621]]]]}, "geometry_name": "GEOMETRIA", "properties": {"ID_EDIF": 2317582, "AREA": 526.75, "COTA_MAX_MDE": 861.7, "COTA_MIN_MDT": 845.9, "MODA_MDE": 859, "ALT_EST_MAXMDE_MINMDT": 15.8, "ALT_EST_MODAMDE_MINMDT": 13.1, "OBSERVACAO_MAXMDE_MINMDT": null, "OBSERVACAO_MODAMDE_MINMDT": null}},{"type": "Feature", "id": "EDIFICACAO.2317580", "geometry": {"type": "MultiPolygon", "coordinates": [[[[-43.94220196, -19.92056261], [-43.94214112, -19.92057752], [-43.94211958, -19.92049925], [-43.94215099, -19.92049121], [-43.94218027, -19.92048371], [-43.94218504, -19.92050099], [-43.94217249, -19.92050372], [-43.94218009, -19.9205343], [-43.94219342, -19.92053139], [-43.94220196, -19.92056261]]]]}, "geometry_name": "GEOMETRIA", "properties": {"ID_EDIF": 2317580, "AREA": 54.32, "COTA_MAX_MDE": 870.91, "COTA_MIN_MDT": 848.88, "MODA_MDE": 850, "ALT_EST_MAXMDE_MINMDT": 22.03, "ALT_EST_MODAMDE_MINMDT": 1.12, "OBSERVACAO_MAXMDE_MINMDT": null, "OBSERVACAO_MODAMDE_MINMDT": "Valor da altura da edificação impreciso."}}],"totalFeatures":3494,"numberMatched":3494,"numberReturned":3}"#;

    #[test]
    fn buildings_stand_from_lowest_ground_to_their_most_common_roof_height() {
        let v: Value = serde_json::from_str(BH).unwrap();
        let (b, n) = parse(Provider::BeloHorizonte, &v);
        assert_eq!((b.len(), n), (2, 3), "the imprecise one is left to the map");
        assert_eq!((b[0].0.as_str(), b[1].0.as_str()), ("2337031-0", "2317582-0"));
        let zs: Vec<f64> = b[0].1.polys.iter().flatten().flatten().map(|p| p[2]).collect();
        let (lo, hi) = (zs.iter().copied().fold(f64::MAX, f64::min), zs.iter().copied().fold(f64::MIN, f64::max));
        // The city's own most common surface height over it is 946 m.
        assert!((lo - 853.25).abs() < 1e-9 && (hi - 946.0).abs() < 1e-9, "{lo} {hi}");
        // Latitude first in the block's points, and the courtyard is kept as a hole in the roof.
        let c = b[0].1.polys[0][0][0];
        assert!((c[0] + 19.9185282).abs() < 1e-9 && (c[1] + 43.93928931).abs() < 1e-9, "{c:?}");
        assert_eq!(b[1].1.polys[0].len(), 2);
        // As a mesh its roof faces up, 92.75 m above the ground.
        let sh = crate::citymodels::shape(&b[0].1, -19.9187, -43.9393).expect("a mesh");
        assert!((sh.base - 853.25).abs() < 1e-6);
        let top = sh.pts.iter().map(|p| p[2]).fold(0.0f32, f32::max);
        assert!((top - 92.75).abs() < 0.01, "{top}");
        let up: Vec<f32> = sh
            .tris
            .iter()
            .map(|t| t.map(|i| sh.pts[i as usize]))
            .filter(|p| p.iter().all(|q| (q[2] - top).abs() < 1e-3))
            .map(|[a, b, c]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
            .collect();
        assert!(!up.is_empty() && up.iter().all(|z| *z > 0.0), "{up:?}");
        assert!(parse(Provider::Vienna, &v).0.is_empty());
    }

    #[test]
    fn heights_the_city_does_not_vouch_for_are_left_out() {
        let ok = serde_json::json!({"COTA_MIN_MDT": 848.71, "ALT_EST_MODAMDE_MINMDT": 7.29, "OBSERVACAO_MODAMDE_MINMDT": null});
        let (g, t) = bh_heights(&ok).unwrap();
        assert!((g - 848.71).abs() < 1e-9 && (t - 856.0).abs() < 1e-9);
        for bad in [
            // Real: under construction in 2015.
            serde_json::json!({"COTA_MIN_MDT": 837.63, "ALT_EST_MODAMDE_MINMDT": 3.37, "OBSERVACAO_MODAMDE_MINMDT": "Edificação em Construção em 2015."}),
            // No survey point under it: the city writes 0.
            serde_json::json!({"COTA_MIN_MDT": 0, "ALT_EST_MODAMDE_MINMDT": 0, "OBSERVACAO_MODAMDE_MINMDT": null}),
            serde_json::json!({"COTA_MIN_MDT": 848.0, "ALT_EST_MODAMDE_MINMDT": null}),
            serde_json::json!({"ALT_EST_MODAMDE_MINMDT": 12.0}),
        ] {
            assert!(bh_heights(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_tower_on_a_podium_stands_at_its_podium() {
        // Real (building 2373481, 2,736 m2, December 2026): most of it 9 m tall with something 128 m
        // tall on it. The figures don't say where or how wide that is, so nothing is made up.
        let p = serde_json::json!({"ID_EDIF": 2373481, "AREA": 2735.87, "COTA_MAX_MDE": 982.28, "COTA_MIN_MDE": 863.81, "COTA_MIN_MDT": 854.62,
            "DESVIO_PADRAO_MDE": 55.01, "MEDIA_MDE": 916.65, "MODA_MDE": 864, "ALT_EST_MAXMDE_MINMDT": 127.66, "ALT_EST_MODAMDE_MINMDT": 9.38,
            "OBSERVACAO_MAXMDE_MINMDT": null, "OBSERVACAO_MODAMDE_MINMDT": null});
        let (g, t) = bh_heights(&p).unwrap();
        assert!((g - 854.62).abs() < 1e-9 && (t - 864.0).abs() < 1e-9, "{g} {t}");
    }

    #[test]
    fn the_downtown_square_takes_two_pages() {
        // 3,494 buildings matched in the square, 2,000 a page.
        let v = serde_json::json!({"features": [], "numberMatched": 3494});
        assert!(more(Provider::BeloHorizonte, &v, 2000, 0));
        assert!(!more(Provider::BeloHorizonte, &v, 1494, 2000));
        assert!(!more(Provider::BeloHorizonte, &v, 0, 2000), "an empty page ends it");
        assert!(!more(Provider::Vienna, &v, 2000, 0));
    }

    #[test]
    fn landmark_square_is_the_one_the_ci_probe_asks_for() {
        // The probe (tools/ci/probe-r11-countries.sh) must ask for exactly the pages the app asks for.
        let probe = include_str!("../../../tools/ci/probe-r11-countries.sh");
        let (code, p) = ("E0840910884", Provider::BeloHorizonte);
        assert_eq!(crate::opencity::square_code(-19.9191, -43.9386).as_deref(), Some(code));
        assert_eq!(crate::opencity::providers_for(code), vec![p]);
        let (s, w, dh, dw) = crate::opencity::square_box(code).unwrap();
        let pad = crate::footprints::PAD;
        // Through footprints_world, the way the app asks.
        let u = crate::footprints_world::url(p, s - pad, w - pad, s + dh + pad, w + dw + pad, 0).unwrap();
        assert!(u.starts_with(BH_WFS) && !u.contains(' ') && !u.contains('\n'), "{u}");
        assert!(probe.contains(&u), "the probe lacks {u}");
    }
}
