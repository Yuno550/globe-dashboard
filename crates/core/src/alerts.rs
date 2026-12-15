//! Which pins may pop up as a notification. v1 popped up to nine at once,
//! which was too many. The rules now:
//!
//! - When the page opens: at most 3, the worst bad news, the best good
//!   news and the worst weather (weather only if it is a real heads-up).
//! - After that: only new items at level 2 or more (weather needs level 3),
//!   at most one every two minutes. The rest fold into one "N more" card.
//! - Quiet mode pops nothing and only counts.

use crate::model::Event;
use std::collections::HashSet;

pub const GAP_MS: f64 = 120_000.0;
pub const OPENING_MAX: usize = 3;

fn rank(a: &Event, b: &Event) -> std::cmp::Ordering {
    b.level.cmp(&a.level).then(b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal))
}

/// Whether a new item is loud enough to pop on its own.
pub fn qualifies(e: &Event) -> bool {
    if e.kind == "weather" {
        e.level >= 3
    } else {
        e.level >= 2
    }
}

/// The few ids that pop when the page opens.
pub fn opening_picks(events: &[Event]) -> Vec<String> {
    let mut bad: Vec<&Event> = events.iter().filter(|e| e.mood == "bad" && e.kind != "weather" && e.level >= 1).collect();
    let mut good: Vec<&Event> = events.iter().filter(|e| e.mood == "good").collect();
    let mut wx: Vec<&Event> = events.iter().filter(|e| e.kind == "weather" && e.level >= 2).collect();
    bad.sort_by(|a, b| rank(a, b));
    good.sort_by(|a, b| rank(a, b));
    wx.sort_by(|a, b| rank(a, b));
    let mut out: Vec<String> = Vec::new();
    for e in [bad.first(), good.first(), wx.first()].into_iter().flatten() {
        if !out.contains(&e.id) && out.len() < OPENING_MAX {
            out.push(e.id.clone());
        }
    }
    out
}

/// Remembers what was already seen and when the last pop was.
#[derive(Debug, Default)]
pub struct Gate {
    seen: HashSet<String>,
    last_pop: f64,
    /// New loud items that didn't get their own pop.
    pub folded: Vec<String>,
}

impl Gate {
    pub fn new() -> Self {
        Self { seen: HashSet::new(), last_pop: f64::NEG_INFINITY, folded: Vec::new() }
    }

    /// Marks everything on screen as seen, so only later items can pop.
    pub fn prime(&mut self, events: &[Event], now_ms: f64) {
        for e in events {
            self.seen.insert(e.id.clone());
        }
        self.last_pop = now_ms;
    }

    /// Called after each refresh. Returns the one id to pop now, if any.
    pub fn offer(&mut self, events: &[Event], now_ms: f64, quiet: bool) -> Option<String> {
        let mut fresh: Vec<&Event> = events.iter().filter(|e| !self.seen.contains(&e.id) && qualifies(e)).collect();
        for e in events {
            self.seen.insert(e.id.clone());
        }
        fresh.sort_by(|a, b| rank(a, b));
        let mut pop = None;
        if !quiet && now_ms - self.last_pop >= GAP_MS {
            if let Some(first) = fresh.first() {
                pop = Some(first.id.clone());
                self.last_pop = now_ms;
            }
        }
        for e in fresh {
            if Some(&e.id) != pop.as_ref() && !self.folded.contains(&e.id) {
                self.folded.push(e.id.clone());
            }
        }
        pop
    }

    /// The "N more" card was opened or dismissed.
    pub fn clear_folded(&mut self) {
        self.folded.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: &str, kind: &str, mood: &str, level: u8, t: f64) -> Event {
        Event { id: id.into(), kind: kind.into(), mood: mood.into(), level, t, ..Default::default() }
    }

    #[test]
    fn opening_is_three_at_most_and_mixed() {
        let events = vec![
            ev("q1", "quake", "bad", 3, 1.0),
            ev("q2", "quake", "bad", 3, 2.0),
            ev("n1", "news", "bad", 2, 3.0),
            ev("g1", "news", "good", 2, 1.0),
            ev("g2", "news", "good", 1, 5.0),
            ev("w1", "weather", "weather", 2, 1.0),
            ev("w2", "weather", "weather", 0, 1.0),
        ];
        let picks = opening_picks(&events);
        assert_eq!(picks, vec!["q2", "g1", "w1"]);
    }

    #[test]
    fn mild_weather_does_not_open() {
        let events = vec![ev("w", "weather", "weather", 1, 1.0), ev("g", "news", "good", 1, 1.0)];
        assert_eq!(opening_picks(&events), vec!["g"]);
    }

    #[test]
    fn one_pop_per_two_minutes_and_the_rest_fold() {
        let mut gate = Gate::new();
        let first = vec![ev("a", "quake", "bad", 3, 1.0)];
        gate.prime(&first, 0.0);
        // Too soon after opening: nothing pops, the new loud one folds.
        let second = vec![ev("a", "quake", "bad", 3, 1.0), ev("b", "news", "bad", 2, 2.0)];
        assert_eq!(gate.offer(&second, 60_000.0, false), None);
        assert_eq!(gate.folded, vec!["b"]);
        // Later: the next new one pops, quiet items never do.
        let third = vec![ev("c", "news", "bad", 3, 3.0), ev("d", "news", "bad", 1, 4.0), ev("e", "weather", "weather", 2, 4.0)];
        assert_eq!(gate.offer(&third, 200_000.0, false).as_deref(), Some("c"));
        assert_eq!(gate.folded, vec!["b"]);
        // Seen items never pop twice.
        assert_eq!(gate.offer(&third, 900_000.0, false), None);
    }

    #[test]
    fn quiet_mode_only_counts() {
        let mut gate = Gate::new();
        gate.prime(&[], 0.0);
        let evs = vec![ev("x", "quake", "bad", 3, 1.0), ev("y", "weather", "weather", 3, 1.0)];
        assert_eq!(gate.offer(&evs, 1e9, true), None);
        assert_eq!(gate.folded.len(), 2);
        gate.clear_folded();
        assert!(gate.folded.is_empty());
    }
}
