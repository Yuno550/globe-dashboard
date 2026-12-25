//! The close-up 3D camera: a real perspective camera above a point on the
//! Earth, for cities, terrain, and the chase and cockpit views. Everything is
//! worked out in metres in a local east-north-up frame around the target, so
//! 32-bit numbers on the GPU stay precise.

use globe_core::geo::{dot, from_vec, to_vec, Vec3, RAD};

pub const EARTH_M: f64 = 6_371_000.0;
/// 4x4 matrices are column-major, as WebGL wants them.
pub type M4 = [f64; 16];

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: Vec3, k: f64) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt().max(1e-12);
    scale(a, 1.0 / l)
}

/// East, north and up at a place, in the globe's own axes.
pub fn basis(lat: f64, lon: f64) -> (Vec3, Vec3, Vec3) {
    let (sla, cla) = (lat * RAD).sin_cos();
    let (slo, clo) = (lon * RAD).sin_cos();
    ([clo, 0.0, -slo], [-sla * slo, cla, -sla * clo], to_vec(lat, lon))
}

/// A point at a height above sea level, in metres from the Earth's centre.
pub fn ecef(lat: f64, lon: f64, h: f64) -> Vec3 {
    scale(to_vec(lat, lon), EARTH_M + h)
}

pub fn m4_mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

pub fn m4_apply(m: &M4, p: Vec3) -> [f64; 4] {
    let mut o = [0.0; 4];
    for (r, cell) in o.iter_mut().enumerate() {
        *cell = m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r];
    }
    o
}

pub fn to_f32(m: &M4) -> [f32; 16] {
    let mut o = [0.0f32; 16];
    for (a, b) in o.iter_mut().zip(m.iter()) {
        *a = *b as f32;
    }
    o
}

/// A local frame: an origin on the Earth and its east, north, up axes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub o: Vec3,
    pub e: Vec3,
    pub n: Vec3,
    pub u: Vec3,
}

impl Frame {
    pub fn at(lat: f64, lon: f64) -> Frame {
        let (e, n, u) = basis(lat, lon);
        Frame { o: ecef(lat, lon, 0.0), e, n, u }
    }
    /// An Earth point into this frame's metres.
    pub fn local(&self, p: Vec3) -> Vec3 {
        let r = sub(p, self.o);
        [dot(r, self.e), dot(r, self.n), dot(r, self.u)]
    }
    pub fn world(&self, l: Vec3) -> Vec3 {
        add(self.o, add(scale(self.e, l[0]), add(scale(self.n, l[1]), scale(self.u, l[2]))))
    }
    /// The matrix that takes points in `self` into `to`.
    pub fn to(&self, to: &Frame) -> M4 {
        let cols = [self.e, self.n, self.u];
        let mut m = [0.0; 16];
        for (c, col) in cols.iter().enumerate() {
            m[c * 4] = dot(*col, to.e);
            m[c * 4 + 1] = dot(*col, to.n);
            m[c * 4 + 2] = dot(*col, to.u);
        }
        let t = to.local(self.o);
        m[12] = t[0];
        m[13] = t[1];
        m[14] = t[2];
        m[15] = 1.0;
        m
    }
}

#[derive(Clone, Debug)]
pub struct Cam3 {
    /// What the camera looks at, and how high it is (metres above sea level).
    pub lat: f64,
    pub lon: f64,
    pub alt: f64,
    /// Height of the ground around the target (metres above sea level); 0 up in the air.
    pub ground: f64,
    /// Camera distance from the target, metres.
    pub dist: f64,
    pub hdg: f64,
    /// 0 looks straight down, 90 looks level at the horizon.
    pub tilt: f64,
    pub fov: f64,
    pub w: f64,
    pub h: f64,
    pub frame: Frame,
    /// Camera position in the frame.
    pub eye: Vec3,
    pub view: M4,
    pub proj: M4,
    pub vp: M4,
    pub near: f64,
    pub far: f64,
}

