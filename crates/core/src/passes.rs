//! Satellites seen from the ground: how high and which way one stands over a place,
//! whether it can be seen there (the satellite in sunlight, the sky dark, high enough), and
//! its passes over the next hours. Plain math, used by the server and the page alike.
//!
//! Positions are Earth-fixed vectors in km on the same axes as `geo`: x toward lon 90E,
//! y north, z toward lat 0, lon 0.

use crate::geo::{compass_word, dot, subsolar_point, to_vec, Vec3, EARTH_KM, RAD};
use crate::model::Pass;

/// Lower than this, houses and haze are in the way: not listed, not called visible.
pub const MIN_EL: f64 = 10.0;
/// The sun this far below the horizon (degrees): the end of civil twilight, when the
/// brightest satellites stand out.
pub const DARK_SUN_EL: f64 = -6.0;
/// The ISS and Tiangong: far brighter than anything else in the "stations" group, which is
/// mostly shoebox-sized satellites let out from them and craft docked to them.
pub const BIG_STATIONS: [u64; 2] = [25544, 48274];

/// `Pass::see`, and the answer for right now.
pub const YES: &str = "yes";
pub const DAY: &str = "day";
pub const SHADOW: &str = "shadow";
pub const FAINT: &str = "faint";

/// The Earth's equator radius and flattening (WGS84), km.
const A: f64 = 6378.137;
const E2: f64 = 0.006_694_379_990_14;

const STEP_MS: f64 = 30_000.0;
/// No satellite's horizon gap closes faster than this (degrees a minute), Earth's turn and a
/// low perigee included, so a far-off one is left alone until it could be back.
const MAX_CLOSING: f64 = 8.0;

/// A place on the ground, ready to look up from. On the real, flattened Earth: a round one is
/// off by up to 21 km, which moves a satellite right overhead by 3 degrees.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    at: Vec3,
    up: Vec3,
    east: Vec3,
    north: Vec3,
}

/// Where a satellite stands in the sky: degrees above the horizon, bearing, and km away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub el: f64,
    pub az: f64,
    pub km: f64,
}

impl Spot {
    pub fn new(lat: f64, lon: f64) -> Self {
        let ((sla, cla), (slo, clo)) = ((lat * RAD).sin_cos(), (lon * RAD).sin_cos());
        let n = A / (1.0 - E2 * sla * sla).sqrt();
        Self {
            at: [n * cla * slo, n * (1.0 - E2) * sla, n * cla * clo],
            up: to_vec(lat, lon),
            east: [clo, 0.0, -slo],
            north: [-sla * slo, cla, -sla * clo],
        }
    }

    pub fn look(&self, sat: Vec3) -> Look {
        let d = [sat[0] - self.at[0], sat[1] - self.at[1], sat[2] - self.at[2]];
        let km = dot(d, d).sqrt().max(1e-9);
        let el = (dot(d, self.up) / km).clamp(-1.0, 1.0).asin() / RAD;
        let az = (dot(d, self.east).atan2(dot(d, self.north)) / RAD).rem_euclid(360.0);
        Look { el, az, km }
    }

    /// The sun's height above the horizon here, in degrees.
    pub fn sun_el(&self, sun: Vec3) -> f64 {
        dot(self.up, sun).clamp(-1.0, 1.0).asin() / RAD
    }

    /// Steps that can be skipped while a satellite is far below the horizon.
    fn skip(&self, sat: Vec3) -> f64 {
        let r = dot(sat, sat).sqrt().max(EARTH_KM);
        let apart = (dot(self.up, sat) / r).clamp(-1.0, 1.0).acos() / RAD;
        let reach = (EARTH_KM / r).acos() / RAD;
        // Two degrees to spare for the flattened Earth.
        ((apart - reach - 2.0) / MAX_CLOSING * 60_000.0 / STEP_MS).floor().max(1.0)
    }
}

/// The way to the sun.
pub fn sun_vec(unix_ms: f64) -> Vec3 {
    let (lat, lon) = subsolar_point(unix_ms);
    to_vec(lat, lon)
}

