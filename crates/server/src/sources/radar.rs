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
use std::io::Read;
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

/// The lower 48 states' newest mosaic before `t`.
fn before(v: &Value, t: i64) -> Option<i64> {
    let rows = v.get("features")?.as_array()?.iter().filter_map(|f| f.get("attributes"));
    let main = rows.filter(|a| a.get("idp_subset").and_then(Value::as_str) == Some("CONUS"));
    main.filter_map(|a| a.get("idp_validtime")?.as_f64()).map(|x| x as i64).filter(|x| *x < t).max()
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

/// West, south, east, north of the lower 48 states, inside their own mosaic only.
const MAIN_BOX: [f64; 4] = [-124.0, 26.0, -67.0, 49.0];

/// Whether the picture holds any echo over the lower 48 states. While a new mosaic comes in,
/// the service can list it and still draw the picture without it (seen on December 24, 2026),
/// and it is never dry over all of them. None when the picture isn't plain 8-bit RGBA.
fn has_main(png: &[u8]) -> Option<bool> {
    let (mut at, mut idat, mut width) = (8, Vec::new(), 0);
    while let Some(head) = png.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let body = png.get(at + 8..at.checked_add(8)?.checked_add(len)?)?;
        match &head[4..] {
            b"IHDR" => {
                // Bit depth, colour type, compression, filter, interlace.
                if body.get(8..13)? != [8, 6, 0, 0, 0] {
                    return None;
                }
                width = u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize;
            }
            b"IDAT" => idat.extend_from_slice(body),
            _ => {}
        }
        at += 12 + len;
    }
    let [w, _, e, n] = RADAR_BOX;
    let px = width as f64 / (e - w);
    let (left, right) = (((MAIN_BOX[0] - w) * px) as usize, ((MAIN_BOX[2] - w) * px) as usize);
    let (top, bottom) = (((n - MAIN_BOX[3]) * px) as usize, ((n - MAIN_BOX[1]) * px) as usize);
    let mut rows = flate2::read::ZlibDecoder::new(idat.as_slice());
    let (mut above, mut line, mut filter) = (vec![0u8; width * 4], vec![0u8; width * 4], [0u8]);
    for y in 0..bottom {
        rows.read_exact(&mut filter).ok()?;
        rows.read_exact(&mut line).ok()?;
        for i in 0..line.len() {
            let (a, c) = if i >= 4 { (line[i - 4] as i32, above[i - 4] as i32) } else { (0, 0) };
            let b = above[i] as i32;
            let guess = match filter[0] {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return None,
            };
            line[i] = line[i].wrapping_add(guess as u8);
        }
        if y >= top && (left..right).any(|x| line[x * 4 + 3] > 0) {
            return Some(true);
        }
        std::mem::swap(&mut above, &mut line);
    }
    Some(false)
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

/// Fetches and saves the picture for one time. False when the lower 48 states are missing from it.
async fn draw(fx: &Fetcher, data: &Path, t: i64) -> Result<bool, String> {
    let png = fx.bytes_slow(&picture_url(t), "image/png", MAX_BYTES, WAIT).await?;
    if !is_radar_png(&png) {
        return Err("the radar service didn't send a picture".into());
    }
    let (png, whole) = tokio::task::spawn_blocking(move || {
        let whole = has_main(&png) != Some(false);
        (png, whole)
    })
    .await
    .map_err(|e| format!("couldn't read the radar picture: {e}"))?;
    if !whole {
        return Ok(false);
    }
    let path = file(data, t);
    let tmp = path.with_extension("part");
    tokio::fs::create_dir_all(dir(data)).await.map_err(|e| format!("couldn't save the radar picture: {e}"))?;
    tokio::fs::write(&tmp, &png).await.map_err(|e| format!("couldn't save the radar picture: {e}"))?;
    tokio::fs::rename(&tmp, &path).await.map_err(|e| format!("couldn't save the radar picture: {e}"))?;
    tidy(data).await;
    Ok(true)
}

pub async fn fetch(fx: &Fetcher, c: &crate::config::Config) -> Result<Out, String> {
    let list = fx.json_from(&[SERVICE], |v| newest(v).map(|_| ()).ok_or_else(|| "the answer had no picture time".into())).await?.0;
    let first = newest(&list).ok_or("the radar service gave no picture time")?;
    let mut shown = None;
    for t in [Some(first), before(&list, first)].into_iter().flatten() {
        let age = crate::util::now_ms() - t as f64;
        if age > MAX_AGE_MS {
            return Err(format!("the newest radar picture is {:.0} minutes old, so it isn't shown", age / 60_000.0));
        }
        if file(&c.data_dir, t).is_file() || draw(fx, &c.data_dir, t).await? {
            shown = Some(t);
            break;
        }
    }
    let t = shown.ok_or("the radar service sent a picture without the lower 48 states, so it isn't shown")?;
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

    #[test]
    fn a_picture_without_the_lower_48_states_is_not_shown() {
        use std::io::Write;
        const W: usize = 976;
        const H: usize = 488;
        // An RGBA picture with one echo at a place, each row written with the filter given.
        let picture = |lat: f64, lon: f64, filter: u8| {
            let [w, _, _, n] = RADAR_BOX;
            let (ex, ey) = (((lon - w) * 8.0) as usize, ((n - lat) * 8.0) as usize);
            let row = |y: usize| (0..W).flat_map(|x| if (x, y) == (ex, ey) { [40, 200, 80, 255] } else { [0; 4] }).collect::<Vec<u8>>();
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            for y in 0..H {
                let (line, above) = (row(y), if y > 0 { row(y - 1) } else { vec![0; W * 4] });
                z.write_all(&[filter]).unwrap();
                let out: Vec<u8> = (0..line.len())
                    .map(|i| {
                        let a = if i >= 4 { line[i - 4] } else { 0 };
                        let c = if i >= 4 { above[i - 4] } else { 0 };
                        let b = above[i];
                        let (p, near) = (a as i32 + b as i32 - c as i32, |v: u8, p: i32| (p - v as i32).abs());
                        let guess = match filter {
                            1 => a,
                            2 => b,
                            3 => ((a as u16 + b as u16) / 2) as u8,
                            4 if near(a, p) <= near(b, p) && near(a, p) <= near(c, p) => a,
                            4 if near(b, p) <= near(c, p) => b,
                            4 => c,
                            _ => 0,
                        };
                        line[i].wrapping_sub(guess)
                    })
                    .collect();
                z.write_all(&out).unwrap();
            }
            let mut b = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            let mut head = Vec::new();
            head.extend((W as u32).to_be_bytes());
            head.extend((H as u32).to_be_bytes());
            head.extend([8, 6, 0, 0, 0]);
            for (kind, body) in [(b"IHDR", head), (b"IDAT", z.finish().unwrap()), (b"IEND", vec![])] {
                b.extend((body.len() as u32).to_be_bytes());
                b.extend(kind);
                b.extend(body);
                b.extend([0; 4]);
            }
            b
        };
        for filter in 0..=4 {
            assert_eq!(has_main(&picture(39.0, -97.0, filter)), Some(true), "Kansas, filter {filter}");
            assert_eq!(has_main(&picture(61.0, -150.0, filter)), Some(false), "only Alaska, filter {filter}");
            assert_eq!(has_main(&picture(18.0, -66.5, filter)), Some(false), "only Puerto Rico, filter {filter}");
        }
        assert_eq!(has_main(&png(WIDTH, HEIGHT)), None, "not a picture this can read");
        // The one to ask for instead is the lower 48 states' mosaic before it.
        let list = serde_json::from_str(LIST).unwrap();
        assert_eq!(before(&list, 1_798_088_179_000), Some(1_798_087_805_000));
        assert_eq!(before(&list, 1_798_087_805_000), None);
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
