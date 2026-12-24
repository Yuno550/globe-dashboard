//! Directions for a drive, a bike ride or a walk, from the OSRM routing server that FOSSGIS
//! runs for the OpenStreetMap community (routing.openstreetmap.de). Opt-in (DIRECTIONS).
//!
//! Its usage policy, as its own page puts it (https://routing.openstreetmap.de/about.html):
//! "Display the required attribution and display a link to 'fix the map'.", "Use a valid
//! user agent and, if applicable, a correct referrer.", "One request per second max." and
//! "No scraping, no heavy usage." So nothing here runs on a timer: one press of GET ROUTE is
//! at most one request, never two at once, never less than `GAP` after the last one ended,
//! and the same trip asked again is answered from memory.

use crate::http::Fetcher;
use crate::util::{arr, f, s};
use globe_core::geo::distance_km;
use globe_core::route::{refuse, step_text, Route, Step};
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const HOST: &str = "https://routing.openstreetmap.de";
/// Longer than the one second the policy asks for.
pub const GAP: Duration = Duration::from_millis(1500);
/// How long to leave the server alone after it says it is asked too much (429).
const REST: Duration = Duration::from_secs(120);
/// Trips kept in memory.
const KEEP: usize = 20;
/// The whole line up to this far apart (km); a thinned one beyond, to keep the answer small.
const FULL_KM: f64 = 200.0;

type Key = (String, [i64; 4]);

pub struct Directions {
    pub on: bool,
    state: tokio::sync::Mutex<State>,
}

#[derive(Default)]
struct State {
    /// No request before this moment.
    not_before: Option<Instant>,
    done: VecDeque<(Key, Route)>,
}

/// What went wrong: the HTTP status for the page, and plain words.
pub type Failure = (u16, String);

pub fn url(mode: &str, from: (f64, f64), to: (f64, f64)) -> String {
    let detail = if distance_km(from.0, from.1, to.0, to.1) <= FULL_KM { "full" } else { "simplified" };
    // OSRM takes longitude first. Five decimals are about a metre.
    format!(
        "{HOST}/routed-{mode}/route/v1/driving/{:.5},{:.5};{:.5},{:.5}?overview={detail}&geometries=geojson&steps=true&alternatives=false",
        from.1, from.0, to.1, to.0
    )
}

fn point(v: &Value) -> Option<[f64; 2]> {
    let (lon, lat) = (v.get(0)?.as_f64()?, v.get(1)?.as_f64()?);
    crate::util::valid_lat_lon(lat, lon).then_some([lat, lon])
}

/// The road's name, its number when it has no name, or both.
fn road(step: &Value) -> String {
    match (s(step, "name"), s(step, "ref")) {
        (n, r) if n.is_empty() || n == r => r,
        (n, r) if r.is_empty() => n,
        (n, r) => format!("{n} ({r})"),
    }
}

pub fn parse(v: &Value, mode: &str, from: (f64, f64), to: (f64, f64)) -> Result<Route, Failure> {
    let bad = || (502, "The routing server sent an answer this app can't read.".to_string());
    if s(v, "code") != "Ok" {
        return Err((404, "No route found between these places.".into()));
    }
    let r = arr(v, "routes").first().ok_or_else(bad)?;
    let line: Vec<[f64; 2]> = r.get("geometry").map(|g| arr(g, "coordinates").iter().filter_map(point).collect()).unwrap_or_default();
    let (metres, secs) = (f(r, "distance").ok_or_else(bad)?, f(r, "duration").ok_or_else(bad)?);
    if line.len() < 2 || metres < 0.0 || secs < 0.0 {
        return Err(bad());
    }
    let snapped: Vec<[f64; 2]> = arr(v, "waypoints").iter().filter_map(|w| point(w.get("location")?)).collect();
    let [a, b] = snapped.as_slice() else { return Err(bad()) };
    let off_m = [distance_km(from.0, from.1, a[0], a[1]) * 1000.0, distance_km(to.0, to.1, b[0], b[1]) * 1000.0];
    // With no road to the other side the server moves an end to where there is one, an ocean
    // away if need be (New York to Lisbon "starts" in Portugal). That is not a route from here.
    let apart_m = distance_km(from.0, from.1, to.0, to.1) * 1000.0;
    let most = (apart_m / 3.0).clamp(300.0, 10_000.0);
    if off_m.iter().any(|m| *m > most) {
        return Err((404, "No route found: no road or path near one end connects to the other.".into()));
    }
    let steps = arr(r, "legs")
        .iter()
        .flat_map(|leg| arr(leg, "steps"))
        .filter_map(|st| {
            let m = st.get("maneuver")?;
            let [lat, lon] = point(m.get("location")?)?;
            let text =
                step_text(&s(m, "type"), &s(m, "modifier"), &road(st), m.get("exit").and_then(Value::as_u64), s(st, "mode") == "ferry");
            Some(Step { text, km: f(st, "distance").unwrap_or(0.0) / 1000.0, lat, lon })
        })
        .collect();
    Ok(Route { mode: mode.into(), km: metres / 1000.0, min: secs / 60.0, line, steps, off_m })
}

