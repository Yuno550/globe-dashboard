//! Made-up data for `--demo` and for when every live source is down.
//! Every item says "Sample data" and carries the SAMPLE badge.

use crate::build::finish;
use globe_core::model::{Event, GlobeData, Home, Plane, SideItem, SourceStatus};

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
        ev("n1", "news", "good", 2, "City opens its largest solar park", "Nairobi, Kenya", -1.29, 36.82, 45.0, now),
        ev("n2", "news", "good", 1, "Rescued sea turtles go back to the ocean", "Florida, United States", 27.0, -80.1, 120.0, now),
        ev("n3", "news", "bad", 2, "Floods close main roads", "Dhaka, Bangladesh", 23.8, 90.4, 70.0, now),
        ev("n4", "news", "neutral", 0, "Leaders meet for climate talks", "Geneva, Switzerland", 46.2, 6.14, 200.0, now),
        ev("w1", "weather", "weather", 2, "Heavy snow, 28°F", "Moscow, Russia", 55.75, 37.62, 10.0, now),
        ev("w2", "weather", "weather", 0, "Clear, 81°F", "Sydney, Australia", -33.87, 151.2, 10.0, now),
        ev("w3", "weather", "weather", 0, "Cloudy, 54°F", "London, United Kingdom", 51.5, -0.12, 10.0, now),
    ];
    let mut wx = ev("home", "weather", "weather", 0, "Partly cloudy, 41°F", &home.name, home.lat, home.lon, 10.0, now);
    wx.home = true;
    events.insert(0, wx);
    let side = vec![SideItem {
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
    }];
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
    for e in &mut events {
        e.fetched_at = now;
    }
    finish(&mut data, events, now);
    data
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
    }
}
