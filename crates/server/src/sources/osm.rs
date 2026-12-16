//! Places near home from OpenStreetMap (ODbL), asked of the public Overpass
//! API once a week and kept on disk: airports, power plants and hospitals.
//! One small query per week keeps well inside Overpass's usage policy.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, valid_lat_lon};
use globe_core::model::Poi;
use serde_json::Value;

pub const URL: &str = "https://overpass-api.de/api/interpreter";

pub fn query(lat: f64, lon: f64) -> String {
    format!(
        "[out:json][timeout:25];(nwr[\"aeroway\"=\"aerodrome\"][\"iata\"](around:150000,{lat:.4},{lon:.4});nwr[\"power\"=\"plant\"](around:60000,{lat:.4},{lon:.4});nwr[\"amenity\"=\"hospital\"](around:25000,{lat:.4},{lon:.4}););out center 600;"
    )
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn url(base: &str, lat: f64, lon: f64) -> String {
    format!("{base}?data={}", enc(&query(lat, lon)))
}

pub fn parse(v: &Value) -> Vec<Poi> {
    crate::util::arr(v, "elements")
        .iter()
        .filter_map(|e| {
            let (lat, lon) = match (f(e, "lat"), f(e, "lon")) {
                (Some(a), Some(b)) => (a, b),
                _ => {
                    let c = e.get("center")?;
                    (f(c, "lat")?, f(c, "lon")?)
                }
            };
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let tags = e.get("tags")?;
            let t = |k: &str| tags.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let kind = if !t("aeroway").is_empty() {
                "airport"
            } else if !t("power").is_empty() {
                "power"
            } else {
                "hospital"
            };
            let mut name = t("name");
            if kind == "airport" && !t("iata").is_empty() {
                name = format!("{} ({})", if name.is_empty() { "Airport".into() } else { name }, t("iata"));
            }
            if name.is_empty() {
                let src = t("plant:source");
                name = if kind == "power" && !src.is_empty() { format!("Power plant ({src})") } else { return None };
            }
            Some(Poi { id: format!("osm-{}-{}", crate::util::s(e, "type"), crate::util::s(e, "id")), kind: kind.into(), name, lat, lon })
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher, c: &Config) -> Result<Out, String> {
    let (v, _) = fx.json_from(&[&url(URL, c.home.lat, c.home.lon)], crate::http::has_list("elements")).await?;
    let pois = parse(&v);
    Ok(Out { note: format!("{} places near home", pois.len()), pois, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        assert!(url(URL, 40.7, -74.0).starts_with("https://overpass-api.de/api/interpreter?data=%5Bout%3Ajson%5D"));
        let v = serde_json::json!({"elements":[
            {"type":"node","id":1,"lat":40.64,"lon":-73.78,"tags":{"aeroway":"aerodrome","iata":"JFK","name":"John F. Kennedy International Airport"}},
            {"type":"way","id":2,"center":{"lat":40.78,"lon":-73.9},"tags":{"power":"plant","plant:source":"gas"}},
            {"type":"way","id":3,"center":{"lat":40.7,"lon":-74.0},"tags":{"amenity":"hospital"}}
        ]});
        let p = parse(&v);
        assert_eq!(p.len(), 2, "a hospital with no name is left out");
        assert_eq!(p[0].name, "John F. Kennedy International Airport (JFK)");
        assert_eq!(p[1].name, "Power plant (gas)");
    }
}