/// The Fetcher's words for a failure, as a status and words for the page.
fn explain(e: &str) -> Failure {
    if e.ends_with("answered 400") {
        // OSRM's answer when it knows no road there, or no way through.
        (404, "No route found between these places.".into())
    } else if e.ends_with("answered 429") {
        (429, "The routing server is asked too much right now. Try again in a few minutes.".into())
    } else {
        (502, format!("Directions didn't load: {e}."))
    }
}

impl Directions {
    pub fn new(on: bool) -> Self {
        Self { on, state: Default::default() }
    }

    /// One trip, asked for by the person at the page.
    pub async fn get(&self, fx: &Fetcher, mode: &str, from: (f64, f64), to: (f64, f64)) -> Result<Route, Failure> {
        if !self.on {
            return Err((403, "Directions are off. Set DIRECTIONS=true in .env and start the program again.".into()));
        }
        if let Some(why) = refuse(mode, from, to) {
            return Err((400, why));
        }
        // Held through the request, so there is never a second one beside it. A press while one
        // runs is turned away instead of waiting in line.
        let Ok(mut st) = self.state.try_lock() else {
            return Err((429, "Still working on the last route.".into()));
        };
        let k = |x: f64| (x * 1e5).round() as i64;
        let key: Key = (mode.into(), [k(from.0), k(from.1), k(to.0), k(to.1)]);
        if let Some((_, r)) = st.done.iter().find(|(d, _)| *d == key) {
            return Ok(r.clone());
        }
        if let Some(wait) = st.not_before.and_then(|t| t.checked_duration_since(Instant::now())) {
            if wait > GAP {
                return Err(explain("answered 429"));
            }
            tokio::time::sleep(wait).await;
        }
        // Set before asking too: if the page goes away mid-request, this function is dropped there.
        st.not_before = Some(Instant::now() + GAP);
        let got = fx.json(&url(mode, from, to)).await;
        let rest = matches!(&got, Err(e) if e.ends_with("answered 429"));
        st.not_before = Some(Instant::now() + if rest { REST } else { GAP });
        let route = parse(&got.map_err(|e| explain(&e))?, mode, from, to)?;
        if st.done.len() >= KEEP {
            st.done.pop_front();
        }
        st.done.push_back((key, route.clone()));
        Ok(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: (f64, f64) = (40.7128, -74.0060);
    const TO: (f64, f64) = (40.7359, -73.9904);

    /// The server's answer for City Hall to Union Square, New York, by car on December 24, 2026
    /// (tools/ci/probe-directions.sh), with the per-junction details left out.
    /// Data © OpenStreetMap contributors, ODbL 1.0.
    fn sample() -> Value {
        serde_json::from_str(include_str!("testdata/osrm-drive.json")).unwrap()
    }

    #[test]
    fn reads_a_real_drive() {
        let r = parse(&sample(), "car", FROM, TO).unwrap();
        assert_eq!((r.mode.as_str(), r.line.len(), r.steps.len()), ("car", 227, 7));
        assert!((r.km - 4.09).abs() < 0.01, "{}", r.km);
        assert!((r.min - 9.8).abs() < 0.1, "{}", r.min);
        let words: Vec<&str> = r.steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            words,
            [
                "Start",
                "Go straight onto Park Row",
                "Continue onto Barclay Street",
                "Turn right onto Church Street",
                "Continue onto 6th Avenue",
                "Turn right onto West 16th Street",
                "Arrive, on your left"
            ]
        );
        assert_eq!((r.steps[3].lat, r.steps[3].lon), (40.712713, -74.009634), "latitude first here");
        let sum: f64 = r.steps.iter().map(|s| s.km).sum();
        assert!((sum - r.km).abs() < 0.01, "the steps add up to the trip");
        // The server's own numbers for how far it moved each end onto a road.
        assert!((r.off_m[0] - 78.5).abs() < 1.0 && (r.off_m[1] - 60.7).abs() < 1.0, "{:?}", r.off_m);
    }

    #[test]
    fn an_end_moved_across_the_sea_is_no_route() {
        // Asked for New York to Lisbon by car, the server answered "Ok" with a drive that
        // starts at Cabo da Roca, Portugal.
        let mut v = sample();
        v["waypoints"][0]["location"] = serde_json::json!([-9.497727, 38.78069]);
        assert_eq!(parse(&v, "car", FROM, (38.7223, -9.1393)).unwrap_err().0, 404);
    }

    #[test]
    fn bad_answers_are_failures() {
        assert_eq!(parse(&serde_json::json!({"code": "NoRoute"}), "car", FROM, TO).unwrap_err().0, 404);
        assert_eq!(parse(&serde_json::json!({"code": "Ok", "routes": []}), "car", FROM, TO).unwrap_err().0, 502);
        assert_eq!(explain("routing.openstreetmap.de answered 400").0, 404);
        assert_eq!(explain("routing.openstreetmap.de answered 429").0, 429);
        assert_eq!(explain("couldn't reach routing.openstreetmap.de: timed out").0, 502);
    }

    #[test]
    fn asks_the_right_address() {
        let u = url("bike", FROM, TO);
        assert!(u.starts_with(
            "https://routing.openstreetmap.de/routed-bike/route/v1/driving/-74.00600,40.71280;-73.99040,40.73590?overview=full&"
        ));
        assert!(url("car", FROM, (34.05, -118.24)).contains("overview=simplified"));
    }

    #[test]
    fn roads_keep_their_numbers() {
        assert_eq!(road(&serde_json::json!({"name": "Rua de Cascais", "ref": "EN 247-5"})), "Rua de Cascais (EN 247-5)");
        assert_eq!(road(&serde_json::json!({"name": "", "ref": "EN 247"})), "EN 247");
        assert_eq!(road(&serde_json::json!({"name": "Bowery"})), "Bowery");
    }

    // None of these reach the network: each is answered before a request would be made.
    #[tokio::test]
    async fn off_far_busy_and_repeated_trips_make_no_request() {
        let fx = Fetcher::new("");
        assert_eq!(Directions::new(false).get(&fx, "car", FROM, TO).await.unwrap_err().0, 403);
        let d = Directions::new(true);
        assert_eq!(d.get(&fx, "foot", FROM, (34.05, -118.24)).await.unwrap_err().0, 400);
        {
            let _busy = d.state.lock().await;
            assert_eq!(d.get(&fx, "car", FROM, TO).await.unwrap_err().0, 429);
        }
        d.state.lock().await.not_before = Some(Instant::now() + REST);
        assert_eq!(d.get(&fx, "car", FROM, TO).await.unwrap_err().0, 429, "resting after a 429");
        let r = parse(&sample(), "car", FROM, TO).unwrap();
        d.state.lock().await.done.push_back((("car".into(), [4_071_280, -7_400_600, 4_073_590, -7_399_040]), r.clone()));
        assert_eq!(d.get(&fx, "car", FROM, TO).await.unwrap(), r, "the same trip comes from memory");
        assert!(GAP >= Duration::from_secs(1));
    }
}
