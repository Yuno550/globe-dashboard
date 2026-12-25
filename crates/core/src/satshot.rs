//! A recent Sentinel-2 satellite photo of one area: what the server tells the page about it.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// The terms of the data, as the European Commission states them.
pub const LICENSE_URL: &str = "https://sentinel.esa.int/documents/247904/690755/Sentinel_Data_Legal_Notice";
/// Smallest and largest half width of the area, in km. Smaller would only magnify the
/// satellite's 10 m pixels; a larger one spills over the 110 km scenes.
pub const HALF_KM: (f64, f64) = (5.0, 40.0);

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct SatShot {
    /// The picture is /sentinel/<pic>.
    pub pic: String,
    /// The scene's own name in the catalogue.
    pub scene: String,
    /// When the satellite took it (ms since 1970).
    pub t: f64,
    /// Percent of the whole scene under cloud.
    pub cloud: f64,
    /// West, south, east, north in degrees. The picture is in Web Mercator between them.
    pub bounds: [f64; 4],
    /// Metres on the ground for one pixel.
    pub m_px: f64,
    /// How much of the area the scene covers, 0 to 1.
    pub covered: f64,
}

/// The notice the terms ask for on data that was changed (here cut out and re-projected),
/// with the year the picture was taken.
pub fn credit(year: &str) -> String {
    format!("Contains modified Copernicus Sentinel data {year}")
}

/// A place in Web Mercator, both from 0 to 1, y down.
pub fn mercator(lat: f64, lon: f64) -> (f64, f64) {
    let r = lat.clamp(-85.05, 85.05).to_radians();
    ((lon + 180.0) / 360.0, (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0)
}

/// The place back from Web Mercator: latitude, longitude.
pub fn from_mercator(x: f64, y: f64) -> (f64, f64) {
    ((std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees(), x * 360.0 - 180.0)
}

/// Where a picture of `bounds` lands on a map tile, as x, y, width and height in tile
/// widths; None when they don't touch.
pub fn on_tile(bounds: [f64; 4], z: u32, x: u32, y: u32) -> Option<[f64; 4]> {
    let n = 2f64.powi(z as i32);
    let ((l, b), (r, t)) = (mercator(bounds[1], bounds[0]), mercator(bounds[3], bounds[2]));
    let at = [l * n - x as f64, t * n - y as f64, (r - l) * n, (b - t) * n];
    (at[0] < 1.0 && at[1] < 1.0 && at[0] + at[2] > 0.0 && at[1] + at[3] > 0.0).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_there_and_back() {
        for (lat, lon) in [(38.72, -9.14), (-33.9, 151.2), (69.6, 18.9)] {
            let (x, y) = mercator(lat, lon);
            let (a, b) = from_mercator(x, y);
            assert!((a - lat).abs() < 1e-9 && (b - lon).abs() < 1e-9);
        }
        assert!(mercator(10.0, 0.0).1 < mercator(-10.0, 0.0).1, "north is up");
    }

    #[test]
    fn lands_on_the_right_tiles() {
        // The north-west quarter of the world fills tile 1/0/0 and only touches 0/0/0.
        let b = [-180.0, 0.0, 0.0, from_mercator(0.0, 0.0).0];
        let at = on_tile(b, 1, 0, 0).unwrap();
        assert!(at[0].abs() < 1e-9 && at[1].abs() < 1e-4 && (at[2] - 1.0).abs() < 1e-9 && (at[3] - 1.0).abs() < 1e-4, "{at:?}");
        assert_eq!(on_tile(b, 1, 1, 1), None);
        let whole = on_tile(b, 0, 0, 0).unwrap();
        assert!((whole[2] - 0.5).abs() < 1e-9, "{whole:?}");
        // A 10 km square over Lisbon is far smaller than a zoom 5 tile and larger than a zoom 14 one.
        let lisbon = [-9.20, 38.67, -9.08, 38.77];
        assert!(on_tile(lisbon, 5, 15, 12).unwrap()[2] < 0.02);
        assert!(on_tile(lisbon, 14, 7776, 6277).unwrap()[2] > 5.0);
        assert_eq!(on_tile(lisbon, 14, 0, 0), None);
    }

    #[test]
    fn credit_names_the_year() {
        assert_eq!(credit("2026"), "Contains modified Copernicus Sentinel data 2026");
    }
}
