//! Rain radar over the United States: NOAA's National Weather Service serves its
//! Multi-Radar/Multi-Sensor (MRMS) mosaic as a public ArcGIS image service. The app asks
//! it which mosaics it holds, then for one picture of the newest time all regions share, over the
//! lower 48 states, Alaska, Hawaii and the Caribbean (Guam is outside the picture).
//! Saved in data/tex/radar; the page asks for it as /tex/radar-<ms>.

use crate::http::Fetcher;
use crate::sources::Out;
use globe_core::model::RADAR_BOX;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SERVICE: &str =
    "https://mapservices.weather.noaa.gov/eventdriven/rest/services/radar/radar_base_reflectivity_time/ImageServer/query?where=1%3D1&outFields=idp_subset,idp_validtime&returnGeometry=false&orderByFields=idp_validtime%20DESC&resultRecordCount=40&f=json";
const EXPORT: &str =
    "https://mapservices.weather.noaa.gov/eventdriven/rest/services/radar/radar_base_reflectivity_time/ImageServer/exportImage";

/// 32 pixels a degree, about 3.5 km: a picture every graphics card takes.
const WIDTH: u32 = 3904;
const HEIGHT: u32 = 1952;
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The service draws the picture when asked: 4 seconds on a good day, over 20 on a busy one.
const WAIT: std::time::Duration = std::time::Duration::from_secs(90);
/// The mosaics arrive 3 to 15 minutes after their time. A picture older than this is not shown as the radar now.
pub const MAX_AGE_MS: f64 = 90.0 * 60_000.0;

/// A region this far behind the lower 48 states has stopped sending: the rest don't wait for it.
const BEHIND_MS: i64 = 20 * 60_000;

/// The newest time every region has a mosaic for, from the service's list of them.
/// Each region (CONUS, ALASKA, HAWAII, CARIB, GUAM) has its own times, seconds to minutes
/// apart, and its latest mosaic counts for that one moment until the next arrives. Asked
/// for the newest time of all, the service leaves the other regions empty. Without the lower
/// 48 states there is no picture: an empty map would read as no rain.
pub fn newest(v: &Value) -> Option<i64> {
    let mut last: BTreeMap<&str, i64> = BTreeMap::new();
    for row in v.get("features")?.as_array()? {
        let Some(a) = row.get("attributes") else { continue };
        let (Some(region), Some(t)) = (a.get("idp_subset").and_then(Value::as_str), a.get("idp_validtime").and_then(Value::as_f64)) else {
            continue;
        };
        // Guam is outside the picture.
        if region != "GUAM" && t > 0.0 {
            let e = last.entry(region).or_insert(0);
            *e = (*e).max(t as i64);
        }
    }
    let main = *last.get("CONUS")?;
    last.into_values().filter(|t| main - t <= BEHIND_MS).min()
}

pub fn picture_url(t: i64) -> String {
    let [w, s, e, n] = RADAR_BOX;
    format!(
        "{EXPORT}?bbox={w},{s},{e},{n}&bboxSR=4326&imageSR=4326&size={WIDTH},{HEIGHT}&format=png32&transparent=true&interpolation=RSP_NearestNeighbor&time={t}&f=image"
    )
}

/// A PNG of the size asked for, not an error message.
pub fn is_radar_png(b: &[u8]) -> bool {
    let side = |at: usize| b.get(at..at + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]));
    crate::gibs::is_png(b) && side(16) == Some(WIDTH) && side(20) == Some(HEIGHT)
}

fn dir(data: &Path) -> PathBuf {
    data.join("tex").join("radar")
}

fn file(data: &Path, t: i64) -> PathBuf {
    dir(data).join(format!("{t}.png"))
}

/// The picture's time if that picture is on disk, else 0.
pub fn saved(data: &Path, t: f64) -> f64 {
    if t > 0.0 && file(data, t as i64).is_file() {
        t
    } else {
        0.0
    }
}

/// The same, but only while the picture is recent enough to be called now.
pub fn current(data: &Path, t: f64, now: f64) -> f64 {
    if now - t <= MAX_AGE_MS {
        saved(data, t)
    } else {
        0.0
    }
}

/// One picture by its name on the page ("radar-1765800000000"). Only a number gets through.
pub fn by_name(data: &Path, name: &str) -> Option<PathBuf> {
    let t: i64 = name.strip_prefix("radar-")?.parse().ok()?;
    Some(file(data, t)).filter(|p| p.is_file())
}

/// Keeps the two newest pictures: a page may still be asking for the one before.
async fn tidy(data: &Path) {
    let Ok(list) = std::fs::read_dir(dir(data)) else { return };
    let mut times: Vec<i64> = list.filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".png")?.parse().ok()).collect();
    times.sort_unstable_by(|a, b| b.cmp(a));
    for t in times.into_iter().skip(2) {
        let _ = tokio::fs::remove_file(file(data, t)).await;
    }
}

