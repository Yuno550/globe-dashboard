//! Incident dossiers: when something big happens (a strong quake, a fire, a
//! storm), everything else the app knows about near it is linked into one
//! timeline: other events, headlines that name the place, planes and ships
//! close by, lightning, radio stations, and places from OpenStreetMap.
//! Plain rules, no AI: distance and time only.

use globe_core::geo::distance_km;
use globe_core::model::{Dossier, DossierItem, Event, GlobeData};
use std::collections::BTreeMap;

pub const MAX: usize = 12;

/// How far around the incident to look, by kind.
pub fn radius_km(kind: &str) -> f64 {
    match kind {
        "storm" => 600.0,
        "quake" => 300.0,
        _ => 200.0,
    }
}

fn is_incident(e: &Event) -> bool {
    e.level >= 2 && matches!(e.kind.as_str(), "quake" | "hazard" | "storm" | "alert" | "flood")
}

/// Whether a headline has one of these words, as a whole word: "Oman" isn't in "woman".
fn names_place(title: &str, words: &[String]) -> bool {
    title.split(|c: char| !c.is_alphanumeric()).any(|t| words.iter().any(|w| t.eq_ignore_ascii_case(w)))
}

/// Words from a place worth matching in headlines ("Hilo, Hawaii" -> ["hilo", "hawaii"]).
fn place_words(p: &str) -> Vec<String> {
    p.split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            w.len() >= 4
                && !matches!(
                    w.to_ascii_lowercase().as_str(),
                    "basin"
                        | "region"
                        | "near"
                        | "north"
                        | "south"
                        | "east"
                        | "west"
                        | "coast"
                        | "northern"
                        | "southern"
                        | "eastern"
                        | "western"
                        | "central"
                        | "island"
                        | "islands"
                        | "ocean"
                        | "ridge"
                        | "area"
                        | "with"
                        | "hemisphere"
                )
        })
        .map(|w| w.to_ascii_lowercase())
        .collect()
}

pub fn build(events: &[Event], d: &GlobeData, now: f64) -> Vec<Dossier> {
    let mut list: Vec<&Event> = events.iter().filter(|e| is_incident(e)).collect();
    list.sort_by(|a, b| b.level.cmp(&a.level).then(b.t.total_cmp(&a.t)));
    // One incident often comes from two feeds (a cyclone from JTWC and from
    // NASA EONET); each would link the other. Keep the fuller dossier only.
    let mut all: Vec<(u8, Dossier)> = list.iter().take(MAX * 3).map(|e| (e.level, one(e, events, d, now))).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.items.len().cmp(&a.1.items.len())));
    let mut kept: Vec<(u8, Dossier)> = Vec::new();
    for (level, x) in all {
        let links = |a: &Dossier, b: &Dossier| a.items.iter().any(|i| i.open == format!("event:{}", b.id));
        if kept.iter().any(|(_, k)| links(k, &x) || links(&x, k)) {
            continue;
        }
        kept.push((level, x));
        if kept.len() == MAX {
            break;
        }
    }
    let t = |x: &Dossier| x.items.iter().find(|i| i.open == format!("event:{}", x.id)).map_or(0.0, |i| i.t);
    kept.sort_by(|a, b| b.0.cmp(&a.0).then(t(&b.1).total_cmp(&t(&a.1))));
    kept.into_iter().map(|(_, x)| x).collect()
}

