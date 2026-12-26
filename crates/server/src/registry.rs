//! Runs each feed: waits its fresh time, fetches through its circuit breaker,
//! keeps the last good copy (on disk too), and wakes early for a manual refresh.

use crate::cache;
use crate::sources::{avwx, Ctx, Id};
use crate::util::now_ms;
use globe_core::breaker::{jitter_from, Breaker};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// A manual refresh is ignored if the feed fetched this recently.
const MIN_GAP_MS: f64 = 30_000.0;

/// Feeds that fetch every minute or two (planes, buses, trains) write their
/// disk copy at most this often. The copy is only what a restart shows first,
/// and writing thousands of items each minute cost CPU and disk for nothing.
const DISK_EVERY_MS: f64 = 300_000.0;

/// Whether this good fetch should also go to disk (the first one always does).
pub fn save_now(ttl_ms: f64, now: f64, saved_at: f64) -> bool {
    saved_at <= 0.0 || ttl_ms >= DISK_EVERY_MS || now - saved_at >= DISK_EVERY_MS
}

/// The longest one fetch may take, all its requests together. Each request
/// already stops after 30 seconds (Overpass: 2 minutes), but a feed that makes
/// several, or reads a stream, could otherwise hold its slot for good.
pub const FETCH_LIMIT: Duration = Duration::from_secs(240);

/// Runs one fetch on its own task, with a time limit. A panic on odd data or
/// a fetch that never ends becomes an ordinary error, so the feed keeps its
/// last good copy and tries again later instead of stopping for good.
pub async fn guarded<F, T>(limit: Duration, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    let mut task = tokio::spawn(fut);
    match tokio::time::timeout(limit, &mut task).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) if e.is_panic() => Err("the app couldn't read this answer (a bug); it will try again later".into()),
        Ok(Err(_)) => Err("the fetch was stopped".into()),
        Err(_) => {
            task.abort();
            Err(format!("took longer than {} seconds, so it was stopped", limit.as_secs()))
        }
    }
}

fn jitter() -> f64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    jitter_from(nanos)
}

/// When the first fetch is due, given a cached copy: right away if there's
/// none or it's past its fresh time, otherwise when it runs out.
pub fn first_due(now: f64, cached_at: Option<f64>, ttl_ms: f64) -> f64 {
    match cached_at {
        Some(t) if t > 0.0 && t + ttl_ms > now => t + ttl_ms,
        _ => now,
    }
}

/// The longest sleep before looking at the clock again. Sleeping stands still while a laptop
/// is asleep, so one long sleep would leave last night's data up for hours after it wakes.
const NAP_MS: f64 = 30_000.0;

/// How long to sleep now for a fetch due at `due`.
fn nap(due: f64, now: f64) -> Duration {
    Duration::from_millis((due - now).clamp(0.0, NAP_MS).ceil() as u64)
}