pub async fn fetch(fx: &Fetcher, c: &crate::config::Config) -> Result<Out, String> {
    let list = fx.json_from(&[SERVICE], |v| newest(v).map(|_| ()).ok_or_else(|| "the answer had no picture time".into())).await?.0;
    let t = newest(&list).ok_or("the radar service gave no picture time")?;
    let age = crate::util::now_ms() - t as f64;
    if age > MAX_AGE_MS {
        return Err(format!("the newest radar picture is {:.0} minutes old, so it isn't shown", age / 60_000.0));
    }
    let path = file(&c.data_dir, t);
    if !path.is_file() {
        let png = fx.bytes_slow(&picture_url(t), "image/png", MAX_BYTES, WAIT).await?;
        if !is_radar_png(&png) {
            return Err("the radar service didn't send a picture".into());
        }
        let tmp = path.with_extension("part");
        tokio::fs::create_dir_all(dir(&c.data_dir)).await.map_err(|e| format!("couldn't save the radar picture: {e}"))?;
        tokio::fs::write(&tmp, &png).await.map_err(|e| format!("couldn't save the radar picture: {e}"))?;
        tokio::fs::rename(&tmp, &path).await.map_err(|e| format!("couldn't save the radar picture: {e}"))?;
        tidy(&c.data_dir).await;
    }
    let at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(t).map(|d| d.format("%H:%M UTC").to_string()).unwrap_or_default();
    Ok(Out { radar: t as f64, note: format!("Radar picture of {at}"), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest ten mosaics as the service listed them on December 24, 2026.
    const LIST: &str = r#"{"features": [
        {"attributes": {"idp_subset": "CARIB", "idp_validtime": 1798088218000}},
        {"attributes": {"idp_subset": "GUAM", "idp_validtime": 1798088218000}},
        {"attributes": {"idp_subset": "HAWAII", "idp_validtime": 1798088218000}},
        {"attributes": {"idp_subset": "ALASKA", "idp_validtime": 1798088216000}},
        {"attributes": {"idp_subset": "CONUS", "idp_validtime": 1798088179000}},
        {"attributes": {"idp_subset": "HAWAII", "idp_validtime": 1798087857000}},
        {"attributes": {"idp_subset": "ALASKA", "idp_validtime": 1798087855000}},
        {"attributes": {"idp_subset": "CARIB", "idp_validtime": 1798087854000}},
        {"attributes": {"idp_subset": "GUAM", "idp_validtime": 1798087854000}},
        {"attributes": {"idp_subset": "CONUS", "idp_validtime": 1798087805000}}]}"#;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.resize(5_000, 0);
        b
    }

    #[test]
    fn asks_for_the_newest_picture() {
        let t = newest(&serde_json::from_str(LIST).unwrap()).unwrap();
        assert_eq!(t, 1_798_088_179_000, "the lower 48 states' mosaic, not Hawaii's 39 seconds later");
        let u = picture_url(t);
        assert!(u.starts_with("https://mapservices.weather.noaa.gov/"));
        assert!(u.contains("bbox=-178,10,-56,71&") && u.contains("size=3904,1952&") && u.contains("time=1798088179000&"), "{u}");
        // Square pixels: as many a degree across as down.
        let [w, s, e, n] = RADAR_BOX;
        assert_eq!(WIDTH as f64 / (e - w), HEIGHT as f64 / (n - s));
        assert_eq!(newest(&serde_json::json!({"error": {"code": 500}})), None);
        assert_eq!(newest(&serde_json::json!({"features": []})), None);
    }

    #[test]
    fn waits_for_every_region_but_not_for_one_that_stopped() {
        let row = |r: &str, t: i64| serde_json::json!({"attributes": {"idp_subset": r, "idp_validtime": t}});
        // The lower 48 states' new mosaic is in and the other regions' aren't yet.
        let mut v: Value = serde_json::from_str(LIST).unwrap();
        v["features"].as_array_mut().unwrap().drain(..4);
        assert_eq!(newest(&v), Some(1_798_087_854_000));
        let t = 1_798_088_179_000;
        assert_eq!(newest(&serde_json::json!({"features": [row("CONUS", t), row("ALASKA", t - 3 * 3_600_000)]})), Some(t));
        assert_eq!(newest(&serde_json::json!({"features": [row("ALASKA", t), row("CONUS", t - 3 * 3_600_000)]})), Some(t - 3 * 3_600_000));
        assert_eq!(newest(&serde_json::json!({"features": [row("GUAM", t), row("ALASKA", t)]})), None);
    }

    #[test]
    fn only_a_whole_picture_counts() {
        assert!(is_radar_png(&png(WIDTH, HEIGHT)));
        assert!(!is_radar_png(&png(400, 400)));
        assert!(!is_radar_png(br#"{"error":{"code":400,"message":"Unable to complete operation."}}"#));
        assert!(!is_radar_png(b""));
    }

    #[tokio::test]
    async fn old_pictures_are_not_shown_and_get_tidied() {
        let data = std::env::temp_dir().join(format!("gd-radar-{}", std::process::id()));
        std::fs::create_dir_all(dir(&data)).unwrap();
        for t in [1_000, 2_000, 3_000] {
            std::fs::write(file(&data, t), b"x").unwrap();
        }
        tidy(&data).await;
        assert!(by_name(&data, "radar-1000").is_none(), "the oldest went");
        assert!(by_name(&data, "radar-2000").is_some() && by_name(&data, "radar-3000").is_some());
        assert!(by_name(&data, "radar-../3000").is_none() && by_name(&data, "clouds-3000").is_none());
        assert_eq!(current(&data, 3_000.0, 4_000.0), 3_000.0);
        assert_eq!(current(&data, 3_000.0, 4_000.0 + MAX_AGE_MS), 0.0, "too old to call now");
        assert_eq!(current(&data, 9_000.0, 9_000.0), 0.0, "never saved");
        assert_eq!(saved(&data, 0.0), 0.0);
        let _ = std::fs::remove_dir_all(&data);
    }
}
