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
}
