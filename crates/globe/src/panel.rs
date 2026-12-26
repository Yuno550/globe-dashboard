//! The side panel's numbers (web/panel.js): counts for the overview row, the
//! spotlight card for what is picked, the city under the view, and the newest
//! real events. Everything comes from what the app already holds (the live
//! feeds, the orbit data, the open city models, the camera list); nothing is
//! made up here, and a field the feeds don't give is left out.

use crate::{flight_level, fmt, layers, motion, ship_name, ui, with_app, App};
use globe_core::geo::distance_km;
use globe_core::model::squawk_meaning;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

/// How far (km) a public camera may be from a city spot to show on its card.
const CAM_KM: f64 = 5.0;
/// How far (km) a city may be from the view centre to name it.
const CITY_KM: f64 = 40.0;
/// Events sent to the page, newest first.
const EVENTS: usize = 80;
/// How far (km) from the view centre an event counts as near it (Cities mode feed).
const NEAR_KM: f64 = 500.0;

/// The panel's state as JSON, for the mode the page shows ("atlas", "air",
/// "orbit", "sea" or "cities"). "{}" before the first data arrives. With `full`
/// false (the panel is folded) only the counts and the lock-on come back, so the
/// trend lines keep filling without sorting events or finding a spotlight each second.
#[wasm_bindgen]
pub fn panel_state(mode: &str, full: bool) -> String {
    let mut out = String::from("{}");
    with_app(|a| out = state(a, mode, crate::now(), full).to_string());
    out
}

fn state(a: &App, mode: &str, t: f64, full: bool) -> Value {
    let Some(d) = a.data.as_ref() else { return json!({}) };
    let ahead: Vec<&globe_core::model::Pass> = d.passes.iter().filter(|p| p.set > t && p.rise < t + 86_400_000.0).collect();
    let kind_count = |k: &str| d.events.iter().filter(|e| e.kind == k).count();
    let squawk = d.planes.iter().filter(|p| squawk_meaning(&p.sqk).is_some()).count();
    let (squares, buildings) = a.ground.as_ref().map(|g| g.squares_shown()).unwrap_or((0, 0));
    let counts = json!({
        "planes": d.planes.len(),
        "ships": d.ships.len(),
        "sats": d.sats.len(),
        "squawk": squawk,
        "mil": d.planes.iter().filter(|p| p.mil).count(),
        // Those that can be seen; nothing for an older recording, which doesn't say.
        "passes": ahead.iter().any(|p| !p.see.is_empty()).then(|| ahead.iter().filter(|p| p.see == "yes" && p.see_to >= t).count()),
        "up": ahead.iter().filter(|p| p.rise <= t).count(),
        "buoys": kind_count("buoy"),
        "tsunami": kind_count("tsunami"),
        "alerts": d.events.iter().filter(|e| e.level >= 2).count(),
        "cams": a.cams.cams.len(),
        "transit": d.vehicles.len(),
        "squares": squares,
        "buildings": buildings,
    });
    if !full {
        return json!({
            "gen": d.generated_at,
            "recorded": d.recorded_at,
            "now": t,
            "counts": counts,
            "lock": a.target.as_ref().map(|g| g.key()).unwrap_or_default(),
            "lock_name": lock_name(a),
            "city_model": in_3d(a) && a.ground.as_ref().is_some_and(|g| g.city_credit().is_some()),
        });
    }
    let mut events: Vec<&globe_core::model::Event> =
        d.events.iter().filter(|e| e.t > 0.0 && !matches!(e.kind.as_str(), "weather" | "air")).collect();
    // Launches lie days ahead, so newest-first they would push what has happened off the
    // capped list; only Orbit mode lists them.
    events.retain(|e| e.kind != "launch" || mode == "orbit");
    events.sort_by(|x, y| y.t.partial_cmp(&x.t).unwrap_or(std::cmp::Ordering::Equal));
    let ev_json = |e: &globe_core::model::Event| json!({"id": e.id, "t": e.t, "kind": e.kind, "mood": e.mood, "level": e.level, "title": e.title, "place": e.place, "day_only": e.kind == "launch" && e.unit == "day"});
    // Cities mode lists what happened near the view first (newest first), not the world.
    let near: Vec<Value> = if mode == "cities" {
        let (lat, lon) = view_centre(a);
        events.iter().filter(|e| distance_km(lat, lon, e.lat, e.lon) <= NEAR_KM).take(EVENTS).map(|e| ev_json(e)).collect()
    } else {
        vec![]
    };
    let events: Vec<Value> = events.into_iter().take(EVENTS).map(ev_json).collect();
    let passes: Vec<Value> = ahead
        .iter()
        .take(12)
        .map(|p| json!({"sat": p.sat, "name": p.name, "rise": p.rise, "set": p.set, "max_el": p.max_el.round(), "az": ui::compass(p.az_rise)}))
        .collect();
    let spot = picked(a, t).or_else(|| match mode {
        "orbit" => {
            let iss = d.sats.iter().find(|s| s.name.to_ascii_uppercase().starts_with("ISS"));
            iss.and_then(|s| sat_spot(a, s.id, t)).map(|mut v| {
                v["default"] = json!(true);
                v
            })
        }
        "cities" => Some(city_spot(a, t)),
        _ => None,
    });
    json!({
        "gen": d.generated_at,
        "recorded": d.recorded_at,
        "now": t,
        "home": d.home.name,
        "counts": counts,
        "events": events,
        "near_events": near,
        "near_km": NEAR_KM,
        "passes": passes,
        "spot": spot,
        "lock": a.target.as_ref().map(|g| g.key()).unwrap_or_default(),
        "lock_name": lock_name(a),
        "three_d": in_3d(a),
        "city_model": in_3d(a) && a.ground.as_ref().is_some_and(|g| g.city_credit().is_some()),
    })
}

