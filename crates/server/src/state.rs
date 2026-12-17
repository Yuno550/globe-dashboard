//! What each source last gave us, and whether it's fresh.

use crate::sources::{Id, Out, ALL};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Slot {
    /// loading, ok, stale, error, off
    pub status: String,
    pub updated_at: f64,
    pub note: String,
    pub out: Out,
    pub latency_ms: f64,
    pub fails: u32,
    pub breaker: String,
    pub next_at: f64,
    /// Loaded from the disk cache at start-up and not refetched yet.
    pub cached: bool,
}

#[derive(Default)]
pub struct Store {
    slots: RwLock<HashMap<Id, Slot>>,
}

/// Moves each item's raw copy into the feed's raw list, so the globe JSON stays small.
fn take_raw(out: &mut Out) {
    for e in &mut out.events {
        if !e.raw.is_empty() {
            out.raw.insert(e.id.clone(), std::mem::take(&mut e.raw));
        }
    }
    for s in &mut out.side {
        if !s.raw.is_empty() {
            out.raw.insert(s.id.clone(), std::mem::take(&mut s.raw));
        }
    }
}

impl Store {
    /// A copy of one feed's slot. Camera feeds hold thousands of cameras, so
    /// prefer `with` or `read` where a look is enough.
    pub fn get(&self, id: Id) -> Option<Slot> {
        self.slots.read().ok()?.get(&id).cloned()
    }

    /// Looks at one feed's slot without copying it.
    pub fn with<R>(&self, id: Id, f: impl FnOnce(&Slot) -> R) -> Option<R> {
        let m = self.slots.read().ok()?;
        m.get(&id).map(f)
    }

    /// Looks at every slot under one lock, without copying them.
    pub fn read<R>(&self, f: impl FnOnce(&HashMap<Id, Slot>) -> R) -> Option<R> {
        let m = self.slots.read().ok()?;
        Some(f(&m))
    }

    pub fn set_ok(&self, id: Id, mut out: Out, now: f64, latency_ms: f64, next_at: f64) {
        take_raw(&mut out);
        if let Ok(mut m) = self.slots.write() {
            let note = out.note.clone();
            m.insert(
                id,
                Slot {
                    status: "ok".into(),
                    updated_at: now,
                    note,
                    out,
                    latency_ms,
                    fails: 0,
                    breaker: "closed".into(),
                    next_at,
                    cached: false,
                },
            );
        }
    }

    /// Keeps the last good data and marks it stale, so a hiccup doesn't empty the globe.
    pub fn set_err(&self, id: Id, err: String, fails: u32, breaker: &str, next_at: f64) {
        if let Ok(mut m) = self.slots.write() {
            let slot = m.entry(id).or_default();
            slot.status = if slot.updated_at > 0.0 { "stale".into() } else { "error".into() };
            slot.note = err;
            slot.fails = fails;
            slot.breaker = breaker.into();
            slot.next_at = next_at;
        }
    }

    /// Last-good data from the disk cache. Fresh enough counts as ok; older is stale.
    pub fn restore(&self, id: Id, mut slot: Slot, fresh: bool) {
        slot.status = if fresh { "ok".into() } else { "stale".into() };
        slot.cached = true;
        slot.fails = 0;
        slot.breaker = "closed".into();
        if !fresh {
            slot.note = "Last good copy from the disk cache; fetching a new one".into();
        }
        if let Ok(mut m) = self.slots.write() {
            m.insert(id, slot);
        }
    }

    pub fn set_next(&self, id: Id, next_at: f64) {
        if let Ok(mut m) = self.slots.write() {
            m.entry(id).or_default().next_at = next_at;
        }
    }

    pub fn set_off(&self, id: Id, note: &str) {
        if let Ok(mut m) = self.slots.write() {
            m.insert(id, Slot { status: "off".into(), note: note.into(), ..Default::default() });
        }
    }

    /// The raw copy of one item, as its source sent it.
    pub fn raw(&self, item: &str) -> Option<(Id, String)> {
        let m = self.slots.read().ok()?;
        for id in ALL {
            if let Some(slot) = m.get(id) {
                if let Some(r) = slot.out.raw.get(item) {
                    return Some((*id, r.clone()));
                }
            }
        }
        // Satellites: the orbit record for that NORAD number.
        let norad: u64 = item.strip_prefix("sat-")?.parse().ok()?;
        let slot = m.get(&Id::Sats)?;
        for (i, group) in slot.out.sat_json.iter().enumerate() {
            let (_, text) = crate::sources::sats::split_group(group, i);
            let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(text) else { continue };
            if let Some(v) = list.iter().find(|v| v.get("NORAD_CAT_ID").and_then(serde_json::Value::as_u64) == Some(norad)) {
                return Some((Id::Sats, crate::util::raw_json(v)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::model::Event;

    #[test]
    fn raw_moves_out_of_events_and_stale_keeps_data() {
        let st = Store::default();
        let e = Event { id: "q1".into(), raw: "{\"mag\": 5}".into(), ..Default::default() };
        st.set_ok(Id::Quakes, Out { events: vec![e], ..Default::default() }, 10.0, 120.0, 610.0);
        let slot = st.get(Id::Quakes).unwrap();
        assert!(slot.out.events[0].raw.is_empty());
        assert_eq!(st.raw("q1").unwrap().1, "{\"mag\": 5}");
        st.set_err(Id::Quakes, "down".into(), 1, "closed", 700.0);
        let slot = st.get(Id::Quakes).unwrap();
        assert_eq!((slot.status.as_str(), slot.out.events.len(), slot.fails), ("stale", 1, 1));
        st.set_err(Id::News, "down".into(), 1, "closed", 700.0);
        assert_eq!(st.get(Id::News).unwrap().status, "error");
        assert!(st.raw("nope").is_none());
        assert_eq!(st.with(Id::Quakes, |s| s.out.events.len()), Some(1));
        assert_eq!(st.with(Id::Ships, |s| s.out.events.len()), None);
        assert_eq!(st.read(|m| m.len()), Some(2));
    }
}