pub const MIN_DIST: f64 = 120.0;
pub const MAX_DIST: f64 = 320_000.0;
pub const MAX_TILT3: f64 = 88.0;

impl Cam3 {
    pub fn new(lat: f64, lon: f64, dist: f64, hdg: f64, tilt: f64, w: f64, h: f64) -> Cam3 {
        let mut c = Cam3 {
            lat,
            lon,
            alt: 0.0,
            ground: 0.0,
            dist,
            hdg,
            tilt,
            fov: 50.0,
            w,
            h,
            frame: Frame::default(),
            eye: [0.0; 3],
            view: [0.0; 16],
            proj: [0.0; 16],
            vp: [0.0; 16],
            near: 1.0,
            far: 1e6,
        };
        c.update();
        c
    }

    pub fn update(&mut self) {
        self.lat = self.lat.clamp(-85.0, 85.0);
        self.lon = globe_core::geo::wrap_lon(self.lon);
        self.tilt = self.tilt.clamp(0.0, MAX_TILT3);
        self.hdg = self.hdg.rem_euclid(360.0);
        self.frame = Frame::at(self.lat, self.lon);
        let (sh, ch) = (self.hdg * RAD).sin_cos();
        let (st, ct) = (self.tilt * RAD).sin_cos();
        let fwd_h = [sh, ch, 0.0];
        let target = [0.0, 0.0, self.alt];
        self.eye = [-sh * self.dist * st, -ch * self.dist * st, self.alt + self.dist * ct];
        let f = norm(sub(target, self.eye));
        let up = add(scale(fwd_h, ct), [0.0, 0.0, st]);
        let r = norm(cross(f, up));
        let u = cross(r, f);
        let e = self.eye;
        self.view = [r[0], u[0], -f[0], 0.0, r[1], u[1], -f[1], 0.0, r[2], u[2], -f[2], 0.0, -dot(r, e), -dot(u, e), dot(f, e), 1.0];
        // How high the eye is decides how far the horizon is.
        let eye_h = self.eye[2].max(2.0);
        // What the eye may be close to is the ground, however high that is.
        let over = (self.eye[2] - self.ground).max(2.0);
        self.near = (over * 0.02).clamp(0.5, 2_000.0).min(self.dist * 0.5);
        self.far = ((2.0 * EARTH_M * eye_h).sqrt() + 250_000.0).max(self.dist * 3.0);
        let aspect = (self.w / self.h.max(1.0)).max(0.1);
        let fy = 1.0 / (self.fov * RAD / 2.0).tan();
        let (n, fa) = (self.near, self.far);
        self.proj =
            [fy / aspect, 0.0, 0.0, 0.0, 0.0, fy, 0.0, 0.0, 0.0, 0.0, (fa + n) / (n - fa), -1.0, 0.0, 0.0, 2.0 * fa * n / (n - fa), 0.0];
        self.vp = m4_mul(&self.proj, &self.view);
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        self.w = w;
        self.h = h;
        self.update();
    }

    /// The eye as an Earth point.
    pub fn eye_world(&self) -> Vec3 {
        self.frame.world(self.eye)
    }

    /// Screen x, y, and 1 when in view (-1 when behind the camera or over the horizon).
    pub fn project_world(&self, p: Vec3) -> (f64, f64, f64) {
        let eye = self.eye_world();
        // Over the horizon: the point faces away from the eye.
        let up = norm(p);
        if dot(sub(eye, p), up) < -1.0 {
            return (0.0, 0.0, -1.0);
        }
        let c = m4_apply(&self.vp, self.frame.local(p));
        if c[3] <= 1e-6 {
            return (0.0, 0.0, -1.0);
        }
        let (x, y) = (c[0] / c[3], c[1] / c[3]);
        ((x + 1.0) * 0.5 * self.w, (1.0 - y) * 0.5 * self.h, 1.0)
    }

    /// A unit globe vector on the ground (as high as it is at the target), as the 2D overlay uses.
    pub fn project(&self, v: Vec3) -> (f64, f64, f64) {
        self.project_world(scale(v, EARTH_M + self.ground))
    }

