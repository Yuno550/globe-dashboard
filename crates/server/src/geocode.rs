//! Place and address search online, for names the built-in place list lacks.
//! It asks Photon, komoot's OpenStreetMap search (no key), and only when
//! someone pressed Enter or a search button on the page: never while typing.
//!
//! Photon's README (github.com/komoot/photon) allows this: "You are welcome to
//! use the API for your project as long as the number of requests stay in a
//! reasonable limit. Extensive usage will be throttled or completely banned."
//! So: one request at a time, at most one a second, answers are kept for a day,
//! and after a "too many" or "no" the app leaves the service alone for a while.
//! The request holds the typed words and nothing else: no home, no view, no CONTACT.

use crate::http::Fetcher;
use crate::util::{arr, s, valid_lat_lon};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const URL: &str = "https://photon.komoot.io/api/";
/// How the page credits every answer.
pub const SOURCE: &str = "© OpenStreetMap contributors (ODbL), via Photon by komoot";

const MAX_Q: usize = 160;
const MAX_HITS: usize = 5;
const GAP: Duration = Duration::from_secs(1);
/// The longest a search waits for its turn before the page hears "busy".
const WAIT: Duration = Duration::from_secs(8);
const KEEP: Duration = Duration::from_secs(24 * 3600);
const MAX_KEPT: usize = 300;
/// After "too many requests" or "forbidden", ask nothing for this long.
const BACK_OFF: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub name: String,
    pub sub: String,
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

/// The typed words as one plain line, or None when there is nothing to look up.
pub fn clean(q: &str) -> Option<String> {
    let t: String = q.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_Q).collect();
    (t.chars().filter(|c| c.is_alphanumeric()).count() >= 2).then_some(t)
}

pub fn url(q: &str) -> String {
    let enc: String = q
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{URL}?q={enc}&limit={MAX_HITS}&lang=en")
}

/// A zoom that fits the place: from its outline when Photon sends one
/// ([west, north, east, south]), else from what kind of place it is.
fn zoom_for(kind: &str, extent: &[Value]) -> f64 {
    let closest = if kind == "house" { 9000.0 } else { 5000.0 };
    let e: Vec<f64> = extent.iter().filter_map(Value::as_f64).collect();
    if let [w, n, e, so] = e[..] {
        let tall = (n - so).abs() * 111.2;
        let wide = (e - w).abs() * 111.2 * ((n + so) / 2.0).to_radians().cos();
        // The camera stands about 14,000 km / zoom away; leave some room around the place.
        return (14_000.0 / (tall.max(wide) * 1.6).max(0.1)).clamp(2.0, closest);
    }
    match kind {
        "country" => 2.5,
        "state" => 6.0,
        "county" => 40.0,
        "city" => 150.0,
        "district" | "locality" => 900.0,
        _ => closest,
    }
}

pub fn parse(v: &Value) -> Vec<Hit> {
    let mut out: Vec<Hit> = Vec::new();
    for x in arr(v, "features") {
        let Some(p) = x.get("properties") else { continue };
        let c = x.get("geometry").map(|g| arr(g, "coordinates")).unwrap_or(&[]);
        let (Some(lon), Some(lat)) = (c.first().and_then(Value::as_f64), c.get(1).and_then(Value::as_f64)) else { continue };
        if !valid_lat_lon(lat, lon) {
            continue;
        }
        let address = [s(p, "housenumber"), s(p, "street")].iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        let named = s(p, "name");
        let name = if named.is_empty() { address.clone() } else { named };
        if name.is_empty() {
            continue;
        }
        let mut parts: Vec<String> = Vec::new();
        for t in [address, s(p, "district"), s(p, "city"), s(p, "county"), s(p, "state"), s(p, "country")] {
            if !t.is_empty() && t != name && !parts.contains(&t) {
                parts.push(t);
            }
        }
        let hit = Hit { name, sub: parts.join(", "), lat, lon, zoom: zoom_for(&s(p, "type"), arr(p, "extent")) };
        // A long street comes back piece by piece with the same words; one row is enough.
        if !out.iter().any(|h| h.name == hit.name && h.sub == hit.sub) {
            out.push(hit);
        }
    }
    out.truncate(MAX_HITS);
    out
}

/// The service said to slow down or stay away.
fn told_off(e: &str) -> bool {
    e.contains(" answered 429") || e.contains(" answered 403")
}

#[derive(Default)]
struct Turn {
    last: Option<Instant>,
    off_until: Option<Instant>,
}

pub struct Places {
    fx: Fetcher,
    on: bool,
    /// Held for a whole request, so there is never more than one.
    turn: tokio::sync::Mutex<Turn>,
    kept: Mutex<HashMap<String, (Instant, Vec<Hit>)>>,
}

