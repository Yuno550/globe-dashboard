//! Large US dams from the National Inventory of Dams (US Army Corps of Engineers), read
//! from the copy the US Department of Transportation publishes in its National
//! Transportation Atlas Database. The layer's own words: "This work is available for
//! unrestricted public use." Dam ratings (hazard, condition) are not read.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, s, valid_lat_lon};
use globe_core::infra::Dam;
use serde_json::Value;

pub const TERMS: &str = "https://www.arcgis.com/home/item.html?id=7215635eed4241099d9b26a84ac9d6fa";
/// Dams at least 100 feet high or holding 100,000 acre-feet: about 2,300 of the 92,000.
/// The first page; the server sends 2,000 at a time, so later pages add a resultOffset.
pub const URL: &str = "https://services.arcgis.com/xOi1kZaI0eWDREZv/ArcGIS/rest/services/NTAD_Dams/FeatureServer/0/query?where=nidHeight%3E%3D100+OR+nidStorage%3E%3D100000&outFields=federalId,name,riverName,state,nidHeight,nidStorage,yearCompleted&orderByFields=OBJECTID&resultRecordCount=2000&outSR=4326&geometryPrecision=4&f=geojson";
const PAGE: usize = 2000;
const MAX_PAGES: usize = 3;

pub fn parse(v: &Value) -> Vec<Dam> {
    arr(v, "features")
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            let at = x.get("geometry")?.get("coordinates")?;
            let (lon, lat) = (at.get(0)?.as_f64()?, at.get(1)?.as_f64()?);
            let id = s(p, "federalId");
            let plain = !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric());
            let name = globe_core::text::clip(&s(p, "name"), 80);
            if !plain || name.is_empty() || !valid_lat_lon(lat, lon) || (lat == 0.0 && lon == 0.0) {
                return None;
            }
            Some(Dam {
                id,
                name,
                river: globe_core::text::clip(&s(p, "riverName"), 60),
                state: globe_core::text::clip(&s(p, "state"), 40),
                lat,
                lon,
                height_ft: f(p, "nidHeight").filter(|h| *h > 0.0).unwrap_or(0.0),
                storage_af: f(p, "nidStorage").filter(|a| *a > 0.0).unwrap_or(0.0),
                year: f(p, "yearCompleted").filter(|y| (1600.0..=2100.0).contains(y)).map_or(0, |y| y as u32),
            })
        })
        .collect()
}

/// ArcGIS reports its own trouble with a normal 200 and {"error": {...}}, so say what it said.
fn check(v: &Value) -> Result<(), String> {
    if let Some(e) = v.get("error") {
        return Err(format!("the dam layer answered error {}: {}", s(e, "code"), globe_core::text::clip(&s(e, "message"), 120)));
    }
    crate::http::has_list("features")(v)
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let mut dams: Vec<Dam> = Vec::new();
    for page in 0..MAX_PAGES {
        let url = if page == 0 { URL.to_string() } else { format!("{URL}&resultOffset={}", page * PAGE) };
        let raw = fx.json_from(&[&url], check).await?.0;
        dams.extend(parse(&raw));
        if arr(&raw, "features").len() < PAGE {
            break;
        }
    }
    if dams.is_empty() {
        return Err("the dam layer sent no dams".into());
    }
    // Tallest first: those keep their names where dams crowd.
    dams.sort_by(|a, b| b.height_ft.total_cmp(&a.height_ft).then_with(|| a.id.cmp(&b.id)));
    dams.dedup_by(|a, b| a.id == b.id);
    Ok(Out { note: format!("{} large dams", dams.len()), dams, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two dams as the layer sent them on 24 Dec 2026 (the fields this feed asks for).
    #[test]
    fn dams_as_sent() {
        let v = serde_json::json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "geometry": {"type": "Point", "coordinates": [-114.7374, 36.0163]}, "properties": {"federalId": "NV10122",
             "name": "Hoover Dam", "riverName": "Colorado River", "state": "Nevada", "nidHeight": 730, "nidStorage": 30237000, "yearCompleted": 1935}},
            {"type": "Feature", "geometry": {"type": "Point", "coordinates": [-83.11194, 36.88278]}, "properties": {"federalId": "KY83509",
             "name": "Abner Fork Dam", "riverName": null, "state": "Kentucky", "nidHeight": 700, "nidStorage": 5900, "yearCompleted": null}},
            {"type": "Feature", "geometry": null, "properties": {"federalId": "XX1", "name": "Nowhere"}},
            {"type": "Feature", "geometry": {"type": "Point", "coordinates": [-83.0, 36.0]}, "properties": {"federalId": "a/b", "name": "Odd id"}}
        ]});
        let d = parse(&v);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].id.as_str(), d[0].name.as_str(), d[0].river.as_str()), ("NV10122", "Hoover Dam", "Colorado River"));
        assert_eq!((d[0].lat, d[0].lon, d[0].height_ft, d[0].storage_af, d[0].year), (36.0163, -114.7374, 730.0, 30_237_000.0, 1935));
        assert_eq!((d[1].river.as_str(), d[1].year), ("", 0), "what the inventory doesn't give stays empty");
    }

    #[test]
    fn a_layer_in_trouble_says_so() {
        let e = check(&serde_json::json!({"error": {"code": 400, "message": "Invalid field"}})).unwrap_err();
        assert!(e.contains("400") && e.contains("Invalid field"));
        assert!(check(&serde_json::json!({"features": []})).is_ok());
    }
}
