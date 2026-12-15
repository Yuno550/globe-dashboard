//! Where moving things are right now: satellites between their track points,
//! planes pushed forward from their last report.

use globe_core::geo::{from_vec, to_vec, RAD};

/// Position on a [time ms, lat, lon] track at `t`, if `t` is inside it.
pub fn along_track(track: &[[f64; 3]], t: f64) -> Option<(f64, f64)> {
    if track.len() < 2 || t < track[0][0] || t > track[track.len() - 1][0] {
        return None;
    }
    let i = track.partition_point(|p| p[0] <= t).clamp(1, track.len() - 1);
    let (a, b) = (track[i - 1], track[i]);
    let k = if b[0] > a[0] { (t - a[0]) / (b[0] - a[0]) } else { 0.0 };
    let (va, vb) = (to_vec(a[1], a[2]), to_vec(b[1], b[2]));
    Some(from_vec([va[0] + (vb[0] - va[0]) * k, va[1] + (vb[1] - va[1]) * k, va[2] + (vb[2] - va[2]) * k]))
}

/// A plane moved forward along its heading, for at most 20 minutes.
pub fn dead_reckon(lat: f64, lon: f64, hdg_deg: f64, speed_ms: f64, secs: f64) -> (f64, f64) {
    let secs = secs.clamp(0.0, 1200.0);
    if speed_ms.is_nan() || speed_ms <= 0.0 || secs == 0.0 {
        return (lat, lon);
    }
    let d = speed_ms * secs / 6_371_000.0;
    let (la, lo, h) = (lat * RAD, lon * RAD, hdg_deg * RAD);
    let la2 = (la.sin() * d.cos() + la.cos() * d.sin() * h.cos()).asin();
    let lo2 = lo + (h.sin() * d.sin() * la.cos()).atan2(d.cos() - la.sin() * la2.sin());
    (la2 / RAD, globe_core::geo::wrap_lon(lo2 / RAD))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_and_planes() {
        let tr = [[0.0, 0.0, 170.0], [60_000.0, 0.0, -170.0]];
        let (lat, lon) = along_track(&tr, 30_000.0).unwrap();
        assert!(lat.abs() < 1e-6 && (lon.abs() - 180.0).abs() < 1e-6, "crosses the date line the short way: {lon}");
        assert!(along_track(&tr, 90_000.0).is_none());
        // 250 m/s east for 10 minutes on the equator is about 1.35 degrees.
        let (la, lo) = dead_reckon(0.0, 0.0, 90.0, 250.0, 600.0);
        assert!(la.abs() < 1e-6 && (lo - 1.349).abs() < 0.01);
        assert_eq!(dead_reckon(10.0, 10.0, 90.0, 0.0, 600.0), (10.0, 10.0));
    }
}