/// A satellite's vector from the lat, lon and height the page and the server pass around
/// (counted from Earth's centre, on a round Earth: see the server's `teme_to_geo`).
pub fn sat_vec(lat: f64, lon: f64, alt_km: f64) -> Vec3 {
    let r = EARTH_KM + alt_km;
    to_vec(lat, lon).map(|x| x * r)
}

/// True while the sun shines on it: anywhere but in the shadow Earth throws behind it.
pub fn sunlit(sat: Vec3, sun: Vec3) -> bool {
    let along = dot(sat, sun);
    along > 0.0 || dot(sat, sat) - along * along > A * A
}

/// Bright enough for the naked eye: CelesTrak's list of the brightest, and the two big stations.
pub fn bright(id: u64, group: &str) -> bool {
    group == "brightest" || BIG_STATIONS.contains(&id)
}

/// Can one that stands high enough be seen right now?
pub fn see_now(bright: bool, sat: Vec3, spot: &Spot, sun: Vec3) -> &'static str {
    if !bright {
        FAINT
    } else if spot.sun_el(sun) > DARK_SUN_EL {
        DAY
    } else if !sunlit(sat, sun) {
        SHADOW
    } else {
        YES
    }
}

/// The answer in words. Empty for a pass from an older file, which has none.
pub fn see_word(see: &str) -> &'static str {
    match see {
        YES => "YOU CAN SEE IT",
        DAY => "NO: THE SKY IS TOO BRIGHT",
        SHADOW => "NO: IT IS IN EARTH'S SHADOW",
        FAINT => "NO: TOO FAINT FOR THE EYE",
        _ => "",
    }
}

/// Where to look at its best moment, "LOOK NORTHWEST, 54° UP". Empty when it can't be seen.
pub fn where_to_look(p: &Pass) -> String {
    if p.see != YES {
        return String::new();
    }
    // Close to straight up, a compass point says nothing.
    if p.see_el >= 80.0 {
        return "LOOK STRAIGHT UP".into();
    }
    format!("LOOK {}, {:.0}° UP", compass_word(p.see_az), p.see_el)
}

/// One pass while it is being followed.
struct Following {
    p: Pass,
    /// The sky was dark at some moment it stood high enough.
    dark: bool,
}

impl Following {
    fn note(&mut self, spot: &Spot, t: f64, l: Look, sat: Vec3) {
        let p = &mut self.p;
        if l.el > p.max_el {
            (p.max_el, p.peak) = (l.el, t);
        }
        if l.el < MIN_EL {
            return;
        }
        let sun = sun_vec(t);
        if spot.sun_el(sun) > DARK_SUN_EL {
            return;
        }
        self.dark = true;
        if !sunlit(sat, sun) {
            return;
        }
        if p.see_from == 0.0 {
            (p.see_from, p.see_to) = (t, t);
        }
        (p.see_from, p.see_to) = (p.see_from.min(t), p.see_to.max(t));
        if l.el > p.see_el {
            (p.see_el, p.see_az, p.see_at) = (l.el, l.az, t);
        }
    }
}

/// Every pass that gets `MIN_EL` high between two times (ms), soonest first. `at` gives the
/// satellite's position; None ends the search. The sat's own fields and "too faint" are the
/// caller's to fill in (`Pass::see` here says yes, day or shadow).
pub fn scan(spot: &Spot, from: f64, to: f64, mut at: impl FnMut(f64) -> Option<Vec3>) -> Vec<Pass> {
    let mut out = Vec::new();
    let mut cur: Option<Following> = None;
    let mut i = 0.0;
    loop {
        let t = from + i * STEP_MS;
        let sat = if t <= to { at(t) } else { None };
        let look = sat.map(|s| (s, spot.look(s)));
        match look {
            Some((s, l)) if l.el > 0.0 => {
                let f = cur.get_or_insert_with(|| Following { p: Pass { rise: t, az_rise: l.az, ..Default::default() }, dark: false });
                f.note(spot, t, l, s);
                (f.p.set, f.p.az_set) = (t, l.az);
                i += 1.0;
            }
            _ => {
                if let Some(f) = cur.take() {
                    out.extend(finish(spot, f, &mut at));
                }
                let Some(s) = sat else { break };
                i += spot.skip(s);
            }
        }
    }
    out
}

