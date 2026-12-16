//! Made-up data for `--demo` and for when every live source is down.
//! Every item says "Sample data" and carries the SAMPLE badge.

use crate::build::finish;
use globe_core::model::{Cone, Event, GlobeData, Home, Pass, Plane, Poi, Ship, SideItem, SourceStatus, Vehicle, Wind};

const SRC: &str = "Sample data";

#[allow(clippy::too_many_arguments)]
fn ev(id: &str, kind: &str, mood: &str, level: u8, title: &str, place: &str, lat: f64, lon: f64, mins_ago: f64, now: f64) -> Event {
    Event {
        id: format!("sample-{id}"),
        kind: kind.into(),
        mood: mood.into(),
        level,
        title: title.into(),
        place: place.into(),
        lat,
        lon,
        t: now - mins_ago * 60_000.0,
        source: SRC.into(),
        fetched_at: now,
        sample: true,
        why: "Sample item to show how the globe looks. Not real news.".into(),
        ..Default::default()
    }
}

pub fn build(home: &Home, now: f64, textures: Vec<String>) -> GlobeData {
    let mut events = vec![
        ev("q1", "quake", "bad", 3, "M6.4 earthquake", "Off the coast of Honshu, Japan", 38.3, 142.4, 25.0, now),
        ev("q2", "quake", "bad", 1, "M4.8 earthquake", "Central Chile", -33.6, -70.9, 90.0, now),
        ev("h1", "hazard", "bad", 2, "Wildfire", "New South Wales, Australia", -33.1, 150.2, 300.0, now),
        ev("h2", "hazard", "bad", 1, "Volcano: raised activity", "Etna, Italy", 37.75, 14.99, 600.0, now),
        ev("s1", "storm", "bad", 3, "Tropical storm, 65 mph", "Western Pacific", 15.2, 131.0, 60.0, now),
        ev("f1", "flood", "bad", 2, "Flood mapping (sample)", "Po valley, Italy", 45.05, 11.2, 400.0, now),
        ev("n1", "news", "good", 2, "City opens its largest solar park", "Nairobi, Kenya", -1.29, 36.82, 45.0, now),
        ev("n2", "news", "good", 1, "Rescued sea turtles go back to the ocean", "Florida, United States", 27.0, -80.1, 120.0, now),
        ev("n3", "news", "bad", 2, "Floods close main roads", "Dhaka, Bangladesh", 23.8, 90.4, 70.0, now),
        ev("n4", "news", "neutral", 0, "Leaders meet for climate talks", "Geneva, Switzerland", 46.2, 6.14, 200.0, now),
        ev("w1", "weather", "weather", 2, "Heavy snow, 28°F", "Moscow, Russia", 55.75, 37.62, 10.0, now),
        ev("w2", "weather", "weather", 0, "Clear, 81°F", "Sydney, Australia", -33.87, 151.2, 10.0, now),
        ev("w3", "weather", "weather", 0, "Cloudy, 54°F", "London, United Kingdom", 51.5, -0.12, 10.0, now),
    ];
    // One sample plane squawking 7700, so the emergency pin can be seen offline.
    if let Some(pl) = planes().into_iter().find(|p| p.sqk == "7700") {
        let mut e = crate::sources::adsb::trouble_event(&pl, 3, "general emergency", "London", now, String::new());
        e.id = "sample-squawk".into();
        e.source = SRC.into();
        e.fetched_at = now;
        e.sample = true;
        e.link = String::new();
        e.why = "Sample item to show how a plane emergency looks. Not a real flight.".into();
        events.push(e);
    }
    let mut wx = ev("home", "weather", "weather", 0, "Partly cloudy, 41°F", &home.name, home.lat, home.lon, 10.0, now);
    wx.home = true;
    events.insert(0, wx);
    let side = vec![
        SideItem {
            id: "sample-cyber".into(),
            kind: "cyber".into(),
            level: 2,
            title: "Sample: a web server bug is being used in attacks".into(),
            sub: "Patch due in 3 weeks".into(),
            t: now - 3_600_000.0,
            source: SRC.into(),
            fetched_at: now,
            sample: true,
            ..Default::default()
        },
        SideItem {
            id: "sample-unusual".into(),
            kind: "unusual".into(),
            level: 2,
            title: "Sample: Unusual activity: 9 earthquakes near Hokkaido, Japan today".into(),
            sub: "Usually about 2 a day (last 30 days)".into(),
            t: now - 600_000.0,
            source: SRC.into(),
            fetched_at: now,
            sample: true,
            ..Default::default()
        },
    ];
    let mut data = GlobeData { generated_at: now, demo: true, home: home.clone(), side, textures, ..Default::default() };
    data.sources.insert(
        "sample".into(),
        SourceStatus {
            label: "Sample data".into(),
            status: "ok".into(),
            updated_at: now,
            note: "Demo mode: nothing here is real.".into(),
            group: "Demo".into(),
            ..Default::default()
        },
    );
    data.planes = planes();
    data.planes_at = now - 15_000.0;
    data.planes_source = SRC.into();
    data.ships = ships(now);
    data.ships_at = now - 60_000.0;
    data.ships_source = SRC.into();
    data.strikes = strikes(now);
    data.strikes_at = now - 60_000.0;
    data.cones = vec![cone()];
    data.wind = Some(wind(now));
    data.passes = passes(now);
    data.vehicles = vehicles(now);
    data.pois = vec![
        Poi { id: "sample-poi-1".into(), kind: "airport".into(), name: "Sample airport".into(), lat: 40.64, lon: -73.78 },
        Poi { id: "sample-poi-2".into(), kind: "power".into(), name: "Sample power plant".into(), lat: 40.79, lon: -73.91 },
        Poi { id: "sample-poi-3".into(), kind: "hospital".into(), name: "Sample hospital".into(), lat: 40.74, lon: -73.97 },
    ];
    for e in &mut events {
        e.fetched_at = now;
    }
    let dossier_events = events.clone();
    finish(&mut data, events, now);
    data.dossiers = crate::dossier::build(&dossier_events, &data, now);
    for d in &mut data.dossiers {
        d.title = format!("Sample: {}", d.title);
    }
    data
}

