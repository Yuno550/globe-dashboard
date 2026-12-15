//! The Earth pictures (NASA, public domain) are downloaded once into the data
//! folder on first run, so the repo stays small and nothing is fetched twice.

use crate::config::Config;
use crate::http::Fetcher;
use std::path::PathBuf;

pub const NAMES: &[&str] = &["day", "night"];
const MAX_BYTES: usize = 40 * 1024 * 1024;

pub fn path(c: &Config, name: &str) -> Option<PathBuf> {
    NAMES.contains(&name).then(|| c.data_dir.join("tex").join(format!("{name}.jpg")))
}

/// Which pictures are saved and ready.
pub fn ready(c: &Config) -> Vec<String> {
    NAMES.iter().filter(|n| path(c, n).is_some_and(|p| p.is_file())).map(|n| n.to_string()).collect()
}

/// Downloads whatever is missing. A failure leaves the dotted Earth in place.
pub async fn ensure(c: &Config, fx: &Fetcher) {
    for (name, url) in [("day", &c.day_texture), ("night", &c.night_texture)] {
        let Some(p) = path(c, name) else { continue };
        if p.is_file() || !url.starts_with("https://") {
            continue;
        }
        match fx.bytes(url, "image/jpeg", MAX_BYTES).await {
            Ok(b) if b.starts_with(&[0xFF, 0xD8]) => {
                if let Some(dir) = p.parent() {
                    let _ = tokio::fs::create_dir_all(dir).await;
                }
                let tmp = p.with_extension("part");
                if tokio::fs::write(&tmp, &b).await.is_ok() {
                    let _ = tokio::fs::rename(&tmp, &p).await;
                    println!("Saved the {name} Earth picture ({} MB).", b.len() / 1_048_576);
                }
            }
            Ok(_) => eprintln!("The {name} Earth picture wasn't a JPEG; keeping the dotted Earth."),
            Err(e) => eprintln!("Couldn't get the {name} Earth picture: {e}"),
        }
    }
}
