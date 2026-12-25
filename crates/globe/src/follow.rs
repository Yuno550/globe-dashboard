//! Keeps the close-up camera above the ground: the point it looks at rides at the
//! ground's height, and the lean gives way when a hill would stand over the eye.
//! Plain maths over a height lookup, so it is tested without a browser.

use crate::cam3::{scale, Frame, EARTH_M};
use globe_core::geo::{dot, from_vec, RAD};

/// How long the camera takes to settle on a new ground height, in milliseconds.
const EASE_MS: f64 = 300.0;

/// Where the camera is meant to be, before the ground has its say.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    pub lat: f64,
    pub lon: f64,
    pub dist: f64,
    pub hdg: f64,
    pub tilt: f64,
}

/// What to give the view: the ground height it stands on and the degrees of lean taken off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stand {
    pub ground: f64,
    pub lean_off: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Follow {
    /// The height the camera stands on now; None until a tile with heights has loaded.
    ground: Option<f64>,
    /// The lean the camera really had last time.
    lean: Option<f64>,
}

/// The least the eye keeps between itself and the ground. Always less than the
/// flattest lean leaves over level ground, so level ground never changes the view.
fn clearance(dist: f64) -> f64 {
    (dist * 0.02).clamp(2.0, 60.0)
}

/// The eye for a lean, over a target at `ground`: its spot, and its height above sea level.
fn eye_at(a: &Aim, frame: &Frame, ground: f64, tilt: f64) -> (f64, f64, f64) {
    let (sh, ch) = (a.hdg * RAD).sin_cos();
    let (st, ct) = (tilt * RAD).sin_cos();
    let p = frame.world([-sh * a.dist * st, -ch * a.dist * st, ground + a.dist * ct]);
    let r = dot(p, p).sqrt();
    let (la, lo) = from_vec(scale(p, 1.0 / r));
    (la, lo, r - EARTH_M)
}