/// Made-up ships off Japan, the Baltic and New York, so ship tracking can be tried offline.
pub fn ships(now: f64) -> Vec<Ship> {
    let list: [(&str, &str, f64, f64, f64, &str); 8] = [
        ("s1", "SAMPLE STAR", 38.0, 142.9, 12.5, "cargo"),
        ("s2", "SAMPLE WAVE", 37.6, 142.0, 9.0, "tanker"),
        ("s3", "SAMPLE FERRY", 60.1, 24.9, 18.0, "passenger"),
        ("s4", "SAMPLE TUG", 59.9, 24.6, 6.0, "tug"),
        ("s5", "SAMPLE NET", 60.4, 22.1, 4.5, "fishing"),
        ("s6", "SAMPLE HARBOR", 40.55, -73.95, 11.0, "cargo"),
        ("s7", "SAMPLE BAY", 40.45, -73.80, 14.0, "tanker"),
        ("s8", "SAMPLE SAIL", 40.60, -73.60, 5.0, "pleasure"),
    ];
    list.iter()
        .enumerate()
        .map(|(i, &(id, name, lat, lon, sog, kind))| Ship {
            id: format!("sample-{id}"),
            name: name.into(),
            lat,
            lon,
            sog,
            cog: (i as f64 * 47.0) % 360.0,
            hdg: (i as f64 * 47.0) % 360.0,
            t: now - 90_000.0,
            kind: kind.into(),
            dest: "SAMPLE PORT".into(),
            source: SRC.into(),
        })
        .collect()
}

/// A made-up thunderstorm cluster near the sample storm and one over Brazil.
pub fn strikes(now: f64) -> Vec<[f64; 3]> {
    let mut v = Vec::new();
    for i in 0..60 {
        let a = i as f64 * 2.4;
        let r = 0.2 + (i % 7) as f64 * 0.25;
        v.push([now - (i as f64 * 13_000.0), 15.2 + r * a.sin(), 131.0 + r * a.cos()]);
        v.push([now - (i as f64 * 11_000.0), -8.0 + r * a.cos(), -60.0 + r * a.sin()]);
    }
    v
}

/// A made-up forecast cone for the sample storm.
pub fn cone() -> Cone {
    let path = [(15.2, 131.0, 0.6), (17.0, 128.5, 1.4), (19.5, 126.0, 2.3), (22.5, 124.5, 3.3)];
    let mut left = Vec::new();
    let mut right = Vec::new();
    for &(lat, lon, r) in &path {
        left.push([lat + r * 0.7, lon + r * 0.7]);
        right.push([lat - r * 0.7, lon - r * 0.7]);
    }
    right.reverse();
    let mut ring = left;
    ring.extend(right);
    ring.push(ring[0]);
    Cone { storm: "sample-s1".into(), name: "Sample storm".into(), ring }
}

