//! Recordings of real live data, for tests and the static preview.
//!
//! `RECORD_TO=<file>` runs the app live as usual and, once the feeds have had
//! time to load, writes what it serves to that file: the globe data, the road
//! camera list, the items' raw payloads and the history. It writes again every
//! 10 minutes while it runs. `PLAY_FROM=<file>` serves such a file instead of
//! fetching any feed, and the page shows when it was recorded. A recording only
//! ever holds what the live feeds sent.

use globe_core::model::GlobeData;
use globe_core::replay::History;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const FORMAT: &str = "globe-dashboard-recording";

/// Raw payloads kept per recording for planes (events and side rows are all kept).
const MAX_PLANE_RAW: usize = 300;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recording {
    pub format: String,
    pub version: u32,
    /// When the live data was saved (ms since 1970, UTC).
    pub recorded_at: f64,
    pub data: GlobeData,
    pub history: History,
    /// The /api/cameras answer at that moment.
    pub cameras: serde_json::Value,
    /// /api/raw answers by item id, as the live app gave them.
    pub raw: BTreeMap<String, String>,
}

impl Recording {
    /// The data to serve: as recorded, marked with when it was recorded.
    pub fn data(&self) -> GlobeData {
        let mut d = self.data.clone();
        d.recorded_at = self.recorded_at;
        d
    }
}

/// Reads a recording. A file that isn't one is an error with a plain reason.
pub fn load(path: &Path) -> Result<Recording, String> {
    let b = std::fs::read(path).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    parse(&b).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(b: &[u8]) -> Result<Recording, String> {
    let r: Recording = serde_json::from_slice(b).map_err(|e| format!("not a recording ({e})"))?;
    if r.format != FORMAT {
        return Err(format!("not a recording (format is \"{}\")", r.format));
    }
    if r.recorded_at <= 0.0 {
        return Err("the recording has no time".into());
    }
    Ok(r)
}

/// Writes the file through a temporary copy, so a reader never sees half a file.
pub async fn save(path: &Path, r: &Recording) -> Result<(), String> {
    let b = serde_json::to_vec(r).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(dir).await.map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("part");
    tokio::fs::write(&tmp, &b).await.map_err(|e| format!("couldn't write {}: {e}", tmp.display()))?;
    tokio::fs::rename(&tmp, path).await.map_err(|e| format!("couldn't write {}: {e}", path.display()))
}

/// The ids whose raw payloads a recording keeps.
pub fn raw_ids(d: &GlobeData) -> Vec<String> {
    let mut ids: Vec<String> = d.events.iter().map(|e| e.id.clone()).chain(d.side.iter().map(|s| s.id.clone())).collect();
    ids.extend(d.planes.iter().take(MAX_PLANE_RAW).map(|p| format!("plane-{}", p.id)));
    ids.sort();
    ids.dedup();
    ids
}

/// "2026-12-17 14:05 UTC"
pub fn when(ms: f64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms as i64)
        .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| "an unknown time".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::model::{Event, Plane, SideItem};

    #[test]
    fn round_trip_and_marks_the_time() {
        let mut data = GlobeData { generated_at: 1_797_328_800_000.0, ..Default::default() };
        data.events.push(Event { id: "us7000abcd".into(), kind: "quake".into(), source: "USGS".into(), ..Default::default() });
        let r = Recording {
            format: FORMAT.into(),
            version: 1,
            recorded_at: 1_797_328_800_000.0,
            data,
            cameras: serde_json::json!({"feeds": {}, "cams": []}),
            ..Default::default()
        };
        let back = parse(&serde_json::to_vec(&r).unwrap()).unwrap();
        let d = back.data();
        assert_eq!(d.recorded_at, 1_797_328_800_000.0);
        assert_eq!(d.events[0].id, "us7000abcd");
        assert_eq!(when(back.recorded_at), "2026-12-15 10:00 UTC");
    }

    #[test]
    fn refuses_other_files() {
        assert!(parse(b"{}").is_err());
        assert!(parse(b"not json").is_err());
        assert!(parse(br#"{"format":"globe-dashboard-replay","recorded_at":5}"#).is_err());
        assert!(parse(br#"{"format":"globe-dashboard-recording"}"#).is_err(), "no time");
    }

    #[test]
    fn keeps_raw_for_pins_rows_and_planes() {
        let d = GlobeData {
            events: vec![Event { id: "q1".into(), ..Default::default() }],
            side: vec![SideItem { id: "kev-CVE-2026-1".into(), ..Default::default() }],
            planes: vec![Plane { id: "a1b2c3".into(), ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(raw_ids(&d), vec!["kev-CVE-2026-1", "plane-a1b2c3", "q1"]);
    }
}
