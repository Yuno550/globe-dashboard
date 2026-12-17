//! Where each frame's time goes, for the CI feature test. Off unless the page
//! sets `window.__prof = true` before the app starts; then every frame adds the
//! time between marks, and `prof_report()` lists the averages.

use std::cell::RefCell;
use wasm_bindgen::prelude::*;

#[derive(Default)]
struct Prof {
    on: Option<bool>,
    last: f64,
    frames: u32,
    sums: Vec<(&'static str, f64)>,
}

thread_local! {
    static PROF: RefCell<Prof> = RefCell::new(Prof::default());
}

fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
}

fn wanted() -> bool {
    web_sys::window().and_then(|w| js_sys::Reflect::get(&w, &JsValue::from_str("__prof")).ok()).is_some_and(|v| v.is_truthy())
}

/// Starts a frame.
pub fn begin() {
    PROF.with(|p| {
        let mut p = p.borrow_mut();
        let on = *p.on.get_or_insert_with(wanted);
        if on {
            p.frames += 1;
            let t = now();
            // The time from the end of the last frame: the browser's own work in between.
            if p.last > 0.0 {
                let d = t - p.last;
                match p.sums.iter_mut().find(|(n, _)| *n == "between") {
                    Some(s) => s.1 += d,
                    None => p.sums.push(("between", d)),
                }
            }
            p.last = t;
        }
    });
}

/// Adds the time since the last mark to `name`.
pub fn mark(name: &'static str) {
    PROF.with(|p| {
        let mut p = p.borrow_mut();
        if p.on != Some(true) {
            return;
        }
        let t = now();
        let d = t - p.last;
        p.last = t;
        match p.sums.iter_mut().find(|(n, _)| *n == name) {
            Some(s) => s.1 += d,
            None => p.sums.push((name, d)),
        }
    });
}

/// The average ms per frame in each part since the last report, and starts over.
#[wasm_bindgen]
pub fn prof_report() -> String {
    PROF.with(|p| {
        let mut p = p.borrow_mut();
        let n = p.frames.max(1) as f64;
        let parts: Vec<String> = p.sums.iter().map(|(k, v)| format!("{k} {:.1}", v / n)).collect();
        let out = format!("{} frames: {}", p.frames, parts.join(" · "));
        p.frames = 0;
        p.sums.clear();
        out
    })
}
