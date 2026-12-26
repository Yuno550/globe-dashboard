//! Where moving things are right now: satellites between their track points,
//! planes pushed forward from their last report.

use globe_core::geo::{dot, from_vec, to_vec, RAD};

/// Position on a [time ms, lat, lon] track at `t`, if `t` is inside it.
pub fn along_track(track: &[[f64; 3]], t: f64) -> Option<(f64, f64)> {
    if track.len() < 2 || t < track[0][0] || t > track[track.len() - 1][0] {
        return None;
    }
    let i = track.partition_point(|p| p[0] <= t).clamp(1, track.len() - 1);
    let (a, b) = (track[i - 1], track[i]);
    let k = if b[0] > a[0] { (t - a[0]) / (b[0] - a[0]) } else { 0.0 };
    let (va, vb) = (to_vec(a[1], a[2]), to_vec(b[1], b[2]));
    let v = [va[0] + (vb[0] - va[0]) * k, va[1] + (vb[1] - va[1]) * k, va[2] + (vb[2] - va[2]) * k];
    // Halfway, the straight line runs under the ground: back up, or the latitude comes out too low.
    let r = dot(v, v).sqrt().max(1e-9);
    Some(from_vec(v.map(|x| x / r)))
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

/// The point `km` away from (lat, lon) on compass bearing `brg_deg`.
pub fn destination(lat: f64, lon: f64, brg_deg: f64, km: f64) -> (f64, f64) {
    let d = km / globe_core::geo::EARTH_KM;
    let (la, lo, h) = (lat * RAD, lon * RAD, brg_deg * RAD);
    let la2 = (la.sin() * d.cos() + la.cos() * d.sin() * h.cos()).clamp(-1.0, 1.0).asin();
    let lo2 = lo + (h.sin() * d.sin() * la.cos()).atan2(d.cos() - la.sin() * la2.sin());
    (la2 / RAD, globe_core::geo::wrap_lon(lo2 / RAD))
}

/// A ring `km` around a point, as points on the globe.
pub fn ring(lat: f64, lon: f64, km: f64, steps: usize) -> Vec<(f64, f64)> {
    (0..=steps).map(|i| destination(lat, lon, i as f64 * 360.0 / steps as f64, km)).collect()
}

/// Part way from a to b, going the short way round the date line.
pub fn mix(a: (f64, f64), b: (f64, f64), k: f64) -> (f64, f64) {
    let mut dl = b.1 - a.1;
    if dl > 180.0 {
        dl -= 360.0;
    } else if dl < -180.0 {
        dl += 360.0;
    }
    (a.0 + (b.0 - a.0) * k, globe_core::geo::wrap_lon(a.1 + dl * k))
}

/// Smooth start and stop, 0..1 in, 0..1 out.
pub fn smooth(k: f64) -> f64 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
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
        // Two minutes of the ISS (8 degrees) at the top of its orbit: halfway is as far north as it gets.
        let tr = [[0.0, 51.46, 80.0], [120_000.0, 51.46, 92.4]];
        let (lat, lon) = along_track(&tr, 60_000.0).unwrap();
        assert!((lat - 51.62).abs() < 0.01 && (lon - 86.2).abs() < 1e-6, "{lat} {lon}");
        // 250 m/s east for 10 minutes on the equator is about 1.35 degrees.
        let (la, lo) = dead_reckon(0.0, 0.0, 90.0, 250.0, 600.0);
        assert!(la.abs() < 1e-6 && (lo - 1.349).abs() < 0.01);
        assert_eq!(dead_reckon(10.0, 10.0, 90.0, 0.0, 600.0), (10.0, 10.0));
    }

    #[test]
    fn rings_and_mixing() {
        let (la, lo) = destination(0.0, 0.0, 0.0, 111.195);
        assert!((la - 1.0).abs() < 1e-3 && lo.abs() < 1e-9);
        let r = ring(40.0, -74.0, 250.0, 36);
        assert_eq!(r.len(), 37);
        for (a, b) in &r {
            let d = globe_core::geo::distance_km(40.0, -74.0, *a, *b);
            assert!((d - 250.0).abs() < 0.5, "{d}");
        }
        let (_, lon) = mix((0.0, 179.0), (0.0, -179.0), 0.5);
        assert!((lon.abs() - 180.0).abs() < 1e-9);
        assert_eq!(smooth(-1.0), 0.0);
        assert_eq!(smooth(2.0), 1.0);
    }
}
