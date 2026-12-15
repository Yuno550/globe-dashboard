//! Turns every source's latest data into the one JSON the globe reads.

use crate::sources::{sats, Id, ALL};
use crate::state::Store;
use globe_core::alerts::opening_picks;
use globe_core::geo::subsolar_point;
use globe_core::model::{Event, GlobeData, Home, SourceStatus};
use std::collections::{BTreeMap, HashSet};

pub fn build(store: &Store, home: &Home, now: f64, textures: Vec<String>) -> GlobeData {
    let mut events: Vec<Event> = Vec::new();
    let mut ids = HashSet::new();
    let mut data = GlobeData { generated_at: now, home: home.clone(), textures, ..Default::default() };
    for id in ALL {
        let slot = store.get(*id).unwrap_or_default();
        data.sources.insert(
            id.key().to_string(),
            SourceStatus {
                label: id.label().into(),
                status: if slot.status.is_empty() { "loading".into() } else { slot.status.clone() },
                updated_at: slot.updated_at,
                note: slot.note.clone(),
            },
        );
        for mut e in slot.out.events {
            if !(e.lat.is_finite() && e.lon.is_finite()) || !ids.insert(e.id.clone()) {
                continue;
            }
            e.fetched_at = slot.updated_at;
            events.push(e);
        }
        for mut s in slot.out.side {
            s.fetched_at = slot.updated_at;
            data.side.push(s);
        }
        if *id == Id::Planes {
            data.planes = slot.out.planes;
            data.planes_at = slot.updated_at;
        }
        if *id == Id::Sats && !slot.out.sat_json.is_empty() {
            data.sats = sats::tracks(&slot.out.sat_json, now, slot.updated_at);
        }
    }
    finish(&mut data, events, now);
    data
}

/// Counts, alerts and the sun, shared with the sample build.
pub fn finish(data: &mut GlobeData, events: Vec<Event>, now: f64) {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for e in &events {
        if e.mood != "weather" {
            *counts.entry(e.mood.clone()).or_default() += 1;
        }
        *counts.entry(e.kind.clone()).or_default() += 1;
    }
    data.counts = counts;
    data.alerts = opening_picks(&events);
    let (lat, lon) = subsolar_point(now);
    data.sun = [lat, lon];
    data.events = events;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Out;

    #[test]
    fn stamps_source_time_and_dedupes() {
        let store = Store::default();
        let e = Event { id: "a".into(), kind: "quake".into(), mood: "bad".into(), level: 3, source: "USGS".into(), ..Default::default() };
        store.set_ok(Id::Quakes, Out { events: vec![e.clone(), e], ..Default::default() }, 42.0);
        store.set_err(Id::News, "down".into());
        let home = Home { name: "Home".into(), lat: 1.0, lon: 2.0 };
        let d = build(&store, &home, 100.0, vec![]);
        assert_eq!(d.events.len(), 1);
        assert_eq!(d.events[0].fetched_at, 42.0);
        assert_eq!(d.events[0].source, "USGS");
        assert_eq!(d.alerts, vec!["a"]);
        assert_eq!(d.sources["news"].status, "error");
        assert_eq!(d.sources["quakes"].status, "ok");
        assert_eq!(d.counts["bad"], 1);
    }
}
