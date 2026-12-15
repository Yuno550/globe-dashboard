//! Made-up data for `--demo` and for when every live source is down.
//! Every item says "Sample data" and carries the SAMPLE badge.

use crate::build::finish;
use globe_core::model::{Event, GlobeData, Home, SideItem, SourceStatus};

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
    for e in &mut events {
        e.fetched_at = now;
    }
    finish(&mut data, events, now);
    data
}

#[cfg(test)]
mod tests {
    #[test]
    fn everything_is_marked_sample() {
        let h = globe_core::model::Home { name: "Home".into(), lat: 40.0, lon: -74.0 };
        let d = super::build(&h, 1_797_328_800_000.0, vec![]);
        assert!(d.demo);
        assert!(d.events.iter().all(|e| e.sample && e.source == "Sample data"));
        assert!(d.side.iter().all(|s| s.sample));
        assert!(!d.alerts.is_empty() && d.alerts.len() <= 3);
    }
}