/// The furthest lean, up to the one asked for, that keeps the eye clear of the ground.
/// Straight down always does: `settle` keeps the target within a tenth of the distance.
fn clear_lean(a: &Aim, ground: f64, height: &dyn Fn(f64, f64) -> Option<f64>) -> f64 {
    let frame = Frame::at(a.lat, a.lon);
    let clear = |t: f64| {
        let (la, lo, h) = eye_at(a, &frame, ground, t);
        // Nothing loaded under the eye yet: take it to be as high as the target's ground.
        h - height(la, lo).unwrap_or(ground) >= clearance(a.dist)
    };
    if clear(a.tilt) {
        return a.tilt;
    }
    let mut bad = a.tilt;
    while bad > 0.0 {
        let next = (bad - 2.0).max(0.0);
        if clear(next) {
            // Narrow it down, so the lean moves smoothly rather than in steps.
            let (mut lo, mut hi) = (next, bad);
            for _ in 0..12 {
                let mid = (lo + hi) / 2.0;
                if clear(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return lo;
        }
        bad = next;
    }
    0.0
}

impl Follow {
    /// Back on the globe or up in the air: the next ground height is taken as it comes.
    pub fn reset(&mut self) {
        *self = Follow::default();
    }

    /// The ground height to stand on, `dt` milliseconds after the last one.
    fn settle(&mut self, a: &Aim, dt: f64, height: &dyn Fn(f64, f64) -> Option<f64>) -> f64 {
        let g = match (self.ground, height(a.lat, a.lon)) {
            // The first height: nothing was drawn before it, so there is nothing to jump from.
            (None, Some(to)) => to,
            (Some(from), Some(to)) => {
                let k = 1.0 - (-dt.max(0.0) / EASE_MS).exp();
                // Never so far behind that the target sinks well into the ground.
                let next = from + (to - from) * k;
                (if (to - next).abs() < 0.05 { to } else { next }).max(to - a.dist * 0.1)
            }
            // The tile here is still loading: stay at the last height.
            (Some(from), None) => from,
            (None, None) => return 0.0,
        };
        self.ground = Some(g);
        g
    }

    /// For a plane on the ground in the chase or cockpit view: its height, the lean left alone.
    pub fn ride(&mut self, a: &Aim, dt: f64, height: &dyn Fn(f64, f64) -> Option<f64>) -> Stand {
        self.lean = None;
        Stand { ground: self.settle(a, dt, height), lean_off: 0.0 }
    }

    pub fn step(&mut self, a: &Aim, dt: f64, height: &dyn Fn(f64, f64) -> Option<f64>) -> Stand {
        let ground = self.settle(a, dt, height);
        if self.ground.is_none() {
            return Stand::default();
        }
        let most = clear_lean(a, ground, height);
        // Give way to a hill at once, and lean back over gently once past it.
        let lean = match self.lean {
            Some(was) if was < most => {
                let left = (a.tilt - was) * (-dt.max(0.0) / EASE_MS).exp();
                (a.tilt - if left < 0.01 { 0.0 } else { left }).min(most)
            }
            _ => most,
        };
        self.lean = (lean < a.tilt).then_some(lean);
        Stand { ground, lean_off: a.tilt - lean }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::View;

    /// Praça Sete in Belo Horizonte, a city about 850 m up.
    const BH: (f64, f64) = (-19.9191, -43.9386);

    fn aim(dist: f64, hdg: f64, tilt: f64) -> Aim {
        Aim { lat: BH.0, lon: BH.1, dist, hdg, tilt }
    }

    /// How far the eye is above the ground under it.
    fn above(a: &Aim, s: Stand, height: &dyn Fn(f64, f64) -> Option<f64>) -> f64 {
        let (la, lo, h) = eye_at(a, &Frame::at(a.lat, a.lon), s.ground, a.tilt - s.lean_off);
        h - height(la, lo).unwrap()
    }

    #[test]
    fn high_level_ground_lifts_the_camera_and_leaves_the_lean() {
        let flat = |_: f64, _: f64| Some(850.0);
        for dist in [120.0, 600.0, 3_000.0, 20_000.0, 230_000.0] {
            for tilt in [0.0, 45.0, 75.0, 88.0] {
                let a = aim(dist, 200.0, tilt);
                let s = Follow::default().step(&a, 16.0, &flat);
                assert_eq!(s, Stand { ground: 850.0, lean_off: 0.0 }, "{dist} m, {tilt} degrees");
                assert!(above(&a, s, &flat) >= clearance(dist));
                // At sea level the view is what it always was.
                assert_eq!(Follow::default().step(&a, 16.0, &|_, _| Some(0.0)), Stand::default());
            }
        }
        // The fault this fixes: aimed at sea level, this eye was 640 m under the city.
        let a = aim(600.0, 200.0, 70.0);
        assert!(above(&a, Stand::default(), &flat) < -640.0);
    }

    #[test]
    fn waits_for_tiles_then_settles_without_jumps() {
        let a = aim(3_000.0, 200.0, 70.0);
        let mut f = Follow::default();
        // Nothing loaded: as before.
        assert_eq!(f.step(&a, 16.0, &|_, _| None), Stand::default());
        // The first, coarse tile: straight to its height, as nothing was on screen before it.
        assert_eq!(f.step(&a, 16.0, &|_, _| Some(800.0)).ground, 800.0);
        // A finer tile says otherwise: a glide there, never past it.
        let mut last = 800.0;
        for _ in 0..200 {
            let g = f.step(&a, 16.0, &|_, _| Some(860.0)).ground;
            assert!(g >= last && g - last < 4.0 && g <= 860.0, "{last} to {g}");
            last = g;
        }
        assert_eq!(last, 860.0);
        // Moved over a tile still loading: the last height holds.
        assert_eq!(f.step(&a, 16.0, &|_, _| None).ground, 860.0);
        // Back on the globe, and down again somewhere low.
        f.reset();
        assert_eq!(f.step(&a, 16.0, &|_, _| Some(3.0)).ground, 3.0);
    }

    #[test]
    fn a_hill_behind_the_target_takes_off_lean_until_the_eye_is_clear() {
        // Looking north at a town at 850 m, from over a ridge 1,000 m higher, 2 km to the south.
        let ridge = |la: f64, _: f64| {
            let south_m = (BH.0 - la) * RAD * EARTH_M;
            Some(850.0 + 1_000.0 * (-((south_m - 2_000.0) / 700.0).powi(2)).exp())
        };
        let mut f = Follow::default();
        let mut a = aim(2_200.0, 0.0, 0.0);
        // Leaning over as a drag does: the eye stays clear all the way, and never leaps.
        let mut last = 0.0;
        for i in 0..=170 {
            a.tilt = i as f64 * 0.5;
            let s = f.step(&a, 16.0, &ridge);
            assert!(above(&a, s, &ridge) >= clearance(a.dist) - 0.01, "at {} degrees", a.tilt);
            let lean = a.tilt - s.lean_off;
            assert!((lean - last).abs() < 1.0, "{last} to {lean}");
            last = lean;
        }
        assert!(last < 70.0, "{last}");
        // The same lean from the other side is clear, and comes back without a leap.
        a.hdg = 180.0;
        for _ in 0..400 {
            let lean = a.tilt - f.step(&a, 16.0, &ridge).lean_off;
            assert!(lean >= last && lean - last < 3.0, "{last} to {lean}");
            last = lean;
        }
        assert_eq!(last, a.tilt);
        // Straightening up while held back answers at once.
        a.hdg = 0.0;
        f.step(&a, 16.0, &ridge);
        a.tilt = 20.0;
        assert_eq!(f.step(&a, 16.0, &ridge).lean_off, 0.0);
    }

    #[test]
    fn a_fast_move_over_a_cliff_never_buries_the_eye() {
        let cliff = |la: f64, _: f64| Some(if la > BH.0 { 1_500.0 } else { 200.0 });
        let mut f = Follow::default();
        let mut a = aim(400.0, 0.0, 80.0);
        a.lat = BH.0 - 0.002;
        for _ in 0..80 {
            a.lat += 0.0001;
            let s = f.step(&a, 16.0, &cliff);
            assert!(above(&a, s, &cliff) > 0.0, "at {}", a.lat);
        }
    }

    #[test]
    fn a_plane_on_a_high_runway_is_ridden_at_its_own_height() {
        let field = |_: f64, _: f64| Some(1_655.0);
        for dist in [2.0, 260.0] {
            assert_eq!(Follow::default().ride(&aim(dist, 90.0, 86.0), 16.0, &field), Stand { ground: 1_655.0, lean_off: 0.0 });
        }
    }

    #[test]
    fn the_view_stays_centred_on_high_ground() {
        let mut v = View::new(BH.0, BH.1, 20_000.0);
        v.resize(1000.0, 800.0);
        v.orient(200.0, 70.0);
        let before = v.c3.clone().unwrap();
        v.stand(Stand { ground: 850.0, lean_off: 10.0 });
        let c = v.c3.clone().unwrap();
        assert!((c.tilt - 60.0).abs() < 1e-9 && v.tilt == 70.0, "the lean asked for is kept");
        assert!(c.eye_height() > before.eye_height() + 850.0);
        // Pins at the target and clicks there still land in the middle.
        let (x, y, z) = v.project(globe_core::geo::to_vec(BH.0, BH.1));
        assert!((x - 500.0).abs() < 1e-3 && (y - 400.0).abs() < 1e-3 && z > 0.0, "{x} {y}");
        let (la, lo) = v.unproject(500.0, 400.0).unwrap();
        assert!((la - BH.0).abs() < 1e-6 && (lo - BH.1).abs() < 1e-6);
        // The near edge goes by the height above the ground, so close ground isn't cut away.
        assert!(c.near < 10.0, "{}", c.near);
        // A plane's height still counts from sea level.
        let (_, low, _) = v.project_alt(globe_core::geo::to_vec(BH.0, BH.1), 850.0);
        assert!((low - 400.0).abs() < 1e-3);
        // In the air (chase, cockpit, station) nothing is added.
        v.alt = 3_000.0;
        v.stand(Stand::default());
        assert_eq!(v.c3.as_ref().unwrap().alt, 3_000.0);
        assert_eq!(v.c3.as_ref().unwrap().tilt, 70.0);
    }
}
