//! The Earth pictures. First choice is NASA GIBS (Global Imagery Browse
//! Services), asked for one whole-world picture per layer; the backup is the
//! same NASA imagery as a single file from Visible Earth. Both are free NASA
//! imagery. Saved once in data/tex, so nothing is fetched twice.
//! "We acknowledge the use of imagery provided by services from NASA's Global
//! Imagery Browse Services (GIBS), part of NASA's ESDIS."

use crate::config::Config;
use crate::http::{host, Fetcher};
use globe_core::model::SourceStatus;
use std::path::PathBuf;

pub const NAMES: &[&str] = &["day", "night"];
const MAX_BYTES: usize = 40 * 1024 * 1024;
pub const WMS: &str = "https://gibs.earthdata.nasa.gov/wms/epsg4326/best/wms.cgi";

/// GIBS layers to try in order. A name GIBS doesn't have comes back as an
/// error, not a picture, so the next one is tried.
pub const DAY_LAYERS: &[&str] = &["BlueMarble_NextGeneration", "BlueMarble_ShadedRelief_Bathymetry"];
pub const NIGHT_LAYERS: &[&str] = &["VIIRS_Black_Marble", "VIIRS_CityLights_2012"];

pub fn wms_url(layer: &str, width: u32) -> String {
    format!(
        "{WMS}?SERVICE=WMS&REQUEST=GetMap&VERSION=1.1.1&LAYERS={layer}&STYLES=&SRS=EPSG:4326&BBOX=-180,-90,180,90&WIDTH={width}&HEIGHT={}&FORMAT=image/jpeg",
        width / 2
    )
}

pub fn path(c: &Config, name: &str) -> Option<PathBuf> {
    NAMES.contains(&name).then(|| c.data_dir.join("tex").join(format!("{name}.jpg")))
}

fn note_path(c: &Config, name: &str) -> PathBuf {
    c.data_dir.join("tex").join(format!("{name}.txt"))
}

/// Which pictures are saved and ready.
pub fn ready(c: &Config) -> Vec<String> {
    NAMES.iter().filter(|n| path(c, n).is_some_and(|p| p.is_file())).map(|n| n.to_string()).collect()
}

/// A JPEG of a sensible size, not an error message.
pub fn is_picture(b: &[u8]) -> bool {
    b.len() > 20_000 && b.starts_with(&[0xFF, 0xD8])
}

/// Feed Health row for the pictures.
pub fn status(c: &Config) -> SourceStatus {
    let have = ready(c);
    let notes: Vec<String> =
        NAMES.iter().filter_map(|n| std::fs::read_to_string(note_path(c, n)).ok()).map(|t| t.trim().to_string()).collect();
    let updated = NAMES
        .iter()
        .filter_map(|n| path(c, n))
        .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as f64)
        .fold(0.0, f64::max);
    SourceStatus {
        label: "Earth pictures (NASA GIBS)".into(),
        status: if have.len() == NAMES.len() {
            "ok".into()
        } else if have.is_empty() {
            "loading".into()
        } else {
            "stale".into()
        },
        updated_at: updated,
        note: if notes.is_empty() { "Downloading once on first run".into() } else { notes.join(" · ") },
        group: "world".into(),
        license: "NASA imagery, free to use with credit to GIBS".into(),
        license_url: "https://www.earthdata.nasa.gov/gibs".into(),
        url: WMS.into(),
        backup: "https://eoimages.gsfc.nasa.gov/".into(),
        ttl_s: 0.0,
        ..Default::default()
    }
}

