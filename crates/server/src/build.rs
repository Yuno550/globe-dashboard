//! Turns every source's latest data into the one JSON the globe reads.

use crate::sources::{epss, sats, Id, ALL};
use crate::state::{Slot, Store};
use globe_core::alerts::opening_picks;
use globe_core::geo::subsolar_point;
use globe_core::model::{Event, GlobeData, Home, Plane, SourceStatus};
use std::collections::{BTreeMap, HashSet};

/// Things on the move (planes, ships, buses, lightning) say nothing once their last report is
/// this old, so they come off the globe instead of standing for where they are now.
const MOVING_MAX_MS: f64 = 45.0 * 60_000.0;

/// How much newer the other plane feed's copy must be to win over the usual one. adsb.lol's says
/// more about a plane (its type, its accuracy), so a few minutes between them change nothing.
const NEWER_BY_MS: f64 = 5.0 * 60_000.0;

/// One plane heard by both feeds shows once: adsb.lol's copy, unless it stopped updating and the
/// other one is newer.
fn merge_planes(mut feeds: Vec<(f64, Vec<Plane>)>) -> Vec<Plane> {
    if feeds.len() == 2 && feeds[1].0 - feeds[0].0 > NEWER_BY_MS {
        feeds.swap(0, 1);
    }
    let mut seen = HashSet::new();
    feeds.into_iter().flat_map(|f| f.1).filter(|p| p.id.is_empty() || seen.insert(p.id.clone())).collect()
}

fn moves(id: Id) -> bool {
    matches!(
        id,
        Id::Planes
            | Id::OpenSky
            | Id::Ships
            | Id::ShipsNorway
            | Id::Lightning
            | Id::LightningFmi
            | Id::LightningDmi
            | Id::Subway
            | Id::Buses
            | Id::TrainsFinland
            | Id::TransitNl
            | Id::TransitNdov
            | Id::TransitSeq
            | Id::TransitNorway
    ) || crate::sources::transit_world::feed(id).is_some()
}

/// The feed's state in a word. A good copy counts as ok only while it is about as new as the
/// feed promises: one that rested while nobody looked is old until its next fetch.
fn state_word(slot: &Slot, ttl_s: u64, now: f64) -> String {
    match slot.status.as_str() {
        "" => "loading".into(),
        "ok" if now - slot.updated_at > (ttl_s as f64 * 2.0 + 600.0) * 1000.0 => "stale".into(),
        s => s.into(),
    }
}

/// One feed's row for the Sources list and Feed Health.
pub fn status(id: Id, slot: &Slot, now: f64) -> SourceStatus {
    let i = id.info();
    SourceStatus {
        label: i.label.into(),
        status: state_word(slot, i.ttl_s, now),
        updated_at: slot.updated_at,
        note: slot.note.clone(),
        group: i.group.into(),
        license: i.license.into(),
        license_url: i.license_url.into(),
        url: if slot.out.url.is_empty() { i.main.into() } else { slot.out.url.clone() },
        backup: i.backup.into(),
        latency_ms: slot.latency_ms.round(),
        fails: slot.fails,
        breaker: if slot.breaker.is_empty() { "closed".into() } else { slot.breaker.clone() },
        next_at: slot.next_at,
        ttl_s: i.ttl_s as f64,
        cached: slot.cached,
        optin: i.optin,
    }
}