pub fn one(e: &Event, events: &[Event], d: &GlobeData, now: f64) -> Dossier {
    let km = radius_km(&e.kind);
    let near = |lat: f64, lon: f64| distance_km(e.lat, e.lon, lat, lon);
    let mut items = vec![DossierItem {
        t: e.t,
        kind: e.kind.clone(),
        text: format!("{} · {}", e.title, e.place),
        open: format!("event:{}", e.id),
        km: 0.0,
    }];
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    let words = place_words(&e.place);
    for o in events.iter().filter(|o| o.id != e.id) {
        // A rocket's planned liftoff is no part of what happened here.
        if o.kind == "launch" {
            continue;
        }
        let dk = near(o.lat, o.lon);
        let named = o.kind == "news" && names_place(&o.title, &words);
        if (dk <= km && o.kind != "weather" && (o.t - e.t).abs() < 3.0 * 86_400_000.0) || named {
            *counts.entry(o.kind.clone()).or_default() += 1;
            items.push(DossierItem {
                t: o.t,
                kind: o.kind.clone(),
                text: format!("{}{}", o.title, if o.source.is_empty() { String::new() } else { format!(" ({})", o.source) }),
                open: format!("event:{}", o.id),
                km: dk.round(),
            });
        }
    }
    // Planes and ships: how many, and the nearest few.
    let mut planes: Vec<(f64, &globe_core::model::Plane)> =
        d.planes.iter().map(|p| (near(p.lat, p.lon), p)).filter(|x| x.0 <= km).collect();
    planes.sort_by(|a, b| a.0.total_cmp(&b.0));
    if !planes.is_empty() {
        counts.insert("plane".into(), planes.len() as u32);
        items.push(DossierItem {
            t: d.planes_at,
            kind: "plane".into(),
            text: format!("{} planes in the air within {} km", planes.len(), km.round()),
            open: String::new(),
            km: 0.0,
        });
        for (dk, p) in planes.iter().take(4) {
            let name = if p.cs.is_empty() { p.id.to_uppercase() } else { p.cs.clone() };
            items.push(DossierItem {
                t: d.planes_at,
                kind: "plane".into(),
                text: format!("Plane {name}"),
                open: format!("plane:{}", p.id),
                km: dk.round(),
            });
        }
    }
    let mut ships: Vec<(f64, &globe_core::model::Ship)> = d.ships.iter().map(|s| (near(s.lat, s.lon), s)).filter(|x| x.0 <= km).collect();
    ships.sort_by(|a, b| a.0.total_cmp(&b.0));
    if !ships.is_empty() {
        counts.insert("ship".into(), ships.len() as u32);
        for (dk, s) in ships.iter().take(4) {
            items.push(DossierItem {
                t: s.t,
                kind: "ship".into(),
                text: format!("Ship {} ({})", s.name, s.kind),
                open: format!("ship:{}", s.id),
                km: dk.round(),
            });
        }
    }
    let flashes = d.strikes.iter().filter(|s| near(s[1], s[2]) <= km).count();
    if flashes > 0 {
        counts.insert("lightning".into(), flashes as u32);
        items.push(DossierItem {
            t: d.strikes_at,
            kind: "lightning".into(),
            text: format!("{flashes} lightning flashes in the last 15 minutes"),
            open: String::new(),
            km: 0.0,
        });
    }
    let mut radios: Vec<(f64, &globe_core::model::Radio)> =
        d.radios.iter().map(|r| (near(r.lat, r.lon), r)).filter(|x| x.0 <= km).collect();
    radios.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (dk, r) in radios.iter().take(3) {
        *counts.entry("radio".into()).or_default() += 1;
        items.push(DossierItem {
            t: now,
            kind: "radio".into(),
            text: format!("Local radio: {}", r.name),
            open: format!("radio:{}", r.id),
            km: dk.round(),
        });
    }
    for p in d.pois.iter().filter(|p| near(p.lat, p.lon) <= km.min(150.0) && p.kind != "hospital").take(4) {
        items.push(DossierItem {
            t: now,
            kind: "place".into(),
            text: format!("Nearby {}: {}", p.kind, p.name),
            open: String::new(),
            km: near(p.lat, p.lon).round(),
        });
    }
    items.sort_by(|a, b| b.t.total_cmp(&a.t));
    items.truncate(40);
    Dossier { id: e.id.clone(), title: e.title.clone(), lat: e.lat, lon: e.lon, km, counts, items }
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::model::{Plane, Ship};

    #[test]
    fn one_storm_from_two_feeds_gets_one_dossier() {
        // Seen live: "Tropical Cyclone Yani" from NASA EONET and "Tropical
        // Cyclone Yani (07P)" from JTWC, each with its own dossier.
        let hazard = Event {
            id: "eonet-1".into(),
            kind: "hazard".into(),
            level: 2,
            title: "Tropical Cyclone Yani".into(),
            lat: -17.0,
            lon: 170.0,
            t: 100.0,
            ..Default::default()
        };
        let storm = Event {
            id: "jtwc-07P".into(),
            kind: "storm".into(),
            level: 2,
            title: "Tropical Cyclone Yani (07P)".into(),
            place: "South Pacific, Vanuatu".into(),
            lat: -17.5,
            lon: 170.5,
            t: 200.0,
            ..Default::default()
        };
        let news =
            Event { id: "n".into(), kind: "news".into(), title: "Vanuatu braces for cyclone".into(), t: 300.0, ..Default::default() };
        let far = Event {
            id: "q".into(),
            kind: "quake".into(),
            level: 2,
            title: "M6.0".into(),
            lat: 35.0,
            lon: 140.0,
            t: 50.0,
            ..Default::default()
        };
        let all = build(&[hazard, storm, news, far], &GlobeData::default(), 500.0);
        let ids: Vec<&str> = all.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, vec!["jtwc-07P", "q"], "the fuller storm dossier, then the quake far away");
        assert_eq!(all[0].counts.get("hazard"), Some(&1));
        assert_eq!(all[0].counts.get("news"), Some(&1));
    }

    #[test]
    fn a_place_inside_another_word_links_nothing() {
        let w = |p: &str| place_words(p);
        assert!(!names_place("Woman rescued after two days", &w("Sohar, Oman")));
        assert!(names_place("Oman's ports reopen", &w("Sohar, Oman")));
        assert!(!names_place("Northern Ireland votes", &w("Northern Mid-Atlantic Ridge")));
        assert!(!names_place("Aid reaches Somalia", &w("Gao, Mali")));
        // Seen live: a cyclone placed in the "Southern Hemisphere" linked three headlines about southern somewhere else.
        assert!(!names_place("Strikes reported in southern Lebanon", &w("Southern Hemisphere")));
    }

    #[test]
    fn links_what_is_near() {
        let q = Event {
            id: "q".into(),
            kind: "quake".into(),
            level: 3,
            title: "M7.1 earthquake".into(),
            place: "Hilo, Hawaii".into(),
            lat: 19.7,
            lon: -155.1,
            t: 100.0,
            ..Default::default()
        };
        let aftershock = Event {
            id: "a".into(),
            kind: "quake".into(),
            level: 1,
            title: "M5.0 earthquake".into(),
            lat: 19.9,
            lon: -155.3,
            t: 200.0,
            ..Default::default()
        };
        let far = Event { id: "f".into(), kind: "hazard".into(), level: 1, lat: 40.0, lon: -100.0, t: 150.0, ..Default::default() };
        let news = Event {
            id: "n".into(),
            kind: "news".into(),
            title: "Strong quake shakes Hawaii".into(),
            lat: 0.0,
            lon: 0.0,
            t: 300.0,
            ..Default::default()
        };
        let d = GlobeData {
            planes: vec![Plane { id: "abc".into(), cs: "HAL1".into(), lat: 20.0, lon: -155.0, ..Default::default() }],
            ships: vec![Ship { id: "1".into(), name: "FAR".into(), lat: 60.0, lon: 24.0, ..Default::default() }],
            strikes: vec![[1.0, 19.5, -155.0]],
            ..Default::default()
        };
        let launch = Event {
            id: "l".into(),
            kind: "launch".into(),
            title: "Electron".into(),
            lat: 19.8,
            lon: -155.2,
            t: 900.0,
            ..Default::default()
        };
        let evs = vec![q, aftershock, far, news, launch];
        let all = build(&evs, &d, 500.0);
        assert_eq!(all.len(), 1, "only the big quake gets a dossier");
        let dz = &all[0];
        assert_eq!(dz.counts.get("quake"), Some(&1));
        assert!(!dz.counts.contains_key("launch"), "a planned launch is not linked");
        assert_eq!(dz.counts.get("news"), Some(&1), "the headline names Hawaii");
        assert_eq!(dz.counts.get("plane"), Some(&1));
        assert!(!dz.counts.contains_key("ship") && !dz.counts.contains_key("hazard"));
        assert_eq!(dz.counts.get("lightning"), Some(&1));
        assert!(dz.items.iter().any(|i| i.open == "plane:abc"));
        assert!(dz.items.windows(2).all(|w| w[0].t >= w[1].t), "newest first");
    }
}
