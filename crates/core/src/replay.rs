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

/// The place a saved file gives a plane signalling trouble: the pin's own words name the circle
/// it was found in, and the first circle is drawn around home.
const SQUAWK_PLACE: &str = "In the air";

impl GlobeFile {
    /// The file as it may be handed to anyone: without the home, and without what is only there
    /// because of it (its weather, air and alerts, the places nearby, the passes overhead).
    pub fn without_home(mut self) -> Self {
        let d = &mut self.data;
        let at_home = |e: &Event| e.home || e.id.starts_with("nws-");
        let gone: HashSet<String> = d.events.iter().filter(|e| at_home(e)).map(|e| e.id.clone()).collect();
        let mut names: HashSet<String> = d.events.iter().filter(|e| at_home(e)).map(|e| e.place.clone()).collect();
        names.insert(std::mem::take(&mut d.home.name));
        names.remove("");
        (d.home.lat, d.home.lon) = (0.0, 0.0);
        d.passes.clear();
        d.pois.clear();
        for e in d.events.iter().filter(|e| at_home(e)) {
            let mut less = |k: &str| {
                if let Some(n) = d.counts.get_mut(k) {
                    *n = n.saturating_sub(1);
                }
            };
            less(&e.kind);
            if e.mood != "weather" {
                less(&e.mood);
            }
        }
        d.events.retain(|e| !at_home(e));
        d.alerts.retain(|id| !gone.contains(id));
        // The only alerts counted for "unusual activity" are the ones at home.
        d.side.retain(|s| !gone.contains(&s.id) && !s.id.starts_with("nws-") && !s.id.starts_with("unusual-alert@"));
        d.dossiers.retain(|x| !gone.contains(&x.id));
        for x in &mut d.dossiers {
            let counts = &mut x.counts;
            x.items.retain(|i| {
                let keep = !i.open.strip_prefix("event:").is_some_and(|id| gone.contains(id));
                if let Some(n) = counts.get_mut(&i.kind).filter(|_| !keep) {
                    *n = n.saturating_sub(1);
                }
                keep
            });
            counts.retain(|_, n| *n > 0);
        }
        // A feed's note names the circles that failed ("missing: Queens, NYC").
        for s in d.sources.values_mut().filter(|s| names.iter().any(|n| s.note.contains(n.as_str()))) {
            s.note.clear();
        }
        // The planes come circle by circle, home's first.
        d.planes.sort_by(|a, b| a.id.cmp(&b.id));
        self.history.events.retain(|s| !at_home(&s.event));
        self.history.old.clear();
        for e in d.events.iter_mut().chain(self.history.events.iter_mut().map(|s| &mut s.event)).filter(|e| e.kind == "squawk") {
            e.place = SQUAWK_PLACE.into();
        }
        self
    }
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

    #[test]
    fn a_shared_file_has_no_home_in_it() {
        use crate::model::{Dossier, DossierItem, Home, Pass, Poi, SideItem};
        let e =
            |id: &str, kind: &str, home: bool| Event { id: id.into(), kind: kind.into(), mood: "bad".into(), home, ..Default::default() };
        let item = |open: &str, kind: &str| DossierItem { open: open.into(), kind: kind.into(), ..Default::default() };
        let mut d = GlobeData {
            home: Home { name: "Queens, NYC".into(), lat: 40.68, lon: -73.84, miles: true },
            events: vec![e("nws-1", "alert", true), e("air-home", "air", true), e("q", "quake", false)],
            alerts: vec!["nws-1".into(), "q".into()],
            side: vec![SideItem { id: "nws-1".into(), ..Default::default() }, SideItem { id: "kev-1".into(), ..Default::default() }],
            passes: vec![Pass::default()],
            pois: vec![Poi::default()],
            ..Default::default()
        };
        d.counts = [("alert", 1), ("air", 1), ("quake", 1), ("bad", 3)].map(|(k, n)| (k.to_string(), n)).into();
        let q = Dossier {
            id: "q".into(),
            items: vec![item("event:q", "quake"), item("event:air-home", "air")],
            counts: [("air".to_string(), 1)].into(),
            ..Default::default()
        };
        d.dossiers = vec![Dossier { id: "nws-1".into(), ..Default::default() }, q];
        let mut h = History::default();
        h.record(&d, 1000.0);
        h.old.insert("air-home".into(), 1000.0);
        let f = GlobeFile { data: d, history: h, ..Default::default() }.without_home();
        assert!(f.data.home.is_unset() && f.data.home.miles, "the units stay");
        assert!(f.data.passes.is_empty() && f.data.pois.is_empty() && f.history.old.is_empty());
        assert_eq!(f.data.events.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["q"], "the world's items stay");
        assert_eq!(f.history.events.iter().map(|s| s.event.id.as_str()).collect::<Vec<_>>(), ["q"]);
        assert_eq!((f.data.alerts.len(), f.data.side.len(), f.data.side[0].id.as_str()), (1, 1, "kev-1"));
        assert_eq!((f.data.counts["alert"], f.data.counts["quake"], f.data.counts["bad"]), (0, 1, 1));
        assert_eq!((f.data.dossiers.len(), f.data.dossiers[0].items.len(), f.data.dossiers[0].counts.len()), (1, 1, 0));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn a_file_saved_with_a_home_still_opens() {
        let old = r#"{"format":"globe-dashboard-replay","version":1,"exported_at":5.0,
            "data":{"home":{"name":"Oslo","lat":59.9,"lon":10.7,"miles":false},"passes":[{"sat":25544,"name":"ISS"}]},
            "history":{"events":[{"first_seen":1.0,"event":{"id":"a","kind":"quake"}}],"ticks":[]}}"#;
        let f: GlobeFile = serde_json::from_str(old).unwrap();
        assert!(!f.data.home.is_unset());
        assert_eq!((f.data.home.name.as_str(), f.data.passes.len(), f.history.events.len()), ("Oslo", 1, 1));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn file_round_trip() {
        let f = GlobeFile { format: FORMAT.into(), version: 1, ..Default::default() };
        let back: GlobeFile = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back.format, FORMAT);
    }
}
