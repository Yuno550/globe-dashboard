//! Map math for an orthographic (seen-from-space) globe.
//!
//! A point on Earth is a unit vector: x points to lon 90E, y to the North
//! Pole and z to lat 0, lon 0. The camera looks down -z after the view
//! matrix turns the chosen centre to face it.

pub const RAD: f64 = std::f64::consts::PI / 180.0;
pub const EARTH_KM: f64 = 6371.0;

pub type Vec3 = [f64; 3];
pub type Mat3 = [[f64; 3]; 3];

pub fn to_vec(lat: f64, lon: f64) -> Vec3 {
    let (la, lo) = (lat * RAD, lon * RAD);
    [la.cos() * lo.sin(), la.sin(), la.cos() * lo.cos()]
}

pub fn from_vec(v: Vec3) -> (f64, f64) {
    let lat = v[1].clamp(-1.0, 1.0).asin() / RAD;
    let lon = v[0].atan2(v[2]) / RAD;
    (lat, lon)
}

/// Turns the point (lat0, lon0) to face the camera at (0, 0, 1).
pub fn view_matrix(lat0: f64, lon0: f64) -> Mat3 {
    let (sl, cl) = (lon0 * RAD).sin_cos();
    let (sb, cb) = (lat0 * RAD).sin_cos();
    [[cl, 0.0, -sl], [-sb * sl, cb, -sb * cl], [cb * sl, sb, cb * cl]]
}

pub fn mul(m: &Mat3, v: Vec3) -> Vec3 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// The inverse turn (the matrix is a rotation, so its transpose undoes it).
pub fn mul_t(m: &Mat3, v: Vec3) -> Vec3 {
    [
        m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2],
        m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2],
        m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2],
    ]
}

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn wrap_lon(lon: f64) -> f64 {
    let mut l = (lon + 180.0) % 360.0;
    if l < 0.0 {
        l += 360.0;
    }
    l - 180.0
}

pub fn clamp_lat(lat: f64) -> f64 {
    lat.clamp(-85.0, 85.0)
}

/// Great-circle distance in km (haversine).
pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let dlat = (lat2 - lat1) * RAD;
    let dlon = (lon2 - lon1) * RAD;
    let a = (dlat / 2.0).sin().powi(2) + (lat1 * RAD).cos() * (lat2 * RAD).cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_KM * a.sqrt().min(1.0).asin()
}

/// Points along the shortest path between two places, ends included.
pub fn great_circle(a: (f64, f64), b: (f64, f64), steps: usize) -> Vec<(f64, f64)> {
    let (va, vb) = (to_vec(a.0, a.1), to_vec(b.0, b.1));
    let omega = dot(va, vb).clamp(-1.0, 1.0).acos();
    let steps = steps.max(1);
    if omega < 1e-9 {
        return vec![a; steps + 1];
    }
    let so = omega.sin();
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let (ka, kb) = (((1.0 - t) * omega).sin() / so, (t * omega).sin() / so);
            from_vec([ka * va[0] + kb * vb[0], ka * va[1] + kb * vb[1], ka * va[2] + kb * vb[2]])
        })
        .collect()
}

/// Evenly spread points over the sphere, as (lat, lon).
pub fn fibonacci_sphere(n: usize) -> Vec<(f64, f64)> {
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    (0..n)
        .map(|i| {
            let y = 1.0 - (i as f64 + 0.5) / n as f64 * 2.0;
            let lon = wrap_lon((i as f64 * golden) / RAD);
            (y.asin() / RAD, lon)
        })
        .collect()
}

fn days_since_j2000(unix_ms: f64) -> f64 {
    unix_ms / 86_400_000.0 + 2_440_587.5 - 2_451_545.0
}

/// Greenwich sidereal angle in radians: how far Earth has turned under the stars.
pub fn gmst_rad(unix_ms: f64) -> f64 {
    let d = days_since_j2000(unix_ms);
    ((280.460_618_37 + 360.985_647_366_29 * d) % 360.0) * RAD
}

/// Where the sun is straight overhead right now, as (lat, lon).
/// Good to about a tenth of a degree, plenty for drawing day and night.
pub fn subsolar_point(unix_ms: f64) -> (f64, f64) {
    let d = days_since_j2000(unix_ms);
    let g = (357.529 + 0.985_600_28 * d) * RAD;
    let q = 280.459 + 0.985_647_36 * d;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()) * RAD;
    let e = (23.439 - 0.000_000_36 * d) * RAD;
    let ra = (e.cos() * l.sin()).atan2(l.cos()) / RAD;
    let dec = (e.sin() * l.sin()).asin() / RAD;
    (dec, wrap_lon(ra - gmst_rad(unix_ms) / RAD))
}

pub fn format_lat_lon(lat: f64, lon: f64) -> String {
    format!("{:.2}°{} {:.2}°{}", lat.abs(), if lat >= 0.0 { 'N' } else { 'S' }, lon.abs(), if lon >= 0.0 { 'E' } else { 'W' })
}

