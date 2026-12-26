//! Keeps the "while you were away" history on disk. The history itself (what
//! counts as new, how long it's kept, the .globe file) is in globe_core::replay.

pub use globe_core::replay::{GlobeFile, History, FORMAT};
use std::path::Path;

pub const EVERY_MS: u64 = 5 * 60_000;

pub fn load(path: &Path) -> History {
    load_json(path)
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Writes the file through a temporary copy so a crash never leaves half a file.
pub async fn save<T: serde::Serialize>(path: &Path, h: &T) {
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
    use crate::sources::{adsb, air, nws, weather, Id, Out};
    use globe_core::baseline::Unusual;
    use globe_core::model::{Home, Pass, Plane, Poi};

    /// Every feed that asks about home, through its real parser: the shared file names it nowhere.
    #[test]
    fn a_shared_file_doesnt_say_where_home_is() {
        let home = Home { name: "Testville, ZZ".into(), lat: 41.2345, lon: -73.9876, miles: true };
        let store = crate::state::Store::default();
        let put = |id: Id, out: Out| store.set_ok(id, out, 1000.0, 1.0, 2000.0);
        let row = serde_json::json!([{"current": {"temperature_2m": 70.0, "wind_speed_10m": 5.0, "weather_code": 0, "us_aqi": 160.0}}]);
        put(Id::Weather, Out { events: weather::parse(&row, &weather::city_list(&home), false, 1000.0), ..Default::default() });
        put(Id::Air, Out { events: air::parse(&row, &air::city_list(&home), 1000.0), ..Default::default() });
        let alert = serde_json::json!({"features": [{"properties": {"id": "x1", "event": "Flood Warning", "severity": "Severe",
            "areaDesc": "Testville", "description": "Water is rising in Testville."}}]});
        let (events, side) = nws::parse(&alert, &home);
        assert_eq!((events.len(), side.len()), (1, 1));
        put(Id::Nws, Out { events, side, ..Default::default() });
        let pl = Plane { id: "abc123".into(), cs: "TST1".into(), lat: 42.0, lon: -72.0, sqk: "7700".into(), ..Default::default() };
        let trouble = adsb::trouble_event(&pl, 3, "general emergency", &home.name, 1000.0, String::new());
        let note = format!("1 planes within 250 nm of home and 9 hubs · missing: {}", home.name);
        put(Id::Planes, Out { planes: vec![pl], events: vec![trouble], note, ..Default::default() });
        put(Id::Osm, Out { pois: vec![Poi { name: "Testville Hospital".into(), ..Default::default() }], ..Default::default() });
        let mut data = crate::build::build(&store, &home, 1000.0, vec![]);
        data.passes = vec![Pass { sat: 25544, ..Default::default() }];
        let odd = Unusual {
            key: "alert@8,7".into(),
            kind: "alert".into(),
            lat: 37.5,
            lon: -67.5,
            place: home.name.clone(),
            today: 9,
            usual: 1.0,
            days: 10,
        };
        data.side.push(odd.to_side(1000.0));
        let mut history = History::default();
        history.record(&data, 1000.0);
        let whole = GlobeFile { format: FORMAT.into(), version: 1, exported_at: 1000.0, data, history };
        assert!(serde_json::to_string(&whole).unwrap().contains("Testville"));
        let f = whole.without_home();
        let text = serde_json::to_string(&f).unwrap();
        for word in ["Testville", "41.23", "73.98", "\"home\":true"] {
            assert!(!text.contains(word), "{word} is still in the file: {text}");
        }
        assert_eq!((f.data.planes.len(), f.data.events.len(), f.data.events[0].kind.as_str()), (1, 1, "squawk"), "the rest stays");
    }
}
