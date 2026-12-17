//! Ships from Fintraffic's Digitraffic marine API: live AIS positions around
//! Finland and the Baltic Sea. Open data under CC BY 4.0, no key.
//! Names, types and destinations come from the vessel list, fetched less often.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, now_ms, s, valid_lat_lon};
use globe_core::model::Ship;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

pub const URL: &str = "https://meri.digitraffic.fi/api/ais/v1/locations";
pub const VESSELS: &str = "https://meri.digitraffic.fi/api/ais/v1/vessels";
/// Digitraffic asks each app to name itself in this header.
pub const USER_HEADER: (&str, &str) = ("Digitraffic-User", "northern-lights/0.3");
pub const MAX_SHIPS: usize = 5000;
/// Reports older than this are left off the map.
const MAX_AGE_MS: f64 = 60.0 * 60_000.0;

#[derive(Clone, Default)]
pub struct Meta {
    pub name: String,
    pub kind: String,
    pub dest: String,
}

static META: Mutex<(f64, Option<HashMap<String, Meta>>)> = Mutex::new((0.0, None));

/// AIS ship type number to a plain word.
pub fn kind(code: i64) -> &'static str {
    match code {
        30 => "fishing",
        31 | 32 | 52 => "tug",
        36 | 37 => "pleasure",
        60..=69 => "passenger",
        70..=79 => "cargo",
        80..=89 => "tanker",
        _ => "other",
    }
}

pub fn parse_vessels(v: &Value) -> HashMap<String, Meta> {
    let list = v.as_array().map(Vec::as_slice).unwrap_or(&[]);
    list.iter()
        .filter_map(|x| {
            let id = s(x, "mmsi");
            (!id.is_empty()).then(|| {
                (id, Meta { name: s(x, "name"), kind: kind(f(x, "shipType").unwrap_or(0.0) as i64).into(), dest: s(x, "destination") })
            })
        })
        .collect()
}

pub fn parse(v: &Value, meta: &HashMap<String, Meta>, now: f64) -> Vec<Ship> {
    let mut out: Vec<Ship> = arr(v, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            let c = ft.get("geometry")?.get("coordinates")?.as_array()?;
            let (lon, lat) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let id = {
                let a = s(ft, "mmsi");
                if a.is_empty() {
                    s(p, "mmsi")
                } else {
                    a
                }
            };
            let t = f(p, "timestampExternal").unwrap_or(now);
            if now - t > MAX_AGE_MS {
                return None;
            }
            // 102.3 knots, course 360 and heading 511 mean "not available".
            let sog = f(p, "sog").filter(|x| *x < 102.0).unwrap_or(0.0);
            let cog = f(p, "cog").filter(|x| *x < 360.0).unwrap_or(0.0);
            let hdg = f(p, "heading").filter(|x| *x < 360.0).unwrap_or(cog);
            let m = meta.get(&id).cloned().unwrap_or_default();
            Some(Ship {
                name: if m.name.is_empty() { format!("MMSI {id}") } else { m.name },
                id,
                lat,
                lon,
                sog,
                cog,
                hdg,
                t,
                kind: if m.kind.is_empty() { "other".into() } else { m.kind },
                dest: m.dest,
                source: "Digitraffic".into(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.t.total_cmp(&a.t));
    out.truncate(MAX_SHIPS);
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    // The vessel list changes slowly: once every 6 hours.
    let stale = META.lock().map(|m| m.1.is_none() || now - m.0 > 6.0 * 3_600_000.0).unwrap_or(true);
    if stale {
        if let Ok(v) = fx.json_with_header(VESSELS, USER_HEADER.0, USER_HEADER.1).await {
            let map = parse_vessels(&v);
            if !map.is_empty() {
                if let Ok(mut m) = META.lock() {
                    *m = (now, Some(map));
                }
            }
        }
    }
    let v = fx.json_with_header(URL, USER_HEADER.0, USER_HEADER.1).await?;
    let meta = META.lock().ok().and_then(|m| m.1.clone()).unwrap_or_default();
    let ships = parse(&v, &meta, now);
    if ships.is_empty() && arr(&v, "features").is_empty() {
        return Err("Digitraffic sent no ship positions".into());
    }
    let note = format!("{} ships reporting in the last hour{}", ships.len(), if meta.is_empty() { "; names not loaded yet" } else { "" });
    Ok(Out { ships, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_positions_and_names() {
        let now = 1_766_000_000_000.0;
        let v = serde_json::json!({"type":"FeatureCollection","features":[
            {"mmsi":230123000,"type":"Feature","geometry":{"type":"Point","coordinates":[24.95,60.16]},
             "properties":{"mmsi":230123000,"sog":12.3,"cog":45.0,"heading":511,"timestampExternal":now - 60_000.0}},
            {"mmsi":1,"type":"Feature","geometry":{"type":"Point","coordinates":[24.0,60.0]},
             "properties":{"mmsi":1,"sog":102.3,"cog":360.0,"heading":511,"timestampExternal":now - 7_200_000.0}}
        ]});
        let meta = parse_vessels(&serde_json::json!([{"mmsi":230123000,"name":"VIKING GRACE","shipType":60,"destination":"TURKU"}]));
        let ships = parse(&v, &meta, now);
        assert_eq!(ships.len(), 1, "two-hour-old report is left off");
        let s = &ships[0];
        assert_eq!((s.name.as_str(), s.kind.as_str(), s.dest.as_str()), ("VIKING GRACE", "passenger", "TURKU"));
        assert_eq!(s.hdg, 45.0, "no heading falls back to course");
        assert_eq!(kind(84), "tanker");
    }
}
