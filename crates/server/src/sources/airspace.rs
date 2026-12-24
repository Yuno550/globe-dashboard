//! US prohibited and restricted areas from the FAA's Special Use Airspace layer
//! (Aeronautical Information Services, republished every eight weeks). The item's
//! own terms say "The data provided is for public use." For looking at, never for flying.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, s, valid_lat_lon};
use globe_core::model::Area;
use serde_json::Value;

/// Prohibited (P) and restricted (R) areas only, outlines thinned to about 200 m by the server.
pub const URL: &str = "https://services6.arcgis.com/ssFJjBXIUyZDrSYZ/arcgis/rest/services/Special_Use_Airspace/FeatureServer/0/query?where=TYPE_CODE+IN+%28%27P%27%2C%27R%27%29&outFields=NAME,TYPE_CODE,UPPER_VAL,UPPER_UOM,UPPER_CODE,LOWER_VAL,LOWER_UOM,LOWER_CODE&resultRecordCount=2000&outSR=4326&geometryPrecision=3&maxAllowableOffset=0.002&f=geojson";
pub const TERMS: &str = "https://www.arcgis.com/home/item.html?id=dd0d1b726e504137ab3c41b21835d05b";

const MAX_POINTS: usize = 400;

/// One limit in words: "surface", "4000 ft MSL", "1500 ft above ground", "FL180", "unlimited".
fn limit(p: &Value, end: &str) -> String {
    let (val, uom, code) = (s(p, &format!("{end}_VAL")), s(p, &format!("{end}_UOM")), s(p, &format!("{end}_CODE")));
    let n = val.parse::<f64>().ok();
    match (code.as_str(), uom.as_str(), n) {
        ("UNLTD", _, _) => "unlimited".into(),
        (_, _, None) => String::new(),
        // The layer writes its "no value" as a large negative number.
        (_, _, Some(n)) if n < 0.0 => String::new(),
        ("SFC", _, Some(0.0)) => "surface".into(),
        (_, "FL", Some(n)) => format!("FL{n:03.0}"),
        ("SFC", _, Some(n)) => format!("{n:.0} ft above ground"),
        (_, _, Some(n)) => format!("{n:.0} ft {code}").trim_end().to_string(),
    }
}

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

/// Outer rings only. An area in several pieces is named once, on its first piece.
pub fn parse(v: &Value) -> Vec<Area> {
    let mut out = Vec::new();
    for f in arr(v, "features") {
        let p = f.get("properties").unwrap_or(&Value::Null);
        let kind = match s(p, "TYPE_CODE").as_str() {
            "P" => "prohibited",
            "R" => "restricted",
            _ => continue,
        };
        let id = globe_core::text::clip(&s(p, "NAME"), 40);
        let mut name = format!("{id} {kind}").trim().to_string();
        let (lo, hi) = (limit(p, "LOWER"), limit(p, "UPPER"));
        if !lo.is_empty() && !hi.is_empty() {
            name.push_str(&format!(" · {lo} to {hi}"));
        }
        let Some(g) = f.get("geometry") else { continue };
        let coords = g.get("coordinates").and_then(Value::as_array);
        let outers: Vec<&Value> = match g.get("type").and_then(Value::as_str) {
            Some("Polygon") => coords.and_then(|c| c.first()).into_iter().collect(),
            Some("MultiPolygon") => coords.into_iter().flatten().filter_map(|p| p.get(0)).collect(),
            _ => continue,
        };
        for ring in outers.into_iter().map(ring).filter(|r| r.len() >= 3) {
            out.push(Area { kind: kind.into(), name: std::mem::take(&mut name), ring });
        }
    }
    out
}