/// The spot the view looks at: the 3D close-up's centre, or the globe's.
fn view_centre(a: &App) -> (f64, f64) {
    match a.view.c3.as_ref() {
        Some(c) if a.view.is_3d() => (c.lat, c.lon),
        _ => (a.view.lat, a.view.lon),
    }
}

fn in_3d(a: &App) -> bool {
    a.view.is_3d() && a.ground.is_some() && a.data.as_ref().is_some_and(|d| d.city3d)
}

fn lock_name(a: &App) -> String {
    use crate::track::Target;
    let Some(d) = a.data.as_ref() else { return String::new() };
    match a.target.as_ref() {
        Some(Target::Plane(id)) => {
            a.plane(id).map(|p| if p.cs.is_empty() { p.id.to_uppercase() } else { p.cs.clone() }).unwrap_or_default()
        }
        Some(Target::Sat(id)) => d.sats.iter().find(|s| s.id == *id).map(|s| s.name.clone()).unwrap_or_default(),
        Some(Target::Ship(id)) => a.ship(id).map(ship_name).unwrap_or_default(),
        Some(Target::Event(id)) => d.events.iter().find(|e| &e.id == id).map(|e| e.title.clone()).unwrap_or_default(),
        None => String::new(),
    }
}

/// Whether a report may be called live: not in a recording, and not once it is this old.
fn how_live(recorded_at: f64, at: f64, now: f64) -> &'static str {
    if recorded_at > 0.0 {
        "RECORDED"
    } else if now - at > 20.0 * 60_000.0 {
        "LAST REPORT"
    } else {
        "LIVE"
    }
}

fn field(k: &str, v: impl Into<String>) -> Value {
    json!([k, v.into()])
}