/// Downloads whatever is missing. A failure leaves the dotted Earth in place.
pub async fn ensure(c: &Config, fx: &Fetcher) {
    for name in NAMES {
        let Some(p) = path(c, name) else { continue };
        if p.is_file() {
            continue;
        }
        let (layers, backup) = if *name == "day" { (DAY_LAYERS, &c.day_texture) } else { (NIGHT_LAYERS, &c.night_texture) };
        let mut tries: Vec<(String, String)> = layers.iter().map(|l| (wms_url(l, c.tex_width), format!("NASA GIBS layer {l}"))).collect();
        tries.push((backup.clone(), format!("NASA Visible Earth file from {}", host(backup))));
        for (url, label) in tries {
            match fx.bytes(&url, "image/jpeg", MAX_BYTES).await {
                Ok(b) if is_picture(&b) => {
                    if let Some(dir) = p.parent() {
                        let _ = tokio::fs::create_dir_all(dir).await;
                    }
                    let tmp = p.with_extension("part");
                    if tokio::fs::write(&tmp, &b).await.is_ok() && tokio::fs::rename(&tmp, &p).await.is_ok() {
                        let _ = tokio::fs::write(note_path(c, name), format!("{name}: {label}")).await;
                        println!("Saved the {name} Earth picture from {label} ({} KB).", b.len() / 1024);
                        break;
                    }
                }
                Ok(_) => eprintln!("{label} didn't send a picture; trying the next source."),
                Err(e) => eprintln!("{label}: {e}"),
            }
        }
    }
}

// ---- Clouds ----
// Infrared cloud pictures from the GOES-East, GOES-West and Himawari weather
// satellites through the same NASA GIBS service, one whole-world picture every
// 30 minutes for the last few hours, so the page can scrub through them.
// Cold cloud tops show bright; the globe turns brightness into cloud. Europe
// and Africa sit outside these three satellites' view and stay clear.

/// WMS draws the first layer bottom-most. GOES-East goes on top, so the bright rim at the edge
/// of GOES-West's view (about 60° W) no longer cuts across the Americas and the Atlantic; the
/// seams that are left sit out in the middle of the Pacific.
pub const CLOUD_LAYERS: &str = "GOES-West_ABI_Band13_Clean_Infrared,Himawari_AHI_Band13_Clean_Infrared,GOES-East_ABI_Band13_Clean_Infrared";
pub const CLOUD_FRAMES: usize = 7;
const STEP_MS: f64 = 30.0 * 60_000.0;
/// The satellites' pictures reach GIBS a little late.
const LAG_MS: f64 = 50.0 * 60_000.0;
const CLOUD_MAX: usize = 12 * 1024 * 1024;

pub fn cloud_url(t_ms: f64, width: u32) -> String {
    let at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(t_ms as i64)
        .map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default();
    format!(
        "{WMS}?SERVICE=WMS&REQUEST=GetMap&VERSION=1.1.1&LAYERS={CLOUD_LAYERS}&STYLES=&SRS=EPSG:4326&BBOX=-180,-90,180,90&WIDTH={width}&HEIGHT={}&FORMAT=image/png&TRANSPARENT=TRUE&TIME={at}",
        width / 2
    )
}

/// The frame times to keep, oldest first.
pub fn cloud_times(now: f64) -> Vec<f64> {
    let last = ((now - LAG_MS) / STEP_MS).floor() * STEP_MS;
    (0..CLOUD_FRAMES).rev().map(|i| last - i as f64 * STEP_MS).collect()
}

fn cloud_dir(c: &Config) -> PathBuf {
    c.data_dir.join("tex").join("clouds")
}

pub fn cloud_path(c: &Config, t: f64) -> PathBuf {
    cloud_dir(c).join(format!("{}.png", t as i64))
}

pub fn is_png(b: &[u8]) -> bool {
    b.len() > 2_000 && b.starts_with(&[0x89, b'P', b'N', b'G'])
}

/// Saved frame times, oldest first.
pub fn cloud_ready(c: &Config) -> Vec<f64> {
    let mut v: Vec<f64> = std::fs::read_dir(cloud_dir(c))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().to_str()?.strip_suffix(".png")?.parse::<i64>().ok())
                .map(|t| t as f64)
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(f64::total_cmp);
    v
}