pub fn build(store: &Store, home: &Home, now: f64, textures: Vec<String>) -> GlobeData {
    let mut events: Vec<Event> = Vec::new();
    let mut ids = HashSet::new();
    let mut data = GlobeData { generated_at: now, home: home.clone(), textures, ..Default::default() };
    let mut tags: BTreeMap<Id, BTreeMap<String, String>> = BTreeMap::new();
    let mut plane_feeds = Vec::new();
    let empty = Slot::default();
    // FMI and DMI share sensors round the Baltic and the North Sea, so DMI's
    // flashes are added last, minus the ones FMI's latest update already has.
    let (mut fmi, mut dmi) = (Vec::new(), Vec::new());
    // One read lock for the whole pass, and no copy of any feed's full slot:
    // camera feeds alone hold about 20,000 cameras that the globe JSON never carries.
    store.read(|slots| {
        for id in ALL {
            let slot = slots.get(id).unwrap_or(&empty);
            let row = status(*id, slot, now);
            let stale = row.status == "stale";
            data.sources.insert(id.key().to_string(), row);
            if moves(*id) && now - slot.updated_at > MOVING_MAX_MS {
                continue;
            }
            for mut e in slot.out.events.iter().cloned() {
                if !(e.lat.is_finite() && e.lon.is_finite()) || !ids.insert(e.id.clone()) {
                    continue;
                }
                e.fetched_at = slot.updated_at;
                e.stale = stale;
                events.push(e);
            }
            for mut s in slot.out.side.iter().cloned() {
                s.fetched_at = slot.updated_at;
                s.stale = stale;
                data.side.push(s);
            }
            if matches!(id, Id::Planes | Id::OpenSky) && !slot.out.planes.is_empty() {
                plane_feeds.push((slot.updated_at, slot.out.planes.clone()));
                data.planes_at = data.planes_at.max(slot.updated_at);
                let name = if *id == Id::Planes { "adsb.lol" } else { "OpenSky" };
                data.planes_source = if data.planes_source.is_empty() { name.into() } else { format!("{} + {name}", data.planes_source) };
            }
            if *id == Id::Sats && !slot.out.sat_json.is_empty() {
                data.sats = sats::tracks(&slot.out.sat_json, now, slot.updated_at);
                data.passes = passes_cached(&slot.out.sat_json, home, now, slot.updated_at);
            }
            let o = &slot.out;
            if !o.ships.is_empty() {
                data.ships.extend(o.ships.iter().cloned());
                data.ships_at = data.ships_at.max(slot.updated_at);
                let name = if *id == Id::ShipsNorway { "Kystverket" } else { "Fintraffic Digitraffic" };
                data.ships_source = if data.ships_source.is_empty() { name.into() } else { format!("{} + {name}", data.ships_source) };
            }
            if !o.strikes.is_empty() {
                match id {
                    Id::LightningDmi => dmi.extend(o.strikes.iter().copied()),
                    Id::LightningFmi => {
                        fmi.extend(o.strikes.iter().copied());
                        data.strikes.extend(o.strikes.iter().copied());
                    }
                    _ => data.strikes.extend(o.strikes.iter().copied()),
                }
                data.strikes_at = data.strikes_at.max(slot.updated_at);
            }
            data.vehicles.extend(o.vehicles.iter().cloned());
            data.pois.extend(o.pois.iter().cloned());
            data.radios.extend(o.radios.iter().cloned());
            data.cones.extend(o.cones.iter().cloned());
            data.perimeters.extend(o.perimeters.iter().cloned());
            data.radar = data.radar.max(o.radar);
            data.airspace.extend(o.airspace.iter().cloned());
            data.bikes.extend(o.bikes.iter().cloned());
            data.bike_systems.extend(o.bike_systems.iter().cloned());
            data.sightings.extend(o.sightings.iter().cloned());
            if o.wind.is_some() {
                data.wind = o.wind.clone();
            }
            if !slot.out.tags.is_empty() {
                tags.insert(*id, slot.out.tags.clone());
            }
        }
    });
    data.planes = merge_planes(plane_feeds);
    if !dmi.is_empty() {
        crate::sources::lightning_eu::drop_twins(&mut dmi, &mut fmi);
        data.strikes.append(&mut dmi);
    }
    // A ship heard by both Finland and Norway shows once, at its newest place.
    if data.ships_source.contains(" + ") {
        let mut seen = HashSet::new();
        data.ships.sort_by(|a, b| b.t.total_cmp(&a.t));
        data.ships.retain(|s| seen.insert(s.id.clone()));
    }
    drop_dutch_twins(&mut data.vehicles);
    enrich_kev(&mut data, &tags);
    data.dossiers = crate::dossier::build(&events, &data, now);
    data.side.sort_by(|a, b| b.level.cmp(&a.level).then(b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal)));
    finish(&mut data, events, now);
    data
}

/// With both Dutch feeds on, one bus can arrive twice. NDOV's copy is kept: an
/// OVapi vehicle goes when NDOV has the same operator and line within 1 km of it.
fn drop_dutch_twins(vehicles: &mut Vec<globe_core::model::Vehicle>) {
    let mut ndov: std::collections::HashMap<String, Vec<(f64, f64)>> = Default::default();
    for v in vehicles.iter().filter(|v| v.system == crate::sources::ndov::SYSTEM) {
        ndov.entry(v.label.clone()).or_default().push((v.lat, v.lon));
    }
    if ndov.is_empty() {
        return;
    }
    vehicles.retain(|v| {
        v.system != "Netherlands transit"
            || !ndov
                .get(&v.label)
                .is_some_and(|at| at.iter().any(|&(lat, lon)| globe_core::geo::distance_km(v.lat, v.lon, lat, lon) <= 1.0))
    });
}