/// The spotlight for whatever card is open: a plane, satellite, ship, pin or camera.
fn picked(a: &App, t: f64) -> Option<Value> {
    let d = a.data.as_ref()?;
    let miles = d.home.miles;
    if let Some(pl) = a.sel_plane.as_deref().and_then(|id| a.plane(id)) {
        let (lat, lon) = a.plane_pos(pl, t);
        let hdg = pl.hdg.rem_euclid(360.0);
        let mut f = vec![
            field("ALTITUDE", format!("{} · {}", flight_level(pl.alt_m, miles), fmt::height(pl.alt_m, !miles))),
            field("GROUND SPEED", fmt::knots(pl.speed_ms)),
            field("HEADING", format!("{hdg:03.0}° {}", ui::compass(hdg))),
        ];
        if !pl.sqk.is_empty() {
            let m = squawk_meaning(&pl.sqk).map(|m| format!(" · {}", m.to_uppercase())).unwrap_or_default();
            f.push(field("SQUAWK", format!("{}{m}", pl.sqk)));
        }
        if !pl.typ.is_empty() {
            f.push(field("TYPE", pl.typ.to_uppercase()));
        }
        if !pl.country.is_empty() {
            // adsb.lol sends the registration here, OpenSky the country of registration.
            let k = if d.planes_source.contains("OpenSky") { "REGISTERED" } else { "REGISTRATION" };
            f.push(field(k, pl.country.to_uppercase()));
        }
        f.push(field("HEX", pl.id.to_uppercase()));
        if pl.mil {
            f.push(field("FLAGGED", "MILITARY"));
        }
        let title = if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() };
        let route = crate::flightroute::for_panel(pl, lat, lon);
        let more = route.as_ref().map(|r| r.1.clone()).unwrap_or_default();
        if let Some((words, _)) = route {
            f.insert(0, field("USUAL ROUTE", words));
        }
        return Some(json!({
            "kind": "plane",
            "key": format!("plane:{}", pl.id),
            "tag": format!("ADS-B · {}", how_live(d.recorded_at, d.planes_at, t)),
            "title": title,
            "sub": format!("{} · last report {}", globe_core::geo::format_lat_lon(lat, lon), fmt::ago(t, d.planes_at)),
            "fields": f,
            "credit": format!("{}{more}", fmt::provenance(&d.planes_source, d.planes_at, t)),
            "alert": squawk_meaning(&pl.sqk).is_some(),
        }));
    }
    if let Some(id) = a.sel_sat {
        return sat_spot(a, id, t);
    }
    if let Some(sh) = a.sel_ship.as_deref().and_then(|id| a.ship(id)) {
        let (lat, lon) = layers::ship_pos(sh, t);
        let mut f = vec![field("SPEED", format!("{:.1} KT", sh.sog))];
        // A course only means something under way (the same 0.3 kt rule as `layers::ship_pos`);
        // the feeds send 0 when they have none.
        if sh.sog > 0.3 && sh.cog.is_finite() {
            f.push(field("COURSE", format!("{:03.0}° {}", sh.cog.rem_euclid(360.0), ui::compass(sh.cog))));
        }
        f.push(field("TYPE", sh.kind.to_uppercase()));
        f.push(field("MMSI", sh.id.clone()));
        if !sh.dest.is_empty() {
            f.push(field("HEADED TO", sh.dest.to_uppercase()));
        }
        return Some(json!({
            "kind": "ship",
            "key": format!("ship:{}", sh.id),
            "tag": format!("AIS · {}", how_live(d.recorded_at, sh.t, t)),
            "title": ship_name(sh),
            "sub": format!("{} · last report {}", globe_core::geo::format_lat_lon(lat, lon), fmt::ago(t, sh.t)),
            "fields": f,
            "credit": fmt::provenance(&sh.source, sh.t, t),
        }));
    }
    if let Some(e) = a.selected.as_deref().and_then(|id| d.events.iter().find(|e| e.id == id)) {
        let mut f = vec![
            field("LEVEL", fmt::level_word(e.level).to_string()),
            if e.kind == "launch" {
                field("LIFTOFF", fmt::event_time(t, e).trim_start_matches("LIFTOFF ").to_string())
            } else {
                field("REPORTED", format!("{} UTC", fmt::utc_clock(e.t)))
            },
        ];
        if let Some(v) = e.value {
            f.push(field("VALUE", format!("{v} {}", e.unit)));
        }
        let at = globe_core::geo::format_lat_lon(e.lat, e.lon);
        let sub = if e.place.is_empty() { at } else { format!("{} · {at}", e.place) };
        return Some(json!({
            "kind": "event",
            "key": format!("event:{}", e.id),
            "tag": e.kind.to_uppercase(),
            "title": e.title,
            "sub": sub,
            "fields": f,
            "credit": fmt::provenance(&e.source, e.fetched_at, t),
            "alert": e.mood == "bad" && e.level >= 2,
        }));
    }
    if let Some(id) = a.sel_misc.as_deref().and_then(|k| k.strip_prefix("cam:")) {
        let c = a.cams.cams.iter().find(|c| c.0 == id)?;
        let feed = crate::cam_feed(&a.cams.feeds, id).cloned().unwrap_or_default();
        return Some(json!({
            "kind": "cam",
            "tag": "PUBLIC CAMERA",
            "title": c.1,
            "sub": globe_core::geo::format_lat_lon(c.2, c.3),
            "fields": [field("LICENSE", feed.license.clone())],
            "img": format!("/cam/{id}"),
            "credit": feed.credit,
        }));
    }
    None
}

