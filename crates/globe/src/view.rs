//! Where the camera is, and turning globe points into screen points.

use globe_core::geo::{clamp_lat, from_vec, mul, mul_t, view_matrix, wrap_lon, Mat3, Vec3, EARTH_KM};

pub const MIN_ZOOM: f64 = 0.8;
pub const MAX_ZOOM: f64 = 60.0;

#[derive(Clone, Debug)]
pub struct View {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    /// Screen size in CSS pixels and where the globe's centre sits.
    pub w: f64,
    pub h: f64,
    pub cx: f64,
    pub cy: f64,
    pub m: Mat3,
}

impl View {
    pub fn new(lat: f64, lon: f64, zoom: f64) -> Self {
        let mut v = View { lat, lon, zoom, w: 1200.0, h: 800.0, cx: 600.0, cy: 400.0, m: view_matrix(lat, lon) };
        v.set(lat, lon, zoom);
        v
    }

    pub fn set(&mut self, lat: f64, lon: f64, zoom: f64) {
        self.lat = clamp_lat(lat);
        self.lon = wrap_lon(lon);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.m = view_matrix(self.lat, self.lon);
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        self.w = w;
        self.h = h;
        self.cx = w / 2.0;
        self.cy = h / 2.0;
    }

    /// Globe radius in pixels: at zoom 1 the Earth fills about 40% of the short side.
    pub fn r(&self) -> f64 {
        self.w.min(self.h) * 0.40 * self.zoom
    }

    /// Screen x, y and depth (above 0 means on the near side).
    pub fn project(&self, v: Vec3) -> (f64, f64, f64) {
        let p = mul(&self.m, v);
        let r = self.r();
        (self.cx + p[0] * r, self.cy - p[1] * r, p[2])
    }

    /// Screen point to lat, lon, if it lands on the globe.
    pub fn unproject(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let r = self.r();
        let (px, py) = ((x - self.cx) / r, (self.cy - y) / r);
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
}