/// Passes over home take a moment to work out, so they're kept for 10 minutes.
fn passes_cached(groups: &[String], home: &Home, now: f64, fetched: f64) -> Vec<globe_core::model::Pass> {
    use std::sync::Mutex;
    static CACHE: Mutex<(f64, f64, f64, f64, Vec<globe_core::model::Pass>)> = Mutex::new((0.0, 0.0, 0.0, 0.0, Vec::new()));
    if let Ok(c) = CACHE.lock() {
        if now - c.0 < 600_000.0 && c.1 == fetched && c.2 == home.lat && c.3 == home.lon {
            return c.4.iter().filter(|p| p.set > now).cloned().collect();
        }
    }
    let p = sats::passes(groups, (home.lat, home.lon), now, 24.0);
    if let Ok(mut c) = CACHE.lock() {
        *c = (now, fetched, home.lat, home.lon, p.clone());
    }
    p
}

/// Adds each exploited bug's EPSS chance and NVD severity to its row.
fn enrich_kev(data: &mut GlobeData, tags: &BTreeMap<Id, BTreeMap<String, String>>) {
    for s in data.side.iter_mut().filter(|s| s.kind == "cyber") {
        let Some(cve) = s.id.strip_prefix("kev-") else { continue };
        let mut extra = Vec::new();
        if let Some(sev) = tags.get(&Id::Nvd).and_then(|t| t.get(cve)).filter(|t| t.as_str() != crate::sources::nvd::NO_SCORE) {
            extra.push(format!("CVSS {sev} (NVD)"));
            if sev.contains("CRITICAL") {
                s.level = s.level.max(2);
            }
        }
        if let Some(w) = tags.get(&Id::Epss).and_then(|t| t.get(cve)).and_then(|t| epss::words(t)) {
            extra.push(w);
        }
        if !extra.is_empty() {
            s.detail = format!("{} {}.", s.detail, extra.join(". "));
            s.sub = format!("{} · {}", s.sub, extra.iter().map(|e| e.split(" (").next().unwrap_or(e)).collect::<Vec<_>>().join(" · "));
        }
    }
}

