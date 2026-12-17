//! Each feed's last good answer is saved in data/cache, so a restart shows
//! the globe at once and a source that's down still has its last copy.

use crate::sources::Id;
use crate::state::Slot;
use std::path::{Path, PathBuf};

fn file(dir: &Path, id: Id) -> PathBuf {
    dir.join("cache").join(format!("{}.json", id.key()))
}

pub fn load(dir: &Path, id: Id) -> Option<Slot> {
    let text = std::fs::read_to_string(file(dir, id)).ok()?;
    let slot: Slot = serde_json::from_str(&text).ok()?;
    (slot.updated_at > 0.0).then_some(slot)
}

/// Saves one slot (the tests' way in; the program uses `bytes` and `save_bytes`).
#[cfg(test)]
pub async fn save(dir: &Path, id: Id, slot: &Slot) {
    let Ok(text) = serde_json::to_vec(slot) else { return };
    save_bytes(dir, id, text).await;
}

/// The slot as it goes to disk: made under the store's read lock, so the
/// feed's data (thousands of cameras, planes or buses) isn't copied first.
pub fn bytes(slot: &Slot) -> Option<Vec<u8>> {
    serde_json::to_vec(slot).ok()
}

/// Writes one feed's saved slot (from `bytes`). Writes to a temporary file
/// first, so a crash never leaves half a file.
pub async fn save_bytes(dir: &Path, id: Id, text: Vec<u8>) {
    let path = file(dir, id);
    if let Some(d) = path.parent() {
        let _ = tokio::fs::create_dir_all(d).await;
    }
    let tmp = path.with_extension("part");
    if tokio::fs::write(&tmp, &text).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, &path).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Out;

    #[tokio::test]
    async fn round_trip() {
        let dir = std::env::temp_dir().join(format!("gd-cache-{}", std::process::id()));
        let mut slot = Slot { status: "ok".into(), updated_at: 5.0, ..Default::default() };
        slot.out = Out { note: "hi".into(), ..Default::default() };
        slot.out.raw.insert("a".into(), "raw".into());
        save(&dir, Id::Quakes, &slot).await;
        let back = load(&dir, Id::Quakes).unwrap();
        assert_eq!((back.updated_at, back.out.note.as_str(), back.out.raw["a"].as_str()), (5.0, "hi", "raw"));
        assert!(load(&dir, Id::News).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