/// A made-up wind field: trade winds, westerlies and polar easterlies.
pub fn wind(now: f64) -> Wind {
    let (nlat, nlon, step) = (11usize, 24usize, 15.0);
    let mut u = Vec::new();
    let mut v = Vec::new();
    for i in 0..nlat {
        let lat = -75.0 + i as f64 * step;
        for j in 0..nlon {
            let lon = -180.0 + j as f64 * step;
            let band = if lat.abs() < 30.0 {
                -6.0
            } else if lat.abs() < 60.0 {
                9.0
            } else {
                -4.0
            };
            u.push((band + 2.0 * (lon.to_radians() * 2.0).sin()) as f32);
            v.push((3.0 * (lon.to_radians() * 3.0 + lat.to_radians()).cos()) as f32);
        }
    }
    Wind { at: now - 3_600_000.0, lat0: -75.0, lon0: -180.0, step, nlat, nlon, u, v }
}

/// Made-up passes of the space station over home.
pub fn passes(now: f64) -> Vec<Pass> {
    [(40.0, 62.0), (135.0, 24.0), (230.0, 41.0)]
        .iter()
        .enumerate()
        .map(|(i, &(mins, el))| {
            let rise = now + mins * 60_000.0;
            Pass {
                sat: 99_000 + i as u64,
                name: "SAMPLE STATION".into(),
                group: "stations".into(),
                rise,
                peak: rise + 300_000.0,
                set: rise + 600_000.0,
                max_el: el,
                az_rise: 225.0 + i as f64 * 20.0,
                az_set: 45.0 + i as f64 * 20.0,
            }
        })
        .collect()
}

/// Made-up subway trains in Manhattan.
pub fn vehicles(now: f64) -> Vec<Vehicle> {
    [("A", 40.75, -73.99), ("1", 40.77, -73.98), ("7", 40.75, -73.94), ("L", 40.73, -73.99), ("Q", 40.76, -73.98)]
        .iter()
        .enumerate()
        .map(|(i, &(route, lat, lon))| Vehicle {
            id: format!("sample-v{i}"),
            system: "subway".into(),
            route: route.into(),
            label: format!("Sample {route} train"),
            lat,
            lon,
            brg: 0.0,
            t: now - 30_000.0,
            status: "Sample: between stations".into(),
        })
        .collect()
}

/// Made-up planes around New York, London and Tokyo, so tracking can be tried offline.
pub fn planes() -> Vec<Plane> {
    let list: [(&str, &str, f64, f64, f64, f64, f64); 12] = [
        ("a1", "SMP101", 40.78, -73.62, 245.0, 3_400.0, 160.0),
        ("a2", "SMP202", 40.52, -74.35, 40.0, 9_800.0, 220.0),
        ("a3", "SMP303", 40.95, -74.20, 110.0, 11_300.0, 240.0),
        ("a4", "SMP404", 40.62, -73.95, 310.0, 1_500.0, 90.0),
        ("a5", "SMP505", 41.30, -73.40, 200.0, 10_600.0, 230.0),
        ("a6", "SMP606", 40.20, -73.70, 20.0, 7_200.0, 200.0),
        ("b1", "SMP711", 51.55, -0.35, 80.0, 2_800.0, 140.0),
        ("b2", "SMP722", 51.30, 0.20, 300.0, 9_900.0, 225.0),
        ("b3", "SMP733", 51.80, -0.90, 150.0, 11_000.0, 235.0),
        ("c1", "SMP811", 35.60, 139.90, 340.0, 4_100.0, 170.0),
        ("c2", "SMP822", 35.20, 139.40, 60.0, 10_400.0, 230.0),
        ("d1", "SMP911", 47.00, -35.00, 70.0, 11_600.0, 250.0),
    ];
    list.iter()
        .map(|&(id, cs, lat, lon, hdg, alt_m, speed_ms)| Plane {
            id: format!("sample-{id}"),
            cs: cs.into(),
            country: "Sample".into(),
            lat,
            lon,
            hdg,
            alt_m,
            speed_ms,
            sqk: if id == "b1" { "7700".into() } else { "2000".into() },
            mil: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn everything_is_marked_sample() {
        let h = globe_core::model::Home { name: "Home".into(), lat: 40.0, lon: -74.0, ..Default::default() };
        let d = super::build(&h, 1_797_328_800_000.0, vec![]);
        assert!(d.demo);
        assert!(d.events.iter().all(|e| e.sample && e.source == "Sample data"));
        assert!(d.side.iter().all(|s| s.sample));
        assert!(!d.planes.is_empty() && d.planes.iter().all(|p| p.id.starts_with("sample-")));
        assert!(!d.alerts.is_empty() && d.alerts.len() <= 3);
        assert!(d.ships.iter().all(|s| s.source == "Sample data"));
        assert!(!d.strikes.is_empty() && d.wind.is_some() && !d.cones.is_empty() && !d.passes.is_empty());
        assert!(d.dossiers.iter().all(|x| x.title.starts_with("Sample")));
    }
}
