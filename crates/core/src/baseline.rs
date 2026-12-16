//! 30-day baselines: how many new items of each kind usually show up in each
//! patch of the globe per day, so a sudden jump can be flagged as "Unusual
//! activity". Plain counting, no AI. Kept on this computer only.
//!
//! The globe is cut into 15-degree squares. A square is flagged when today's
//! count (so far) is at least 5, and more than the usual day by three
//! standard deviations, once there are at least 7 days to compare with.

use crate::model::{Event, SideItem};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const DAYS: usize = 30;
pub const MIN_DAYS: usize = 7;
pub const MIN_COUNT: u32 = 5;
const CELL: f64 = 15.0;
const DAY_MS: f64 = 86_400_000.0;
/// Kinds worth counting. Weather pins are refreshed snapshots, not new items.
const KINDS: &[&str] = &["quake", "news", "hazard", "storm", "flood", "alert"];
const SEEN_MAX: usize = 20_000;

#[derive(Debug, Default, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(default))]
pub struct Baselines {
    /// Past days, oldest first: (day number, counts by "kind@cell").
    pub days: VecDeque<(i64, BTreeMap<String, u32>)>,
    pub today: i64,
    pub counts: BTreeMap<String, u32>,
    /// A place name seen today in each square, for the label.
    pub names: BTreeMap<String, String>,
    pub seen: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Unusual {
    pub key: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub place: String,
    pub today: u32,
    pub usual: f64,
    pub days: usize,
}

fn cell(lat: f64, lon: f64) -> (i32, i32) {
    let la = ((lat.clamp(-90.0, 89.999) + 90.0) / CELL).floor() as i32;
    let lo = ((crate::geo::wrap_lon(lon) + 180.0) / CELL).floor().min(23.0) as i32;
    (la, lo)
}

fn key(kind: &str, lat: f64, lon: f64) -> String {
    let (a, b) = cell(lat, lon);
    format!("{kind}@{a},{b}")
}

fn centre(k: &str) -> Option<(String, f64, f64)> {
    let (kind, c) = k.split_once('@')?;
    let (a, b) = c.split_once(',')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    Some((kind.to_string(), a * CELL - 90.0 + CELL / 2.0, b * CELL - 180.0 + CELL / 2.0))
}

fn area(lat: f64, lon: f64) -> String {
    let ns = if lat >= 0.0 { "N" } else { "S" };
    let ew = if lon >= 0.0 { "E" } else { "W" };
    format!("the area around {:.0}°{ns} {:.0}°{ew}", lat.abs(), lon.abs())
}

impl Baselines {
    /// Counts items not seen before. Call it every few minutes.
    pub fn add(&mut self, events: &[Event], now_ms: f64) {
        let day = (now_ms / DAY_MS).floor() as i64;
        if self.today == 0 {
            self.today = day;
        }
        if day != self.today {
            let done = std::mem::take(&mut self.counts);
            // Days with no data at all (the app was off) are skipped, not counted as zero.
            if !done.is_empty() || !self.seen.is_empty() {
                self.days.push_back((self.today, done));
            }
            while self.days.len() > DAYS || self.days.front().is_some_and(|(d, _)| day - d > DAYS as i64) {
                self.days.pop_front();
            }
            self.today = day;
            self.names.clear();
            self.seen.clear();
        }
        for e in events.iter().filter(|e| !e.sample && KINDS.contains(&e.kind.as_str())) {
            if self.seen.len() >= SEEN_MAX || !self.seen.insert(e.id.clone()) {
                continue;
            }
            let k = key(&e.kind, e.lat, e.lon);
            *self.counts.entry(k.clone()).or_insert(0) += 1;
            if !e.place.is_empty() {
                self.names.insert(k, e.place.chars().take(60).collect());
            }
        }
    }

