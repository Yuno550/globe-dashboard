//! An estimate of where satellite navigation (GPS and the like) is being
//! disturbed, from what aircraft themselves report.
//!
//! ADS-B aircraft send a navigation accuracy figure with their position (NACp).
//! When many aircraft in one area report poor accuracy at the same moment,
//! interference is a likely reason, though not the only one: old equipment,
//! an inertial backup or a fault look the same. So this counts aircraft per
//! map cell and needs several of them before it says anything. The formula and
//! the 2% and 10% steps are the ones gpsjam.org explains in its FAQ; the cells
//! here hold one moment's aircraft, not a whole day's.
//!
//! It counts aircraft, never people, and keeps no history.

use crate::geo::{distance_km, wrap_lon, RAD};
use crate::model::Plane;
use std::collections::BTreeMap;

/// NACp below this is degraded. 8 means "better than 0.05 nautical miles", the
/// accuracy US rules ask of ADS-B aircraft (14 CFR 91.227(c)(1)(i)).
pub const GOOD_NAC_P: u8 = 8;
/// A cell with fewer reporting aircraft than this is left out: too few to say.
pub const MIN_PLANES: u32 = 5;
/// Cell height in degrees; cells are made about as wide as they are high.
pub const CELL_DEG: f64 = 3.0;
/// Shares above these are "some" and "high".
pub const SOME: f64 = 0.02;
pub const HIGH: f64 = 0.10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Enough aircraft, and their navigation looks fine.
    Fine,
    Some,
    High,
}

/// One map cell with enough reporting aircraft in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Row from the South Pole and column from 180 W.
    pub row: u32,
    pub col: u32,
    /// Aircraft that reported an accuracy, and how many of them a degraded one.
    pub planes: u32,
    pub low: u32,
}

/// The accuracy to count for an aircraft, from the feed's own words. Only a figure the
/// aircraft sent itself counts. That includes planes placed by MLAT (timing on the ground):
/// one that lost GPS often falls back to it while still sending its poor accuracy. TIS-B
/// targets send nothing themselves. ADS-B version 0 has no accuracy message, so any figure
/// with it is the receiver's guess from the position type, and old transponders would
/// read as interference wherever many of them fly.
pub fn nac_p(source_type: &str, version: Option<f64>, nac_p: Option<f64>) -> Option<u8> {
    let own = ["adsb", "adsr", "mlat"].iter().any(|t| source_type.starts_with(t)) && version.is_some_and(|v| v >= 1.0);
    nac_p.filter(|v| own && (0.0..=11.0).contains(v)).map(|v| v as u8)
}

fn cols(row: u32) -> u32 {
    let mid = -90.0 + (f64::from(row) + 0.5) * CELL_DEG;
    ((360.0 / CELL_DEG) * (mid * RAD).cos()).round().max(1.0) as u32
}

/// The cell (row, column) a place is in.
pub fn cell_of(lat: f64, lon: f64) -> (u32, u32) {
    let rows = (180.0 / CELL_DEG) as u32;
    let row = (((lat + 90.0) / CELL_DEG).max(0.0) as u32).min(rows - 1);
    let n = cols(row);
    let col = (((wrap_lon(lon) + 180.0) / 360.0 * f64::from(n)) as u32).min(n - 1);
    (row, col)
}

impl Cell {
    /// Share of aircraft with degraded accuracy, 0 to 1. One aircraft is taken off
    /// the count, so a single plane with poor equipment never marks a cell.
    pub fn share(&self) -> f64 {
        f64::from(self.low.saturating_sub(1)) / f64::from(self.planes.max(1))
    }

    pub fn level(&self) -> Level {
        match self.share() {
            s if s > HIGH => Level::High,
            s if s > SOME => Level::Some,
            _ => Level::Fine,
        }
    }

    pub fn key(&self) -> String {
        format!("{}-{}", self.row, self.col)
    }

    /// South, west, north and east edges in degrees.
    pub fn bounds(&self) -> [f64; 4] {
        let s = -90.0 + f64::from(self.row) * CELL_DEG;
        let w = 360.0 / f64::from(cols(self.row));
        let west = -180.0 + f64::from(self.col) * w;
        [s, west, s + CELL_DEG, west + w]
    }

    pub fn center(&self) -> (f64, f64) {
        let [s, w, n, e] = self.bounds();
        ((s + n) / 2.0, (w + e) / 2.0)
    }

    /// The outline, `steps` points a side so its edges follow the globe's curve.
    pub fn ring(&self, steps: usize) -> Vec<(f64, f64)> {
        let [s, w, n, e] = self.bounds();
        let k = steps.max(1);
        let at = |a: f64, b: f64, i: usize| a + (b - a) * i as f64 / k as f64;
        let mut v = Vec::with_capacity(k * 4);
        v.extend((0..k).map(|i| (s, at(w, e, i))));
        v.extend((0..k).map(|i| (at(s, n, i), e)));
        v.extend((0..k).map(|i| (n, at(e, w, i))));
        v.extend((0..k).map(|i| (at(n, s, i), w)));
        v
    }

