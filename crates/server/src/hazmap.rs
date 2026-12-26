//! /api/hazmap/<key>: conflict reports, shipwrecks, the storm outlook and US alert areas.
//! Their layers start switched off, so their sources are asked only while a page asks here.

use crate::sources::Id;
use crate::App;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use globe_core::hazmap::{Listed, SERVED};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// A page asks again every 5 minutes while its layer is on.
const KEEP_MS: f64 = 15.0 * 60_000.0;
/// Older than this, reports are no longer "the last 24 hours".
const DAY_MS: f64 = 86_400_000.0;

static ASKED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// The feeds behind each key of SERVED.
const FEEDS: [&[Id]; 4] = [&[Id::Conflict], &[Id::WrecksWikidata, Id::WrecksEmodnet], &[Id::StormOutlook], &[Id::AlertsUs]];

/// True for a feed of these layers that no page has asked for lately.
pub fn resting(id: Id, now: f64) -> bool {
    FEEDS.iter().position(|f| f.contains(&id)).is_some_and(|i| now - ASKED[i].load(Ordering::Relaxed) as f64 > KEEP_MS)
}

/// Whether a page should ask again in seconds. Not when a source is out and there is something
/// to show already: these lists are up to 2 MB, so asking over and over would be a burden.
fn soon(old: bool, fails: u32, some: bool) -> bool {
    old && (fails == 0 || !some)
}

fn send<T: serde::Serialize>(list: Listed<T>) -> Response {
    let mut res = Json(list).into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// A recording has none of these lists.
pub async fn list(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(i) = SERVED.iter().position(|k| *k == key) else { return StatusCode::NOT_FOUND.into_response() };
    let now = crate::util::now_ms();
    if app.play.is_none() {
        ASKED[i].store(now as u64, Ordering::Relaxed);
    }
    let live: Vec<Id> = FEEDS[i].iter().copied().filter(|id| app.play.is_none() && id.enabled(&app.cfg)).collect();
    let mut at = 0.0_f64;
    // For each feed: whether what is here is missing or kept from an earlier run and too old, and its failures.
    let mut state: Vec<(bool, u32)> = vec![];
    let mut look = |id: Id, max_age: f64| {
        let (t, fails) = app.store.with(id, |s| (s.updated_at, s.fails)).unwrap_or_default();
        at = at.max(t);
        state.push((t == 0.0 || now - t > max_age, fails));
    };
    match i {
        0 => {
            live.iter().for_each(|id| look(*id, 3_600_000.0));
            let mut items = vec![];
            for id in &live {
                app.store.with(*id, |s| items.extend(s.out.reports.iter().filter(|r| now - r.t < DAY_MS).cloned()));
            }
            let waiting = state.iter().any(|s| soon(s.0, s.1, !items.is_empty()));
            send(Listed { at, waiting, items })
        }
        1 => {
            live.iter().for_each(|id| look(*id, f64::MAX));
            let mut lists = live.iter().map(|id| app.store.with(*id, |s| s.out.wrecks.clone()).unwrap_or_default());
            let first = lists.next().unwrap_or_default();
            let items = crate::sources::wrecks::merge(first, lists.next().unwrap_or_default());
            let waiting = state.iter().any(|s| soon(s.0, s.1, !items.is_empty()));
            send(Listed { at, waiting, items })
        }
        _ => {
            live.iter().for_each(|id| look(*id, 7_200_000.0));
            let mut items = vec![];
            for id in &live {
                app.store.with(*id, |s| items.extend(s.out.zones.iter().filter(|z| z.until <= 0.0 || z.until > now).cloned()));
            }
            let waiting = state.iter().any(|s| soon(s.0, s.1, !items.is_empty()));
            send(Listed { at, waiting, items })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_that_is_out_does_not_have_pages_ask_on_and_on() {
        assert!(soon(true, 0, true), "the other half is on its way");
        assert!(!soon(true, 3, true) && soon(true, 3, false) && !soon(false, 0, false));
    }

    #[test]
    fn feeds_rest_until_a_page_asks() {
        let now = crate::util::now_ms();
        assert!(resting(Id::StormOutlook, now));
        assert!(!resting(Id::Quakes, now), "only the feeds of these layers");
        ASKED[2].store(now as u64, Ordering::Relaxed);
        assert!(!resting(Id::StormOutlook, now + 60_000.0) && resting(Id::StormOutlook, now + KEEP_MS + 1000.0));
    }
}