/// ArcGIS reports its own trouble with a normal 200 and {"error": {...}}, so say what it said.
fn check(v: &Value) -> Result<(), String> {
    if let Some(e) = v.get("error") {
        return Err(format!("the FAA layer answered error {}: {}", s(e, "code"), globe_core::text::clip(&s(e, "message"), 120)));
    }
    crate::http::has_list("features")(v)
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    // Those errors usually pass within seconds: one more try, then the feed's normal wait.
    let raw = match fx.json_from(&[URL], check).await {
        Ok(r) => r.0,
        Err(_) => {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            fx.json_from(&[URL], check).await?.0
        }
    };
    let airspace = parse(&raw);
    if airspace.is_empty() {
        return Err("the FAA airspace layer sent no areas".into());
    }
    let count = |k: &str| airspace.iter().filter(|a| a.kind == k && !a.name.is_empty()).count();
    let note = format!("{} prohibited and {} restricted areas", count("prohibited"), count("restricted"));
    Ok(Out { airspace, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_with_their_limits() {
        // Trimmed from the FAA layer's own answer (P-205, R-2101, R-2102B).
        let v = serde_json::json!({"type":"FeatureCollection","features":[
            {"type":"Feature","id":311,"geometry":{"type":"Polygon","coordinates":[[[-92.163,48.049],[-91.95,48.035],[-92.052,47.917],[-92.375,47.917],[-92.375,48.019],[-92.245,48.035],[-92.233,48.122],[-92.163,48.049]]]},
             "properties":{"NAME":"P-205","TYPE_CODE":"P","UPPER_VAL":"4000","UPPER_UOM":"FT","UPPER_CODE":"MSL","LOWER_VAL":"0","LOWER_UOM":"FT","LOWER_CODE":"SFC"}},
            {"type":"Feature","id":322,"geometry":{"type":"Polygon","coordinates":[[[-85.997,33.661],[-86.008,33.689],[-85.983,33.689],[-85.997,33.661]]]},
             "properties":{"NAME":"R-2101","TYPE_CODE":"R","UPPER_VAL":"5000","UPPER_UOM":"FT","UPPER_CODE":"MSL","LOWER_VAL":"0","LOWER_UOM":"FT","LOWER_CODE":"SFC"}},
            {"type":"Feature","id":324,"geometry":{"type":"Polygon","coordinates":[[[-85.991,33.758],[-85.882,33.684],[-86.019,33.689],[-85.991,33.758]]]},
             "properties":{"NAME":"R-2102B","TYPE_CODE":"R","UPPER_VAL":"14000","UPPER_UOM":"FT","UPPER_CODE":"MSL","LOWER_VAL":"8000","LOWER_UOM":"FT","LOWER_CODE":"MSL"}}
        ]});
        let a = parse(&v);
        assert_eq!(a.len(), 3);
        assert_eq!((a[0].kind.as_str(), a[0].name.as_str()), ("prohibited", "P-205 prohibited · surface to 4000 ft MSL"));
        assert_eq!(a[0].ring[0], [48.049, -92.163], "latitude first");
        assert_eq!(a[0].ring.len(), 8);
        assert_eq!(a[1].name, "R-2101 restricted · surface to 5000 ft MSL");
        assert_eq!(a[2].name, "R-2102B restricted · 8000 ft MSL to 14000 ft MSL");
    }

    #[test]
    fn an_arcgis_error_says_why() {
        let e = check(&serde_json::json!({"error": {"code": 504, "message": "Your request has timed out.", "details": []}})).unwrap_err();
        assert_eq!(e, "the FAA layer answered error 504: Your request has timed out.");
        assert!(check(&serde_json::json!({"features": []})).is_ok());
        assert!(check(&serde_json::json!({})).is_err());
    }

    #[test]
    fn odd_limits_and_shapes() {
        // Value, unit and code combinations the layer uses.
        let up = |val: &str, uom: Value, code: Value| {
            limit(&serde_json::json!({"UPPER_VAL": val, "UPPER_UOM": uom, "UPPER_CODE": code}), "UPPER")
        };
        assert_eq!(up("180", "FL".into(), "STD".into()), "FL180");
        assert_eq!(up("1500", "FT".into(), "SFC".into()), "1500 ft above ground");
        assert_eq!(up("10000", "FT".into(), Value::Null), "10000 ft");
        assert_eq!(up("-9998", Value::Null, "UNLTD".into()), "unlimited");
        assert_eq!(up("-9998", Value::Null, Value::Null), "");
        let v = serde_json::json!({"features": [
            {"properties": {"NAME": "R-1", "TYPE_CODE": "R"}, "geometry": {"type": "MultiPolygon", "coordinates": [
                [[[-110.0, 40.0], [-110.1, 40.0], [-110.1, 40.1]]], [[[-111.0, 40.0], [-111.1, 40.0], [-111.1, 40.1]]], [[[0.0, 0.0]]]]}},
            {"properties": {"NAME": "SOME MOA", "TYPE_CODE": "MOA"}, "geometry": {"type": "Polygon", "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]]}},
            {"properties": {"NAME": "P-0", "TYPE_CODE": "P"}, "geometry": null}
        ]});
        let a = parse(&v);
        assert_eq!(a.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["R-1 restricted", ""], "named once; other types left out");
    }
}