/// A satellite: height, speed over the ground (from the next minute of its own
/// track) and, when the server worked one out, its next pass over home.
fn sat_spot(a: &App, id: u64, t: f64) -> Option<Value> {
    let d = a.data.as_ref()?;
    let s = d.sats.iter().find(|s| s.id == id)?;
    let (lat, lon) = motion::along_track(&s.track, t)?;
    let mut f = vec![field("ALTITUDE", fmt::dist(s.alt_km, d.home.miles))];
    if let Some((la, lo)) = motion::along_track(&s.track, t + 60_000.0) {
        f.push(field("GROUND SPEED", format!("{:.2} KM/S", distance_km(lat, lon, la, lo) / 60.0)));
    }
    if let Some(p) = d.passes.iter().find(|p| p.sat == s.id && p.set > t) {
        let when = if p.rise <= t { "UP NOW".to_string() } else { format!("IN {}", fmt::until(t, p.rise).to_uppercase()) };
        f.push(field("NEXT PASS", format!("{when} · {:.0}° HIGH", p.max_el)));
        f.push(field("PASS RISES", format!("{} UTC · {}", fmt::utc_clock(p.rise), ui::compass(p.az_rise))));
    }
    f.push(field("NORAD", s.id.to_string()));
    f.push(field("TYPE", layers::sat_type(&s.group).to_string()));
    Some(json!({
        "kind": "sat",
        "key": format!("sat:{}", s.id),
        "tag": "ORBIT · SGP4",
        "title": s.name,
        "sub": globe_core::geo::format_lat_lon(lat, lon),
        "fields": f,
        "credit": fmt::provenance(&s.source, s.fetched_at, t),
        "home": d.home.name,
        "sat": s.id,
    }))
}

/// The city under the view: its name, which open city model (and license) the
/// close-up's buildings come from, how many buildings are loaded, and the nearest
/// public camera within a few km.
fn city_spot(a: &App, _t: f64) -> Value {
    let (lat, lon) = view_centre(a);
    let near = a
        .cities
        .iter()
        .map(|c| (distance_km(lat, lon, c.lat, c.lon), c))
        .filter(|(km, _)| *km <= CITY_KM)
        .min_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let title = near.map(|(_, c)| c.name.clone()).unwrap_or_else(|| "View centre".into());
    let three_d = in_3d(a);
    let mut f = vec![];
    let mut credit = String::new();
    if three_d {
        let (squares, buildings) = a.ground.as_ref().map(|g| g.squares_shown()).unwrap_or((0, 0));
        match a.ground.as_ref().and_then(|g| g.city_credit()) {
            Some(c) => {
                f.push(field("BUILDINGS", buildings.to_string()));
                f.push(field("SQUARES", format!("{squares} × 1 KM")));
                credit = c;
            }
            None => {
                f.push(field("BUILDINGS", "MAP SHAPES"));
                credit = "3D BUILDINGS: © OPENSTREETMAP CONTRIBUTORS (ODBL) · OPENFREEMAP · OPENMAPTILES".into();
            }
        }
    }
    let cam = a
        .cams
        .cams
        .iter()
        .map(|c| (distance_km(lat, lon, c.2, c.3), c))
        .filter(|(km, _)| *km <= CAM_KM)
        .min_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal));
    let (img, img_note) = match cam {
        Some((km, c)) => {
            let feed = crate::cam_feed(&a.cams.feeds, &c.0).cloned().unwrap_or_default();
            f.push(field("NEAREST CAMERA", format!("{} · {}", c.1, fmt::dist(km, a.miles()))));
            (format!("/cam/{}", c.0), format!("{} · {}", c.1, short_license(&feed.license)))
        }
        None => (String::new(), String::new()),
    };
    let tag = if three_d { "CITY 3D · LIVE VIEW" } else { "CITY" };
    json!({
        "kind": "city",
        "tag": tag,
        "title": title,
        "sub": globe_core::geo::format_lat_lon(lat, lon),
        "fields": f,
        "credit": credit,
        "img": img,
        "img_note": img_note,
        "three_d": three_d,
        "default": true,
    })
}

fn short_license(s: &str) -> String {
    s.chars().take(40).collect()
}