/// Counts, alerts and the sun.
fn finish(data: &mut GlobeData, events: Vec<Event>, now: f64) {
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
    use globe_core::model::SideItem;

    #[test]
    fn stamps_source_time_and_dedupes() {
        let store = Store::default();
        let e = Event { id: "a".into(), kind: "quake".into(), mood: "bad".into(), level: 3, source: "USGS".into(), ..Default::default() };
        store.set_ok(Id::Quakes, Out { events: vec![e.clone(), e], ..Default::default() }, 42.0, 100.0, 642.0);
        store.set_err(Id::News, "down".into(), 1, "closed", 0.0);
        let home = Home { name: "Home".into(), lat: 1.0, lon: 2.0, ..Default::default() };
        let d = build(&store, &home, 100.0, vec![]);
        assert_eq!(d.events.len(), 1);
        assert_eq!(d.events[0].fetched_at, 42.0);
        assert_eq!(d.events[0].source, "USGS");
        assert!(!d.events[0].stale);
        assert_eq!(d.alerts, vec!["a"]);
        assert_eq!(d.sources["news"].status, "error");
        assert_eq!(d.sources["quakes"].status, "ok");
        assert_eq!(d.sources["quakes"].latency_ms, 100.0);
        assert!(d.sources["quakes"].license.contains("public domain"));
        assert_eq!(d.counts["bad"], 1);
    }

    #[test]
    fn old_moving_things_come_off_and_old_copies_read_stale() {
        let store = Store::default();
        let plane = |id: &str| globe_core::model::Plane { id: id.into(), ..Default::default() };
        let quake = Event { id: "q".into(), kind: "quake".into(), ..Default::default() };
        let day = 86_400_000.0;
        store.set_ok(Id::Planes, Out { planes: vec![plane("a1")], ..Default::default() }, day, 1.0, 0.0);
        store.set_ok(Id::Quakes, Out { events: vec![quake], ..Default::default() }, day, 1.0, 0.0);
        let at = |now: f64| build(&store, &Home::default(), now, vec![]);
        let d = at(day + 120_000.0);
        assert_eq!((d.planes.len(), d.sources["planes"].status.as_str()), (1, "ok"));
        let d = at(day + 20.0 * 60_000.0);
        assert_eq!((d.planes.len(), d.sources["planes"].status.as_str()), (1, "stale"), "late, still shown");
        // The next morning: yesterday's planes are nowhere now; the quake did happen and stays, marked.
        let d = at(day + 8.0 * 3_600_000.0);
        assert_eq!((d.planes.len(), d.planes_at, d.sources["planes"].status.as_str()), (0, 0.0, "stale"));
        assert!(d.events.len() == 1 && d.events[0].stale && d.sources["quakes"].status == "stale");
        assert_eq!(d.sources["ships"].status, "loading", "a feed that never loaded isn't stale");
    }

    #[test]
    fn a_plane_from_a_feed_that_stopped_gives_way_to_the_newer_copy() {
        let plane = |id: &str, cs: &str| Plane { id: id.into(), cs: cs.into(), ..Default::default() };
        let from = |adsb: f64, sky: f64| {
            let store = Store::default();
            store.set_ok(Id::Planes, Out { planes: vec![plane("a", "ADSB"), plane("b", "ADSB")], ..Default::default() }, adsb, 1.0, 0.0);
            store.set_ok(Id::OpenSky, Out { planes: vec![plane("a", "SKY"), plane("c", "SKY")], ..Default::default() }, sky, 1.0, 0.0);
            let d = build(&store, &Home::default(), adsb.max(sky), vec![]);
            let mut got: Vec<String> = d.planes.iter().map(|p| format!("{} {}", p.id, p.cs)).collect();
            got.sort();
            (got, d.planes_source)
        };
        let day = 86_400_000.0;
        let both = "adsb.lol + OpenSky".to_string();
        let usual = ["a ADSB", "b ADSB", "c SKY"].map(String::from).to_vec();
        assert_eq!(from(day, day + 60_000.0), (usual.clone(), both.clone()), "a minute between them: the fuller copy");
        assert_eq!(from(day + 900_000.0, day), (usual, both.clone()));
        assert_eq!(from(day, day + 1_800_000.0), (["a SKY", "b ADSB", "c SKY"].map(String::from).to_vec(), both));
    }

    #[test]
    fn stale_feed_marks_items_and_kev_gets_scores() {
        let store = Store::default();
        let e = Event { id: "q".into(), kind: "quake".into(), lat: 1.0, lon: 1.0, ..Default::default() };
        store.set_ok(Id::Quakes, Out { events: vec![e], ..Default::default() }, 1.0, 1.0, 2.0);
        store.set_err(Id::Quakes, "timeout".into(), 1, "closed", 9.0);
        let k = SideItem { id: "kev-CVE-2026-1".into(), kind: "cyber".into(), level: 1, sub: "CVE-2026-1".into(), ..Default::default() };
        store.set_ok(Id::Kev, Out { side: vec![k], ..Default::default() }, 1.0, 1.0, 2.0);
        let mut t = Out::default();
        t.tags.insert("CVE-2026-1".into(), "9.8 CRITICAL".into());
        store.set_ok(Id::Nvd, t, 1.0, 1.0, 2.0);
        let mut t = Out::default();
        t.tags.insert("CVE-2026-1".into(), "0.5|0.9".into());
        store.set_ok(Id::Epss, t, 1.0, 1.0, 2.0);
        let d = build(&store, &Home::default(), 10.0, vec![]);
        assert!(d.events[0].stale);
        assert_eq!(d.sources["quakes"].status, "stale");
        let row = d.side.iter().find(|s| s.id == "kev-CVE-2026-1").unwrap();
        assert_eq!(row.level, 2);
        assert!(row.sub.contains("CVSS 9.8 CRITICAL") && row.sub.contains("EPSS 50%"), "{}", row.sub);
    }
}

#[cfg(test)]
mod dutch_tests {
    use super::*;
    use globe_core::model::Vehicle;

    #[test]
    fn one_bus_from_two_feeds_shows_once() {
        let v = |id: &str, system: &str, label: &str, lat: f64| Vehicle {
            id: id.into(),
            system: system.into(),
            label: label.into(),
            lat,
            lon: 4.89,
            ..Default::default()
        };
        let mut all = vec![
            v("ndov-a", crate::sources::ndov::SYSTEM, "ARR line 1", 52.370),
            v("nl-same", "Netherlands transit", "ARR line 1", 52.372),
            v("nl-far", "Netherlands transit", "ARR line 1", 52.450),
            v("nl-other", "Netherlands transit", "CXX line 1", 52.370),
        ];
        drop_dutch_twins(&mut all);
        let ids: Vec<&str> = all.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["ndov-a", "nl-far", "nl-other"]);
    }
}
