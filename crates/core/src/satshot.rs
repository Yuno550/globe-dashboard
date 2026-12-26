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
    /// Other days with a clear scene of the whole area, newest first ("2026-12-14"). They came
    /// with the same answer, so listing them asked nothing more.
    pub days: Vec<String>,
}

/// The first day there can be a photo of: Sentinel-2A was launched on June 23, 2015, and the
/// archive starts with its first pictures.
pub const FIRST_DAY: &str = "2015-06-27";

/// "2026-12-24" as days since 1970, when it is a real day no earlier than the archive.
pub fn day_number(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (s[..4].parse::<i64>().ok()?, s[5..7].parse::<i64>().ok()?, s[8..].parse::<i64>().ok()?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let long = match m {
        2 => 28 + leap as i64,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=long).contains(&d) || s < FIRST_DAY {
        return None;
    }
    // Years that start in March, so a leap day comes last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468)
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
    fn days_are_checked_and_numbered() {
        assert_eq!(day_number("2026-12-24"), Some(20_811));
        assert_eq!(day_number("2024-03-01").unwrap() - day_number("2024-02-29").unwrap(), 1);
        assert_eq!(day_number("2025-01-01").unwrap() - day_number("2024-01-01").unwrap(), 366);
        assert_eq!(day_number(FIRST_DAY), Some(16_613));
        for bad in
            ["2015-06-26", "2025-02-29", "2026-13-01", "2026-00-10", "2026-04-31", "2026-1-1", "", "2026-12-24T", "20é6-1-01", "+026-12-24"]
        {
            assert_eq!(day_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn credit_names_the_year() {
        assert_eq!(credit("2026"), "Contains modified Copernicus Sentinel data 2026");
    }
}
