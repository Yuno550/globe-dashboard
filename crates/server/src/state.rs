//! What each source last gave us, and whether it's fresh.

use crate::sources::{Id, Out};
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Clone, Debug, Default)]
pub struct Slot {
    /// loading, ok, stale, error, off
    pub status: String,
    pub updated_at: f64,
    pub note: String,
    pub out: Out,
}

#[derive(Default)]
pub struct Store {
    slots: RwLock<HashMap<Id, Slot>>,
}

impl Store {
    pub fn get(&self, id: Id) -> Option<Slot> {
        self.slots.read().ok()?.get(&id).cloned()
    }

    pub fn set_ok(&self, id: Id, out: Out, now: f64) {
        if let Ok(mut m) = self.slots.write() {
            let note = out.note.clone();
            m.insert(id, Slot { status: "ok".into(), updated_at: now, note, out });
        }
    }

    /// Keeps the last good data and marks it stale, so a hiccup doesn't empty the globe.
    pub fn set_err(&self, id: Id, err: String) {
        if let Ok(mut m) = self.slots.write() {
            let slot = m.entry(id).or_default();
            slot.status = if slot.updated_at > 0.0 { "stale".into() } else { "error".into() };
            slot.note = err;
        }
    }

    pub fn set_off(&self, id: Id, note: &str) {
        if let Ok(mut m) = self.slots.write() {
            m.insert(id, Slot { status: "off".into(), note: note.into(), ..Default::default() });
        }
    }
}
