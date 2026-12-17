//! Which pins may pop up as a notification. v1 popped up to nine at once,
//! which was too many. The rules now:
//!
//! - When the page opens: at most 3, the worst bad news, the best good
//!   news and the worst weather (weather only if it is a real heads-up).
//! - After that: only new items at level 2 or more (weather needs level 3),
//!   at most one every two minutes. The rest fold into one "N more" card.
//! - Quiet mode pops nothing and only counts.
//! - Tuning from local use: a kind of alert that pops five times in a row
//!   without being opened needs one level more to pop; ten times, two levels.
//!   Opening one of that kind undoes it. Tuning only ever makes alerts
//!   rarer, so it stays inside the caps above.

use crate::model::Event;
use std::collections::{BTreeMap, HashSet};

pub const GAP_MS: f64 = 120_000.0;
pub const OPENING_MAX: usize = 3;

fn rank(a: &Event, b: &Event) -> std::cmp::Ordering {
    b.level.cmp(&a.level).then(b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal))
}

/// Whether a new item is loud enough to pop on its own.
pub fn qualifies(e: &Event) -> bool {
    e.level >= base_level(&e.kind)
}

fn base_level(kind: &str) -> u8 {
    if kind == "weather" {
        3
    } else {
        2
    }
}

/// How many pops in a row went unopened, per kind of alert. Kept on this
/// computer only (the page saves it as text).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Tuning {
    ignored: BTreeMap<String, u32>,
}

const TUNING_KINDS_MAX: usize = 32;

impl Tuning {
    /// Reads `kind|count` lines; anything else is skipped.
    pub fn parse(text: &str) -> Self {
        let mut t = Self::default();
        for line in text.lines().take(TUNING_KINDS_MAX) {
            let mut it = line.split('|');
            let (Some(k), Some(n)) = (it.next(), it.next()) else { continue };
            let k: String = k.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(24).collect();
            if let (false, Ok(n)) = (k.is_empty(), n.trim().parse::<u32>()) {
                t.ignored.insert(k, n.min(99));
            }
        }
        t
    }

    pub fn to_text(&self) -> String {
        self.ignored.iter().filter(|(_, n)| **n > 0).map(|(k, n)| format!("{k}|{n}\n")).collect()
    }

    /// Extra levels this kind needs before it pops (0, 1 or 2).
    pub fn extra(&self, kind: &str) -> u8 {
        match self.ignored.get(kind).copied().unwrap_or(0) {
            n if n >= 10 => 2,
            n if n >= 5 => 1,
            _ => 0,
        }
    }

    /// An alert of this kind went by without being opened. Returns true when
    /// that just made the kind quieter, so the page can say so once.
    pub fn ignored(&mut self, kind: &str) -> bool {
        if kind.is_empty() || (!self.ignored.contains_key(kind) && self.ignored.len() >= TUNING_KINDS_MAX) {
            return false;
        }
        let before = self.extra(kind);
        let n = self.ignored.entry(kind.to_string()).or_insert(0);
        *n = (*n + 1).min(99);
        self.extra(kind) > before
    }

    /// Something of this kind was opened: back to the normal level. Returns
    /// true when it had been quieter.
    pub fn opened(&mut self, kind: &str) -> bool {
        let was = self.extra(kind) > 0;
        self.ignored.remove(kind);
        was
    }

    /// Kinds that are quieter than normal, with their extra levels.
    pub fn quieter(&self) -> Vec<(String, u8)> {
        self.ignored.keys().map(|k| (k.clone(), self.extra(k))).filter(|(_, x)| *x > 0).collect()
    }

    pub fn qualifies(&self, e: &Event) -> bool {
        e.level >= base_level(&e.kind).saturating_add(self.extra(&e.kind))
    }
}

/// The few ids that pop when the page opens.
pub fn opening_picks(events: &[Event]) -> Vec<String> {
    let mut bad: Vec<&Event> = events.iter().filter(|e| e.mood == "bad" && e.kind != "weather" && e.level >= 1).collect();
    let mut good: Vec<&Event> = events.iter().filter(|e| e.mood == "good").collect();
    let mut wx: Vec<&Event> = events.iter().filter(|e| matches!(e.kind.as_str(), "weather" | "wxalert" | "air") && e.level >= 2).collect();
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
    /// Learned from what gets opened and what goes by unopened.
    pub tuning: Tuning,
}

impl Gate {
    pub fn new() -> Self {
        Self { seen: HashSet::new(), last_pop: f64::NEG_INFINITY, folded: Vec::new(), tuning: Tuning::default() }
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
        let mut fresh: Vec<&Event> = events.iter().filter(|e| !self.seen.contains(&e.id) && self.tuning.qualifies(e)).collect();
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

    #[test]
    fn opening_picks_take_weather_alerts_and_bad_air() {
        let ev = |id: &str, kind: &str, level: u8| Event {
            id: id.into(),
            kind: kind.into(),
            mood: "weather".into(),
            level,
            ..Default::default()
        };
        assert_eq!(opening_picks(&[ev("ca-1", "wxalert", 3)]), vec!["ca-1".to_string()]);
        assert_eq!(opening_picks(&[ev("air-1", "air", 2)]), vec!["air-1".to_string()]);
        assert!(opening_picks(&[ev("ca-2", "wxalert", 1)]).is_empty());
    }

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

    #[test]
    fn tuning_only_makes_alerts_rarer_and_opening_undoes_it() {
        let mut t = Tuning::default();
        let storm = ev("s", "storm", "bad", 2, 1.0);
        assert!(t.qualifies(&storm));
        for i in 0..4 {
            assert!(!t.ignored("storm"), "{i}");
        }
        assert!(t.ignored("storm"), "fifth unopened pop makes storms quieter");
        assert!(!t.qualifies(&storm));
        assert!(t.qualifies(&ev("s2", "storm", "bad", 3, 1.0)));
        for _ in 0..5 {
            t.ignored("storm");
        }
        assert_eq!(t.extra("storm"), 2);
        // Never quieter than two levels, and other kinds are untouched.
        for _ in 0..50 {
            t.ignored("storm");
        }
        assert_eq!(t.extra("storm"), 2);
        assert!(t.qualifies(&ev("q", "quake", "bad", 2, 1.0)));
        let back = Tuning::parse(&t.to_text());
        assert_eq!(back, t);
        assert!(t.opened("storm"));
        assert!(t.qualifies(&storm));
        assert_eq!(t.to_text(), "");
    }

    #[test]
    fn tuning_text_is_cleaned() {
        let t = Tuning::parse("storm|7\n<b>x</b>|3\nbad line\nquake|nope\n");
        assert_eq!(t.extra("storm"), 1);
        assert_eq!(t.quieter(), vec![("storm".to_string(), 1)]);
        assert_eq!(t.extra("bxb"), 0);
    }

    #[test]
    fn gate_uses_tuning() {
        let mut gate = Gate::new();
        gate.prime(&[], 0.0);
        for _ in 0..5 {
            gate.tuning.ignored("news");
        }
        let evs = vec![ev("n", "news", "bad", 2, 1.0)];
        assert_eq!(gate.offer(&evs, 1e9, false), None);
        assert!(gate.folded.is_empty(), "too quiet to pop is not folded either");
    }
}