    /// Where a screen point meets the ground (as high as it is at the target), if it does.
    pub fn unproject(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let ndc = [x / self.w * 2.0 - 1.0, 1.0 - y / self.h * 2.0];
        let fy = (self.fov * RAD / 2.0).tan();
        let aspect = self.w / self.h.max(1.0);
        let dir_cam = [ndc[0] * fy * aspect, ndc[1] * fy, -1.0];
        // Camera axes in the frame are the rows of the view matrix.
        let r = [self.view[0], self.view[4], self.view[8]];
        let u = [self.view[1], self.view[5], self.view[9]];
        let b = [self.view[2], self.view[6], self.view[10]];
        let d_local = norm(add(add(scale(r, dir_cam[0]), scale(u, dir_cam[1])), scale(b, dir_cam[2])));
        let f = &self.frame;
        let d = norm(add(add(scale(f.e, d_local[0]), scale(f.n, d_local[1])), scale(f.u, d_local[2])));
        let o = self.eye_world();
        // Ray against the sphere.
        let bq = dot(o, d);
        let cq = dot(o, o) - (EARTH_M + self.ground).powi(2);
        let disc = bq * bq - cq;
        if disc < 0.0 {
            return None;
        }
        let t = -bq - disc.sqrt();
        if t <= 0.0 {
            return None;
        }
        Some(from_vec(norm(add(o, scale(d, t)))))
    }

    /// Metres across one screen pixel at the target.
    pub fn m_per_px(&self) -> f64 {
        2.0 * self.dist * (self.fov * RAD / 2.0).tan() / self.h.max(1.0)
    }

    /// Moves the target for a drag of (dx, dy) pixels, allowing for heading.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let k = self.m_per_px() / (self.tilt * RAD).cos().max(0.35);
        let (sh, ch) = (self.hdg * RAD).sin_cos();
        let right = -dx * k;
        let fwd = dy * k;
        let east = right * ch + fwd * sh;
        let north = -right * sh + fwd * ch;
        self.lat += north / EARTH_M / RAD;
        self.lon += east / (EARTH_M * (self.lat * RAD).cos().max(0.05)) / RAD;
        self.update();
    }

    /// Height of the eye above sea level, metres.
    pub fn eye_height(&self) -> f64 {
        dot(self.eye_world(), self.eye_world()).sqrt() - EARTH_M
    }
}

/// Web Mercator tile maths.
pub fn tile_of(lat: f64, lon: f64, z: u32) -> (u32, u32) {
    let n = (1u64 << z) as f64;
    let lat = lat.clamp(-85.05, 85.05) * RAD;
    let x = ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0);
    let y = ((1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n).floor().clamp(0.0, n - 1.0);
    (x as u32, y as u32)
}

/// A spot inside a tile (fx, fy from 0 to 1, y down) as lat, lon.
pub fn tile_point(z: u32, x: u32, y: u32, fx: f64, fy: f64) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let lon = (x as f64 + fx) / n * 360.0 - 180.0;
    let m = std::f64::consts::PI * (1.0 - 2.0 * (y as f64 + fy) / n);
    (m.sinh().atan() / RAD, lon)
}

/// Tile size in metres across at its centre.
pub fn tile_metres(z: u32, lat: f64) -> f64 {
    2.0 * std::f64::consts::PI * EARTH_M * (lat * RAD).cos() / (1u64 << z) as f64
}

