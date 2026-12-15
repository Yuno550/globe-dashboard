//! Where the camera is, and turning globe points into screen points.

use globe_core::geo::{clamp_lat, from_vec, mul, mul_t, view_matrix, wrap_lon, Mat3, Vec3, EARTH_KM, RAD};

fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut o = [[0.0; 3]; 3];
    for (i, row) in o.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

pub const MIN_ZOOM: f64 = 0.8;
pub const MAX_ZOOM: f64 = 60.0;
/// Most the camera leans toward the horizon, in degrees.
pub const MAX_TILT: f64 = 65.0;

/// Leaning far over only makes sense close in; from far out the globe would slide off screen.
pub fn max_tilt(zoom: f64) -> f64 {
    (15.0 + 25.0 * (zoom - 1.0)).clamp(0.0, MAX_TILT)
}

#[derive(Clone, Debug)]
pub struct View {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    /// Which way is up on screen, as a compass bearing (0 is north-up).
    pub hdg: f64,
    /// How far the camera leans toward the horizon (0 looks straight down).
    pub tilt: f64,
    /// Screen size in CSS pixels and where the globe's centre sits.
    pub w: f64,
    pub h: f64,
    pub cx: f64,
    pub cy: f64,
    /// Where the globe's own centre sits on screen (below the target when tilted).
    pub gx: f64,
    pub gy: f64,
    pub m: Mat3,
}

impl View {
    pub fn new(lat: f64, lon: f64, zoom: f64) -> Self {
        let mut v = View {
            lat,
            lon,
            zoom,
            hdg: 0.0,
            tilt: 0.0,
            w: 1200.0,
            h: 800.0,
            cx: 600.0,
            cy: 400.0,
            gx: 600.0,
            gy: 400.0,
            m: view_matrix(lat, lon),
        };
        v.set(lat, lon, zoom);
        v
    }

    pub fn set(&mut self, lat: f64, lon: f64, zoom: f64) {
        self.lat = clamp_lat(lat);
        self.lon = wrap_lon(lon);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.tilt = self.tilt.min(max_tilt(self.zoom));
        self.update();
    }

    /// Turns and leans the camera. Heading wraps; tilt stays between 0 and MAX_TILT.
    pub fn orient(&mut self, hdg: f64, tilt: f64) {
        self.hdg = hdg.rem_euclid(360.0);
        self.tilt = tilt.clamp(0.0, max_tilt(self.zoom));
        self.update();
    }

    fn update(&mut self) {
        let base = view_matrix(self.lat, self.lon);
        let (sh, ch) = (self.hdg * RAD).sin_cos();
        let (st, ct) = (self.tilt * RAD).sin_cos();
        // Heading turns the picture about the screen's centre; tilt leans the
        // camera so the ground ahead runs off toward the horizon.
        let rz: Mat3 = [[ch, -sh, 0.0], [sh, ch, 0.0], [0.0, 0.0, 1.0]];
        let rx: Mat3 = [[1.0, 0.0, 0.0], [0.0, ct, st], [0.0, -st, ct]];
        self.m = mat_mul(&rx, &mat_mul(&rz, &base));
        let r = self.r();
        self.gx = self.cx;
        self.gy = self.cy + st * r;
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        self.w = w;
        self.h = h;
        self.cx = w / 2.0;
        self.cy = h / 2.0;
        self.update();
    }

    /// Globe radius in pixels: at zoom 1 the Earth fills about 40% of the short side.
    pub fn r(&self) -> f64 {
        self.w.min(self.h) * 0.40 * self.zoom
    }

    /// Screen x, y and depth (above 0 means on the near side).
    pub fn project(&self, v: Vec3) -> (f64, f64, f64) {
        let p = mul(&self.m, v);
        let r = self.r();
        (self.gx + p[0] * r, self.gy - p[1] * r, p[2])
    }

    /// Screen point to lat, lon, if it lands on the globe.
    pub fn unproject(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let r = self.r();
        let (px, py) = ((x - self.gx) / r, (self.gy - y) / r);
        let d = px * px + py * py;
        if d > 1.0 {
            return None;
        }
        Some(from_vec(mul_t(&self.m, [px, py, (1.0 - d).sqrt()])))
    }

    /// Height a camera would need for this view, roughly, in km (for the HUD).
    pub fn altitude_km(&self) -> f64 {
        (EARTH_KM * 2.2 / self.zoom).max(1.0)
    }

    /// Degrees per screen pixel near the centre, for dragging.
    pub fn deg_per_px(&self) -> f64 {
        57.295_779_5 / self.r()
    }

    /// A drag of (dx, dy) screen pixels as a change in (lat, lon), allowing for heading and tilt.
    pub fn drag_to_move(&self, dx: f64, dy: f64) -> (f64, f64) {
        let k = self.deg_per_px();
        let up = dy * k / (self.tilt * RAD).cos().max(0.35);
        let right = -dx * k;
        let (sh, ch) = (self.hdg * RAD).sin_cos();
        let north = up * ch - right * sh;
        let east = up * sh + right * ch;
        (north, east / (self.lat * RAD).cos().max(0.2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::geo::to_vec;

    #[test]
    fn centre_projects_to_middle_and_back() {
        let mut v = View::new(40.0, -74.0, 1.0);
        v.resize(1000.0, 800.0);
        let (x, y, z) = v.project(to_vec(40.0, -74.0));
        assert!((x - 500.0).abs() < 1e-6 && (y - 400.0).abs() < 1e-6 && z > 0.99);
        let (lat, lon) = v.unproject(x, y).unwrap();
        assert!((lat - 40.0).abs() < 1e-6 && (lon + 74.0).abs() < 1e-6);
        // North is up.
        let (_, yn, _) = v.project(to_vec(45.0, -74.0));
        assert!(yn < y);
        // East is right.
        let (xe, _, _) = v.project(to_vec(40.0, -70.0));
        assert!(xe > x);
        // The far side is hidden.
        assert!(v.project(to_vec(-40.0, 106.0)).2 < 0.0);
        assert!(v.unproject(0.0, 0.0).is_none());
    }

    #[test]
    fn heading_and_tilt_keep_the_target_centred() {
        let mut v = View::new(40.0, -74.0, 4.0);
        v.resize(1000.0, 800.0);
        v.orient(90.0, 45.0);
        assert_eq!(v.tilt, 45.0);
        let (x, y, _) = v.project(to_vec(40.0, -74.0));
        assert!((x - 500.0).abs() < 1e-6 && (y - 400.0).abs() < 1e-6, "{x} {y}");
        let (lat, lon) = v.unproject(500.0, 400.0).unwrap();
        assert!((lat - 40.0).abs() < 1e-6 && (lon + 74.0).abs() < 1e-6);
        // Heading east: east is up on screen.
        let (_, ye, _) = v.project(to_vec(40.0, -70.0));
        assert!(ye < y);
        // Dragging down moves the camera east when heading east.
        let (dn, de) = v.drag_to_move(0.0, 10.0);
        assert!(dn.abs() < 1e-9 && de > 0.0);
        v.orient(-10.0, 99.0);
        assert!((v.hdg - 350.0).abs() < 1e-9 && v.tilt == MAX_TILT);
        v.set(40.0, -74.0, 1.0);
        assert_eq!(v.tilt, 15.0);
    }
}
