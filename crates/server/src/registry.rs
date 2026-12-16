//! Runs each feed: waits its fresh time, fetches through its circuit breaker,
//! keeps the last good copy (on disk too), and wakes early for a manual refresh.

use crate::cache;
use crate::sources::{Ctx, Id};
use crate::util::now_ms;
use globe_core::breaker::{jitter_from, Breaker};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// A manual refresh is ignored if the feed fetched this recently.
const MIN_GAP_MS: f64 = 30_000.0;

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
    // EPSS and NVD score the KEV bugs, so they wait for the KEV list (up to 3 minutes).
    if matches!(id, Id::Epss | Id::Nvd) && due <= now {
        for _ in 0..90 {
            if cx.store.get(Id::Kev).is_some_and(|s| !s.out.side.is_empty()) {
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
    loop {
        let wait = (due - now_ms()).max(0.0);
        let woke = tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(wait as u64)) => false,
            _ = wake.notified(), if info.refreshable => true,
        };
        let now = now_ms();
        if woke && now - last_try < MIN_GAP_MS {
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
        let result = id.fetch(&cx).await;
        let latency = t0.elapsed().as_secs_f64() * 1000.0;
        let done = now_ms();
        match result {
            Ok(out) => {
                br.success();
                due = done + ttl_ms;
                cx.store.set_ok(id, out, done, latency, due);
                if let Some(slot) = cx.store.get(id) {
                    cache::save(&dir, id, &slot).await;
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
    fn cached_copy_delays_first_fetch_only_while_fresh() {
        assert_eq!(first_due(1000.0, None, 500.0), 1000.0);
        assert_eq!(first_due(1000.0, Some(800.0), 500.0), 1300.0);
        assert_eq!(first_due(1000.0, Some(100.0), 500.0), 1000.0);
    }
}
