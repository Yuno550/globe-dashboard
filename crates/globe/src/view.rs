//! Where the camera is, and turning globe points into screen points.

use crate::cam3::{Cam3, MAX_TILT3};
use crate::follow::Stand;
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
/// Past this zoom the camera drops into the close-up 3D view (about 230 km up).
pub const THREE_D: f64 = 60.0;
/// Closest the 3D camera gets (about 120 m from the ground).
pub const MAX_ZOOM: f64 = 116_000.0;
/// Most the camera leans toward the horizon, in degrees.
pub const MAX_TILT: f64 = 65.0;

/// Leaning far over only makes sense close in; from far out the globe would slide off screen.
pub fn max_tilt(zoom: f64) -> f64 {
    if zoom > THREE_D {
        return MAX_TILT3;
    }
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
    /// The close-up 3D camera, when zoomed in past THREE_D.
    pub c3: Option<Cam3>,
    /// Height of the 3D camera's target above sea level (a plane's altitude in chase view).
    pub alt: f64,
    /// The ground under the 3D camera's target, and the lean a hill on the eye's side takes off.
    pub on: Stand,
    /// A fixed 3D camera distance in metres (the cockpit view sits right at the plane).
    pub dist_override: Option<f64>,
    /// How far in the camera may go: THREE_D when the 3D map isn't served.
    pub max_zoom: f64,
}

/// Camera distance in metres for a zoom level (matches altitude_km on the globe).
pub fn zoom_to_dist(zoom: f64) -> f64 {
    EARTH_KM * 1000.0 * 2.2 / zoom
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
            c3: None,
            alt: 0.0,
            on: Stand::default(),
            dist_override: None,
            max_zoom: MAX_ZOOM,
        };
        v.set(lat, lon, zoom);
        v
    }

    pub fn set(&mut self, lat: f64, lon: f64, zoom: f64) {
        self.lat = clamp_lat(lat);
        self.lon = wrap_lon(lon);
        self.zoom = zoom.clamp(MIN_ZOOM, self.max_zoom);
        self.tilt = self.tilt.min(max_tilt(self.zoom));
        self.update();
    }

    /// Sets how far in the camera may go, pulling back if it is already closer.
    pub fn limit_zoom(&mut self, max: f64) {
        if (self.max_zoom - max).abs() > f64::EPSILON {
            self.max_zoom = max.clamp(MIN_ZOOM, MAX_ZOOM);
            let (lat, lon, z) = (self.lat, self.lon, self.zoom);
            self.set(lat, lon, z);
        }
    }

    /// Turns and leans the camera. Heading wraps; tilt stays between 0 and MAX_TILT.
    pub fn orient(&mut self, hdg: f64, tilt: f64) {
        self.hdg = hdg.rem_euclid(360.0);
        self.tilt = tilt.clamp(0.0, max_tilt(self.zoom));
        self.update();
    }

    /// Puts the 3D camera on the ground as `follow` found it.
    pub fn stand(&mut self, on: Stand) {
        if self.on != on {
            self.on = on;
            self.update();
        }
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
        if self.zoom > THREE_D {
            let d = self.dist_override.unwrap_or_else(|| zoom_to_dist(self.zoom));
            match &mut self.c3 {
                Some(c) => {
                    c.lat = self.lat;
                    c.lon = self.lon;
                    c.dist = d;
                    c.hdg = self.hdg;
                    c.tilt = self.tilt - self.on.lean_off;
                    c.alt = self.alt + self.on.ground;
                    c.ground = self.on.ground;
                    c.w = self.w;
                    c.h = self.h;
                    c.update();
                }
                None => {
                    let mut c = Cam3::new(self.lat, self.lon, d, self.hdg, self.tilt - self.on.lean_off, self.w, self.h);
                    c.alt = self.alt + self.on.ground;
                    c.ground = self.on.ground;
                    c.update();
                    self.c3 = Some(c);
                }
            }
        } else {
            self.c3 = None;
        }
    }

    pub fn is_3d(&self) -> bool {
        self.c3.is_some()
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
        if let Some(c) = &self.c3 {
            return c.project(v);
        }
        let p = mul(&self.m, v);
        let r = self.r();
        (self.gx + p[0] * r, self.gy - p[1] * r, p[2])
    }

    /// Like project, but for something in the air (metres above sea level).
    /// Height only shows in the close-up 3D view.
    pub fn project_alt(&self, v: Vec3, alt_m: f64) -> (f64, f64, f64) {
        match &self.c3 {
            // On the ground (a parked plane reports 0): where the ground is.
            Some(c) if alt_m < 0.5 => c.project(v),
            Some(c) => c.project_world(crate::cam3::scale(v, crate::cam3::EARTH_M + alt_m.clamp(0.0, 50_000.0))),
            None => self.project(v),
        }
    }

    /// Screen point to lat, lon, if it lands on the globe.
    pub fn unproject(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        if let Some(c) = &self.c3 {
            return c.unproject(x, y);
        }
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
        if let Some(c) = &self.c3 {
            return (c.eye_height() / 1000.0).max(0.01);
        }
        (EARTH_KM * 2.2 / self.zoom).max(1.0)
    }

    /// Degrees per screen pixel near the centre, for dragging.
    pub fn deg_per_px(&self) -> f64 {
        57.295_779_5 / self.r()
    }

    /// A drag of (dx, dy) screen pixels as a change in (lat, lon), allowing for heading and tilt.
    pub fn drag_to_move(&self, dx: f64, dy: f64) -> (f64, f64) {
        // Close up, a hill may have taken some of the lean off.
        let (k, tilt) = match &self.c3 {
            Some(c) => (c.m_per_px() / (EARTH_KM * 1000.0) / RAD, c.tilt),
            None => (self.deg_per_px(), self.tilt),
        };
        let up = dy * k / (tilt * RAD).cos().max(0.35);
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

    #[test]
    fn zooming_far_in_switches_to_the_3d_camera_and_back() {
        let mut v = View::new(40.7, -74.0, 50.0);
        v.resize(1000.0, 800.0);
        assert!(!v.is_3d());
        v.set(40.7, -74.0, 2000.0);
        assert!(v.is_3d());
        v.orient(30.0, 80.0);
        assert_eq!(v.tilt, 80.0);
        let (x, y, z) = v.project(to_vec(40.7, -74.0));
        assert!((x - 500.0).abs() < 1e-3 && (y - 400.0).abs() < 1e-3 && z > 0.0);
        let (la, lo) = v.unproject(500.0, 400.0).unwrap();
        assert!((la - 40.7).abs() < 1e-6 && (lo + 74.0).abs() < 1e-6);
        assert!(v.altitude_km() < 10.0);
        let (dn, de) = v.drag_to_move(0.0, 10.0);
        assert!(dn > 0.0 && de > 0.0, "drag down moves ahead along heading 30");
        v.set(40.7, -74.0, 10.0);
        assert!(!v.is_3d());
        assert!(v.tilt <= max_tilt(10.0));
    }
}
