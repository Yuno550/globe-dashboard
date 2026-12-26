//! "While you were away" and the .globe replay file. The server notes each new
//! item when it first shows up, and a few counts every 5 minutes, for a week.
//! The page replays them; a .globe file carries them with the data, offline.

use crate::model::{Event, GlobeData};
#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const KEEP_MS: f64 = 7.0 * 86_400_000.0;
pub const MAX_EVENTS: usize = 6000;
pub const FORMAT: &str = "globe-dashboard-replay";

/// Counts at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Tick {
    pub t: f64,
    pub planes: u32,
    pub ships: u32,
    pub strikes: u32,
    pub sats: u32,
    pub bad: u32,
    pub good: u32,
}

/// An item and when the app first saw it.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Seen {
    pub first_seen: f64,
    pub event: Event,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct History {
    pub events: Vec<Seen>,
    pub ticks: Vec<Tick>,
    /// Items past the week (or over the cap) that a feed still lists, and when it last did, so
    /// a volcano on alert for a month doesn't turn up as new again every week.
    pub old: BTreeMap<String, f64>,
}

/// The .globe file: a replay that needs no network.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct GlobeFile {
    pub format: String,
    pub version: u32,
    pub exported_at: f64,
    pub data: GlobeData,
    pub history: History,
}

impl History {
    /// Adds what's new in this data and one tick, and forgets what's past a week.
    pub fn record(&mut self, d: &GlobeData, now: f64) {
        for e in &d.events {
            if let Some(last) = self.old.get_mut(&e.id) {
                *last = now;
            }
        }
        self.old.retain(|_, last| now - *last < KEEP_MS);
        let have: HashSet<String> = self.events.iter().map(|s| s.event.id.clone()).chain(self.old.keys().cloned()).collect();
        for e in d.events.iter().filter(|e| e.kind != "weather" && !have.contains(&e.id)) {
            let mut e = e.clone();
            e.raw.clear();
            e.detail = e.detail.chars().take(400).collect();
            self.events.push(Seen { first_seen: now, event: e });
        }
        self.ticks.push(Tick {
            t: now,
            planes: d.planes.len() as u32,
            ships: d.ships.len() as u32,
            strikes: d.strikes.len() as u32,
            sats: d.sats.len() as u32,
            bad: d.counts.get("bad").copied().unwrap_or(0),
            good: d.counts.get("good").copied().unwrap_or(0),
        });
        self.ticks.retain(|s| now - s.t < KEEP_MS);
        let over = self.events.len().saturating_sub(MAX_EVENTS);
        let listed: HashSet<&str> = d.events.iter().map(|e| e.id.as_str()).collect();
        let mut i = 0;
        let old = &mut self.old;
        self.events.retain(|s| {
            i += 1;
            let keep = i > over && now - s.first_seen < KEEP_MS;
            if !keep && listed.contains(s.event.id.as_str()) {
                old.insert(s.event.id.clone(), now);
            }
            keep
        });
    }

    pub fn since(&self, t: f64) -> History {
        History {
            events: self.events.iter().filter(|s| s.first_seen > t).cloned().collect(),
            ticks: self.ticks.iter().filter(|s| s.t > t).cloned().collect(),
            ..Default::default()
        }
    }

    /// The span the history covers, or None when it's empty.
    pub fn span(&self) -> Option<(f64, f64)> {
        let times = self.events.iter().map(|s| s.first_seen).chain(self.ticks.iter().map(|t| t.t));
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for t in times {
            lo = lo.min(t);
            hi = hi.max(t);
        }
        (lo <= hi).then_some((lo, hi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_new_items_once() {
        let mut h = History::default();
        let e = Event { id: "a".into(), kind: "quake".into(), ..Default::default() };
        let w = Event { id: "w".into(), kind: "weather".into(), ..Default::default() };
        let d = GlobeData { events: vec![e, w], ..Default::default() };
        h.record(&d, 1000.0);
        h.record(&d, 2000.0);
        assert_eq!(h.events.len(), 1, "seen once, weather left out");
        assert_eq!(h.events[0].first_seen, 1000.0);
        assert_eq!(h.ticks.len(), 2);
        assert_eq!(h.span(), Some((1000.0, 2000.0)));
        assert_eq!(h.since(1500.0).events.len(), 0);
        assert_eq!(h.since(500.0).events.len(), 1);
        h.record(&GlobeData::default(), 1000.0 + KEEP_MS + 1.0);
        assert!(h.events.is_empty(), "a week later it's forgotten");
    }

    #[test]
    fn a_long_lasting_item_is_new_only_once() {
        let mut h = History::default();
        let volcano = Event { id: "v".into(), kind: "volcano".into(), ..Default::default() };
        let d = GlobeData { events: vec![volcano], ..Default::default() };
        let day = 86_400_000.0;
        for i in 0..30 {
            h.record(&d, (1 + i) as f64 * day);
        }
        assert!(h.events.is_empty(), "first seen a month ago, so not news");
        assert!(h.since(20.0 * day).events.is_empty());
        // Gone for over a week, then back: news again.
        h.record(&GlobeData::default(), 40.0 * day);
        h.record(&d, 41.0 * day);
        assert_eq!(h.since(40.0 * day).events.len(), 1);
    }

    #[test]
    fn items_cut_at_the_cap_dont_come_back_as_new() {
        let mut h = History::default();
        let e = |i: usize| Event { id: format!("e{i}"), kind: "buoy".into(), ..Default::default() };
        let d = GlobeData { events: (0..MAX_EVENTS + 50).map(e).collect(), ..Default::default() };
        h.record(&d, 1000.0);
        assert_eq!(h.events.len(), MAX_EVENTS);
        h.record(&d, 2000.0);
        assert!(h.since(1500.0).events.is_empty());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn file_round_trip() {
        let f = GlobeFile { format: FORMAT.into(), version: 1, ..Default::default() };
        let back: GlobeFile = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back.format, FORMAT);
    }
}