/// Starting compass bearing from the first place to the second, 0 to 360 degrees.
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2, dl) = (lat1 * RAD, lat2 * RAD, (lon2 - lon1) * RAD);
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x) / RAD).rem_euclid(360.0)
}

/// The eight compass points spelled out, so they still read right in lower case.
pub fn compass_word(deg: f64) -> &'static str {
    const W: [&str; 8] = ["NORTH", "NORTHEAST", "EAST", "SOUTHEAST", "SOUTH", "SOUTHWEST", "WEST", "NORTHWEST"];
    W[((deg.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// N, NE, E and so on for a bearing.
pub fn compass(deg: f64) -> &'static str {
    const W: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    W[((deg.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// A whole number with thousands commas: 12345 -> "12,345".
pub fn commas(n: f64) -> String {
    let n = n.round().max(0.0) as u64;
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// What the measuring tool says about two places, e.g.
/// "5,570 KM (3,461 MI) · HEADING 51° NORTHEAST".
pub fn measure_text(a: (f64, f64), b: (f64, f64)) -> String {
    let km = distance_km(a.0, a.1, b.0, b.1);
    let deg = bearing_deg(a.0, a.1, b.0, b.1);
    let d = if km < 10.0 {
        format!("{km:.1} KM ({:.1} MI)", km * 0.621_371)
    } else {
        format!("{} KM ({} MI)", commas(km), commas(km * 0.621_371))
    };
    format!("{d} · HEADING {}° {}", deg.round() as i64 % 360, compass_word(deg))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn measures_new_york_to_london() {
        let (ny, ldn) = ((40.71, -74.01), (51.51, -0.13));
        assert!(close(distance_km(ny.0, ny.1, ldn.0, ldn.1), 5570.0, 10.0));
        assert!(close(bearing_deg(ny.0, ny.1, ldn.0, ldn.1), 51.0, 1.0));
        assert_eq!(compass(51.0), "NE");
        assert_eq!(compass(359.0), "N");
        assert_eq!(compass(-90.0), "W");
        assert_eq!(compass_word(94.0), "EAST");
        assert_eq!(commas(1234567.4), "1,234,567");
        assert_eq!(commas(999.0), "999");
        let t = measure_text(ny, ldn);
        assert!(t.starts_with("5,5") && t.contains(" KM (3,4") && t.ends_with("° NORTHEAST"), "{t}");
        assert!(measure_text((0.0, 0.0), (0.0, 0.05)).contains("5.6 KM"));
    }

    #[test]
    fn vectors_round_trip() {
        for &(lat, lon) in &[(0.0, 0.0), (40.68, -73.84), (-33.9, 151.2), (89.0, 179.0)] {
            let (la, lo) = from_vec(to_vec(lat, lon));
            assert!(close(la, lat, 1e-9) && close(lo, lon, 1e-9), "{lat},{lon} -> {la},{lo}");
        }
    }

    #[test]
    fn view_centre_faces_camera() {
        let m = view_matrix(40.68, -73.84);
        let v = mul(&m, to_vec(40.68, -73.84));
        assert!(close(v[0], 0.0, 1e-9) && close(v[1], 0.0, 1e-9) && close(v[2], 1.0, 1e-9));
        let back = from_vec(mul_t(&m, [0.0, 0.0, 1.0]));
        assert!(close(back.0, 40.68, 1e-9) && close(back.1, -73.84, 1e-9));
        // North stays up: a point a bit north of the centre is above it on screen.
        let up = mul(&m, to_vec(45.0, -73.84));
        assert!(up[1] > 0.0);
    }

    #[test]
    fn distance_new_york_to_london() {
        let km = distance_km(40.71, -74.01, 51.51, -0.13);
        assert!(close(km, 5570.0, 30.0), "{km}");
    }

    #[test]
    fn great_circle_ends_match() {
        let pts = great_circle((40.71, -74.01), (35.68, 139.69), 32);
        assert_eq!(pts.len(), 33);
        assert!(close(pts[0].0, 40.71, 1e-6) && close(pts[32].1, 139.69, 1e-6));
        // The path from New York to Tokyo goes far north.
        assert!(pts.iter().any(|p| p.0 > 60.0));
    }

    #[test]
    fn sun_is_south_in_december() {
        // 2026-12-21 17:00 UTC: near the solstice, sun over the Tropic of Capricorn,
        // and late morning in the Americas.
        let ms = 1_797_872_400_000.0;
        let (lat, lon) = subsolar_point(ms);
        assert!(close(lat, -23.44, 0.3), "lat {lat}");
        assert!(lon < -60.0 && lon > -100.0, "lon {lon}");
    }

    #[test]
    fn fibonacci_is_spread() {
        let pts = fibonacci_sphere(1000);
        assert_eq!(pts.len(), 1000);
        let north = pts.iter().filter(|p| p.0 > 0.0).count();
        assert!((480..=520).contains(&north));
    }

    #[test]
    fn wraps_longitude() {
        assert!(close(wrap_lon(190.0), -170.0, 1e-9));
        assert!(close(wrap_lon(-190.0), 170.0, 1e-9));
        assert_eq!(format_lat_lon(40.7128, -74.0), "40.71°N 74.00°W");
    }
}
