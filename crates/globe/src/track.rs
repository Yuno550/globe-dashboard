//! Following one thing: which target is tracked, the trail it leaves, and
//! the glide that hides the jump when a new report moves a plane.

use crate::motion::{mix, smooth};
use std::collections::HashMap;

/// How long a plane takes to slide to its newly reported place.
pub const GLIDE_MS: f64 = 2500.0;
/// A jump bigger than this is a new report far away (or a bad one): snap, don't slide.
const GLIDE_MAX_DEG: f64 = 3.0;
const TRAIL_MAX: usize = 180;
/// Forget a trail nobody has updated in this long.
const TRAIL_TTL_MS: f64 = 30.0 * 60_000.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Plane(String),
    Sat(u64),
    Event(String),
    Ship(String),
}

impl Target {
    /// "plane:abc123", "sat:25544", "event:q1" (used in the page address).
    pub fn key(&self) -> String {
        match self {
            Target::Plane(id) => format!("plane:{id}"),
            Target::Sat(id) => format!("sat:{id}"),
            Target::Event(id) => format!("event:{id}"),
            Target::Ship(id) => format!("ship:{id}"),
        }
    }

    pub fn parse(s: &str) -> Option<Target> {
        let (kind, id) = s.split_once(':')?;
        if id.is_empty() || id.len() > 80 {
            return None;
        }
        match kind {
            "plane" => Some(Target::Plane(id.to_string())),
            "sat" => id.parse().ok().map(Target::Sat),
            "event" => Some(Target::Event(id.to_string())),
            "ship" => Some(Target::Ship(id.to_string())),
            _ => None,
        }
    }
}

/// Recent positions per thing, newest last: (time ms, lat, lon).
#[derive(Default)]
pub struct Trails {
    map: HashMap<String, Vec<(f64, f64, f64)>>,
}

impl Trails {
    /// Adds a point unless it repeats the last one.
    pub fn push(&mut self, id: &str, t: f64, lat: f64, lon: f64) {
        let v = self.map.entry(id.to_string()).or_default();
        if let Some(&(lt, la, lo)) = v.last() {
            if t <= lt || ((la - lat).abs() < 1e-5 && (lo - lon).abs() < 1e-5) {
                return;
            }
        }
        v.push((t, lat, lon));
        if v.len() > TRAIL_MAX {
            let cut = v.len() - TRAIL_MAX;
            v.drain(..cut);
        }
    }

    pub fn get(&self, id: &str) -> &[(f64, f64, f64)] {
        self.map.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Drops trails that stopped updating, keeping the one being followed.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn prune(&mut self, now: f64, keep: Option<&str>) {
        self.map.retain(|k, v| Some(k.as_str()) == keep || v.last().is_some_and(|p| now - p.0 < TRAIL_TTL_MS));
    }
}

/// Where each plane was drawn when its new report came in, and when.
#[derive(Default)]
pub struct Glides {
    map: HashMap<String, (f64, f64, f64)>,
}

impl Glides {
    pub fn start(&mut self, id: &str, from: (f64, f64), to: (f64, f64), t: f64) {
        let far = (from.0 - to.0).abs() > GLIDE_MAX_DEG || {
            let mut d = (from.1 - to.1).abs();
            if d > 180.0 {
                d = 360.0 - d;
            }
            d > GLIDE_MAX_DEG
        };
        if far {
            self.map.remove(id);
        } else {
            self.map.insert(id.to_string(), (from.0, from.1, t));
        }
    }

    /// The drawn place: slides from the old drawn place to `target` over GLIDE_MS.
    pub fn place(&self, id: &str, target: (f64, f64), now: f64) -> (f64, f64) {
        match self.map.get(id) {
            Some(&(la, lo, t0)) if now - t0 < GLIDE_MS => mix((la, lo), target, smooth((now - t0) / GLIDE_MS)),
            _ => target,
        }
    }

    pub fn prune(&mut self, now: f64) {
        self.map.retain(|_, g| now - g.2 < GLIDE_MS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_keys_round_trip() {
        for t in [Target::Plane("a1b2c3".into()), Target::Sat(25544), Target::Event("us7000abcd".into())] {
            assert_eq!(Target::parse(&t.key()), Some(t));
        }
        assert_eq!(Target::parse("sat:abc"), None);
        assert_eq!(Target::parse("boat:1"), None);
        assert_eq!(Target::parse("ship:230123000"), Some(Target::Ship("230123000".into())));
        assert_eq!(Target::parse("plane:"), None);
    }

    #[test]
    fn trails_skip_repeats_and_cap() {
        let mut tr = Trails::default();
        tr.push("a", 1.0, 10.0, 10.0);
        tr.push("a", 2.0, 10.0, 10.0);
        tr.push("a", 0.5, 11.0, 10.0);
        assert_eq!(tr.get("a").len(), 1);
        for i in 0..400 {
            tr.push("a", 10.0 + i as f64, 10.0 + i as f64 * 0.01, 10.0);
        }
        assert_eq!(tr.get("a").len(), TRAIL_MAX);
        tr.push("b", 1.0, 0.0, 0.0);
        tr.prune(TRAIL_TTL_MS + 1000.0, Some("b"));
        assert_eq!(tr.len(), 1);
        assert!(tr.get("a").is_empty());
    }

    #[test]
    fn glides_slide_then_settle() {
        let mut g = Glides::default();
        g.start("p", (40.0, -74.0), (40.1, -74.0), 0.0);
        let (la, _) = g.place("p", (40.1, -74.0), 0.0);
        assert!((la - 40.0).abs() < 1e-9);
        let (la, _) = g.place("p", (40.1, -74.0), GLIDE_MS / 2.0);
        assert!((la - 40.05).abs() < 1e-9);
        assert_eq!(g.place("p", (40.1, -74.0), GLIDE_MS), (40.1, -74.0));
        // A big jump snaps.
        g.start("q", (0.0, 0.0), (10.0, 0.0), 0.0);
        assert_eq!(g.place("q", (10.0, 0.0), 10.0), (10.0, 0.0));
        g.prune(GLIDE_MS + 1.0);
        assert_eq!(g.place("p", (5.0, 5.0), 1.0), (5.0, 5.0));
    }
}