/// The exact top of a pass (a low satellite moves 30 degrees in half a minute up there), and its answer.
fn finish(spot: &Spot, mut f: Following, at: &mut impl FnMut(f64) -> Option<Vec3>) -> Option<Pass> {
    let (rise, set, top) = (f.p.rise, f.p.set, f.p.peak);
    for k in -14..15 {
        let t = top + f64::from(k) * 2_000.0;
        if t < rise || t > set {
            continue;
        }
        if let Some(s) = at(t) {
            f.note(spot, t, spot.look(s), s);
        }
    }
    let Following { mut p, dark } = f;
    if p.max_el < MIN_EL {
        return None;
    }
    p.see = if p.see_at > 0.0 {
        YES
    } else if dark {
        SHADOW
    } else {
        DAY
    }
    .into();
    for x in [&mut p.max_el, &mut p.az_rise, &mut p.az_set, &mut p.see_el, &mut p.see_az] {
        *x = x.round();
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::gmst_rad;

    /// 2026-12-21 17:00 UTC.
    const T: f64 = 1_797_872_400_000.0;

    /// A round orbit like the ISS's: 420 km up, tilted 51.6 degrees, 92.8 minutes a lap.
    fn orbit(t: f64) -> Option<Vec3> {
        turned(t, 0.0)
    }

    /// The same orbit with its plane turned by `node` degrees under the stars.
    fn turned(t: f64, node: f64) -> Option<Vec3> {
        let a = (t - T) / (92.8 * 60_000.0) * std::f64::consts::TAU;
        let (tilt, r) = (51.6 * RAD, EARTH_KM + 420.0);
        // Among the stars: from the ascending node, then turned back by Earth's own turn.
        let (x, y, z) = (r * a.cos(), r * a.sin() * tilt.cos(), r * a.sin() * tilt.sin());
        let (s, c) = (gmst_rad(t) - node * RAD).sin_cos();
        Some([-s * x + c * y, z, c * x + s * y])
    }

    #[test]
    fn looking_up() {
        // Straight up is along the place's own plumb line, not away from Earth's centre.
        let s = Spot::new(40.0, -74.0);
        let over = [0, 1, 2].map(|i| s.at[i] + s.up[i] * 400.0);
        let l = s.look(over);
        assert!((l.el - 90.0).abs() < 1e-3 && (l.km - 400.0).abs() < 1e-6, "{l:?}");
        // The round-Earth position over 40 N is 21 km off that line.
        let round = s.look(sat_vec(40.0, -74.0, 400.0));
        assert!(round.el > 86.0 && round.el < 88.0, "{round:?}");
        // Due north and low, due east.
        let s = Spot::new(0.0, 0.0);
        let l = s.look(sat_vec(20.0, 0.0, 400.0));
        assert!(l.el < 10.0 && (l.az < 1.0 || l.az > 359.0), "{l:?}");
        let l = s.look(sat_vec(0.0, 20.0, 400.0));
        assert!((l.az - 90.0).abs() < 1.0, "{l:?}");
        // The equator and the pole, by the book.
        assert!((s.at[2] - 6378.137).abs() < 1e-6);
        assert!((Spot::new(90.0, 0.0).at[1] - 6356.752).abs() < 1e-3);
    }

    #[test]
    fn earths_shadow() {
        let sun = to_vec(0.0, 0.0);
        assert!(sunlit(sat_vec(0.0, 10.0, 400.0), sun), "on the day side");
        assert!(!sunlit(sat_vec(0.0, 180.0, 400.0), sun), "right behind Earth");
        // Just past the edge of day a low satellite still has the sun; further round it does not.
        assert!(sunlit(sat_vec(0.0, 105.0, 420.0), sun));
        assert!(!sunlit(sat_vec(0.0, 115.0, 420.0), sun));
        assert!(sunlit(sat_vec(0.0, 115.0, 1500.0), sun), "a higher one is lit for longer");
    }

    #[test]
    fn the_answer_for_right_now() {
        let sun = to_vec(0.0, 0.0);
        let see = |lon: f64, id: u64, group: &str, sat_lon: f64| {
            see_now(bright(id, group), sat_vec(0.0, sat_lon, 420.0), &Spot::new(0.0, lon), sun)
        };
        assert_eq!(see(0.0, 1, "brightest", 0.0), DAY);
        assert_eq!(see(94.0, 1, "brightest", 94.0), DAY, "the sun is 4 degrees down");
        assert_eq!(see(100.0, 1, "brightest", 102.0), YES);
        assert_eq!(see(170.0, 1, "brightest", 170.0), SHADOW);
        assert_eq!(see(100.0, 25544, "stations", 102.0), YES);
        assert_eq!(see(100.0, 60000, "stations", 102.0), FAINT);
        assert_eq!(see_word(YES), "YOU CAN SEE IT");
        assert_eq!(see_word(""), "", "a pass from an older file has no answer");
    }

    #[test]
    fn skipping_ahead_misses_nothing() {
        for (lat, lon) in [(40.7, -74.0), (51.5, -0.1), (-33.9, 151.2), (0.0, 100.0), (56.0, 20.0)] {
            let spot = Spot::new(lat, lon);
            let mut asked = 0;
            let got = scan(&spot, T, T + 86_400_000.0, |t| {
                asked += 1;
                orbit(t)
            });
            // Every half minute of the day, one by one.
            let (mut plain, mut up, mut top) = (Vec::new(), false, 0.0f64);
            for i in 0..=2880 {
                let el = spot.look(orbit(T + f64::from(i) * STEP_MS).unwrap()).el;
                if el > 0.0 {
                    top = if up { top.max(el) } else { el };
                } else if up && top >= MIN_EL {
                    plain.push(top);
                }
                up = el > 0.0;
            }
            // The scan also looks between the half minutes, so it can only find a higher top.
            assert!(got.len() >= plain.len() && plain.len() >= 2, "{lat},{lon}: {} of {}", got.len(), plain.len());
            for top in plain {
                assert!(got.iter().any(|p| p.max_el >= top.round() && p.max_el <= top.round() + 25.0), "{lat},{lon}: {top}");
            }
            assert!(asked < 1500, "{asked} positions worked out, of 2880 half minutes");
            assert!(got.windows(2).all(|w| w[0].set < w[1].rise), "soonest first, none twice");
        }
    }

    #[test]
    fn each_pass_says_whether_it_can_be_seen() {
        let spot = Spot::new(51.5, -0.1);
        let mut kinds = Vec::new();
        // Four planes, so passes come at every hour of the day.
        for (node, p) in [0.0, 90.0, 180.0, 270.0]
            .into_iter()
            .flat_map(|n| scan(&spot, T, T + 3.0 * 86_400_000.0, move |t| turned(t, n)).into_iter().map(move |p| (n, p)))
        {
            let orbit = |t: f64| turned(t, node);
            kinds.push(p.see.clone());
            let (sun, sat) = (sun_vec(p.peak), orbit(p.peak).unwrap());
            assert!(p.rise <= p.peak && p.peak <= p.set && p.max_el >= MIN_EL);
            match p.see.as_str() {
                YES => {
                    assert!(p.rise <= p.see_from && p.see_from <= p.see_at && p.see_at <= p.see_to && p.see_to <= p.set);
                    let (sun, sat) = (sun_vec(p.see_at), orbit(p.see_at).unwrap());
                    assert!(sunlit(sat, sun) && spot.sun_el(sun) <= DARK_SUN_EL && p.see_el >= MIN_EL);
                    let l = spot.look(sat);
                    assert!((l.el - p.see_el).abs() <= 0.5 && (l.az - p.see_az).abs() <= 0.5);
                    assert!(where_to_look(&p).starts_with("LOOK "));
                }
                DAY => assert!(spot.sun_el(sun) > DARK_SUN_EL && p.see_at == 0.0),
                SHADOW => assert!((!sunlit(sat, sun) || spot.sun_el(sun) > DARK_SUN_EL) && p.see_at == 0.0),
                s => panic!("{s}"),
            }
            if p.see != YES {
                assert_eq!(where_to_look(&p), "");
            }
        }
        for s in [YES, DAY, SHADOW] {
            assert!(kinds.iter().any(|k| k == s), "London has passes of each kind in three days: no {s}");
        }
    }

    #[test]
    fn a_search_ends_when_the_orbit_does() {
        assert!(scan(&Spot::new(0.0, 0.0), T, T + 1e8, |_| None).is_empty());
    }
}
