//! What the first-run setup (web/setup.js) asks of the globe: the same place
//! search as the search box, the spot the view is looking at, and a new home.
//!
//! With the program running, the home is saved by the server (settings.env)
//! and comes back in /api/globe. In the static preview there is no server to
//! save to, so the page keeps the home in the browser and hands it over here;
//! it is then put on every globe answer the page reads.

use crate::{search, with_app, APP};
use globe_core::model::{GlobeData, Home};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static HOME: RefCell<Option<Home>> = const { RefCell::new(None) };
}

/// Puts the page's own home (static preview only) on a globe answer.
pub fn apply_home(d: &mut GlobeData) {
    HOME.with(|h| {
        if let Some(h) = h.borrow().as_ref() {
            d.home = h.clone();
        }
    });
}

/// Places for a typed name, best first, as JSON: [{name, sub, lat, lon}].
#[wasm_bindgen]
pub fn place_search(q: &str) -> String {
    let mut out = String::from("[]");
    with_app(|a| {
        let hits = search::find(q, &a.countries, &a.states, &a.cities, 6);
        let list: Vec<serde_json::Value> =
            hits.iter().map(|h| serde_json::json!({"name": h.name, "sub": h.sub, "lat": h.lat, "lon": h.lon})).collect();
        out = serde_json::Value::from(list).to_string();
    });
    out
}

/// Where the view is looking, as JSON {lat, lon, name}; "{}" before the globe starts.
#[wasm_bindgen]
pub fn view_spot() -> String {
    let mut out = String::from("{}");
    with_app(|a| {
        let (lat, lon) = (a.view.lat, a.view.lon);
        out = serde_json::json!({"lat": lat, "lon": lon, "name": globe_core::geo::format_lat_lon(lat, lon)}).to_string();
    });
    out
}

/// A new home, shown at once; with `fly` the view goes there. `keep` (static
/// preview) also puts it on every later globe answer.
#[wasm_bindgen]
pub fn set_home(name: &str, lat: f64, lon: f64, miles: bool, keep: bool, fly: bool) {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return;
    }
    let home = Home { name: name.chars().filter(|c| !c.is_control()).take(80).collect(), lat, lon, miles };
    if keep {
        HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
    }
    with_app(|a| {
        if let Some(d) = a.data.as_mut() {
            d.home = home;
        }
        if fly {
            a.fly_to(lat, lon, 5.0);
        }
    });
}

/// Reads the globe data again now (after the server saved a new home).
#[wasm_bindgen]
pub fn reload_globe() {
    if let Some(app) = APP.with(|a| a.borrow().clone()) {
        wasm_bindgen_futures::spawn_local(async move { crate::fetch_globe(&app).await });
    }
}