impl Places {
    pub fn new(on: bool) -> Self {
        // Its own client: the user's CONTACT (often an email) is not sent with searches.
        Places { fx: Fetcher::new(""), on, turn: Default::default(), kept: Default::default() }
    }

    fn kept(&self, key: &str) -> Option<Vec<Hit>> {
        let m = self.kept.lock().ok()?;
        m.get(key).filter(|(t, _)| t.elapsed() < KEEP).map(|(_, h)| h.clone())
    }

    fn keep(&self, key: String, hits: Vec<Hit>) {
        let Ok(mut m) = self.kept.lock() else { return };
        m.retain(|_, (t, _)| t.elapsed() < KEEP);
        if m.len() >= MAX_KEPT {
            if let Some(oldest) = m.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| k.clone()) {
                m.remove(&oldest);
            }
        }
        m.insert(key, (Instant::now(), hits));
    }

    pub async fn find(&self, q: &str) -> Result<Vec<Hit>, String> {
        self.find_with(q, |u| async move { self.fx.json(&u).await }).await
    }

    async fn find_with<F, R>(&self, q: &str, ask: F) -> Result<Vec<Hit>, String>
    where
        F: FnOnce(String) -> R,
        R: std::future::Future<Output = Result<Value, String>>,
    {
        let key = q.to_lowercase();
        if let Some(h) = self.kept(&key) {
            return Ok(h);
        }
        let mut turn = tokio::time::timeout(WAIT, self.turn.lock()).await.map_err(|_| "busy with other searches, try again in a moment")?;
        // The one before may have asked for the same place.
        if let Some(h) = self.kept(&key) {
            return Ok(h);
        }
        if turn.off_until.is_some_and(|t| Instant::now() < t) {
            return Err("the search service asked for a break, try again in a few minutes".into());
        }
        if let Some(left) = turn.last.and_then(|t| GAP.checked_sub(t.elapsed())) {
            tokio::time::sleep(left).await;
        }
        turn.last = Some(Instant::now());
        let r = ask(url(q)).await.and_then(|v| crate::http::has_list("features")(&v).map(|_| v));
        // The second counts from the end of a slow request, too.
        turn.last = Some(Instant::now());
        match r {
            Ok(v) => {
                let hits = parse(&v);
                self.keep(key, hits.clone());
                Ok(hits)
            }
            Err(e) => {
                if told_off(&e) {
                    turn.off_until = Some(Instant::now() + BACK_OFF);
                }
                Err(e)
            }
        }
    }
}

