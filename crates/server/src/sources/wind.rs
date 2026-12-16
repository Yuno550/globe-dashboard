//! Surface wind on a 15-degree world grid from Open-Meteo (CC BY 4.0 data;
//! the free API is for non-commercial use, labeled in the app). One request
//! every three hours asks for every grid point at once.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, now_ms};
use globe_core::model::Wind;
use serde_json::Value;

pub const URL: &str = "https://api.open-meteo.com/v1/forecast";
pub const STEP: f64 = 15.0;
pub const LAT0: f64 = -75.0;
pub const LON0: f64 = -180.0;
pub const NLAT: usize = 11;
pub const NLON: usize = 24;

pub fn grid() -> Vec<(f64, f64)> {
    let mut v = Vec::with_capacity(NLAT * NLON);
    for i in 0..NLAT {
        for j in 0..NLON {
            v.push((LAT0 + i as f64 * STEP, LON0 + j as f64 * STEP));
        }
    }
    v
}

pub fn url() -> String {
    let g = grid();
    let lats: Vec<String> = g.iter().map(|p| format!("{:.0}", p.0)).collect();
    let lons: Vec<String> = g.iter().map(|p| format!("{:.0}", p.1)).collect();
    format!("{URL}?latitude={}&longitude={}&current=wind_speed_10m,wind_direction_10m&wind_speed_unit=ms", lats.join(","), lons.join(","))
}

/// East and north parts of a wind blowing from `from_deg` at `speed`.
pub fn uv(speed: f64, from_deg: f64) -> (f64, f64) {
    let r = from_deg.to_radians();
    (-speed * r.sin(), -speed * r.cos())
}

pub fn parse(v: &Value, at: f64) -> Option<Wind> {
    let list = v.as_array()?;
    if list.len() != NLAT * NLON {
        return None;
    }
    let mut w = Wind { at, lat0: LAT0, lon0: LON0, step: STEP, nlat: NLAT, nlon: NLON, ..Default::default() };
    for item in list {
        let c = item.get("current")?;
        let (sp, dir) = (f(c, "wind_speed_10m").unwrap_or(0.0), f(c, "wind_direction_10m").unwrap_or(0.0));
        let (u, vv) = uv(sp, dir);
        w.u.push(u as f32);
        w.v.push(vv as f32);
    }
    Some(w)
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let v = fx.json(&url()).await?;
    let w = parse(&v, now_ms()).ok_or("Open-Meteo didn't send the whole wind grid")?;
    Ok(Out { wind: Some(w), note: format!("{} grid points", NLAT * NLON), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_and_directions() {
        assert_eq!(grid().len(), 264);
        assert!(url().starts_with("https://api.open-meteo.com/") && url().contains("latitude=-75,-75"));
        // A north wind blows toward the south.
        let (u, v) = uv(10.0, 0.0);
        assert!(u.abs() < 1e-9 && (v + 10.0).abs() < 1e-9);
        let (u, _) = uv(5.0, 270.0);
        assert!((u - 5.0).abs() < 1e-9, "a west wind blows east");
        let one = serde_json::json!({"current":{"wind_speed_10m":3.0,"wind_direction_10m":90.0}});
        let all = Value::Array(vec![one; 264]);
        let w = parse(&all, 1.0).unwrap();
        assert_eq!(w.u.len(), 264);
        assert!((w.u[0] + 3.0).abs() < 1e-5);
        assert!(parse(&Value::Array(vec![]), 1.0).is_none());
    }
}
