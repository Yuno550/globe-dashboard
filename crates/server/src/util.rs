//! Small helpers for reading loose JSON and dates.

use chrono::{DateTime, Utc};
use serde_json::Value;

pub fn now_ms() -> f64 {
    Utc::now().timestamp_millis() as f64
}

static LAST_VIEW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A page asked for data just now.
pub fn seen_viewer() {
    LAST_VIEW.store(now_ms() as u64, std::sync::atomic::Ordering::Relaxed);
}

/// Has a page asked for data in the last 15 minutes?
pub fn watched(now: f64) -> bool {
    let t = LAST_VIEW.load(std::sync::atomic::Ordering::Relaxed) as f64;
    t > 0.0 && now - t < 15.0 * 60_000.0
}

/// Milliseconds since 1970 from an RFC 3339 or RFC 2822 date.
pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(s).or_else(|_| DateTime::parse_from_rfc2822(s)).ok().map(|d| d.timestamp_millis() as f64).or_else(|| {
        // "2026-12-15" alone, read as noon UTC.
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .ok()
            .and_then(|d| d.and_hms_opt(12, 0, 0))
            .map(|d| d.and_utc().timestamp_millis() as f64)
    })
}

pub fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

pub fn f(v: &Value, k: &str) -> Option<f64> {
    match v.get(k)? {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(x) => x.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

pub fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

pub fn valid_lat_lon(lat: f64, lon: f64) -> bool {
    lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

/// One item as the source sent it, pretty-printed and capped, for the Raw payload view.
pub fn raw_json(v: &Value) -> String {
    let t = serde_json::to_string_pretty(v).unwrap_or_default();
    cap(&t, 16_000)
}

/// Cuts long text at a character boundary and says so.
pub fn cap(t: &str, max: usize) -> String {
    if t.len() <= max {
        return t.to_string();
    }
    let mut end = max;
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… (cut at {max} bytes)", &t[..end])
}

/// Locks a loaded-model slot. If an earlier call panicked while holding it,
/// the model in it may be broken, so it is dropped (and loaded again on the
/// next use) instead of every later call failing with "busy" until a restart.
#[cfg_attr(not(any(feature = "voice", feature = "ask", feature = "kokoro")), allow(dead_code))]
pub fn lock_fresh<T>(m: &std::sync::Mutex<Option<T>>) -> std::sync::MutexGuard<'_, Option<T>> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => {
            m.clear_poison();
            let mut g = poisoned.into_inner();
            *g = None;
            g
        }
    }
}

pub fn https_only(url: &str) -> String {
    let l = globe_core::text::safe_link(url);
    if l.starts_with("https://") {
        l
    } else {
        String::new()
    }
}

/// Hands freed memory back to the system. The C library on Linux (glibc) keeps
/// freed heap pages for reuse, so after a large one-off (a local model, a big
/// city tile, a feed with thousands of items) the program would stay that size;
/// this gives the free pages back. On Windows and macOS the system heap returns
/// large blocks by itself, so there it does nothing.
pub fn trim_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: malloc_trim only releases memory the allocator already holds as free;
        // glibc allows it at any time, from any thread.
        unsafe {
            malloc_trim(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_time("2026-12-15T10:00:00Z"), Some(1_797_328_800_000.0));
        assert_eq!(parse_time("Tue, 15 Dec 2026 10:00:00 GMT"), Some(1_797_328_800_000.0));
        assert_eq!(parse_time("Tue, 15 Dec 2026 05:00:00 -0500"), Some(1_797_328_800_000.0));
        assert!(parse_time("2026-12-15").is_some());
        assert_eq!(parse_time("soon"), None);
    }

    #[test]
    fn a_panic_while_loaded_frees_the_slot() {
        static SLOT: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
        *lock_fresh(&SLOT) = Some(1);
        let _ = std::thread::spawn(|| {
            let _g = lock_fresh(&SLOT);
            panic!("the model broke");
        })
        .join();
        assert!(SLOT.is_poisoned());
        assert_eq!(*lock_fresh(&SLOT), None, "dropped, to be loaded again");
        assert!(!SLOT.is_poisoned());
        *lock_fresh(&SLOT) = Some(2);
        assert_eq!(*lock_fresh(&SLOT), Some(2));
    }

    #[test]
    fn caps_on_char_boundary() {
        assert_eq!(cap("abc", 10), "abc");
        let c = cap("ééé", 3);
        assert!(c.starts_with('é') && c.contains("cut at 3 bytes"));
        assert!(raw_json(&serde_json::json!({"a": 1})).contains("\"a\": 1"));
    }
}
