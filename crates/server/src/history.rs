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