/// The tiles to draw: rings from coarse to fine around the target.
pub fn tiles_for(cam: &Cam3) -> Vec<(u32, u32, u32)> {
    // From orbit (the station view) the ground is the eye's whole height away.
    let h = if cam.alt > 100_000.0 { cam.eye[2] } else { cam.eye[2] - cam.alt.min(cam.eye[2]) };
    let h = h.max(cam.dist * 0.3).max(60.0);
    let span = 40_075_000.0 * (cam.lat * RAD).cos().max(0.05);
    let fine = ((span / (h * 2.2)).log2().round() as i64).clamp(2, 14) as u32;
    let far = cam.tilt > 50.0 || cam.eye[2] > 20_000.0;
    let levels: Vec<u32> = if far {
        vec![fine.saturating_sub(4).max(1), fine.saturating_sub(2).max(1), fine]
    } else {
        vec![fine.saturating_sub(2).max(1), fine]
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for z in levels {
        let n = 1i64 << z;
        let (cx, cy) = tile_of(cam.lat, cam.lon, z);
        // Leaning over, look further ahead along the heading.
        let r: i64 = if z == 1 { 1 } else { 2 };
        let (sh, ch) = (cam.hdg * RAD).sin_cos();
        let ahead = if cam.tilt > 45.0 { 1.0 } else { 0.0 };
        let (ox, oy) = ((sh * ahead).round() as i64, (-ch * ahead).round() as i64);
        // Middle first, then outward: what's in front of the eye loads first.
        let mut offs: Vec<(i64, i64)> = (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).collect();
        offs.sort_by_key(|(dx, dy)| dx * dx + dy * dy);
        for (dx, dy) in offs {
            let (x, y) = ((cx as i64 + dx + ox).rem_euclid(n), cy as i64 + dy + oy);
            if y < 0 || y >= n {
                continue;
            }
            if seen.insert((z, x, y)) {
                out.push((z, x as u32, y as u32));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_centred_and_ground_round_trips() {
        let mut c = Cam3::new(40.7, -74.0, 2_000.0, 30.0, 60.0, 1000.0, 800.0);
        let (x, y, z) = c.project(to_vec(40.7, -74.0));
        assert!((x - 500.0).abs() < 1e-3 && (y - 400.0).abs() < 1e-3 && z > 0.0, "{x} {y}");
        let (la, lo) = c.unproject(500.0, 400.0).unwrap();
        assert!((la - 40.7).abs() < 1e-6 && (lo + 74.0).abs() < 1e-6);
        // Something ahead (north-east-ish at heading 30) is higher on screen.
        let (_, ya, _) = c.project(ecef(40.71, -73.99, 0.0).map(|v| v / EARTH_M));
        assert!(ya < y);
        // Behind the camera is hidden.
        assert!(c.project(to_vec(40.6, -74.08)).2 < 0.0 || c.project(to_vec(40.6, -74.08)).1 > 400.0);
        // The far side of the Earth is hidden.
        assert!(c.project(to_vec(-40.7, 106.0)).2 < 0.0);
        c.pan(0.0, 100.0);
        assert!(c.lat > 40.7, "dragging down moves the view ahead");
    }

    #[test]
    fn frames_carry_points_between_them() {
        let a = Frame::at(48.85, 2.35);
        let b = Frame::at(48.86, 2.36);
        let p = ecef(48.855, 2.355, 30.0);
        let m = a.to(&b);
        let la = a.local(p);
        let lb = m4_apply(&m, la);
        let want = b.local(p);
        for i in 0..3 {
            assert!((lb[i] - want[i]).abs() < 1e-6);
        }
    }

    #[test]
    fn tiles_round_trip() {
        let (x, y) = tile_of(40.7128, -74.006, 14);
        assert_eq!((x, y), (4823, 6160));
        let (la, lo) = tile_point(14, x, y, 0.0, 0.0);
        assert!(la > 40.7128 && lo < -74.006);
        let c = Cam3::new(40.7, -74.0, 1500.0, 0.0, 30.0, 1000.0, 800.0);
        let t = tiles_for(&c);
        assert!(t.iter().any(|t| t.0 >= 13), "{t:?}");
        // Within each zoom, the tile under the eye comes first.
        let fine = t.iter().map(|k| k.0).max().unwrap();
        let first = t.iter().find(|k| k.0 == fine).unwrap();
        let (cx, cy) = tile_of(c.lat, c.lon, fine);
        assert_eq!((first.1, first.2), (cx, cy));
        assert!((tile_metres(0, 0.0) - 40_030_173.0).abs() < 1000.0);
    }
}