    /// Kilometres across, for the card.
    pub fn size_km(&self) -> f64 {
        let [s, w, n, _] = self.bounds();
        distance_km(s, w, n, w)
    }
}

/// Every cell with enough reporting aircraft. Planes on which the feed gave no
/// accuracy are not counted at all.
pub fn cells(planes: &[Plane]) -> Vec<Cell> {
    let mut m: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
    for p in planes {
        if let Some(nac) = p.nac_p {
            let c = m.entry(cell_of(p.lat, p.lon)).or_default();
            c.0 += 1;
            c.1 += u32::from(nac < GOOD_NAC_P);
        }
    }
    m.into_iter().filter(|(_, (n, _))| *n >= MIN_PLANES).map(|((row, col), (planes, low))| Cell { row, col, planes, low }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planes(at: (f64, f64), nacs: &[Option<u8>]) -> Vec<Plane> {
        nacs.iter().map(|n| Plane { lat: at.0, lon: at.1, nac_p: *n, ..Default::default() }).collect()
    }

    #[test]
    fn counts_only_what_aircraft_sent_themselves() {
        let v2 = Some(2.0);
        assert_eq!(nac_p("adsb_icao", v2, Some(10.0)), Some(10));
        assert_eq!(nac_p("adsr_icao", Some(1.0), Some(8.0)), Some(8));
        assert_eq!(nac_p("adsb_icao", v2, Some(0.0)), Some(0), "0 is a real answer: accuracy unknown or very poor");
        assert_eq!(nac_p("mlat", v2, Some(0.0)), Some(0), "placed from the ground, but its own accuracy figure");
        assert_eq!(nac_p("mlat", None, Some(0.0)), None, "a plane that sends no ADS-B at all");
        assert_eq!(nac_p("tisb_other", v2, Some(0.0)), None);
        assert_eq!(nac_p("adsb_icao", v2, None), None);
        assert_eq!(nac_p("adsb_icao", v2, Some(99.0)), None);
        assert_eq!(nac_p("adsb_icao", Some(0.0), Some(6.0)), None, "version 0 sends no accuracy");
        assert_eq!(nac_p("adsb_icao", None, Some(6.0)), None);
    }

    #[test]
    fn too_few_planes_say_nothing() {
        assert!(cells(&planes((40.0, 30.0), &[Some(0); 4])).is_empty());
        // Planes with no accuracy don't fill a cell up.
        let mut v = planes((40.0, 30.0), &[Some(0); 4]);
        v.extend(planes((40.0, 30.0), &[None; 20]));
        assert!(cells(&v).is_empty());
        assert_eq!(cells(&planes((40.0, 30.0), &[Some(0); 5])).len(), 1);
    }

    #[test]
    fn one_poor_plane_is_not_interference() {
        let mut nacs = vec![Some(9); 9];
        nacs.push(Some(0));
        let c = &cells(&planes((51.0, 0.5), &nacs))[0];
        assert_eq!((c.planes, c.low, c.level()), (10, 1, Level::Fine));
        assert_eq!(c.share(), 0.0);
        nacs.push(Some(7));
        let c = &cells(&planes((51.0, 0.5), &nacs))[0];
        assert_eq!((c.planes, c.low, c.level()), (11, 2, Level::Some));
        nacs.extend([Some(0), Some(3)]);
        let c = &cells(&planes((51.0, 0.5), &nacs))[0];
        assert_eq!(c.level(), Level::High);
        assert!((c.share() - 3.0 / 13.0).abs() < 1e-9);
    }

    #[test]
    fn cells_cover_the_globe_and_hold_their_own_places() {
        for (lat, lon) in [(0.0, 0.0), (89.9, 10.0), (-90.0, -180.0), (90.0, 180.0), (59.4, 24.8), (-33.9, 179.99), (25.2, -540.0)] {
            let (row, col) = cell_of(lat, lon);
            let c = Cell { row, col, planes: 5, low: 0 };
            let [s, w, n, e] = c.bounds();
            let l = wrap_lon(lon);
            assert!(lat >= s - 1e-9 && lat <= n + 1e-9 && l >= w - 1e-9 && l <= e + 1e-9, "{lat} {lon} in {:?}", c.bounds());
            let (la, lo) = c.center();
            assert_eq!(cell_of(la, lo), (row, col));
            assert_eq!(c.ring(4).len(), 16);
        }
        // About as wide as high away from the poles.
        let (row, col) = cell_of(60.5, 25.0);
        let c = Cell { row, col, planes: 5, low: 0 };
        let [s, w, _, e] = c.bounds();
        let wide = distance_km(s + 1.5, w, s + 1.5, e);
        assert!((wide / c.size_km() - 1.0).abs() < 0.1, "{wide} km by {} km", c.size_km());
    }
}
