//! Planes worldwide from the OpenSky Network. Off by default: OpenSky's terms
//! allow non-commercial use only. Turn it on with OPENSKY=true in .env.
//! Anonymous use is limited, so this runs every 20 minutes and keeps a sample.

use crate::http::Fetcher;
use crate::sources::Out;
use globe_core::model::Plane;
use serde_json::Value;

pub const URL: &str = "https://opensky-network.org/api/states/all";
pub const MAX_PLANES: usize = 900;

pub fn parse(raw: &Value) -> Vec<Plane> {
    let states = raw.get("states").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let airborne: Vec<Plane> = states
        .iter()
        .filter_map(|s| {
            let s = s.as_array()?;
            let lon = s.get(5)?.as_f64()?;
            let lat = s.get(6)?.as_f64()?;
            if s.get(8).and_then(Value::as_bool).unwrap_or(false) {
                return None;
            }
            Some(Plane {
                id: s.first().and_then(Value::as_str).unwrap_or("").chars().filter(|c| c.is_ascii_hexdigit()).take(8).collect(),
                cs: s.get(1).and_then(Value::as_str).unwrap_or("").trim().chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect(),
                country: s.get(2).and_then(Value::as_str).unwrap_or("").chars().take(40).collect(),
                lat,
                lon,
                alt_m: s.get(7).and_then(Value::as_f64).unwrap_or(0.0).round(),
                speed_ms: s.get(9).and_then(Value::as_f64).unwrap_or(0.0).round(),
                hdg: s.get(10).and_then(Value::as_f64).unwrap_or(0.0).round(),
                sqk: s.get(14).and_then(Value::as_str).unwrap_or("").chars().filter(char::is_ascii_digit).take(4).collect(),
                mil: false,
                ..Default::default()
            })
        })
        .collect();
    // Keep an even sample so the whole world still shows.
    let step = (airborne.len() / MAX_PLANES).max(1);
    airborne.into_iter().step_by(step).take(MAX_PLANES).collect()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json(URL).await?;
    let planes = parse(&raw);
    if raw.get("states").is_none() {
        return Err("OpenSky's answer had no \"states\" list".into());
    }
    Ok(Out { note: format!("Showing {} planes, a sample of what OpenSky sees", planes.len()), planes, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_airborne() {
        let raw = serde_json::json!({"time": 1, "states": [
            ["abc123", "DAL123  ", "United States", 1, 1, -73.8, 40.6, 10000.0, false, 230.0, 90.0],
            ["def456", "GND1", "United States", 1, 1, -73.8, 40.6, 0.0, true, 0.0, 0.0],
            ["ghi789", null, "France", 1, 1, null, null, null, false, null, null]
        ]});
        let p = parse(&raw);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].cs, "DAL123");
        assert_eq!(p[0].hdg, 90.0);
        assert_eq!(p[0].id, "abc123");
    }
}
