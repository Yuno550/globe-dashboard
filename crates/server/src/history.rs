//! "While you were away": the server notes each new item when it first shows
//! up, and a few counts every 5 minutes, for the last 7 days. The page asks
//! for what's new since you last looked and can replay it. Export writes all of
//! it, with the current data, into one .globe file that replays offline.

use globe_core::model::{Event, GlobeData};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const KEEP_MS: f64 = 7.0 * 86_400_000.0;
pub const MAX_EVENTS: usize = 6000;
pub const EVERY_MS: u64 = 5 * 60_000;

/// Counts at one moment.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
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
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Seen {
    pub first_seen: f64,
    pub event: Event,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct History {
    pub events: Vec<Seen>,
    pub ticks: Vec<Tick>,
}

/// The .globe file: a replay that needs no network.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobeFile {
    pub format: String,
    pub version: u32,
    pub exported_at: f64,
    pub data: GlobeData,
    pub history: History,
}

pub const FORMAT: &str = "globe-dashboard-replay";

impl History {
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Adds what's new in this build and one tick, and forgets what's past a week.
    pub fn record(&mut self, d: &GlobeData, now: f64) {
        let have: HashSet<String> = self.events.iter().map(|s| s.event.id.clone()).collect();
        for e in d.events.iter().filter(|e| e.kind != "weather" && !have.contains(&e.id)) {
            let mut e = e.clone();
            e.raw.clear();
            e.detail = globe_core::text::clip(&e.detail, 400);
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
        self.events.retain(|s| now - s.first_seen < KEEP_MS);
        self.ticks.retain(|s| now - s.t < KEEP_MS);
        if self.events.len() > MAX_EVENTS {
            let cut = self.events.len() - MAX_EVENTS;
            self.events.drain(..cut);
        }
    }

    pub fn since(&self, t: f64) -> History {
        History {
            events: self.events.iter().filter(|s| s.first_seen > t).cloned().collect(),
            ticks: self.ticks.iter().filter(|s| s.t > t).cloned().collect(),
        }
    }
}

/// Writes the file through a temporary copy so a crash never leaves half a file.
pub async fn save(path: &Path, h: &History) {
    let Ok(b) = serde_json::to_vec(h) else { return };
    if let Some(dir) = path.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    let tmp = path.with_extension("part");
    if tokio::fs::write(&tmp, &b).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, path).await;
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
        let d = GlobeData { events: vec![e.clone(), w], ..Default::default() };
        h.record(&d, 1000.0);
        h.record(&d, 2000.0);
        assert_eq!(h.events.len(), 1, "seen once, weather left out");
        assert_eq!(h.events[0].first_seen, 1000.0);
        assert_eq!(h.ticks.len(), 2);
        assert_eq!(h.since(1500.0).events.len(), 0);
        assert_eq!(h.since(500.0).events.len(), 1);
        h.record(&GlobeData::default(), 1000.0 + KEEP_MS + 1.0);
        assert!(h.events.is_empty(), "a week later it's forgotten");
        let f = GlobeFile { format: FORMAT.into(), version: 1, history: h.clone(), ..Default::default() };
        let back: GlobeFile = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(back.format, FORMAT);
    }
}