/// One cloud picture by its time in ms ("clouds-1765800000000"). Only saved frames are served.
pub fn cloud_by_name(c: &Config, name: &str) -> Option<PathBuf> {
    let t: i64 = name.strip_prefix("clouds-")?.parse().ok()?;
    cloud_ready(c).iter().any(|x| *x as i64 == t).then(|| cloud_path(c, t as f64))
}

/// Fetches missing frames and deletes old ones while someone is looking. A frame
/// that failed is not asked for again for 10 minutes.
pub async fn clouds_loop(c: Config, fx: Fetcher) {
    if !c.clouds {
        return;
    }
    let width = c.tex_width.min(2048);
    let mut tried: std::collections::HashMap<i64, f64> = Default::default();
    loop {
        let now = crate::util::now_ms();
        if crate::util::watched(now) {
            let want = cloud_times(now);
            let _ = tokio::fs::create_dir_all(cloud_dir(&c)).await;
            tried.retain(|_, at| now - *at < 600_000.0);
            for t in &want {
                let p = cloud_path(&c, *t);
                if p.is_file() || tried.contains_key(&(*t as i64)) {
                    continue;
                }
                tried.insert(*t as i64, now);
                match fx.bytes(&cloud_url(*t, width), "image/png", CLOUD_MAX).await {
                    Ok(b) if is_png(&b) => {
                        let tmp = p.with_extension("part");
                        if tokio::fs::write(&tmp, &b).await.is_ok() {
                            let _ = tokio::fs::rename(&tmp, &p).await;
                        }
                    }
                    Ok(_) => eprintln!("Clouds: GIBS sent no picture for one frame."),
                    Err(e) => eprintln!("Clouds: {e}"),
                }
            }
            for old in cloud_ready(&c) {
                if !want.contains(&old) && now - old > STEP_MS * (CLOUD_FRAMES as f64 + 2.0) {
                    let _ = tokio::fs::remove_file(cloud_path(&c, old)).await;
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    }
}

/// Feed Health row for the clouds.
pub fn cloud_status(c: &Config) -> SourceStatus {
    let have = cloud_ready(c);
    SourceStatus {
        label: "Clouds (GOES and Himawari infrared via NASA GIBS)".into(),
        status: if !c.clouds {
            "off".into()
        } else if have.is_empty() {
            "loading".into()
        } else {
            "ok".into()
        },
        updated_at: have.last().copied().unwrap_or(0.0),
        note: if have.is_empty() { "Fetched while the page is open".into() } else { format!("{} frames, 30 minutes apart", have.len()) },
        group: "sky".into(),
        license: "NASA and NOAA imagery, free to use with credit to GIBS".into(),
        license_url: "https://www.earthdata.nasa.gov/gibs".into(),
        url: WMS.into(),
        ttl_s: 600.0,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_world_request() {
        let u = wms_url("BlueMarble_NextGeneration", 4096);
        assert!(u.starts_with("https://gibs.earthdata.nasa.gov/"));
        assert!(
            u.contains("LAYERS=BlueMarble_NextGeneration") && u.contains("WIDTH=4096&HEIGHT=2048") && u.contains("BBOX=-180,-90,180,90")
        );
        assert!(!is_picture(b"<?xml version=\"1.0\"?><ServiceExceptionReport>"));
        let mut jpg = vec![0xFF, 0xD8];
        jpg.resize(30_000, 0);
        assert!(is_picture(&jpg));
    }

    #[test]
    fn cloud_frames() {
        let now = 1_765_810_000_000.0;
        let t = cloud_times(now);
        assert_eq!(t.len(), CLOUD_FRAMES);
        assert!(t.windows(2).all(|w| w[1] - w[0] == STEP_MS));
        assert!(*t.last().unwrap() <= now - LAG_MS);
        let u = cloud_url(t[0], 2048);
        assert!(u.starts_with("https://gibs.earthdata.nasa.gov/") && u.contains("TIME=") && u.contains("FORMAT=image/png"));
        assert!(u.contains("WIDTH=2048&HEIGHT=1024"));
    }
}