pub async fn run(id: Id, cx: Ctx, wake: Arc<Notify>) {
    let info = id.info();
    let ttl_ms = info.ttl_s as f64 * 1000.0;
    let dir = cx.cfg.data_dir.clone();
    let cached = cache::load(&dir, id);
    let now = now_ms();
    let mut due = first_due(now, cached.as_ref().map(|s| s.updated_at), ttl_ms);
    if let Some(slot) = cached {
        cx.store.restore(id, slot, due > now);
    }
    if avwx::resting(id, now) {
        due = now;
    }
    // EPSS and NVD score the KEV bugs, so they wait for the KEV list (up to 3 minutes).
    if matches!(id, Id::Epss | Id::Nvd) && due <= now {
        for _ in 0..90 {
            if cx.store.with(Id::Kev, |s| !s.out.side.is_empty()).unwrap_or(false) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    let now = now_ms();
    // Spread the start so every feed doesn't call out in the same second.
    due = due.max(now + jitter() * 3000.0);
    cx.store.set_next(id, due);
    let mut br = Breaker::new(info.retry_s as f64 * 1000.0, info.max_retry_s as f64 * 1000.0).open_after(info.open_after);
    let mut last_try = 0.0;
    let mut saved_at = 0.0;
    loop {
        let woke = tokio::select! {
            _ = tokio::time::sleep(nap(due, now_ms())) => false,
            _ = wake.notified(), if info.refreshable => true,
        };
        let now = now_ms();
        if !woke && now < due {
            continue;
        }
        if woke && now - last_try < MIN_GAP_MS {
            continue;
        }
        // Airport weather and flight hazards rest while their layer is off.
        if avwx::resting(id, now) {
            due = now + avwx::REST_MS;
            if cx.store.with(id, |s| s.status != "off").unwrap_or(true) {
                cx.store.set_off(id, avwx::REST_NOTE);
            }
            continue;
        }
        // Feeds for layers that start switched off wait until one is asked for (hazmap.rs).
        if crate::hazmap::resting(id, now) {
            due = due.max(now + 3_000.0);
            if cx.store.with(id, |s| s.updated_at == 0.0 && s.fails == 0).unwrap_or(true) {
                cx.store.set_off(id, "Asked for once its layer is switched on");
            }
            cx.store.set_next(id, due);
            continue;
        }
        // Heavy feeds rest while nobody has the page open.
        if info.watched_only && !crate::util::watched(now) {
            due = now + 60_000.0;
            cx.store.set_next(id, due);
            continue;
        }
        if !br.allow(now) {
            due = br.open_until;
            cx.store.set_next(id, due);
            continue;
        }
        last_try = now;
        let t0 = Instant::now();
        let cx2 = cx.clone();
        let result = guarded(FETCH_LIMIT, async move { id.fetch(&cx2).await }).await;
        let latency = t0.elapsed().as_secs_f64() * 1000.0;
        let done = now_ms();
        match result {
            Ok(out) => {
                br.success();
                due = done + ttl_ms;
                cx.store.set_ok(id, out, done, latency, due);
                if save_now(ttl_ms, done, saved_at) {
                    saved_at = done;
                    if let Some(text) = cx.store.with(id, cache::bytes).flatten() {
                        cache::save_bytes(&dir, id, text).await;
                    }
                }
            }
            Err(e) => {
                eprintln!("{}: {e}", info.label);
                let w = br.failure(done, jitter());
                due = done + w;
                cx.store.set_err(id, e, br.fails, br.word(), due);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_feeds_save_to_disk_every_five_minutes() {
        assert!(save_now(60_000.0, 1_000.0, 0.0), "the first good fetch is saved");
        assert!(!save_now(60_000.0, 120_000.0, 60_000.0), "a minute later: not yet");
        assert!(save_now(60_000.0, 400_000.0, 60_000.0), "five minutes on: saved again");
        assert!(save_now(600_000.0, 630_000.0, 600_000.0), "slow feeds save every fetch, a manual refresh too");
    }

    #[test]
    fn a_long_wait_is_slept_in_short_naps() {
        assert_eq!(nap(21_600_000.0, 0.0), Duration::from_secs(30), "the clock is read again soon, in case the computer slept");
        assert_eq!(nap(1_500.2, 0.0), Duration::from_millis(1501), "never wakes just before it's due");
        assert_eq!(nap(0.0, 5_000.0), Duration::ZERO);
    }

    #[test]
    fn cached_copy_delays_first_fetch_only_while_fresh() {
        assert_eq!(first_due(1000.0, None, 500.0), 1000.0);
        assert_eq!(first_due(1000.0, Some(800.0), 500.0), 1300.0);
        assert_eq!(first_due(1000.0, Some(100.0), 500.0), 1000.0);
    }

    #[tokio::test]
    async fn a_panic_or_a_hang_is_an_error_not_the_end_of_the_feed() {
        let ok = guarded(Duration::from_secs(5), async { Ok::<u8, String>(7) }).await;
        assert_eq!(ok, Ok(7));
        let bad = guarded(Duration::from_secs(5), async {
            let v: Vec<u8> = std::hint::black_box(Vec::new());
            let x = v[3];
            Ok::<u8, String>(x)
        })
        .await;
        assert!(bad.unwrap_err().contains("couldn't read"));
        let slow = guarded(Duration::from_millis(50), async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            Ok::<u8, String>(1)
        })
        .await;
        assert!(slow.unwrap_err().contains("took longer"));
        assert!(FETCH_LIMIT > crate::sources::osm::WAIT, "Overpass gets its full wait");
    }
}