    /// Squares where today is far above the usual day.
    pub fn unusual(&self) -> Vec<Unusual> {
        let n = self.days.len();
        if n < MIN_DAYS {
            return vec![];
        }
        let mut out = vec![];
        for (k, &today) in &self.counts {
            if today < MIN_COUNT {
                continue;
            }
            let vals: Vec<f64> = self.days.iter().map(|(_, m)| m.get(k).copied().unwrap_or(0) as f64).collect();
            let mean = vals.iter().sum::<f64>() / n as f64;
            let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
            let limit = mean + 3.0 * var.sqrt().max(1.0);
            if (today as f64) > limit {
                let Some((kind, lat, lon)) = centre(k) else { continue };
                let place = self.names.get(k).cloned().unwrap_or_else(|| area(lat, lon));
                out.push(Unusual { key: k.clone(), kind, lat, lon, place, today, usual: mean, days: n });
            }
        }
        out.sort_by(|a, b| (b.today as f64 - b.usual).partial_cmp(&(a.today as f64 - a.usual)).unwrap_or(std::cmp::Ordering::Equal));
        out.truncate(5);
        out
    }
}

fn plural(kind: &str, n: u32) -> String {
    let word = match kind {
        "quake" => "earthquakes",
        "news" => "news items",
        "hazard" => "hazard reports",
        "storm" => "storm reports",
        "flood" => "flood reports",
        "alert" => "alerts",
        _ => "items",
    };
    format!("{n} {word}")
}

impl Unusual {
    pub fn to_side(&self, now_ms: f64, sample: bool) -> SideItem {
        SideItem {
            id: format!("unusual-{}", self.key),
            kind: "unusual".into(),
            level: 2,
            title: format!("Unusual activity: {} near {} today", plural(&self.kind, self.today), self.place),
            sub: format!("Usually about {:.0} a day (last {} days)", self.usual, self.days),
            t: now_ms,
            source: "30-day baseline on this computer".into(),
            fetched_at: now_ms,
            sample,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(id: &str, lat: f64, lon: f64) -> Event {
        Event { id: id.into(), kind: "quake".into(), lat, lon, place: "Hokkaido, Japan".into(), ..Default::default() }
    }

    #[test]
    fn flags_a_spike_after_a_week_only() {
        let mut b = Baselines::default();
        let day0 = 20_000.0 * DAY_MS;
        // Ten quiet days: one or two quakes a day near Japan.
        for d in 0..10 {
            let evs: Vec<Event> = (0..(1 + d % 2)).map(|i| q(&format!("d{d}-{i}"), 43.0, 142.0)).collect();
            b.add(&evs, day0 + d as f64 * DAY_MS + 1000.0);
        }
        // Today: nine.
        let today: Vec<Event> = (0..9).map(|i| q(&format!("t{i}"), 43.0, 142.0)).collect();
        b.add(&today, day0 + 10.0 * DAY_MS + 5000.0);
        // Same items again: not counted twice.
        b.add(&today, day0 + 10.0 * DAY_MS + 6000.0);
        let u = b.unusual();
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].today, 9);
        assert_eq!(u[0].days, 10);
        let s = u[0].to_side(0.0, false);
        assert!(s.title.contains("9 earthquakes near Hokkaido"), "{}", s.title);
        assert!(s.sub.contains("about 2"), "{}", s.sub);
    }

    #[test]
    fn needs_seven_days_and_five_items() {
        let mut b = Baselines::default();
        let day0 = 20_000.0 * DAY_MS;
        for d in 0..5 {
            b.add(&[q(&format!("d{d}"), 10.0, 10.0)], day0 + d as f64 * DAY_MS);
        }
        let spike: Vec<Event> = (0..20).map(|i| q(&format!("t{i}"), 10.0, 10.0)).collect();
        b.add(&spike, day0 + 5.0 * DAY_MS);
        assert!(b.unusual().is_empty(), "too few days yet");
        let mut c = Baselines::default();
        for d in 0..10 {
            c.add(&[q(&format!("x{d}"), 10.0, 10.0)], day0 + d as f64 * DAY_MS);
        }
        let small: Vec<Event> = (0..4).map(|i| q(&format!("s{i}"), 10.0, 10.0)).collect();
        c.add(&small, day0 + 10.0 * DAY_MS);
        assert!(c.unusual().is_empty(), "four is never unusual");
    }

    #[test]
    fn keeps_thirty_days_and_skips_samples() {
        let mut b = Baselines::default();
        let day0 = 20_000.0 * DAY_MS;
        for d in 0..45 {
            b.add(&[q(&format!("d{d}"), 0.0, 0.0)], day0 + d as f64 * DAY_MS);
        }
        assert_eq!(b.days.len(), DAYS);
        let mut s = q("sample", 0.0, 0.0);
        s.sample = true;
        let before = b.counts.clone();
        b.add(&[s], day0 + 44.0 * DAY_MS);
        assert_eq!(b.counts, before);
    }

    #[test]
    fn cells_wrap_and_clamp() {
        assert_eq!(cell(90.0, 180.0), cell(89.999, -180.0));
        assert_eq!(key("quake", -90.0, -180.0), "quake@0,0");
        let (_, la, lo) = centre("quake@0,0").unwrap();
        assert_eq!((la, lo), (-82.5, -172.5));
    }
}