/// POST /api/places {"q": "350 5th Ave, New York"}, from the page only.
pub async fn post_places(State(app): State<Arc<crate::App>>, headers: HeaderMap, body: Bytes) -> Response {
    let fail = |code: StatusCode, why: &str| crate::no_store((code, Json(serde_json::json!({"error": why}))).into_response());
    if !crate::from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    if !app.places.on {
        return fail(StatusCode::NOT_FOUND, "online place search is turned off in .env (PLACE_SEARCH)");
    }
    if body.len() > 4096 {
        return fail(StatusCode::PAYLOAD_TOO_LARGE, "too long");
    }
    let q = serde_json::from_slice::<Value>(&body).ok().and_then(|v| clean(&s(&v, "q")));
    let Some(q) = q else { return fail(StatusCode::BAD_REQUEST, "nothing to search for") };
    match app.places.find(&q).await {
        Ok(hits) => crate::no_store(Json(serde_json::json!({"hits": hits, "source": SOURCE})).into_response()),
        Err(e) => fail(StatusCode::BAD_GATEWAY, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    // What Photon answered to GitHub's CI on 24 December 2026 (first results of each).
    const EMPIRE: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"osm_type":"W","osm_id":34633854,"osm_key":"office","osm_value":"yes","type":"house","housenumber":"350","name":"Empire State Building","street":"5th Avenue","locality":"Koreatown","district":"Manhattan","city":"New York","state":"New York","country":"United States","postcode":"10118","countrycode":"US","extent":[-73.9865012,40.7489585,-73.9848166,40.7479255]},"geometry":{"type":"Point","coordinates":[-73.9856589,40.7484421]}},{"type":"Feature","properties":{"osm_type":"N","osm_id":357606924,"osm_key":"man_made","osm_value":"tower","type":"house","housenumber":"350","name":"WNEW-FM (New York)","street":"5th Avenue","locality":"Koreatown","district":"Manhattan","city":"New York","state":"New York","country":"United States","postcode":"10118","countrycode":"US"},"geometry":{"type":"Point","coordinates":[-73.9856903,40.7484311]}}]}"#;
    const TEXAS: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"osm_type":"R","osm_id":115357,"osm_key":"place","osm_value":"town","type":"city","name":"Paris","county":"Lamar","state":"Texas","country":"United States","countrycode":"US","extra":{"admin_level":"8"},"extent":[-95.6279045,33.7383126,-95.4354005,33.6206314]},"geometry":{"type":"Point","coordinates":[-95.555513,33.6617962]}},{"type":"Feature","properties":{"osm_type":"W","osm_id":714017932,"osm_key":"leisure","osm_value":"park","type":"other","name":"Northeast Texas Trail Corridor","city":"Paris","county":"Lamar","state":"Texas","country":"United States","countrycode":"US","extent":[-95.5035512,33.6528248,-95.4906723,33.6484642]},"geometry":{"type":"Point","coordinates":[-95.4967918,33.6507573]}},{"type":"Feature","properties":{"osm_type":"W","osm_id":714017933,"osm_key":"leisure","osm_value":"park","type":"other","name":"Northeast Texas Trail Corridor","city":"Paris","county":"Lamar","state":"Texas","country":"United States","countrycode":"US","extent":[-95.5438336,33.6495203,-95.5318522,33.6480891]},"geometry":{"type":"Point","coordinates":[-95.5373539,33.6487758]}}]}"#;
    const NOTHING: &str = r#"{"type":"FeatureCollection","features":[]}"#;

    fn json(t: &str) -> Value {
        serde_json::from_str(t).unwrap()
    }

    #[test]
    fn reads_photons_real_answers() {
        let h = parse(&json(EMPIRE));
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].name, "Empire State Building");
        assert_eq!(h[0].sub, "350 5th Avenue, Manhattan, New York, United States");
        assert_eq!((h[0].lat, h[0].lon), (40.7484421, -73.9856589), "Photon sends longitude first");
        assert_eq!(h[0].zoom, 9000.0, "a building is seen from close by");
        let t = parse(&json(TEXAS));
        assert_eq!((t[0].name.as_str(), t[0].sub.as_str()), ("Paris", "Lamar, Texas, United States"));
        assert!((300.0..1000.0).contains(&t[0].zoom), "the whole town fits: {}", t[0].zoom);
        assert_eq!(t.len(), 2, "two pieces of one trail are one row");
        assert!(parse(&json(NOTHING)).is_empty());
    }

    #[test]
    fn an_address_without_a_name_uses_the_address_and_bad_rows_are_skipped() {
        let v = serde_json::json!({"features": [
            {"properties": {"type": "house", "housenumber": "10", "street": "Main Street", "city": "Springfield"}, "geometry": {"coordinates": [-72.5, 42.1]}},
            {"properties": {"name": "Nowhere"}, "geometry": {"coordinates": [200.0, 95.0]}},
            {"properties": {"name": "No spot"}},
            {"properties": {"type": "house"}, "geometry": {"coordinates": [1.0, 2.0]}}
        ]});
        let h = parse(&v);
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].name.as_str(), h[0].sub.as_str()), ("10 Main Street", "Springfield"));
    }

    #[test]
    fn only_the_typed_words_are_sent() {
        assert_eq!(clean("  350 5th\nAve,  New York ").as_deref(), Some("350 5th Ave, New York"));
        assert_eq!(clean(" ? "), None);
        assert_eq!(clean(&"x".repeat(500)).unwrap().len(), MAX_Q);
        assert_eq!(url("Zürich & x=1"), "https://photon.komoot.io/api/?q=Z%C3%BCrich%20%26%20x%3D1&limit=5&lang=en");
    }

    #[tokio::test]
    async fn one_a_second_and_the_same_search_is_asked_once() {
        let p = Places::new(true);
        let n = AtomicU32::new(0);
        let ask = |t: &'static str| {
            let n = &n;
            move |_u: String| async move {
                n.fetch_add(1, Ordering::SeqCst);
                Ok(json(t))
            }
        };
        let t0 = Instant::now();
        assert_eq!(p.find_with("Empire", ask(EMPIRE)).await.unwrap().len(), 2);
        assert_eq!(p.find_with("empire", ask(EMPIRE)).await.unwrap().len(), 2, "kept, whatever the case");
        assert!(t0.elapsed() < GAP, "a kept answer doesn't wait");
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(p.find_with("zzqxwv", ask(NOTHING)).await.unwrap().is_empty());
        assert!(t0.elapsed() >= GAP, "the next request waits a second");
        assert!(p.find_with("zzqxwv", ask(NOTHING)).await.unwrap().is_empty());
        assert_eq!(n.load(Ordering::SeqCst), 2, "\"nothing found\" is kept too");
    }

    #[tokio::test]
    async fn told_to_stop_it_stops() {
        let p = Places::new(true);
        let e = p.find_with("a place", |_| async { Err("photon.komoot.io answered 429".to_string()) }).await.unwrap_err();
        assert!(e.contains("429"));
        let e = p.find_with("other", |_| async { Ok(json(EMPIRE)) }).await.unwrap_err();
        assert!(e.contains("break"), "{e}");
    }
}
