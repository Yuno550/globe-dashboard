//! The globe page, all in Rust. `boot.js` only loads this module and calls `start`.

mod assistant;
mod avwx;
mod cam3;
mod city;
mod data;
mod draw;
mod flightroute;
mod fmt;
mod follow;
mod geoimport;
mod gev;
mod gl;
mod ground;
mod hazmap;
mod infra;
mod labels;
mod layers;
mod mesh;
mod models;
mod motion;
mod mvt;
mod net;
mod overhead;
mod panel;
mod prof;
mod render;
mod route;
mod search;
mod sentinel;
mod setup;
mod talk;
mod theme;
mod track;
mod ui;
mod view;

use globe_core::alerts::Gate;
use globe_core::geo::{distance_km, subsolar_point, to_vec, wrap_lon, Vec3};
use globe_core::model::{Event, GlobeData, Plane, Ship};
use globe_core::replay::{GlobeFile, History, Seen};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use track::Target;
use ui::Ui;
use view::View;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, Element, HtmlCanvasElement, HtmlElement, HtmlImageElement};

const REFRESH_MS: i32 = 60_000;
/// How long the view stays out of the 3D close-up before its tiles are let go.
const RELEASE_3D_MS: f64 = 20_000.0;
const TOAST_MS: f64 = 12_000.0;
const CAPTION: &str = "NORTHERN LIGHTS · LIVE WORLD WATCH · PUBLIC FEEDS ONLY · ";

/// A camera move: lat, lon, zoom, heading, tilt.
struct Fly {
    from: [f64; 5],
    to: [f64; 5],
    t0: f64,
    dur: f64,
    /// How far (in log zoom) the camera pulls back mid-flight on a long jump.
    hop: f64,
    /// What the "ACQUIRING" line names; empty for small moves.
    label: String,
}

/// What a click landed on.
#[derive(Clone, Debug, PartialEq)]
enum Pick {
    Event(String),
    Sat(u64),
    Plane(String),
    Ship(String),
    /// "radio:ID", "poi:ID" or "vehicle:ID": shown on a card, not tracked.
    Misc(String),
}

/// Reticle colours: white for locked and plain things, amber for picked
/// craft, red for bad events.
const RET_WHITE: &str = "#eef3f6";
const RET_AMBER: &str = "#ffbf3c";
const RET_RED: &str = "#ff4d5e";

/// A reticle's place on screen and its readout.
struct RetInfo {
    x: f64,
    y: f64,
    size: f64,
    color: &'static str,
    title: String,
    rows: Vec<String>,
    foot: String,
}

/// "plane:abc", "sat:25544": tells the reticle when what it holds changed.
fn pick_key(p: &Pick) -> String {
    match p {
        Pick::Event(id) => format!("event:{id}"),
        Pick::Sat(id) => format!("sat:{id}"),
        Pick::Plane(id) => format!("plane:{id}"),
        Pick::Ship(id) => format!("ship:{id}"),
        Pick::Misc(k) => k.clone(),
    }
}

/// A public road camera from /api/cameras. Its picture comes from /cam/<id>.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
struct Cam(String, String, f64, f64);

/// Who runs a camera feed, its license and its own camera page.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
struct CamFeed {
    label: String,
    credit: String,
    license: String,
    license_url: String,
    page: String,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct CamList {
    feeds: HashMap<String, CamFeed>,
    cams: Vec<Cam>,
}

/// The feed a camera belongs to: the longest feed key that, followed by "-", starts its id
/// (as the server's cameras::feed_of does), so "cam-nz-volc-ngauruhoe" finds "cam-nz-volc".
fn cam_feed<'a>(feeds: &'a HashMap<String, CamFeed>, id: &str) -> Option<&'a CamFeed> {
    feeds
        .iter()
        .filter(|(k, _)| id.strip_prefix(k.as_str()).is_some_and(|rest| rest.starts_with('-')))
        .max_by_key(|(k, _)| k.len())
        .map(|(_, f)| f)
}

/// Playing back what showed up over a stretch of time.
struct Replay {
    events: Vec<(f64, Event)>,
    from: f64,
    to: f64,
    t0: f64,
    dur: f64,
}

impl Replay {
    fn clock(&self, t: f64) -> f64 {
        let k = ((t - self.t0) / self.dur).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * k
    }
}

/// The Nearby circle: centre, size and what it is around.
#[derive(Clone)]
struct Near {
    lat: f64,
    lon: f64,
    km: f64,
    label: String,
}

/// Everything the page address can carry.
#[derive(Default)]
struct Shared {
    lat: f64,
    lon: f64,
    zoom: f64,
    mode: usize,
    hdg: f64,
    tilt: f64,
    track: Option<String>,
    inspect: Option<String>,
    near: Option<f64>,
    /// The middle of the Nearby circle; older links give none and mean the view's.
    near_at: Option<(f64, f64)>,
}

struct App {
    view: View,
    fly: Option<Fly>,
    spin: bool,
    last_input: f64,
    data: Option<GlobeData>,
    got_at: f64,
    latency: f64,
    countries: Vec<data::Place>,
    states: Vec<data::Place>,
    cities: Vec<data::Place>,
    land: Vec<Vec3>,
    borders: Vec<Vec<Vec3>>,
    state_lines: Vec<Vec<Vec3>>,
    off: HashSet<String>,
    /// Show only planes flagged as military (the switch under Planes).
    mil_only: bool,
    /// GPS interference cells worked out from the planes now loaded.
    gnss: Vec<globe_core::gnss::Cell>,
    mode: usize,
    selected: Option<String>,
    sel_sat: Option<u64>,
    sel_plane: Option<String>,
    target: Option<Target>,
    follow: bool,
    trails: track::Trails,
    glides: track::Glides,
    last_trail: f64,
    near: Option<Near>,
    near_km: f64,
    pending_track: Option<String>,
    pending_inspect: Option<String>,
    /// Undersea cables, data centers and dams (infra.rs).
    infra: infra::Infra,
    /// Conflict reports, wrecks, storm outlook, US alert areas and plate boundaries (hazmap.rs).
    hazmap: hazmap::Hazmap,
    pending_near: Option<f64>,
    pending_near_at: Option<(f64, f64)>,
    rotating: bool,
    gate: Gate,
    primed: bool,
    quiet: bool,
    hits: Vec<search::Hit>,
    ui: Ui,
    earth: Option<gl::EarthGl>,
    /// The close-up 3D view (same GPU canvas), and its map credit line.
    ground: Option<ground::Ground>,
    attrib: HtmlElement,
    /// "Loading 3D map" line while close-up tiles arrive.
    load3d: HtmlElement,
    load3d_text: String,
    /// The button that asks before a big download of real buildings (ground.rs).
    big3d: HtmlElement,
    big3d_text: &'static str,
    /// The city model credit now added to the 3D map credit line.
    attrib_extra: String,
    tex_started: HashSet<String>,
    gl_canvas: HtmlCanvasElement,
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    dpr: f64,
    frame_ms: f64,
    /// Drawing without glows, and the globe's GL picture smaller, while frames run slow
    /// (see `frame`).
    lean: bool,
    gl_scale: f64,
    last_frame: f64,
    last_hud: f64,
    drag: Option<(f64, f64)>,
    moved: bool,
    muted: bool,
    audio: Option<web_sys::AudioContext>,
    hash_dirty: bool,
    last_hash: f64,
    toasts: Vec<(HtmlElement, f64)>,
    more: Option<HtmlElement>,
    since: Vec<String>,
    /// Screen boxes the HUD covers, so place names stay out from under panels.
    hud_boxes: Vec<[f64; 4]>,
    sel_ship: Option<String>,
    sel_misc: Option<String>,
    /// Chase or cockpit camera on the tracked plane.
    cam: Option<&'static str>,
    wind: layers::WindField,
    /// Cloud picture times asked for, and the one showing.
    clouds_started: HashSet<i64>,
    /// The radar picture asked for last (ms), 0 for none.
    radar_asked: i64,
    /// When the close-up 3D view was last drawn (ms).
    last_3d: f64,
    /// Keeps the close-up camera above the ground.
    stand: follow::Follow,
    cloud_at: Option<i64>,
    cloud_follow_latest: bool,
    cloud_play: bool,
    cloud_step_at: f64,
    replay: Option<Replay>,
    away: Vec<Seen>,
    away_since: f64,
    /// A .globe file is open: no live updates until the page is reloaded.
    file_mode: bool,
    dossier_ring: Option<(f64, f64, f64)>,
    /// Command bar, Ask box, voice, notes and scenes.
    talk: talk::Talk,
    /// The measuring tool (X): None when off, else the places clicked so far (at most two).
    measure: Option<Vec<(f64, f64)>>,
    /// The user's own lines, areas and pins (K).
    draw: draw::Draw,
    /// Directions: the two ends, the way of travelling and the route drawn (route.rs).
    trip: route::Trip,
    /// Public road cameras, their feeds, and when the open card's picture last changed.
    cams: CamList,
    cam_pic_at: f64,
    /// What the pointer is over, for the hover reticle.
    hover: Option<Pick>,
    /// When the picked or locked reticle, and the hover one, last changed (for the snap-on).
    snap: (String, f64),
    hover_snap: (String, f64),
    /// "Reduce effects" in the menu, and the OS asking for less motion.
    fx_low: bool,
    calm_motion: bool,
    /// The name the next camera flight shows on its ACQUIRING line.
    fly_label: String,
    /// The ACQUIRING / ON TARGET line: what it says and when it goes.
    acquire_text: String,
    acquire_until: f64,
    /// The command-center look (ops.js) is on.
    ops: bool,
}

thread_local! {
    /// How far the page's clock is set back while a saved .globe file is open (ms).
    static CLOCK_SHIFT: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// The page's clock. While the program plays a recording (PLAY_FROM), boot.js
/// starts it at the moment the recording was made; an opened .globe file does the same here.
fn now() -> f64 {
    js_sys::Date::now() + CLOCK_SHIFT.with(|s| s.get())
}

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

fn storage_get(k: &str) -> Option<String> {
    window().local_storage().ok().flatten()?.get_item(k).ok().flatten()
}

fn storage_set(k: &str, v: &str) {
    if let Some(s) = window().local_storage().ok().flatten() {
        s.set_item(k, v).ok();
    }
}

fn canvas(class: &str) -> HtmlCanvasElement {
    let c: HtmlCanvasElement = ui::doc().create_element("canvas").unwrap().dyn_into().unwrap();
    c.set_class_name(class);
    c
}

fn listen<E: JsCast + wasm_bindgen::convert::FromWasmAbi + 'static>(target: &web_sys::EventTarget, kind: &str, f: impl FnMut(E) + 'static) {
    let cb = Closure::<dyn FnMut(E)>::new(f);
    target.add_event_listener_with_callback(kind, cb.as_ref().unchecked_ref()).ok();
    cb.forget();
}

/// The nearest element (or parent) carrying `attr`, and its value.
fn find_attr(ev: &web_sys::Event, attr: &str) -> Option<String> {
    let t: Element = ev.target()?.dyn_into().ok()?;
    let hit = t.closest(&format!("[{attr}]")).ok()??;
    hit.get_attribute(attr)
}

async fn sleep(ms: i32) {
    let p = js_sys::Promise::new(&mut |res, _| {
        window().set_timeout_with_callback_and_timeout_and_arguments_0(&res, ms).ok();
    });
    wasm_bindgen_futures::JsFuture::from(p).await.ok();
}

fn ease(k: f64) -> f64 {
    if k < 0.5 {
        4.0 * k * k * k
    } else {
        1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
    }
}

/// How long a camera flight takes, and how far (in log zoom) it pulls back on
/// the way. Long jumps rise and come back down; short ones just glide. With
/// less motion asked for, every flight is short and flat.
fn flight_plan(from: [f64; 5], to: [f64; 5], calm: bool) -> (f64, f64) {
    if calm {
        return (350.0, 0.0);
    }
    let deg = distance_km(from[0], from[1], to[0], to[1]) / 111.195;
    let zr = (to[2].max(0.01) / from[2].max(0.01)).ln().abs();
    // Pull back so both ends would fit on screen, but never past the whole globe.
    let fit = (120.0 / deg.max(1.0)).clamp(0.9, 8.0);
    let low = from[2].min(to[2]);
    let hop = if deg > 8.0 && low > fit { (low / fit).ln() } else { 0.0 };
    let dur = 900.0 + 1300.0 * (deg / 180.0).sqrt() + 160.0 * zr.min(6.0) + 350.0 * hop.min(3.0);
    (dur.clamp(700.0, 3200.0), hop)
}

/// Reads the cables the server adds to the copy (NOAA, EMODnet), once the copy is here.
fn load_more_cables() {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    wasm_bindgen_futures::spawn_local(async move {
        let got = net::get_text("/api/cables").await;
        let text = got.ok().filter(|r| r.0 == 200).map(|r| r.1);
        let mut a = app.borrow_mut();
        a.infra.take_more(text.as_deref(), now());
        if let (Some(n), Some(row)) = (a.infra.count("cables"), a.ui.layer_rows.iter().find(|r| r.0 == "cables")) {
            row.2.set_text_content(Some(&n.to_string()));
        }
        a.open_infra_link();
    });
}

/// "#v=40.68,-73.84,2.0,1,30,45&track=plane:a1b2c3&near=250" -> view, sensor, heading, tilt,
/// what is tracked and the Nearby radius.
fn read_hash() -> Option<Shared> {
    let h = window().location().hash().ok()?;
    parse_hash(&h)
}

/// "cam:<id>", "bike:<id>" or an infrastructure key with an id made only of letters, digits, '.', '_' and '-'.
fn is_cam_key(k: &str) -> bool {
    k.strip_prefix("cam:")
        .or(k.strip_prefix("bike:"))
        .or(infra::layer_of(k).or(hazmap::layer_of(k)).and(k.split_once(':')).map(|p| p.1))
        .is_some_and(|id| {
            !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

fn parse_hash(h: &str) -> Option<Shared> {
    let mut parts = h.strip_prefix('#')?.split('&');
    let v = parts.next()?.strip_prefix("v=")?;
    let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
    if p.len() < 3 || !p.iter().all(|x| x.is_finite()) {
        return None;
    }
    let mut out = Shared {
        lat: p[0],
        lon: p[1],
        zoom: p[2],
        mode: p.get(3).copied().unwrap_or(0.0).clamp(0.0, (ui::MODES.len() - 1) as f64) as usize,
        hdg: p.get(4).copied().unwrap_or(0.0),
        tilt: p.get(5).copied().unwrap_or(0.0),
        ..Default::default()
    };
    for kv in parts {
        match kv.split_once('=') {
            Some(("track", t)) if Target::parse(t).is_some() => out.track = Some(t.to_string()),
            Some(("inspect", t)) if Target::parse(t).is_some() || is_cam_key(t) => out.inspect = Some(t.to_string()),
            Some(("near", k)) => {
                let mut n = k.split(',').map(|x| x.parse::<f64>().ok());
                out.near = n.next().flatten().filter(|k| (0.1..=5000.0).contains(k));
                if let (Some(Some(la)), Some(Some(lo))) = (n.next(), n.next()) {
                    out.near_at = (la.abs() <= 90.0 && lo.abs() <= 180.0).then_some((la, lo));
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// The view as the page address writes it. Close up, three decimals (111 m) would open a
/// shared link on another street, so the 3D view gets five (about a metre).
fn view_hash(lat: f64, lon: f64, zoom: f64, mode: usize, hdg: f64, tilt: f64) -> String {
    let n = if zoom > view::THREE_D { 5 } else { 3 };
    let mut h = format!("#v={lat:.n$},{lon:.n$},{zoom:.2},{mode}");
    if hdg.abs() > 0.05 || tilt > 0.05 {
        h.push_str(&format!(",{hdg:.1},{tilt:.1}"));
    }
    h
}

/// The Nearby circle for the page address: its size, and its middle unless that is home
/// (a shared link shouldn't give a home away).
fn near_hash(km: f64, at: (f64, f64), home: Option<(f64, f64)>) -> String {
    let km = (km * 10.0).round().max(1.0) / 10.0;
    if home.is_some_and(|h| distance_km(h.0, h.1, at.0, at.1) < 1.0) {
        return format!("&near={km}");
    }
    format!("&near={km},{:.4},{:.4}", at.0, at.1)
}

/// How long until the camera list is read again: soon while a camera feed is still on its
/// first fetch (at a first start they all are), else every 15 minutes, since it changes slowly.
fn cams_wait_ms(d: Option<&GlobeData>) -> i32 {
    let loading = d.is_none_or(|d| d.sources.iter().any(|(k, s)| k.starts_with("cam-") && s.status == "loading"));
    if loading {
        20_000
    } else {
        15 * 60_000
    }
}

/// Whether an event is news since `last`. Feeds that don't say when an item began carry the time
/// of the fetch, and some warnings a time still to come: those would be "new" at every visit.
fn new_since(e: &Event, last: f64, now: f64) -> bool {
    e.t > last && e.t <= now && e.fetched_at - e.t > 2_000.0 && e.level >= 1 && e.kind != "weather"
}

/// "FL350" above 18,000 ft, otherwise feet or metres.
fn flight_level(alt_m: f64, miles: bool) -> String {
    let ft = alt_m * 3.280_84;
    if ft >= 18_000.0 {
        format!("FL{:03.0}", (ft / 100.0).round())
    } else {
        fmt::height(alt_m, miles)
    }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// A plane card's extra rows: where it is registered, its squawk code and what
/// an emergency code means, and the military flag.
fn plane_flags(pl: &Plane) -> Vec<(String, String)> {
    let mut f = Vec::new();
    if !pl.country.is_empty() {
        f.push(("REGISTERED".to_string(), pl.country.to_uppercase()));
    }
    if !pl.sqk.is_empty() {
        f.push(("SQUAWK".to_string(), pl.sqk.clone()));
        if let Some(m) = globe_core::model::squawk_meaning(&pl.sqk) {
            f.push(("ALERT".to_string(), m.to_uppercase()));
        }
    }
    if pl.mil {
        f.push(("FLAGGED".to_string(), "MILITARY".to_string()));
    }
    f
}

/// What the live chip says, and whether it is a warning: live, a recording and
/// when it was made, the last saved copies, or no live data at all. The map
/// layers (Earth pictures, clouds, 3D tiles) and the local speech row don't count as live data.
fn live_words(d: &GlobeData) -> (String, bool) {
    if d.recorded_at > 0.0 {
        return (format!("RECORDED {} · NOT LIVE", fmt::utc_stamp(d.recorded_at)), true);
    }
    let feeds: Vec<&str> = d
        .sources
        .iter()
        .filter(|(k, s)| !matches!(k.as_str(), "imagery" | "clouds" | "city3d" | "speech") && s.group != "Map" && s.status != "off")
        .map(|(_, s)| s.status.as_str())
        .collect();
    if feeds.contains(&"ok") {
        ("LIVE".into(), false)
    } else if feeds.contains(&"stale") {
        ("OFFLINE · LAST SAVED DATA: CHECK YOUR CONNECTION".into(), true)
    } else if feeds.contains(&"error") {
        ("NO LIVE DATA YET: CHECK YOUR CONNECTION".into(), true)
    } else {
        ("LOADING LIVE FEEDS".into(), false)
    }
}

fn ship_name(s: &Ship) -> String {
    if s.name.trim().is_empty() {
        format!("MMSI {}", s.id)
    } else {
        s.name.trim().to_string()
    }
}

/// The raw-payload id for a plane: they are stored as "plane-HEX".
fn plane_raw_id(id: &str) -> String {
    format!("plane-{id}")
}

impl App {
    fn visible(&self, e: &Event) -> bool {
        !self.off.contains(e.kind.as_str()) && assistant::in_window(e.t)
    }

    fn event(&self, id: &str) -> Option<&Event> {
        self.data
            .as_ref()?
            .events
            .iter()
            .find(|e| e.id == id)
            .or_else(|| self.replay.as_ref()?.events.iter().map(|(_, e)| e).find(|e| e.id == id))
            .or_else(|| self.away.iter().map(|s| &s.event).find(|e| e.id == id))
    }

    fn ship(&self, id: &str) -> Option<&Ship> {
        self.data.as_ref()?.ships.iter().find(|s| s.id == id)
    }

    fn input(&mut self) {
        self.last_input = now();
        self.fly = None;
        self.hash_dirty = true;
    }

    fn fly_to(&mut self, lat: f64, lon: f64, zoom: f64) {
        let (h, t) = (self.view.hdg, self.view.tilt);
        self.fly_full(lat, lon, zoom, h, t);
    }

    fn fly_full(&mut self, lat: f64, lon: f64, zoom: f64, hdg: f64, tilt: f64) {
        let v = &self.view;
        let short_way = |from: f64, to: f64| {
            let mut to = to;
            if to - from > 180.0 {
                to -= 360.0;
            } else if from - to > 180.0 {
                to += 360.0;
            }
            to
        };
        let to = [lat, short_way(v.lon, lon), zoom, short_way(v.hdg, hdg), tilt];
        let from = [v.lat, v.lon, v.zoom, v.hdg, v.tilt];
        let (dur, hop) = flight_plan(from, to, self.calm_motion);
        let mut label = std::mem::take(&mut self.fly_label);
        if label.is_empty() && distance_km(v.lat, v.lon, lat, lon) > 60.0 {
            label = globe_core::geo::format_lat_lon(lat, lon);
        }
        self.fly = Some(Fly { from, to, t0: now(), dur, hop, label });
        self.last_input = now();
        self.hash_dirty = true;
    }

    /// Names the next camera flight on the ACQUIRING line.
    fn aim(&mut self, label: &str) {
        self.fly_label = short(label, 32).to_uppercase();
    }

    fn select(&mut self, id: &str, fly: bool) {
        let Some(e) = self.event(id).cloned() else { return };
        self.selected = Some(e.id.clone());
        self.hash_dirty = true;
        self.sel_sat = None;
        self.sel_plane = None;
        self.sel_ship = None;
        self.sel_misc = None;
        let tracking = self.target == Some(Target::Event(e.id.clone()));
        self.ui.show_event(&e, now(), tracking);
        if self.gate.tuning.opened(&e.kind) {
            self.note(&format!("{} ALERTS ARE BACK TO NORMAL", alert_word(&e.kind)));
        }
        self.save_tuning();
        if fly {
            let z = self.view.zoom.max(2.2);
            self.aim(&e.title);
            self.fly_to(e.lat, e.lon, z);
        }
    }

    fn plane(&self, id: &str) -> Option<&Plane> {
        self.data.as_ref()?.planes.iter().find(|p| p.id == id)
    }

    /// Whether the "Military flights only" switch leaves a plane on the globe. The one you
    /// picked or locked on to stays, so its card never points at nothing.
    fn plane_shown(&self, pl: &Plane) -> bool {
        !self.mil_only
            || pl.mil
            || self.sel_plane.as_deref() == Some(pl.id.as_str())
            || matches!(&self.target, Some(Target::Plane(id)) if *id == pl.id)
    }

    fn set_mil_only(&mut self, on: bool) {
        self.mil_only = on;
        storage_set("gd_mil_only", if on { "1" } else { "0" });
        ui::set_class(&self.ui.mil_row.0, "on", on);
        if let Some(d) = &self.data {
            self.count_planes(&d.planes);
        }
        self.note(if on { "MILITARY FLIGHTS ONLY · FLAGGED IN THE OPEN AIRCRAFT DATABASE" } else { "ALL FLIGHTS" });
    }

    /// The Planes count (what the switch leaves) and the number flagged military.
    fn count_planes(&self, planes: &[Plane]) {
        let mil = planes.iter().filter(|p| p.mil).count();
        self.ui.mil_row.1.set_text_content(Some(&mil.to_string()));
        if let Some((_, _, count)) = self.ui.layer_rows.iter().find(|r| r.0 == "planes") {
            count.set_text_content(Some(&(if self.mil_only { mil } else { planes.len() }).to_string()));
        }
    }

    /// Where a plane is drawn now: pushed forward from its last report, sliding in from where it was.
    fn plane_pos(&self, pl: &Plane, t: f64) -> (f64, f64) {
        let at = self.data.as_ref().map(|d| d.planes_at).unwrap_or(t);
        let to = motion::dead_reckon(pl.lat, pl.lon, pl.hdg, pl.speed_ms, (t - at) / 1000.0);
        self.glides.place(&pl.id, to, t)
    }

    /// Planes, ships and (opt-in) trains and buses near the close-up view, as 3D models.
    fn model_objects(&self, t: f64) -> Vec<ground::Obj> {
        let (Some(d), Some(c)) = (self.data.as_ref(), self.view.c3.as_ref()) else { return vec![] };
        let (clat, clon) = (c.lat, c.lon);
        let reach = (c.eye_height() * 6.0).clamp(8_000.0, 150_000.0) / 1000.0;
        let near = |la: f64, lo: f64| distance_km(clat, clon, la, lo) <= reach;
        let mut out = Vec::new();
        if !self.off.contains("planes") {
            for pl in d.planes.iter().filter(|p| self.plane_shown(p)) {
                let (la, lo) = self.plane_pos(pl, t);
                if near(la, lo) {
                    let selected = self.sel_plane.as_deref() == Some(pl.id.as_str());
                    let (model, len) = models::for_plane(&pl.typ, &pl.cat);
                    out.push(ground::Obj { model, lat: la, lon: lo, alt: pl.alt_m.max(0.0), hdg: pl.hdg, len, selected });
                }
            }
        }
        if !self.off.contains("ships") {
            for sh in d.ships.iter().filter(|s| near(s.lat, s.lon)) {
                let hdg = if sh.hdg >= 0.0 && sh.hdg < 360.0 { sh.hdg } else { sh.cog };
                let selected = self.sel_ship.as_deref() == Some(sh.id.as_str());
                out.push(ground::Obj {
                    model: models::for_ship(&sh.kind, &sh.name),
                    lat: sh.lat,
                    lon: sh.lon,
                    alt: 0.0,
                    hdg,
                    len: 0.0,
                    selected,
                });
            }
        }
        for v in d.vehicles.iter().filter(|v| near(v.lat, v.lon)) {
            out.push(ground::Obj {
                model: models::for_vehicle(&v.system, &v.label),
                lat: v.lat,
                lon: v.lon,
                alt: 2.0,
                hdg: v.brg,
                len: 0.0,
                selected: false,
            });
        }
        // The two space stations, at their orbit height, when the close-up
        // camera is near them or riding along (the station view).
        if !self.off.contains("sats") {
            for s in &d.sats {
                let model = models::for_sat(&s.name);
                let Some((la, lo)) = motion::along_track(&s.track, t) else { continue };
                let riding = self.cam == Some("station") && self.target == Some(Target::Sat(s.id));
                // Other satellites only when nearly overhead, so the sky doesn't fill up.
                let reach = if models::for_station(&s.name).is_some() { 2.0 } else { 0.6 };
                if !riding && distance_km(clat, clon, la, lo) > s.alt_km.max(400.0) * reach {
                    continue;
                }
                out.push(ground::Obj {
                    model,
                    lat: la,
                    lon: lo,
                    alt: s.alt_km * 1000.0,
                    hdg: sat_heading(s, t),
                    len: 0.0,
                    selected: self.sel_sat == Some(s.id),
                });
            }
        }
        // Nearest first, and only so many, to keep the frame rate up.
        out.sort_by(|a, b| {
            distance_km(clat, clon, a.lat, a.lon).partial_cmp(&distance_km(clat, clon, b.lat, b.lon)).unwrap_or(std::cmp::Ordering::Equal)
        });
        out.truncate(150);
        out
    }

    fn miles(&self) -> bool {
        self.data.as_ref().is_some_and(|d| d.home.miles)
    }

    fn target_pos(&self, t: f64) -> Option<(f64, f64)> {
        let d = self.data.as_ref()?;
        match self.target.as_ref()? {
            Target::Plane(id) => self.plane(id).map(|p| self.plane_pos(p, t)),
            Target::Sat(id) => d.sats.iter().find(|s| s.id == *id).and_then(|s| motion::along_track(&s.track, t)),
            Target::Event(id) => self.event(id).map(|e| (e.lat, e.lon)),
            Target::Ship(id) => self.ship(id).map(|s| layers::ship_pos(s, t)),
        }
    }

    fn target_name(&self) -> String {
        match &self.target {
            Some(Target::Plane(id)) => {
                self.plane(id).map(|p| if p.cs.is_empty() { p.id.to_uppercase() } else { p.cs.clone() }).unwrap_or_default()
            }
            Some(Target::Sat(id)) => {
                self.data.as_ref().and_then(|d| d.sats.iter().find(|s| s.id == *id)).map(|s| s.name.clone()).unwrap_or_default()
            }
            Some(Target::Event(id)) => self.event(id).map(|e| short(&e.title, 28)).unwrap_or_default(),
            Some(Target::Ship(id)) => self.ship(id).map(|s| ship_name(s)).unwrap_or_default(),
            None => String::new(),
        }
    }

    /// Starts following something. The camera flies to it and then stays on it.
    fn track(&mut self, tg: Target) {
        self.target = Some(tg.clone());
        self.follow = true;
        self.spin = false;
        if let Some(b) = self.ui.button("spin") {
            ui::set_class(b, "on", false);
        }
        let t = now();
        if let Some((lat, lon)) = self.target_pos(t) {
            let z = match tg {
                Target::Plane(_) => self.view.zoom.max(7.0),
                Target::Sat(_) => self.view.zoom.max(3.0),
                Target::Event(_) => self.view.zoom.max(5.0),
                Target::Ship(_) => self.view.zoom.max(7.0),
            };
            let name = self.target_name();
            self.aim(&format!("LOCK · {name}"));
            self.fly_to(lat, lon, z);
        }
        self.refresh_card();
        let name = self.target_name();
        self.note(&format!("LOCKED ON · {} · CAMERA FOLLOWS", name.to_uppercase()));
        self.hash_dirty = true;
    }

    /// X: click two places to get the distance and heading between them.
    fn toggle_measure(&mut self) {
        if self.measure.take().is_some() {
            self.note("MEASURE OFF");
        } else {
            self.draw_off();
            route::drop_pick(self);
            self.drop_matches();
            self.measure = Some(Vec::new());
            self.note("MEASURE: CLICK TWO PLACES ON THE GLOBE");
        }
    }

    /// A click while measuring. Returns false when the tool is off.
    fn measure_click(&mut self, x: f64, y: f64) -> bool {
        let Some(at) = self.view.unproject(x, y) else { return self.measure.is_some() };
        let Some(pts) = self.measure.as_mut() else { return false };
        if pts.len() >= 2 {
            pts.clear();
        }
        pts.push(at);
        let text = (pts.len() == 2).then(|| globe_core::geo::measure_text(pts[0], pts[1]));
        match text {
            Some(t) => self.note(&t),
            None => self.note("NOW CLICK THE SECOND PLACE"),
        }
        true
    }

    /// G: follow a random plane that is in the air.
    fn random_plane(&mut self) {
        let id = self.data.as_ref().and_then(|d| {
            let air: Vec<&Plane> = d.planes.iter().filter(|p| p.alt_m > 300.0 && (!self.mil_only || p.mil)).collect();
            let n = air.len();
            (n > 0).then(|| air[((js_sys::Math::random() * n as f64) as usize).min(n - 1)].id.clone())
        });
        match id {
            Some(id) => {
                self.select_plane(&id, false);
                self.track(Target::Plane(id));
            }
            None => self.note("NO PLANES TO FOLLOW YET"),
        }
    }

    fn untrack(&mut self) {
        self.end_cam();
        if self.target.take().is_some() {
            self.follow = false;
            self.refresh_card();
            self.note("LOCK RELEASED");
            self.hash_dirty = true;
        }
        ui::set_class(&self.ui.track_chip, "hidden", true);
    }

    /// Rides along with the selected plane: "chase" sits behind it, "cockpit" at it.
    fn start_cam(&mut self, mode: &str) {
        if mode == "station" {
            self.start_station_cam();
            return;
        }
        let Some(id) = self.sel_plane.clone() else { return };
        let Some(pl) = self.plane(&id).cloned() else { return };
        let mode: &'static str = if mode == "cockpit" { "cockpit" } else { "chase" };
        self.track(Target::Plane(id));
        self.cam = Some(mode);
        self.fly = None;
        let (la, lo) = self.plane_pos(&pl, now());
        self.view.alt = pl.alt_m.max(0.0);
        self.view.dist_override = Some(if mode == "cockpit" { 2.0 } else { 260.0 });
        self.view.set(la, lo, view::MAX_ZOOM / 2.0);
        self.view.orient(pl.hdg, if mode == "cockpit" { 86.0 } else { 74.0 });
        self.note(if mode == "cockpit" { "COCKPIT VIEW · ESC TO LEAVE" } else { "CHASE VIEW · ESC TO LEAVE" });
    }

    /// Keeps the close-up camera on the ground as its tiles load and as it moves.
    fn follow_ground(&mut self, three_d: bool, dt: f64) {
        // Riding along: a plane in the air and a station are already at their own height
        // above sea level; a plane on the ground (it reports 0) is as high as its airport.
        let riding = self.cam.is_some();
        let (Some(gr), Some(c)) = (self.ground.as_ref().filter(|_| three_d && !(riding && self.view.alt >= 0.5)), &self.view.c3) else {
            self.stand.reset();
            self.view.stand(follow::Stand::default());
            return;
        };
        let aim = follow::Aim { lat: c.lat, lon: c.lon, dist: c.dist, hdg: c.hdg, tilt: self.view.tilt };
        let height = |la: f64, lo: f64| gr.ground_height(la, lo);
        let on = if riding { self.stand.ride(&aim, dt, &height) } else { self.stand.step(&aim, dt, &height) };
        self.view.stand(on);
    }

    fn end_cam(&mut self) {
        if let Some(was) = self.cam.take() {
            self.view.alt = 0.0;
            self.view.dist_override = None;
            if was == "station" {
                // The station view lifts the zoom limit; put it back.
                let near =
                    if self.data.as_ref().is_some_and(|d| d.city3d) && self.ground.is_some() { view::MAX_ZOOM } else { view::THREE_D };
                self.view.max_zoom = near;
            }
            let (la, lo) = (self.view.lat, self.view.lon);
            self.view.set(la, lo, 40.0);
        }
    }

    /// The selected (or tracked) satellite, if it is the ISS or Tiangong.
    fn station_id(&self) -> Option<u64> {
        let d = self.data.as_ref()?;
        let tracked = match &self.target {
            Some(Target::Sat(id)) => Some(*id),
            _ => None,
        };
        let pick = |id: u64| d.sats.iter().find(|s| s.id == id && models::for_station(&s.name).is_some()).map(|s| s.id);
        self.sel_sat.and_then(pick).or_else(|| tracked.and_then(pick))
    }

    /// Rides alongside the ISS or Tiangong at its orbit height, with the 3D
    /// model drawn where the orbit data puts it right now.
    fn start_station_cam(&mut self) {
        if self.ground.is_none() {
            self.note("STATION VIEW NEEDS WEBGL2");
            return;
        }
        let Some(id) = self.station_id() else { return };
        let Some(s) = self.data.as_ref().and_then(|d| d.sats.iter().find(|s| s.id == id)).cloned() else { return };
        let t = now();
        let Some((la, lo)) = motion::along_track(&s.track, t) else { return };
        self.track(Target::Sat(id));
        self.cam = Some("station");
        self.fly = None;
        // The orbit is far above the 3D map's usual reach.
        self.view.max_zoom = view::MAX_ZOOM;
        self.view.alt = s.alt_km * 1000.0;
        self.view.dist_override = Some(if s.alt_km > 0.0 && s.name.contains("ISS") { 190.0 } else { 120.0 });
        self.view.set(la, lo, view::MAX_ZOOM / 2.0);
        self.view.orient(sat_heading(&s, t) + 35.0, 72.0);
        self.note(&format!("{} · LIVE ORBIT POSITION · ESC TO LEAVE", s.name.to_uppercase()));
    }

    fn select_plane(&mut self, id: &str, fly: bool) {
        let Some(pl) = self.plane(id).cloned() else { return };
        self.selected = None;
        self.sel_sat = None;
        self.sel_ship = None;
        self.sel_misc = None;
        self.sel_plane = Some(pl.id.clone());
        self.hash_dirty = true;
        flightroute::ask(&pl);
        self.ui.show_inspect(&self.inspect_plane(&pl));
        if fly {
            let (lat, lon) = self.plane_pos(&pl, now());
            let z = self.view.zoom.max(5.0);
            self.aim(if pl.cs.is_empty() { &pl.id } else { &pl.cs });
            self.fly_to(lat, lon, z);
        }
    }

    fn inspect_plane(&self, pl: &Plane) -> ui::Inspect {
        let t = now();
        let (lat, lon) = self.plane_pos(pl, t);
        let miles = self.miles();
        let d = self.data.as_ref();
        let (src, at, home) = d.map(|d| (d.planes_source.clone(), d.planes_at, (d.home.lat, d.home.lon))).unwrap_or_default();
        let mut fields = vec![
            ("ALTITUDE".to_string(), format!("{} · {}", flight_level(pl.alt_m, miles), fmt::height(pl.alt_m, !miles))),
            ("SPEED".to_string(), fmt::knots(pl.speed_ms)),
            ("HEADING".to_string(), format!("{:03.0}°", pl.hdg.rem_euclid(360.0))),
            ("HEX".to_string(), pl.id.to_uppercase()),
            ("FROM HOME".to_string(), fmt::dist(distance_km(home.0, home.1, lat, lon), miles)),
            ("POSITION".to_string(), globe_core::geo::format_lat_lon(lat, lon)),
        ];
        fields.extend(plane_flags(pl));
        let mut card = ui::Inspect {
            kind: "PLANE · ADS-B".into(),
            mood: "plane".into(),
            title: if pl.cs.is_empty() { format!("Unknown callsign ({})", pl.id.to_uppercase()) } else { pl.cs.clone() },
            sub: format!("Last report {}", fmt::ago(t, at)),
            fields,
            note: "Between reports the page moves it along its heading at its last speed, so it can drift a little.".into(),
            prov: fmt::provenance(&src, at, t),
            raw: plane_raw_id(&pl.id),
            track: Target::Plane(pl.id.clone()).key(),
            tracking: self.target == Some(Target::Plane(pl.id.clone())),
            lat,
            lon,
            links: vec![],
            image: String::new(),
            cams: self.ground.is_some() && self.data.as_ref().is_some_and(|d| d.city3d),
            station: false,
        };
        flightroute::on_card(pl, lat, lon, &mut card);
        card
    }

    fn select_ship(&mut self, id: &str, fly: bool) {
        let Some(sh) = self.ship(id).cloned() else { return };
        self.selected = None;
        self.sel_sat = None;
        self.sel_plane = None;
        self.sel_misc = None;
        self.sel_ship = Some(sh.id.clone());
        self.hash_dirty = true;
        self.ui.show_inspect(&self.inspect_ship(&sh));
        if fly {
            let (lat, lon) = layers::ship_pos(&sh, now());
            let z = self.view.zoom.max(6.0);
            self.aim(&ship_name(&sh));
            self.fly_to(lat, lon, z);
        }
    }

    fn inspect_ship(&self, sh: &Ship) -> ui::Inspect {
        let t = now();
        let (lat, lon) = layers::ship_pos(sh, t);
        let miles = self.miles();
        let home = self.data.as_ref().map(|d| (d.home.lat, d.home.lon)).unwrap_or_default();
        let mut fields = vec![
            ("TYPE".to_string(), sh.kind.to_uppercase()),
            ("SPEED".to_string(), format!("{:.1} KT", sh.sog)),
            ("COURSE".to_string(), format!("{:03.0}°", sh.cog.rem_euclid(360.0))),
            ("MMSI".to_string(), sh.id.clone()),
            ("FROM HOME".to_string(), fmt::dist(distance_km(home.0, home.1, lat, lon), miles)),
            ("POSITION".to_string(), globe_core::geo::format_lat_lon(lat, lon)),
        ];
        if !sh.dest.is_empty() {
            fields.push(("HEADED TO".to_string(), sh.dest.to_uppercase()));
        }
        ui::Inspect {
            kind: "SHIP · AIS".into(),
            mood: "plane".into(),
            title: ship_name(sh),
            sub: format!("Last report {}", fmt::ago(t, sh.t)),
            fields,
            note: "Between reports the page moves it along its course at its last speed, for up to 20 minutes.".into(),
            prov: fmt::provenance(&sh.source, sh.t, t),
            raw: String::new(),
            track: Target::Ship(sh.id.clone()).key(),
            tracking: self.target == Some(Target::Ship(sh.id.clone())),
            lat,
            lon,
            links: vec![],
            image: String::new(),
            cams: false,
            station: false,
        }
    }

    /// A radio station, place near home, or train or bus: a card with no tracking.
    fn select_misc(&mut self, key: &str) {
        if let Some(id) = key.strip_prefix("cam:") {
            self.select_cam(id);
            return;
        }
        let Some(d) = &self.data else { return };
        let Some((kind, id)) = key.split_once(':') else { return };
        let t = now();
        let info = match kind {
            "radio" => d.radios.iter().find(|r| r.id == id).map(|r| ui::Inspect {
                kind: "RADIO STATION".into(),
                mood: "good".into(),
                title: r.name.clone(),
                sub: r.country.clone(),
                fields: vec![
                    ("TAGS".to_string(), short(&r.tags, 60).to_uppercase()),
                    ("POSITION".to_string(), globe_core::geo::format_lat_lon(r.lat, r.lon)),
                ],
                note: "Listed in the Radio Browser directory. The globe only links to the station's own page; it never plays streams."
                    .into(),
                prov: fmt::provenance("Radio Browser", d.generated_at, t),
                lat: r.lat,
                lon: r.lon,
                links: {
                    let mut l = vec![];
                    if r.link.starts_with("https://") {
                        l.push((r.link.clone(), "STATION PAGE ↗".to_string()));
                    }
                    // Public shortwave receivers anyone can tune in a browser.
                    l.push(("https://www.receiverbook.de/map".to_string(), "OPENWEBRX RECEIVERS ↗".to_string()));
                    // KiwiSDR receivers: kiwisdr.com itself only serves http, so this is
                    // the rx-tx.info map, which lists KiwiSDR, WebSDR and OpenWebRX over https.
                    l.push(("https://rx-tx.info/map-sdr-points".to_string(), "KIWISDR RECEIVERS ↗".to_string()));
                    l
                },
                ..Default::default()
            }),
            "poi" => d.pois.iter().find(|p| p.id == id).map(|p| ui::Inspect {
                kind: format!("{} · OPENSTREETMAP", p.kind.to_uppercase()),
                mood: "neutral".into(),
                title: if p.name.is_empty() { p.kind.clone() } else { p.name.clone() },
                fields: vec![("POSITION".to_string(), globe_core::geo::format_lat_lon(p.lat, p.lon))],
                prov: "© OpenStreetMap contributors (ODbL)".into(),
                lat: p.lat,
                lon: p.lon,
                ..Default::default()
            }),
            "vehicle" => d.vehicles.iter().find(|v| v.id == id).map(|v| ui::Inspect {
                kind: vehicle_source(&v.system).0.into(),
                mood: "plane".into(),
                title: if v.label.is_empty() { format!("Route {}", v.route) } else { v.label.clone() },
                sub: v.status.clone(),
                fields: vec![
                    ("ROUTE".to_string(), v.route.to_uppercase()),
                    ("POSITION".to_string(), globe_core::geo::format_lat_lon(v.lat, v.lon)),
                ],
                prov: fmt::provenance(vehicle_source(&v.system).1, v.t, t),
                lat: v.lat,
                lon: v.lon,
                ..Default::default()
            }),
            "cable" | "dc" | "dam" => self.infra.card(key, self.miles(), |at| fmt::ago(t, at).to_uppercase()),
            "metar" | "avhaz" => avwx::card(key, self.miles()),
            "conf" | "wreck" | "spc" | "wwa" | "plate" => self.hazmap.card(key, t),
            "gnss" => self.gnss.iter().find(|c| c.key() == id).map(|c| {
                let (lat, lon) = c.center();
                ui::Inspect {
                    kind: "GPS INTERFERENCE · ESTIMATE".into(),
                    mood: "bad".into(),
                    title: format!("{} of {} planes report poor navigation accuracy", c.low, c.planes),
                    sub: format!("In a map cell about {} across", fmt::dist(c.size_km(), self.miles())),
                    fields: vec![
                        ("ESTIMATE".to_string(), format!("{:.0}% AFFECTED", c.share() * 100.0)),
                        ("COUNTED AS POOR".to_string(), format!("NACP BELOW {}", globe_core::gnss::GOOD_NAC_P)),
                        ("CELL CENTER".to_string(), globe_core::geo::format_lat_lon(lat, lon)),
                    ],
                    note: "Worked out by this app from the accuracy each plane sends with its position, leaving one plane out so a single faulty one can't mark a cell. Interference is one possible cause; old equipment or a fault looks the same. Not for navigation.".into(),
                    prov: fmt::provenance(&d.planes_source, d.planes_at, t),
                    lat,
                    lon,
                    ..Default::default()
                }
            }),
            "bike" => d.bikes.iter().find(|b| b.id == id).map(|b| {
                let sys = b.id.split_once('-').and_then(|(k, _)| d.bike_systems.iter().find(|s| s.key == k)).cloned().unwrap_or_default();
                let mut fields = vec![("BIKES".to_string(), b.bikes.to_string())];
                if let Some(n) = b.docks {
                    fields.push(("FREE DOCKS".to_string(), n.to_string()));
                }
                fields.push(("RENTING".to_string(), if b.renting { "YES" } else { "NOT NOW" }.to_string()));
                fields.push(("LAST REPORT".to_string(), fmt::ago(t, b.t).to_uppercase()));
                fields.push(("POSITION".to_string(), globe_core::geo::format_lat_lon(b.lat, b.lon)));
                ui::Inspect {
                    kind: "BIKE SHARE STATION".into(),
                    mood: if b.renting && b.bikes > 0 { "good" } else { "neutral" }.into(),
                    title: b.name.clone(),
                    sub: format!("{} · {}", sys.name, sys.city),
                    fields,
                    prov: format!("{} · {}", sys.name, sys.license),
                    lat: b.lat,
                    lon: b.lon,
                    links: vec![(sys.site, "BIKE SHARE SITE ↗".to_string()), (sys.license_url, "LICENSE ↗".to_string())],
                    ..Default::default()
                }
            }),
            "wild" => d.sightings.iter().find(|s| s.id == id).map(|s| {
                let mut fields = vec![
                    ("SEEN ON".to_string(), s.day.clone()),
                    ("POSITION, ABOUT".to_string(), globe_core::geo::format_lat_lon(s.lat, s.lon)),
                    ("LICENSE".to_string(), s.license.clone()),
                ];
                if !s.credit.is_empty() {
                    fields.push(("CREDIT".to_string(), s.credit.clone()));
                }
                ui::Inspect {
                    kind: format!("WILDLIFE SIGHTING · {}", s.group.to_uppercase()),
                    mood: "good".into(),
                    title: if s.name.is_empty() { s.species.clone() } else { s.name.clone() },
                    sub: if s.name.is_empty() { String::new() } else { s.species.clone() },
                    fields,
                    note: "A person's record whose species others on iNaturalist agreed on. This app rounds the place to about 1 km and leaves out today's sightings and any whose place is hidden.".into(),
                    prov: format!("iNaturalist · {}", s.license),
                    lat: s.lat,
                    lon: s.lon,
                    links: vec![
                        (format!("https://www.inaturalist.org/observations/{}", s.id), "RECORD ON INATURALIST ↗".to_string()),
                        (s.license_url.clone(), "LICENSE ↗".to_string()),
                    ],
                    ..Default::default()
                }
            }),
            _ => None,
        };
        let Some(info) = info else { return };
        self.selected = None;
        self.sel_sat = None;
        self.sel_plane = None;
        self.sel_ship = None;
        self.sel_misc = Some(key.to_string());
        self.ui.show_inspect(&info);
    }

    /// A public road camera: its latest still, who runs it, and their license.
    fn select_cam(&mut self, id: &str) {
        let Some(c) = self.cams.cams.iter().find(|c| c.0 == id).cloned() else {
            self.note("THAT CAMERA IS NOT IN THE CAMERA LIST NOW");
            return;
        };
        let feed = cam_feed(&self.cams.feeds, id).cloned().unwrap_or_default();
        let volcano = feed.label.to_ascii_lowercase().contains("volcano");
        let who =
            feed.label.split('(').nth(1).map(|x| x.trim_end_matches(')').replace(", opt-in", "")).unwrap_or_else(|| feed.label.clone());
        let mut links = vec![];
        if feed.page.starts_with("https://") {
            links.push((feed.page.clone(), "AGENCY CAMERA MAP ↗".to_string()));
        }
        if feed.license_url.starts_with("https://") {
            links.push((feed.license_url.clone(), "LICENSE ↗".to_string()));
        }
        let info = ui::Inspect {
            kind: format!("{} · {}", if volcano { "VOLCANO CAMERA" } else { "ROAD CAMERA" }, who.to_uppercase()),
            mood: "neutral".into(),
            title: c.1.clone(),
            fields: vec![
                ("POSITION".to_string(), globe_core::geo::format_lat_lon(c.2, c.3)),
                ("LICENSE".to_string(), short(&feed.license, 60)),
            ],
            note: if volcano {
                format!(
                    "{}. A public camera that a volcano observatory publishes; the picture is a still, not video.",
                    feed.credit.trim_end_matches('.')
                )
            } else {
                format!(
                    "{}. A public camera that a road agency publishes; the picture is a still, not video.",
                    feed.credit.trim_end_matches('.')
                )
            },
            prov: format!("{who} · OPEN DATA"),
            lat: c.2,
            lon: c.3,
            links,
            image: format!("/cam/{id}"),
            ..Default::default()
        };
        self.selected = None;
        self.sel_sat = None;
        self.sel_plane = None;
        self.sel_ship = None;
        self.sel_misc = Some(format!("cam:{id}"));
        self.cam_pic_at = now();
        self.ui.show_inspect(&info);
    }

    /// While a camera's card is open, asks for its newest still once a minute.
    fn refresh_cam_picture(&mut self, t: f64) {
        let Some(id) = self.sel_misc.as_deref().and_then(|k| k.strip_prefix("cam:")) else { return };
        if t - self.cam_pic_at < 60_000.0 || self.ui.card.class_list().contains("hidden") {
            return;
        }
        self.cam_pic_at = t;
        if let Ok(Some(img)) = self.ui.card.query_selector("img.camimg") {
            if let Ok(img) = img.dyn_into::<HtmlImageElement>() {
                img.set_src(&format!("/cam/{id}?t={}", t as u64));
            }
        }
    }

    fn select_sat(&mut self, id: u64) {
        let Some(d) = &self.data else { return };
        let Some(s) = d.sats.iter().find(|s| s.id == id).cloned() else { return };
        let t = now();
        let (lat, lon) = motion::along_track(&s.track, t).unwrap_or((0.0, 0.0));
        let miles = d.home.miles;
        // Ground speed from the next minute of track.
        let speed = motion::along_track(&s.track, t + 60_000.0).map(|(la, lo)| distance_km(lat, lon, la, lo) / 60.0);
        let mut fields = vec![
            ("HEIGHT".to_string(), fmt::dist(s.alt_km, miles)),
            ("NORAD".to_string(), s.id.to_string()),
            ("POSITION".to_string(), globe_core::geo::format_lat_lon(lat, lon)),
            ("FROM HOME".to_string(), fmt::dist(distance_km(d.home.lat, d.home.lon, lat, lon), miles)),
        ];
        if let Some(v) = speed {
            fields.push(("GROUND SPEED".to_string(), format!("{v:.1} KM/S")));
        }
        fields.push(("TYPE".to_string(), layers::sat_type(&s.group).to_string()));
        if let Some(p) = d.passes.iter().find(|p| p.sat == s.id && p.set > t) {
            let when = if p.rise <= t { "UP NOW".to_string() } else { format!("IN {}", fmt::until(t, p.rise).to_uppercase()) };
            fields.push(("NEXT PASS".to_string(), format!("{when} · {:.0}° HIGH", p.max_el)));
        }
        let info = ui::Inspect {
            kind: "SATELLITE · ORBIT".into(),
            mood: "neutral".into(),
            title: s.name.clone(),
            sub: "Position worked out on this computer from the orbit data (SGP4).".into(),
            fields,
            note: String::new(),
            prov: fmt::provenance(&s.source, s.fetched_at, t),
            raw: format!("sat-{}", s.id),
            track: Target::Sat(s.id).key(),
            tracking: self.target == Some(Target::Sat(s.id)),
            lat,
            lon,
            links: vec![],
            image: String::new(),
            cams: false,
            station: models::for_station(&s.name).is_some() && self.ground.is_some(),
        };
        self.selected = None;
        self.sel_plane = None;
        self.sel_ship = None;
        self.sel_misc = None;
        self.sel_sat = Some(id);
        self.hash_dirty = true;
        self.ui.show_inspect(&info);
    }

    /// Redraws whichever card is open with the latest numbers.
    fn refresh_card(&mut self) {
        if let Some(id) = self.selected.clone() {
            if let Some(e) = self.event(&id).cloned() {
                let tracking = self.target == Some(Target::Event(id));
                self.ui.show_event(&e, now(), tracking);
            }
        } else if let Some(id) = self.sel_plane.clone() {
            if let Some(pl) = self.plane(&id).cloned() {
                self.ui.show_inspect(&self.inspect_plane(&pl));
            }
        } else if let Some(id) = self.sel_sat {
            self.select_sat(id);
        } else if let Some(id) = self.sel_ship.clone() {
            if let Some(sh) = self.ship(&id).cloned() {
                self.ui.show_inspect(&self.inspect_ship(&sh));
            }
        }
    }

    /// Opens (or refreshes) the Nearby list around a point.
    fn open_near(&mut self, lat: f64, lon: f64, label: &str, km: f64) {
        self.near_km = km;
        storage_set("gd_near_km", &km.to_string());
        self.near = Some(Near { lat, lon, km, label: label.to_string() });
        self.show_near();
        self.hash_dirty = true;
    }

    fn show_near(&self) {
        let Some(n) = &self.near else { return };
        let rows = self.near_rows(n);
        self.ui.show_nearby(&n.label, n.km, &rows, self.miles(), (n.lat, n.lon));
    }

    fn near_rows(&self, n: &Near) -> Vec<ui::NearRow> {
        let Some(d) = &self.data else { return vec![] };
        let t = now();
        let miles = d.home.miles;
        let mut rows = Vec::new();
        for e in d.events.iter().filter(|e| self.visible(e)) {
            let km = distance_km(n.lat, n.lon, e.lat, e.lon);
            if km <= n.km {
                rows.push(ui::NearRow {
                    attr: "data-id",
                    id: e.id.clone(),
                    mood: e.mood.clone(),
                    title: e.title.clone(),
                    sub: format!("{} · {}", e.kind.to_uppercase(), fmt::provenance(&e.source, e.fetched_at, t)),
                    km,
                });
            }
        }
        if !self.off.contains("planes") {
            for pl in d.planes.iter().filter(|p| self.plane_shown(p)) {
                let (la, lo) = self.plane_pos(pl, t);
                let km = distance_km(n.lat, n.lon, la, lo);
                if km <= n.km {
                    rows.push(ui::NearRow {
                        attr: "data-plane",
                        id: pl.id.clone(),
                        mood: "plane".into(),
                        title: if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() },
                        sub: format!("PLANE · {} · {} · {}", flight_level(pl.alt_m, miles), fmt::knots(pl.speed_ms), d.planes_source),
                        km,
                    });
                }
            }
        }
        if !self.off.contains("ships") {
            for sh in &d.ships {
                let (la, lo) = layers::ship_pos(sh, t);
                let km = distance_km(n.lat, n.lon, la, lo);
                if km <= n.km {
                    rows.push(ui::NearRow {
                        attr: "data-ship",
                        id: sh.id.clone(),
                        mood: "plane".into(),
                        title: ship_name(sh),
                        sub: format!("SHIP · {} · {:.1} KT · {}", sh.kind.to_uppercase(), sh.sog, sh.source),
                        km,
                    });
                }
            }
        }
        if !self.off.contains("sats") {
            for s in &d.sats {
                if let Some((la, lo)) = motion::along_track(&s.track, t) {
                    let km = distance_km(n.lat, n.lon, la, lo);
                    if km <= n.km {
                        rows.push(ui::NearRow {
                            attr: "data-sat",
                            id: s.id.to_string(),
                            mood: "neutral".into(),
                            title: s.name.clone(),
                            sub: format!("SATELLITE · {} UP · {}", fmt::dist(s.alt_km, miles), s.source),
                            km,
                        });
                    }
                }
            }
        }
        rows.sort_by(|a, b| a.km.total_cmp(&b.km));
        rows
    }

    fn close_near(&mut self) {
        if self.near.take().is_some() {
            self.hash_dirty = true;
        }
    }

    fn close_card(&mut self) {
        self.hash_dirty = true;
        self.selected = None;
        self.sel_sat = None;
        self.sel_plane = None;
        self.sel_ship = None;
        self.sel_misc = None;
        self.ui.hide_card();
    }

    fn set_mode(&mut self, m: usize) {
        self.mode = m.min(ui::MODES.len() - 1);
        self.ui.mode_chip.set_text_content(Some(ui::MODES[self.mode]));
        for (i, b) in self.ui.mode_btns.iter().enumerate() {
            ui::set_class(b, "on", i == self.mode);
        }
        ui::set_class(&self.ui.root, "mode-crt", self.mode == 3);
        ui::set_class(&self.ui.root, "mode-nvg", self.mode == 1);
        ui::set_class(&self.ui.root, "mode-thermal", self.mode == 2);
        ui::set_class(&self.ui.root, "mode-tactical", self.mode == 4);
        ui::set_class(&self.ui.root, "mode-noir", self.mode == 5);
        ui::set_class(&self.ui.root, "mode-anime", self.mode == 6);
        self.hash_dirty = true;
    }

    /// Turns the view so north is up again.
    fn north_up(&mut self) {
        let v = &self.view;
        let (la, lo, z, t) = (v.lat, v.lon, v.zoom, v.tilt);
        self.fly_full(la, lo, z, 0.0, t);
    }

    /// Leans the camera over for a 3D look, or back to straight down.
    fn toggle_tilt(&mut self) {
        let v = &self.view;
        let (la, lo, h) = (v.lat, v.lon, v.hdg);
        if v.tilt > 0.5 {
            let z = v.zoom;
            self.fly_full(la, lo, z, h, 0.0);
        } else {
            let z = v.zoom.max(3.4);
            self.fly_full(la, lo, z, h, 50.0_f64.min(view::max_tilt(z)));
        }
    }

    fn toggle_layer(&mut self, key: &str) {
        let on = if self.off.contains(key) {
            self.off.remove(key);
            true
        } else {
            self.off.insert(key.to_string());
            false
        };
        if let Some((_, row, _)) = self.ui.layer_rows.iter().find(|(k, _, _)| k == key) {
            ui::set_class(row, "on", on);
        }
        let list: Vec<&str> = self.off.iter().map(String::as_str).collect();
        storage_set("gd_layers_off", &list.join(","));
        storage_set("gd_radar_seen", "1");
        storage_set("gd_infra_seen", "1");
        storage_set("gd_hazmap_seen", "1");
        storage_set("gd_wildlife_seen", "1");
        storage_set("gd_avwx_seen", "1");
    }

    fn set_quiet(&mut self, q: bool) {
        self.quiet = q;
        if let Some(b) = self.ui.button("quiet") {
            ui::set_class(b, "on", q);
        }
        storage_set("gd_quiet", if q { "1" } else { "0" });
        let note = if q { "QUIET ON · ALERTS ONLY COUNT" } else { "QUIET OFF" };
        self.note(note);
    }

    fn set_muted(&mut self, m: bool) {
        self.muted = m;
        if let Some(b) = self.ui.button("mute") {
            b.set_text_content(Some(if m { "SOUND OFF" } else { "SOUND ON" }));
            ui::set_class(b, "on", !m);
        }
        storage_set("gd_muted", if m { "1" } else { "0" });
        if !m {
            // Browsers only allow sound after a click, which this is.
            if self.audio.is_none() {
                self.audio = web_sys::AudioContext::new().ok();
            }
            self.chirp(&[(784.0, 0.0), (1175.0, 0.08)], 0.04);
        }
    }

    /// The ACQUIRING line while the camera flies somewhere, then ON TARGET.
    fn show_acquire(&mut self, text: &str, k: f64, until: f64) {
        let el = &self.ui.acquire;
        if text != self.acquire_text {
            el.set_text_content(Some(text));
            ui::set_class(el, "done", text.starts_with("ON TARGET"));
            ui::set_class(el, "hidden", false);
            self.acquire_text = text.to_string();
        }
        el.style().set_property("--k", &format!("{:.3}", k.clamp(0.0, 1.0))).ok();
        self.acquire_until = until;
    }

    fn note(&mut self, text: &str) {
        let t = self.ui.note_toast(text);
        self.toasts.push((t, now() + 3500.0));
    }

    fn save_tuning(&self) {
        storage_set("gd_tuning", &self.gate.tuning.to_text());
    }

    fn push_toast(&mut self, id: &str) {
        let Some(e) = self.event(id).cloned() else { return };
        // A big new event: two falling tones; a heads-up: one.
        if e.level >= 3 {
            self.chirp(&[(740.0, 0.0), (494.0, 0.16)], 0.06);
        } else if e.level >= 2 {
            self.chirp(&[(660.0, 0.0)], 0.04);
        }
        let t = self.ui.toast(&e, now());
        self.toasts.push((t, now() + TOAST_MS));
        while self.toasts.len() > 4 {
            let (old, _) = self.toasts.remove(0);
            old.remove();
        }
    }

    fn update_more(&mut self) {
        if let Some(m) = self.more.take() {
            m.remove();
        }
        let n = self.gate.folded.len();
        if n > 0 {
            self.more = Some(self.ui.more_toast(n));
        }
    }

    fn reset(&mut self) {
        let (lat, lon) = self.data.as_ref().map(|d| (d.home.lat, d.home.lon)).unwrap_or((25.0, -40.0));
        self.close_card();
        self.untrack();
        self.close_near();
        ui::set_class(&self.ui.drawer, "hidden", true);
        self.set_mode(0);
        self.aim("WHOLE EARTH");
        self.fly_full(lat, lon, 1.0, 0.0, 0.0);
        self.spin = true;
        if let Some(b) = self.ui.button("spin") {
            ui::set_class(b, "on", true);
        }
    }

    fn share(&mut self) {
        self.write_hash();
        let url = window().location().href().unwrap_or_default();
        let nav = window().navigator();
        let copied = js_sys::Reflect::get(&nav, &"clipboard".into())
            .ok()
            .filter(|c| !c.is_undefined())
            .and_then(|cb| {
                let f: js_sys::Function = js_sys::Reflect::get(&cb, &"writeText".into()).ok()?.dyn_into().ok()?;
                f.call1(&cb, &url.clone().into()).ok()
            })
            .is_some();
        self.note(if copied { "LINK COPIED" } else { "COPY THE ADDRESS BAR TO SHARE THIS VIEW" });
    }

    fn write_hash(&mut self) {
        let v = &self.view;
        let mut h = view_hash(v.lat, v.lon, v.zoom, self.mode, v.hdg, v.tilt);
        if let Some(t) = &self.target {
            h.push_str(&format!("&track={}", t.key()));
        }
        let open = if let Some(id) = &self.sel_plane {
            Some(Target::Plane(id.clone()))
        } else if let Some(id) = &self.sel_ship {
            Some(Target::Ship(id.clone()))
        } else if let Some(id) = self.sel_sat {
            Some(Target::Sat(id))
        } else {
            self.selected.clone().map(Target::Event)
        };
        if let Some(t) = open {
            h.push_str(&format!("&inspect={}", t.key()));
        } else if let Some(k) = self.sel_misc.as_deref().filter(|k| is_cam_key(k)) {
            h.push_str(&format!("&inspect={k}"));
        }
        if let Some(n) = &self.near {
            h.push_str(&near_hash(n.km, (n.lat, n.lon), self.data.as_ref().map(|d| (d.home.lat, d.home.lon))));
        }
        if let Ok(hist) = window().history() {
            hist.replace_state_with_url(&JsValue::NULL, "", Some(&h)).ok();
        }
        self.hash_dirty = false;
        self.last_hash = now();
    }

    /// Events to draw now: during a replay, only what had shown up by the replay clock.
    fn shown_events(&self, t: f64) -> Vec<&Event> {
        if let Some(r) = &self.replay {
            let at = r.clock(t);
            return r.events.iter().filter(|(seen, e)| *seen <= at && self.visible(e)).map(|(_, e)| e).collect();
        }
        match &self.data {
            Some(d) => d.events.iter().filter(|e| self.visible(e)).collect(),
            None => vec![],
        }
    }

    /// Asks for the newest radar picture, once, while its layer is on (it is a big
    /// picture on the GPU), and lets go of it when the layer goes off or no picture is current.
    fn tend_radar(&mut self) {
        let want = self.data.as_ref().map(|d| d.radar as i64).filter(|t| *t > 0 && !self.off.contains("radar"));
        let Some(g) = self.earth.as_mut() else { return };
        match want {
            None => {
                g.clear_radar();
                self.radar_asked = 0;
            }
            Some(t) if t != self.radar_asked => {
                self.radar_asked = t;
                load_radar(t);
            }
            _ => {}
        }
    }

    /// Reads the cables, data centers and dams once each: when their layer is on, or when a
    /// shared link opens one of their cards.
    fn tend_infra(&mut self) {
        let (off, link) = (&self.off, self.pending_inspect.as_deref().and_then(infra::layer_of));
        for key in self.infra.wanted(|k| !off.contains(k) || link == Some(k), now()) {
            load_infra(key);
        }
        if (!self.off.contains("cables") || link == Some("cables")) && self.infra.wants_more(now()) {
            load_more_cables();
        }
    }

    /// Opens the card a shared link asked for, once both its list and the globe's data are here.
    fn open_infra_link(&mut self) {
        let here = |k: &mut String| self.data.is_some() && self.infra.ready(k);
        if let Some(k) = self.pending_inspect.take_if(here) {
            self.select_misc(&k);
        }
    }

    /// The cloud slider and its label.
    fn update_timebar(&self, d: &GlobeData) {
        let u = &self.ui;
        let show = !d.clouds.is_empty() && !self.off.contains("clouds") && self.earth.is_some();
        ui::set_class(&u.timebar, "hidden", !show);
        if !show {
            return;
        }
        let n = d.clouds.len();
        u.time_range.set_max(&(n - 1).to_string());
        let i = self.cloud_at.and_then(|k| d.clouds.iter().position(|t| *t as i64 == k)).unwrap_or(n - 1);
        u.time_range.set_value(&i.to_string());
        let t = d.clouds[i];
        let tag = if d.recorded_at > 0.0 { "RECORDED · " } else { "" };
        u.time_label.set_text_content(Some(&format!(
            "{tag}CLOUDS {} UTC · {} · NASA GIBS",
            fmt::utc_clock(t).get(..5).unwrap_or(""),
            fmt::ago(now(), t).to_uppercase()
        )));
        if let Some(b) = u.button("cloud-play") {
            b.set_text_content(Some(if self.cloud_play { "❚❚" } else { "▶" }));
        }
    }

    fn set_cloud_index(&mut self, i: usize) {
        let Some(d) = self.data.clone() else { return };
        if let Some(t) = d.clouds.get(i) {
            self.cloud_at = Some(*t as i64);
            self.cloud_follow_latest = i + 1 == d.clouds.len();
            self.update_timebar(&d);
        }
    }

    fn open_dossiers(&mut self) {
        self.dossier_ring = None;
        if let Some(d) = &self.data {
            self.ui.show_dossiers(&d.dossiers);
        }
    }

    fn open_dossier(&mut self, i: usize) {
        let Some(dos) = self.data.as_ref().and_then(|d| d.dossiers.get(i)).cloned() else { return };
        self.ui.show_dossier(&dos, now(), self.miles());
        self.dossier_ring = Some((dos.lat, dos.lon, dos.km));
        let z = (self.view.zoom).max(3.0);
        self.fly_to(dos.lat, dos.lon, z);
    }

    /// Opens a "kind:ID" item from a dossier.
    fn open_key(&mut self, key: &str) {
        let Some((kind, id)) = key.split_once(':') else { return };
        match kind {
            "event" => self.select(id, true),
            "plane" => self.select_plane(id, true),
            "ship" => self.select_ship(id, true),
            "radio" | "poi" | "vehicle" | "cam" | "bike" | "wild" => {
                self.select_misc(key);
                let cam = self.cams.cams.iter().find(|c| kind == "cam" && c.0 == id).map(|c| (c.2, c.3));
                let at = cam.or_else(|| {
                    self.data.as_ref().and_then(|d| match kind {
                        "radio" => d.radios.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
                        "poi" => d.pois.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
                        "bike" => d.bikes.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
                        "wild" => d.sightings.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
                        _ => d.vehicles.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
                    })
                });
                if let Some((la, lo)) = at {
                    let z = self.view.zoom.max(if kind == "cam" { 14.0 } else { 5.0 });
                    self.fly_to(la, lo, z);
                }
            }
            _ => {}
        }
    }

    /// Plays what showed up, in order, over about 40 seconds.
    fn start_replay(&mut self) {
        if self.away.is_empty() {
            self.note("NOTHING TO REPLAY YET");
            return;
        }
        let mut events: Vec<(f64, Event)> = self.away.iter().map(|s| (s.first_seen, s.event.clone())).collect();
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        let from = events.first().map(|e| e.0).unwrap_or(0.0) - 60_000.0;
        let to = events.last().map(|e| e.0).unwrap_or(0.0) + 60_000.0;
        self.close_card();
        self.untrack();
        self.replay = Some(Replay { events, from, to, t0: now(), dur: 40_000.0 });
        ui::set_class(&self.ui.replay_chip, "hidden", false);
        let z = self.view.zoom.min(1.4);
        let (la, lo) = (self.view.lat, self.view.lon);
        self.fly_to(la, lo, z);
    }

    fn stop_replay(&mut self) {
        self.replay = None;
        ui::set_class(&self.ui.replay_chip, "hidden", true);
        if self.file_mode {
            self.note("STILL SHOWING THE FILE · RELOAD THE PAGE FOR LIVE DATA");
        }
    }

    /// Sets the page's clock to `at`, and moves every time already noted by the same step, so
    /// a flight, a note or a scene under way neither jumps nor hangs.
    fn set_clock(&mut self, at: f64) {
        let step = at - now();
        CLOCK_SHIFT.with(|s| s.set(s.get() + step));
        for t in [
            &mut self.last_input,
            &mut self.last_hash,
            &mut self.last_trail,
            &mut self.got_at,
            &mut self.cam_pic_at,
            &mut self.acquire_until,
            &mut self.cloud_step_at,
            &mut self.last_3d,
            &mut self.last_hud,
            &mut self.snap.1,
            &mut self.hover_snap.1,
        ] {
            *t += step;
        }
        if let Some(f) = &mut self.fly {
            f.t0 += step;
        }
        if let Some((_, next)) = &mut self.talk.playing {
            *next += step;
        }
        for (_, until) in &mut self.toasts {
            *until += step;
        }
    }

    /// Opens a saved .globe file: the page stops asking the server and shows the file.
    fn open_file(&mut self, text: &str) {
        let f: GlobeFile = match serde_json::from_str(text) {
            Ok(f) => f,
            Err(_) => {
                self.note("THAT FILE ISN'T A .GLOBE FILE THIS PAGE CAN READ");
                return;
            }
        };
        if f.format != globe_core::replay::FORMAT {
            self.note("THAT FILE ISN'T A .GLOBE FILE");
            return;
        }
        if made_up(text) {
            self.note("THAT FILE WAS SAVED IN THE OLD DEMO MODE AND HOLDS MADE-UP DATA, SO IT ISN'T OPENED");
            return;
        }
        self.file_mode = true;
        let mut data = f.data;
        // Planes, satellites and ages are worked out from the clock: it goes back to when the file
        // was saved, or its planes would all sit 20 minutes on and its satellites be gone.
        if f.exported_at > 0.0 {
            let at = if data.recorded_at > 0.0 { data.recorded_at } else { f.exported_at };
            data.recorded_at = at;
            self.set_clock(at);
        }
        // Files carry no home (older ones do): distances are from this page's own.
        if data.home.is_unset() {
            let miles = data.home.miles;
            let usual = || globe_core::model::Home { name: "New York, NY".into(), lat: 40.7128, lon: -74.006, miles };
            data.home = self.data.as_ref().map(|d| d.home.clone()).unwrap_or_else(usual);
            setup::apply_home(&mut data);
        }
        self.data = None;
        self.trails = track::Trails::default();
        self.glides = track::Glides::default();
        self.cloud_follow_latest = false;
        self.cloud_at = None;
        self.replay = None;
        self.away = f.history.events.clone();
        self.away_since = f.history.span().map(|s| s.0).unwrap_or(0.0);
        self.apply(data);
        self.ui.live_chip.set_text_content(Some(&format!("REPLAY FILE · SAVED {} · NOT LIVE", fmt::utc_stamp(f.exported_at))));
        ui::set_class(&self.ui.live_chip, "warn", true);
        self.ui.show_away(&self.away, self.away_since, f.exported_at, true);
        self.start_replay();
    }

    fn apply(&mut self, d: GlobeData) {
        let t = now();
        let near = if (d.city3d || self.cam == Some("station")) && self.ground.is_some() { view::MAX_ZOOM } else { view::THREE_D };
        self.view.limit_zoom(near);
        self.prep_planes(&d, t);
        self.gnss = globe_core::gnss::cells(&d.planes);
        route::set_on(d.directions);
        // Counts per layer.
        for (key, _, count) in &self.ui.layer_rows {
            if key == "radar" {
                // The time of the picture instead of a count.
                let at = if d.radar > 0.0 { format!("{}Z", fmt::utc_clock(d.radar).get(..5).unwrap_or("")) } else { "0".into() };
                count.set_text_content(Some(&at));
                continue;
            }
            let n = match key.as_str() {
                "sats" => d.sats.len(),
                "planes" => d.planes.len(),
                "ships" => d.ships.len(),
                "gnss" => self.gnss.iter().filter(|c| c.level() != globe_core::gnss::Level::Fine).count(),
                "lightning" => d.strikes.len(),
                "clouds" => d.clouds.len(),
                "cones" => d.cones.len(),
                "transit" => d.vehicles.len(),
                "places" => d.pois.len(),
                "radio" => d.radios.len(),
                "bikes" => d.bikes.len(),
                "wildlife" => d.sightings.len(),
                "airspace" => d.airspace.len(),
                "metar" | "avhaz" => avwx::count(key).unwrap_or(usize::MAX),
                "cams" => self.cams.cams.len(),
                "cables" | "datacenters" | "dams" => self.infra.count(key).unwrap_or(usize::MAX),
                k if hazmap::KEYS.contains(&k) => self.hazmap.count(k).unwrap_or(usize::MAX),
                "borders" | "labels" | "grid" | "boxes" | "wind" => usize::MAX,
                k => d.events.iter().filter(|e| e.kind == k).count(),
            };
            count.set_text_content(Some(&if n == usize::MAX { String::new() } else { n.to_string() }));
        }
        self.count_planes(&d.planes);
        self.ui.set_sources(&d.sources, t);
        self.ui.set_side(&d.side, t);
        let (chip, warn) = live_words(&d);
        self.ui.live_chip.set_text_content(Some(&chip));
        ui::set_class(&self.ui.live_chip, "warn", warn);
        self.draw_spark(&d.events, t);
        // Earth pictures, once each.
        for name in &d.textures {
            if self.earth.is_some() && self.tex_started.insert(name.clone()) {
                load_texture(name);
            }
        }
        // Cloud pictures, once each; the newest shows unless you've picked another.
        if self.earth.is_some() && !self.file_mode {
            for t in &d.clouds {
                let k = *t as i64;
                if self.clouds_started.insert(k) {
                    load_cloud(k);
                }
            }
        }
        if self.cloud_follow_latest {
            self.cloud_at = d.clouds.last().map(|t| *t as i64);
        }
        self.update_timebar(&d);
        if !self.primed {
            self.primed = true;
            if !self.quiet {
                for id in d.alerts.iter().take(globe_core::alerts::OPENING_MAX) {
                    if let Some(e) = d.events.iter().find(|e| &e.id == id).cloned() {
                        let el = self.ui.toast(&e, t);
                        self.toasts.push((el, t + TOAST_MS));
                    }
                }
            }
            self.gate.prime(&d.events, t);
            // "Since you last looked."
            let last: f64 = storage_get("gd_last_seen").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            if !self.file_mode {
                self.away_since = last;
            }
            if last > 0.0 {
                let mut new: Vec<&Event> = d.events.iter().filter(|e| new_since(e, last, t)).collect();
                new.sort_by_key(|e| std::cmp::Reverse(e.level));
                self.since = new.iter().map(|e| e.id.clone()).collect();
                if !self.since.is_empty() {
                    self.ui.since_chip.set_text_content(Some(&format!("SINCE YOU LAST LOOKED · {} NEW", self.since.len())));
                    ui::set_class(&self.ui.since_chip, "hidden", false);
                }
            }
            // An opened file's clock is in the past: it says nothing about when you last looked.
            if !self.file_mode {
                storage_set("gd_last_seen", &t.to_string());
            }
            if read_hash().is_none() {
                self.view.set(d.home.lat, d.home.lon - 30.0, self.view.zoom);
            }
            self.data = Some(d);
        } else {
            let pop = self.gate.offer(&d.events, t, self.quiet);
            self.data = Some(d);
            if let Some(id) = pop {
                self.push_toast(&id);
            }
            self.update_more();
            // An opened file's clock is in the past: it says nothing about when you last looked.
            if !self.file_mode {
                storage_set("gd_last_seen", &t.to_string());
            }
        }
        // A tracked target from a shared link, once its data is here.
        if let Some(key) = self.pending_track.take() {
            if let Some(tg) = Target::parse(&key) {
                self.target = Some(tg);
                self.follow = true;
                if self.target_pos(t).is_none() {
                    self.target = None;
                    self.note("THE TRACKED ITEM IN THIS LINK IS NOT IN THE DATA NOW");
                }
            }
        }
        // A shared link that opens a bike station's card waits until the stations are here.
        let bike = |k: &mut String| k.strip_prefix("bike:").is_some_and(|id| self.data.iter().any(|d| d.bikes.iter().any(|b| b.id == id)));
        if let Some(k) = self.pending_inspect.take_if(bike) {
            self.select_misc(&k);
        }
        self.open_infra_link();
        self.open_hazmap_link();
        let cam_link = self.pending_inspect.as_deref().is_some_and(is_cam_key);
        if let Some(tg) = if cam_link { None } else { self.pending_inspect.take().and_then(|k| Target::parse(&k)) } {
            match tg {
                Target::Plane(id) => self.select_plane(&id, false),
                Target::Sat(id) => self.select_sat(id),
                Target::Event(id) => self.select(&id, false),
                Target::Ship(id) => self.select_ship(&id, false),
            }
        }
        if let Some(km) = self.pending_near.take() {
            let at = self.pending_near_at.take();
            let (lat, lon) = at.or_else(|| self.target_pos(t)).unwrap_or((self.view.lat, self.view.lon));
            let label = match at {
                Some((la, lo)) => globe_core::geo::format_lat_lon(la, lo),
                None if self.target.is_some() => self.target_name(),
                None => "View centre".into(),
            };
            self.open_near(lat, lon, &label, km);
        }
        // Something tracked that has dropped out of the data stops being tracked.
        if self.target.is_some() && self.target_pos(t).is_none() {
            let name = self.target_name();
            self.untrack();
            self.note(&format!("LOST {} · NO LONGER IN THE FEED", name.to_uppercase()));
        }
        // Keep an open card and list current.
        self.refresh_card();
        if self.near.is_some() && !self.ui.drawer.class_list().contains("hidden") {
            self.show_near();
        }
    }

    /// Before new plane reports replace the old: start each plane's glide from where it is drawn,
    /// and add the reports to the trails.
    fn prep_planes(&mut self, new: &GlobeData, t: f64) {
        if self.data.is_some() {
            let from: HashMap<String, (f64, f64)> = self
                .data
                .as_ref()
                .map(|old| old.planes.iter().map(|pl| (pl.id.clone(), self.plane_pos(pl, t))).collect())
                .unwrap_or_default();
            for pl in &new.planes {
                if let Some(f) = from.get(&pl.id) {
                    let to = motion::dead_reckon(pl.lat, pl.lon, pl.hdg, pl.speed_ms, (t - new.planes_at) / 1000.0);
                    self.glides.start(&pl.id, *f, to, t);
                }
            }
        }
        let tracked = match &self.target {
            Some(Target::Plane(id)) => Some(id.clone()),
            _ => None,
        };
        for pl in &new.planes {
            if tracked.as_deref() != Some(pl.id.as_str()) {
                self.trails.push(&pl.id, new.planes_at, pl.lat, pl.lon);
            }
        }
        self.trails.prune(t, tracked.as_deref());
        self.glides.prune(t);
    }

    fn draw_spark(&self, events: &[Event], t: f64) {
        let c = &self.ui.spark;
        let (w, h) = (220.0, 36.0);
        c.set_width((w * self.dpr) as u32);
        c.set_height((h * self.dpr) as u32);
        let Some(ctx) = c.get_context("2d").ok().flatten().and_then(|x| x.dyn_into::<CanvasRenderingContext2d>().ok()) else { return };
        ctx.scale(self.dpr, self.dpr).ok();
        let mut buckets = [0u32; 24];
        for e in events.iter().filter(|e| e.kind != "weather") {
            let age_h = (t - e.t) / 3_600_000.0;
            if (0.0..24.0).contains(&age_h) {
                buckets[23 - age_h as usize] += 1;
            }
        }
        let max = (*buckets.iter().max().unwrap_or(&1)).max(1) as f64;
        let bw = w / 24.0;
        for (i, n) in buckets.iter().enumerate() {
            let bh = (*n as f64 / max) * (h - 4.0);
            ctx.set_fill_style_str(if i == 23 { "#36dcff" } else { "rgba(54,220,255,0.45)" });
            ctx.fill_rect(i as f64 * bw + 1.0, h - bh, bw - 2.0, bh.max(1.0));
        }
    }

    fn resize(&mut self) {
        let w = window().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1200.0);
        let h = window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0);
        let dpr = window().device_pixel_ratio().clamp(1.0, 2.0);
        if (w - self.view.w).abs() > 0.5 || (h - self.view.h).abs() > 0.5 || (dpr - self.dpr).abs() > 0.01 || self.canvas.width() == 0 {
            self.dpr = dpr;
            self.view.resize(w, h);
            self.canvas.set_width((w * dpr) as u32);
            self.canvas.set_height((h * dpr) as u32);
        }
        // The globe's GL picture is drawn smaller (and stretched) while frames run slow.
        let (gw, gh) = ((w * dpr * self.gl_scale) as u32, (h * dpr * self.gl_scale) as u32);
        if self.gl_canvas.width() != gw || self.gl_canvas.height() != gh {
            self.gl_canvas.set_width(gw);
            self.gl_canvas.set_height(gh);
        }
    }

    fn frame(&mut self, t: f64) {
        prof::begin();
        let dt = if self.last_frame > 0.0 { t - self.last_frame } else { 16.0 };
        self.last_frame = t;
        self.frame_ms = self.frame_ms * 0.9 + dt * 0.1;
        // Slow frames (a software renderer, a weak computer): drop the glows until frames are
        // quick again. Wide apart, so it doesn't flip back and forth.
        if self.frame_ms > 70.0 {
            self.lean = true;
        } else if self.frame_ms < 22.0 {
            self.lean = false;
        }
        self.gl_scale = if self.lean { 0.6 } else { 1.0 };
        self.resize();
        let clock = now();
        self.refresh_cam_picture(clock);

        // Camera: a flight in progress, following a target, or a slow spin when idle.
        let tpos = if self.follow { self.target_pos(clock) } else { None };
        if let Some(f) = &mut self.fly {
            if let Some((la, lo)) = tpos {
                // Land on the target where it is now, not where it was when the flight began.
                let mut lo = lo;
                if lo - f.from[1] > 180.0 {
                    lo -= 360.0;
                } else if f.from[1] - lo > 180.0 {
                    lo += 360.0;
                }
                f.to[0] = la;
                f.to[1] = lo;
            }
            let k = ((clock - f.t0) / f.dur).clamp(0.0, 1.0);
            let e = ease(k);
            let lerp = |i: usize| f.from[i] + (f.to[i] - f.from[i]) * e;
            let zoom = (f.from[2].ln() + (f.to[2].ln() - f.from[2].ln()) * e - f.hop * (std::f64::consts::PI * e).sin()).exp();
            let (la, lo, h, ti) = (lerp(0), lerp(1), lerp(3), lerp(4));
            let done = k >= 1.0;
            let label = f.label.clone();
            self.view.set(la, lo, zoom);
            self.view.orient(h, ti);
            if !label.is_empty() {
                if done {
                    self.show_acquire(&format!("ON TARGET ▸ {label}"), 1.0, clock + 1300.0);
                } else {
                    self.show_acquire(&format!("ACQUIRING ▸ {label}"), k, clock + 600.0);
                }
            }
            if done {
                self.fly = None;
            }
        } else if let (Some((la, lo)), None) = (tpos, self.drag) {
            if self.cam == Some("station") {
                // The camera keeps its own angle so you can look around the station.
                if let Some(Target::Sat(id)) = self.target.clone() {
                    if let Some(s) = self.data.as_ref().and_then(|d| d.sats.iter().find(|s| s.id == id)) {
                        self.view.alt = s.alt_km * 1000.0;
                    }
                }
            } else if self.cam.is_some() {
                if let Some(Target::Plane(id)) = self.target.clone() {
                    if let Some(pl) = self.plane(&id).cloned() {
                        self.view.alt = pl.alt_m.max(0.0);
                        let ti = self.view.tilt;
                        self.view.orient(pl.hdg, ti);
                    }
                }
            }
            let z = self.view.zoom;
            self.view.set(la, lo, z);
        } else if self.spin && self.drag.is_none() && self.target.is_none() && clock - self.last_input > 8000.0 {
            let (lat, lon, z) = (self.view.lat, self.view.lon + dt / 1000.0 * 1.2, self.view.zoom);
            self.view.set(lat, wrap_lon(lon), z);
        }
        // North lock and the slow orbit (God's Eye View's Shift+N and O).
        gev::steer(self, dt);
        if self.hash_dirty && clock - self.last_hash > 600.0 && self.fly.is_none() && self.drag.is_none() {
            self.write_hash();
        }
        // The tracked plane leaves a fine-grained trail.
        if clock - self.last_trail > 1000.0 {
            self.last_trail = clock;
            if let Some(Target::Plane(id)) = self.target.clone() {
                if let Some((la, lo)) = self.target_pos(clock) {
                    self.trails.push(&id, clock, la, lo);
                }
            }
        }

        // Cloud loop: a new picture every 0.6 s while playing.
        if self.cloud_play && clock - self.cloud_step_at > 600.0 {
            self.cloud_step_at = clock;
            if let Some(d) = self.data.clone() {
                let n = d.clouds.len();
                if n > 0 {
                    let i = self.cloud_at.and_then(|k| d.clouds.iter().position(|t| *t as i64 == k)).map(|i| (i + 1) % n).unwrap_or(0);
                    self.cloud_at = Some(d.clouds[i] as i64);
                    self.cloud_follow_latest = false;
                    self.update_timebar(&d);
                }
            }
        }
        if let Some(r) = &self.replay {
            let at = r.clock(clock);
            let done = clock - r.t0 > r.dur;
            self.ui.replay_chip.set_text_content(Some(&format!(
                "{} · {} UTC · {}",
                if done { "REPLAY DONE" } else { "▶ REPLAY" },
                fmt::utc_clock(at).get(..5).unwrap_or(""),
                if done { "BACK TO NOW" } else { "STOP" }
            )));
        }
        prof::mark("move");
        let show_clouds = !self.off.contains("clouds");
        let cloud_at = self.cloud_at;
        if let Some(g) = &mut self.earth {
            g.cloud = if show_clouds { cloud_at } else { None };
        }
        self.tend_radar();
        self.tend_infra();
        avwx::tend(&self.off);
        self.tend_hazmap();
        if !self.off.contains("wind") {
            if let Some(w) = self.data.as_ref().and_then(|d| d.wind.clone()) {
                self.wind.step(&w, dt / 1000.0);
            }
        }

        let (slat, slon) = subsolar_point(clock);
        let sun = to_vec(slat, slon);
        // Device pixels of the GL picture per page pixel.
        let gdpr = self.dpr * self.gl_scale;
        let three_d = self.view.is_3d() && self.ground.is_some() && self.data.as_ref().is_some_and(|d| d.city3d);
        route::tend_credit(&self.attrib, &self.trip, three_d);
        self.follow_ground(three_d, dt);
        let objs = if three_d { self.model_objects(clock) } else { vec![] };
        if three_d {
            if let (Some(gr), Some(c)) = (self.ground.as_mut(), self.view.c3.as_ref()) {
                let mut c = c.clone();
                c.resize(self.view.w * gdpr, self.view.h * gdpr);
                let (day, night) = self.earth.as_ref().map(|g| (g.day_texture(), g.night_texture())).unwrap_or((None, None));
                gr.draw(&c, self.gl_canvas.width(), self.gl_canvas.height(), sun, day, night, self.mode as i32, clock / 1000.0, &objs);
            }
        } else if let Some(g) = &self.earth {
            let v = &self.view;
            g.draw(
                self.gl_canvas.width(),
                self.gl_canvas.height(),
                v.gx * gdpr,
                v.gy * gdpr,
                v.r() * gdpr,
                &v.m,
                sun,
                self.mode as i32,
                clock / 1000.0,
            );
        }
        prof::mark("gl");
        // Back on the globe for a while: let go of the close-up's tiles and buildings
        // (300 MB or more on the GPU). Coming back down loads them again, from the
        // program's disk copy.
        if three_d {
            self.last_3d = now();
        } else if now() - self.last_3d > RELEASE_3D_MS {
            if let Some(gr) = self.ground.as_mut() {
                gr.release();
            }
        }
        // Open city model credit, shown while their buildings are on screen.
        let extra = self.ground.as_ref().filter(|_| three_d).and_then(|g| g.map_credit()).unwrap_or_default();
        if extra != self.attrib_extra {
            let text = if extra.is_empty() { ATTRIB.to_string() } else { format!("{ATTRIB} · {extra}") };
            if let Some(words) = self.attrib.first_element_child() {
                words.set_text_content(Some(&text));
            }
            self.attrib_extra = extra;
        }
        // The loading line for the close-up; set only when it changes.
        let line = match self.ground.as_ref().filter(|_| three_d).map(|g| g.progress()) {
            Some(p) => load3d_line(p),
            None => String::new(),
        };
        if line != self.load3d_text {
            self.load3d.set_text_content(Some(&line));
            self.load3d.class_list().toggle_with_force("hidden", line.is_empty()).ok();
            self.load3d_text = line;
        }
        let (words, press) = self.ground.as_ref().filter(|_| three_d).and_then(|g| g.big_button()).unwrap_or_default();
        if words != self.big3d_text {
            self.big3d.set_text_content(Some(words));
            self.big3d.toggle_attribute_with_force("disabled", !press).ok();
            self.big3d.class_list().toggle_with_force("hidden", words.is_empty()).ok();
            self.big3d_text = words;
        }

        let rets = self.update_reticles(clock);
        prof::mark("reticles");
        // Tag and reticle labels keep off the panels, card, bars and alerts.
        let p = render::Painter {
            ctx: &self.ctx,
            view: &self.view,
            t: clock,
            tags: std::cell::RefCell::new(label_keepout(&self.hud_boxes)),
            calm: self.calm_motion || self.fx_low,
            names: std::cell::RefCell::new(Vec::new()),
            lean: self.lean || self.fx_low,
        };
        p.clear(self.dpr);
        let has_photo = self.earth.as_ref().is_some_and(|g| g.has_day());
        if self.earth.is_none() {
            self.ctx.set_fill_style_str(theme::pick("#06121a", "#a7bfd3"));
            self.ctx.begin_path();
            self.ctx.arc(self.view.gx, self.view.gy, self.view.r(), 0.0, std::f64::consts::TAU).ok();
            self.ctx.fill();
        }
        // Dots stand in for the photo; up close they only add noise, and borders take over.
        if !has_photo && self.view.zoom < 3.5 {
            p.land_dots(&self.land);
        }
        if !self.off.contains("grid") && !three_d {
            p.graticule();
        }
        if !self.off.contains("borders") {
            p.lines(&self.borders, theme::pick("rgba(54,220,255,0.38)", "rgba(55,65,78,0.5)"), 0.8);
            if self.view.zoom >= 2.6 {
                p.lines(&self.state_lines, theme::pick("rgba(54,220,255,0.18)", "rgba(55,65,78,0.22)"), 0.6);
            }
        }
        prof::mark("borders");
        let draw_tags = p.draw_tags(&self.draw, self.miles());
        if !self.off.contains("labels") {
            let mut taken = self.hud_boxes.clone();
            taken.extend(draw::keepout(&draw_tags));
            if let Some(d) = &self.data {
                for e in d.events.iter().filter(|e| self.visible(e)) {
                    let (x, y, z) = self.view.project(to_vec(e.lat, e.lon));
                    if z > 0.0 {
                        taken.push([x - 8.0, y - 8.0, x + 8.0, y + 8.0]);
                    }
                }
                let (x, y, z) = self.view.project(to_vec(d.home.lat, d.home.lon));
                if z > 0.0 {
                    taken.push([x - 9.0, y - 9.0, x + 44.0, y + 9.0]);
                }
            }
            let l = labels::plan(&self.view, &self.countries, &self.states, &self.cities, &taken, 220);
            p.labels(&l);
        }
        prof::mark("labels");
        if !self.talk.notes.is_empty() {
            let notes: Vec<(f64, f64, &str)> = self.talk.notes.iter().map(|n| (n.lat, n.lon, n.text.as_str())).collect();
            p.notes(&notes);
        }
        p.drawings(&self.draw, &draw_tags);
        if let Some(n) = &self.talk.place_pin {
            p.notes(&[(n.lat, n.lon, n.text.as_str())]);
        }
        if let Some(n) = &self.near {
            let ring = motion::ring(n.lat, n.lon, n.km, 96);
            p.ring(&ring, &format!("NEARBY · {}", fmt::dist(n.km, self.miles())));
        }
        let boxes = !self.off.contains("boxes");
        let miles = self.miles();
        if let Some(d) = &self.data {
            // Phase 3 layers, under the planes and pins.
            p.hazmap(&self.hazmap, &self.off, self.sel_misc.as_deref());
            if !self.off.contains("gnss") {
                p.gnss(&self.gnss);
            }
            if !self.off.contains("airspace") {
                p.airspace(&d.airspace);
            }
            if !self.off.contains("hazard") {
                p.perimeters(&d.perimeters);
            }
            if !self.off.contains("cones") {
                p.cones(&d.cones);
            }
            avwx::draw(&p, &self.off, self.sel_misc.as_deref());
            let infra_mark = |kind: &str| self.sel_misc.as_deref().and_then(|k| k.strip_prefix(kind));
            if !self.off.contains("cables") {
                p.cables(&self.infra.cables, infra_mark("cable:"));
            }
            if !self.off.contains("datacenters") {
                p.data_centers(&self.infra.centers, infra_mark("dc:"));
            }
            if !self.off.contains("dams") {
                p.dams(&self.infra.dams, infra_mark("dam:"));
            }
            if !self.off.contains("wind") {
                if let Some(w) = &d.wind {
                    self.wind.draw(&p, w);
                }
            }
            if !self.off.contains("lightning") {
                p.strikes(&d.strikes);
            }
            if !self.off.contains("radio") {
                p.radios(&d.radios);
            }
            if !self.off.contains("cams") {
                let mark = self.sel_misc.as_deref().and_then(|k| k.strip_prefix("cam:"));
                p.cameras(self.cams.cams.iter().map(|c| (c.2, c.3, mark == Some(c.0.as_str()))));
            }
            if !self.off.contains("bikes") {
                p.bikes(&d.bikes, self.sel_misc.as_deref().and_then(|k| k.strip_prefix("bike:")));
            }
            if !self.off.contains("wildlife") {
                p.sightings(&d.sightings, self.sel_misc.as_deref().and_then(|k| k.strip_prefix("wild:")));
            }
            if !self.off.contains("places") {
                p.pois(&d.pois);
            }
            prof::mark("layers");
            if !self.off.contains("transit") {
                let mark = self.sel_misc.as_deref().and_then(|k| k.strip_prefix("vehicle:"));
                p.vehicles(&d.vehicles, mark);
            }
            prof::mark("transit");
            if !self.off.contains("ships") {
                let tracked_ship = match &self.target {
                    Some(Target::Ship(id)) => Some(id.as_str()),
                    _ => None,
                };
                let pts: Vec<(f64, f64, f64, &str, bool)> = d
                    .ships
                    .iter()
                    .map(|sh| {
                        let (la, lo) = layers::ship_pos(sh, clock);
                        let mark = Some(sh.id.as_str()) == tracked_ship || self.sel_ship.as_deref() == Some(sh.id.as_str());
                        (la, lo, sh.cog, sh.kind.as_str(), mark)
                    })
                    .collect();
                // Shaded hulls up close, simple shapes further out.
                if !gev::ships(&p, &pts, self.fx_low) {
                    p.ships(&pts);
                }
            }
            prof::mark("ships");
            if let Some((la, lo, km)) = self.dossier_ring {
                if !self.ui.drawer.class_list().contains("hidden") {
                    p.dossier_ring(la, lo, km);
                }
            }
            if let Some(pts) = &self.measure {
                p.measure(pts);
            }
            p.route(&self.trip, route::covered(&self.ui.drawer), miles);
            let tracked_plane = match &self.target {
                Some(Target::Plane(id)) => Some(id.as_str()),
                _ => None,
            };
            let mut plane_pts: Vec<(f64, f64, f64, &Plane)> = Vec::new();
            if !self.off.contains("planes") && !d.planes.is_empty() {
                plane_pts = d
                    .planes
                    .iter()
                    .filter(|pl| self.plane_shown(pl))
                    .map(|pl| {
                        let (la, lo) = self.plane_pos(pl, clock);
                        (la, lo, pl.hdg, pl)
                    })
                    .collect();
                // Trails for the tracked and the selected plane.
                for id in [tracked_plane, self.sel_plane.as_deref()].into_iter().flatten() {
                    if let Some(&(la, lo, _, _)) = plane_pts.iter().find(|p| p.3.id == id) {
                        let mut pts: Vec<(f64, f64)> = self.trails.get(id).iter().map(|p| (p.1, p.2)).collect();
                        pts.push((la, lo));
                        p.trail(&pts, "255,200,120", 2.0);
                    }
                }
                if let Some(&(la, lo, _, pl)) = self.sel_plane.as_deref().and_then(|id| plane_pts.iter().find(|p| p.3.id == id)) {
                    flightroute::draw(&p, pl, la, lo);
                }
                let marks: Vec<(f64, f64, f64, bool, f64)> = plane_pts
                    .iter()
                    .map(|&(la, lo, h, pl)| {
                        (la, lo, h, Some(pl.id.as_str()) == tracked_plane || self.sel_plane.as_deref() == Some(pl.id.as_str()), pl.alt_m)
                    })
                    .collect();
                // Shaded top-down shapes by type up close (God's Eye View's view sheets), arrows further out.
                let marked = |id: &str| Some(id) == tracked_plane || self.sel_plane.as_deref() == Some(id);
                if !gev::planes(&p, &plane_pts, &marked, self.fx_low) {
                    p.planes(&marks);
                }
            }
            prof::mark("planes");
            let sat_now: Vec<(u64, String, f64, f64)> = if self.off.contains("sats") {
                vec![]
            } else {
                d.sats.iter().filter_map(|s| motion::along_track(&s.track, clock).map(|(la, lo)| (s.id, s.name.clone(), la, lo))).collect()
            };
            if !self.off.contains("sats") {
                let tracked_sat = match &self.target {
                    Some(Target::Sat(id)) => Some(*id),
                    _ => None,
                };
                let pts: Vec<(String, f64, f64, bool, &str)> = sat_now
                    .iter()
                    .map(|(id, name, la, lo)| {
                        let station = name.contains("ISS") || name.contains("TIANHE") || name.contains("CSS");
                        let group = d.sats.iter().find(|s| s.id == *id).map(|s| s.group.as_str()).unwrap_or("");
                        (name.clone(), *la, *lo, station || self.sel_sat == Some(*id) || tracked_sat == Some(*id), layers::sat_color(group))
                    })
                    .collect();
                let show = self.sel_sat.or(tracked_sat);
                let track = show.and_then(|id| d.sats.iter().find(|s| s.id == id)).map(|s| s.track.as_slice());
                p.sats(&pts, track);
                // The picked satellite's footprint and sensor cone.
                if let Some(s) = show.and_then(|id| d.sats.iter().find(|s| s.id == id)) {
                    if let Some((la, lo)) = motion::along_track(&s.track, clock) {
                        gev::sat_footprint(&p, la, lo, s.alt_km, self.fx_low || self.calm_motion);
                    }
                }
            }
            prof::mark("sats");
            let evs: Vec<&Event> = self.shown_events(clock);
            p.events(&evs, if boxes { None } else { self.selected.as_deref() });
            p.home(d.home.lat, d.home.lon);

            prof::mark("events");
            // Reticles: the locked target, the picked item and the one under the pointer.
            let calm = self.fx_low || self.calm_motion;
            for (pk, hold, at) in &rets {
                if let Some(r) = self.reticle_info(pk, clock) {
                    let (color, rows): (&str, Vec<String>) = match hold {
                        render::Hold::Locked => {
                            let mut rows = r.rows.clone();
                            rows.push("F · RELEASE LOCK".to_string());
                            (RET_WHITE, rows)
                        }
                        render::Hold::Picked => {
                            let mut rows = r.rows.clone();
                            if !matches!(pk, Pick::Misc(_)) {
                                rows.push("F · LOCK ON".to_string());
                            }
                            (r.color, rows)
                        }
                        render::Hold::Hover => ("rgba(238,243,246,0.8)", vec![]),
                    };
                    let snap = ((clock - at) / 320.0).clamp(0.0, 1.0);
                    let ret =
                        render::Reticle { x: r.x, y: r.y, size: r.size, color, hold: *hold, title: &r.title, rows: &rows, foot: &r.foot };
                    p.reticle_on(&ret, snap, calm);
                }
            }
            // Detection boxes: big events, nearby planes up close, the selected item and the lock-on.
            if boxes {
                let on_screen = |x: f64, y: f64, z: f64| z > 0.0 && x > 0.0 && y > 0.0 && x < self.view.w && y < self.view.h;
                let mut big: Vec<&&Event> = evs.iter().filter(|e| boxed_kind(&e.kind) && e.level >= 2).collect();
                big.sort_by_key(|e| std::cmp::Reverse(e.level));
                let (most, per_kind) = box_budget(self.view.zoom, self.view.w);
                let mut n = 0;
                let mut kinds: HashMap<&str, usize> = HashMap::new();
                for e in big {
                    let (x, y, z) = self.view.project(to_vec(e.lat, e.lon));
                    if !on_screen(x, y, z) || self.selected.as_deref() == Some(e.id.as_str()) {
                        continue;
                    }
                    let k = kinds.entry(e.kind.as_str()).or_default();
                    if *k >= per_kind {
                        continue;
                    }
                    *k += 1;
                    let col = fmt::mood_color(&e.mood);
                    let l1 = format!("{} · {}", e.kind.to_uppercase(), fmt::level_word(e.level));
                    p.tag_box(x, y, 9.0 + e.level as f64, col, &l1, &short(&e.title, 26), false);
                    n += 1;
                    if n >= most {
                        break;
                    }
                }
                if self.view.zoom >= 4.0 {
                    let (cx, cy) = (self.view.cx, self.view.cy);
                    let mut near: Vec<(f64, f64, f64, &Plane)> = plane_pts
                        .iter()
                        .filter_map(|&(la, lo, _, pl)| {
                            let (x, y, z) = self.view.project(to_vec(la, lo));
                            on_screen(x, y, z).then_some(((x - cx).hypot(y - cy), x, y, pl))
                        })
                        .collect();
                    near.sort_by(|a, b| a.0.total_cmp(&b.0));
                    for &(_, x, y, pl) in near.iter().take(14) {
                        if Some(pl.id.as_str()) == tracked_plane || self.sel_plane.as_deref() == Some(pl.id.as_str()) {
                            continue;
                        }
                        let cs = if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() };
                        p.tag_box(
                            x,
                            y,
                            8.0,
                            "#ffb547",
                            &cs,
                            &format!("{} · {}", flight_level(pl.alt_m, miles), fmt::knots(pl.speed_ms)),
                            false,
                        );
                    }
                }
            }
        }
        p.draw_marks(&self.draw, &draw_tags);
        prof::mark("boxes");
        // The radar scope beside a locked plane or ship.
        gev::radar(self, clock);
        if !three_d {
            // Where the sun and the moon are, on a ring round the whole Earth.
            if !self.fx_low {
                gev::sky_ring(&p, clock);
            }
            // The glass look has its own title; the turning caption only adds clutter there.
            let mixed = ui::doc().body().is_some_and(|b| b.class_list().contains("mixed"));
            p.reticle(if mixed { "" } else { CAPTION });
        }
        prof::mark("gev");
        // The command-center look draws its own frame round the page.
        if !self.ops {
            p.frame();
        }
        if self.mode == 3 && !self.fx_low {
            p.scanlines();
        }

        if !self.acquire_text.is_empty() && clock > self.acquire_until {
            ui::set_class(&self.ui.acquire, "hidden", true);
            self.acquire_text.clear();
        }
        // Expire alert cards.
        let mut i = 0;
        while i < self.toasts.len() {
            if self.toasts[i].1 < clock {
                let (el, _) = self.toasts.remove(i);
                // An alert that went by without a click teaches the tuning.
                if let (Some(kind), None) = (el.get_attribute("data-kind"), el.get_attribute("data-opened")) {
                    if self.gate.tuning.ignored(&kind) {
                        self.note(&format!("FEWER {} ALERTS NOW, AS THE LAST FEW WENT UNOPENED; OPEN ONE TO UNDO", alert_word(&kind)));
                    }
                    self.save_tuning();
                }
                el.remove();
            } else {
                i += 1;
            }
        }
        prof::mark("frame");
        self.tick_scenes(clock);
        if clock - self.last_hud > 250.0 {
            self.last_hud = clock;
            self.hud(clock);
            self.hud_boxes = hud_boxes(&self.ui.root);
            self.ops = ui::doc().body().is_some_and(|b| b.class_list().contains("ops"));
        }
        prof::mark("hud");
    }

    fn hud(&self, t: f64) {
        let v = &self.view;
        let u = &self.ui;
        u.clock.set_text_content(Some(&format!("{} UTC", fmt::utc_clock(t))));
        u.coords.set_text_content(Some(&globe_core::geo::format_lat_lon(v.lat, v.lon)));
        u.set_tele("VIEW", &globe_core::geo::format_lat_lon(v.lat, v.lon));
        u.set_tele("ALT", &fmt::km(v.altitude_km()));
        u.set_tele("ZOOM", &format!("{:.1}×", v.zoom));
        u.set_tele("HDG", &format!("{:03.0}°", v.hdg));
        u.set_tele("TILT", &format!("{:.0}°", v.tilt));
        if let Some(b) = u.button("north") {
            ui::set_class(b, "on", v.hdg.abs() > 0.5 && (360.0 - v.hdg).abs() > 0.5);
        }
        if let Some(b) = u.button("tilt") {
            ui::set_class(b, "on", v.tilt > 0.5);
        }
        if let Some(b) = u.button("near") {
            ui::set_class(b, "on", self.near.is_some());
        }
        // The tracking chip.
        ui::set_class(&u.track_chip, "hidden", self.target.is_none());
        if self.target.is_some() {
            let name = self.target_name().to_uppercase();
            let text = if self.follow { format!("◎ LOCKED · {name} · RELEASE") } else { format!("◎ {name} · RELOCK") };
            u.track_chip.set_text_content(Some(&text));
            ui::set_class(&u.track_chip, "free", !self.follow);
        }
        let (mut pins, mut sats, mut planes, mut srcs_ok, mut srcs) = (0, 0, 0, 0, 0);
        let mut updated = String::from("--:--:--");
        let mut mode = "LIVE FEEDS".to_string();
        if let Some(d) = &self.data {
            pins = d.events.len();
            sats = d.sats.len();
            planes = d.planes.len() + d.ships.len();
            u.set_tele("BAD", &d.counts.get("bad").copied().unwrap_or(0).to_string());
            u.set_tele("GOOD", &d.counts.get("good").copied().unwrap_or(0).to_string());
            u.set_tele("PINS", &pins.to_string());
            u.set_tele("SATS", &sats.to_string());
            u.set_tele("PLANES", &planes.to_string());
            srcs = d.sources.values().filter(|s| s.status != "off").count();
            srcs_ok = d.sources.values().filter(|s| s.status == "ok").count();
            updated = fmt::utc_clock(self.got_at);
            mode = live_words(d).0;
        }
        u.status.set_text_content(Some(&format!(
            "NODES {} │ SOURCES {}/{} │ FRAME {:.0} MS │ LATENCY {:.0} MS │ UPDATED {} UTC │ {}",
            pins + sats + planes,
            srcs_ok,
            srcs,
            self.frame_ms,
            self.latency,
            updated,
            mode
        )));
    }

    /// Which reticles to draw this frame, each with when it snapped on. A new
    /// pick or a new lock snaps on again, with a blip when sound is on.
    fn update_reticles(&mut self, clock: f64) -> Vec<(Pick, render::Hold, f64)> {
        let locked = if self.follow { self.target_pick() } else { None };
        let picked = self.picked().or_else(|| self.target_pick());
        let main = locked.clone().or(picked.clone());
        let key = main.as_ref().map(|m| format!("{}|{}", pick_key(m), locked.is_some())).unwrap_or_default();
        if key != self.snap.0 {
            if !key.is_empty() {
                self.ensure_audio();
                if locked.is_some() {
                    self.chirp(&[(988.0, 0.0), (1480.0, 0.07)], 0.05);
                } else {
                    self.chirp(&[(1320.0, 0.0)], 0.03);
                }
            }
            self.snap = (key, clock);
        }
        let mut out = Vec::new();
        if let Some(l) = &locked {
            out.push((l.clone(), render::Hold::Locked, self.snap.1));
        }
        if let Some(pk) = picked.filter(|pk| Some(pk) != locked.as_ref()) {
            let hold = if locked.is_some() { render::Hold::Hover } else { render::Hold::Picked };
            out.push((pk, hold, self.snap.1));
        }
        let hover = self.hover.clone().filter(|h| !out.iter().any(|(p, _, _)| p == h));
        let hkey = hover.as_ref().map(pick_key).unwrap_or_default();
        if hkey != self.hover_snap.0 {
            self.hover_snap = (hkey, clock);
        }
        if let Some(h) = hover {
            out.push((h, render::Hold::Hover, self.hover_snap.1));
        }
        out
    }

    /// Sound left on from an earlier visit has no audio context yet (browsers
    /// only allow one after a click), so it is made on the first pick, which
    /// follows a click or key press.
    fn ensure_audio(&mut self) {
        if self.muted || self.audio.is_some() {
            return;
        }
        let active = web_sys::window()
            .and_then(|w| js_sys::Reflect::get(&w.navigator(), &JsValue::from_str("userActivation")).ok())
            .and_then(|u| js_sys::Reflect::get(&u, &JsValue::from_str("hasBeenActive")).ok())
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if active {
            self.audio = web_sys::AudioContext::new().ok();
        }
    }

    /// A few short soft tones (sound is off until turned on in the menu).
    /// `notes` are (pitch, start offset in seconds).
    fn chirp(&self, notes: &[(f32, f64)], vol: f32) {
        if self.muted {
            return;
        }
        let Some(ac) = &self.audio else { return };
        let t = ac.current_time();
        for &(hz, at) in notes {
            let (Ok(osc), Ok(gain)) = (ac.create_oscillator(), ac.create_gain()) else { return };
            osc.frequency().set_value(hz);
            let t0 = t + at;
            gain.gain().set_value(0.0);
            gain.gain().set_value_at_time(0.0, t0).ok();
            gain.gain().linear_ramp_to_value_at_time(vol, t0 + 0.012).ok();
            gain.gain().exponential_ramp_to_value_at_time(0.0001, t0 + 0.14).ok();
            let node: &web_sys::AudioNode = osc.as_ref();
            if node.connect_with_audio_node(gain.as_ref()).is_err() {
                return;
            }
            let g: &web_sys::AudioNode = gain.as_ref();
            g.connect_with_audio_node(ac.destination().as_ref()).ok();
            let src: &web_sys::AudioScheduledSourceNode = osc.as_ref();
            src.start_with_when(t0).ok();
            src.stop_with_when(t0 + 0.16).ok();
        }
    }

    /// What the open card is about, as a pick (for its reticle).
    fn picked(&self) -> Option<Pick> {
        if let Some(id) = &self.selected {
            return Some(Pick::Event(id.clone()));
        }
        if let Some(id) = &self.sel_plane {
            return Some(Pick::Plane(id.clone()));
        }
        if let Some(id) = self.sel_sat {
            return Some(Pick::Sat(id));
        }
        if let Some(id) = &self.sel_ship {
            return Some(Pick::Ship(id.clone()));
        }
        self.sel_misc.as_ref().filter(|k| k.starts_with("vehicle:") || k.starts_with("cam:")).map(|k| Pick::Misc(k.clone()))
    }

    /// The tracked target, as a pick.
    fn target_pick(&self) -> Option<Pick> {
        Some(match self.target.as_ref()? {
            Target::Plane(id) => Pick::Plane(id.clone()),
            Target::Sat(id) => Pick::Sat(*id),
            Target::Ship(id) => Pick::Ship(id.clone()),
            Target::Event(id) => Pick::Event(id.clone()),
        })
    }

    /// Where a plane, ship, satellite, train, camera or pin is on screen now,
    /// and the readout its reticle shows: only what its public feed publishes.
    fn reticle_info(&self, pk: &Pick, t: f64) -> Option<RetInfo> {
        let d = self.data.as_ref()?;
        let miles = d.home.miles;
        let src = |s: &str| if s.is_empty() { String::new() } else { format!("SRC · {}", s.to_uppercase()) };
        let (la, lo, alt, size, color, title, rows, foot) = match pk {
            Pick::Plane(id) => {
                let pl = self.plane(id)?;
                let (la, lo) = self.plane_pos(pl, t);
                let mut rows = vec![
                    format!("ALT  {}", flight_level(pl.alt_m, miles)),
                    format!("SPD  {} · HDG {:03.0}°", fmt::knots(pl.speed_ms), pl.hdg),
                ];
                if let Some(m) = globe_core::model::squawk_meaning(&pl.sqk) {
                    rows.push(format!("SQK  {} · {}", pl.sqk, m.to_uppercase()));
                }
                if !pl.country.is_empty() {
                    rows.push(format!("REG  {}", short(&pl.country, 24).to_uppercase()));
                }
                let title = if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() };
                (la, lo, pl.alt_m.max(0.0), 13.0, RET_AMBER, title, rows, src(&d.planes_source))
            }
            Pick::Ship(id) => {
                let sh = self.ship(id)?;
                let (la, lo) = layers::ship_pos(sh, t);
                let mut rows = vec![sh.kind.to_uppercase(), format!("SOG  {:.1} KT · COG {:03.0}°", sh.sog, sh.cog)];
                if !sh.dest.is_empty() {
                    rows.push(format!("DEST {}", short(&sh.dest, 22).to_uppercase()));
                }
                (la, lo, 0.0, 12.0, RET_AMBER, ship_name(sh), rows, src(&sh.source))
            }
            Pick::Sat(id) => {
                let sat = d.sats.iter().find(|s| s.id == *id)?;
                let (la, lo) = motion::along_track(&sat.track, t)?;
                let rows = vec![
                    format!("ALT  {}", fmt::dist(sat.alt_km, miles)),
                    format!("HDG  {:03.0}° · {}", sat_heading(sat, t), layers::sat_type(&sat.group).to_uppercase()),
                ];
                (la, lo, 0.0, 11.0, RET_WHITE, sat.name.clone(), rows, src(&sat.source))
            }
            Pick::Event(id) => {
                let e = self.event(id)?;
                let mut rows = vec![format!("{} · {}", e.kind.to_uppercase(), fmt::level_word(e.level))];
                if let Some(v) = e.value {
                    rows.push(format!("VAL  {v:.1} {}", e.unit.to_uppercase()).trim_end().to_string());
                }
                if !e.place.is_empty() {
                    rows.push(short(&e.place, 30).to_uppercase());
                }
                if e.kind == "launch" {
                    rows.push(fmt::event_time(t, e));
                } else {
                    rows.push(format!("T    {}", fmt::ago(t, e.t).to_uppercase()));
                }
                let color = match e.mood.as_str() {
                    "bad" => RET_RED,
                    "weather" => RET_AMBER,
                    _ => RET_WHITE,
                };
                (e.lat, e.lon, 0.0, 10.0 + e.level as f64 * 2.0, color, short(&e.title, 34).to_uppercase(), rows, src(&e.source))
            }
            Pick::Misc(key) => {
                if let Some(id) = key.strip_prefix("vehicle:") {
                    let v = d.vehicles.iter().find(|v| v.id == id)?;
                    let (what, who) = vehicle_source(&v.system);
                    let mut rows = vec![what.to_string()];
                    if !v.status.is_empty() {
                        rows.push(short(&v.status, 26).to_uppercase());
                    }
                    let title = format!("{} {}", v.route, v.label).trim().to_uppercase();
                    (v.lat, v.lon, 0.0, 9.0, RET_AMBER, title, rows, src(who))
                } else if let Some(id) = key.strip_prefix("cam:") {
                    let c = self.cams.cams.iter().find(|c| c.0 == id)?;
                    let volcano = cam_feed(&self.cams.feeds, id).is_some_and(|f| f.label.to_ascii_lowercase().contains("volcano"));
                    let what = if volcano { "VOLCANO CAMERA · STILL PICTURE" } else { "ROAD CAMERA · STILL PICTURE" };
                    let rows = vec![what.to_string(), globe_core::geo::format_lat_lon(c.2, c.3)];
                    (c.2, c.3, 0.0, 9.0, RET_WHITE, short(&c.1, 32).to_uppercase(), rows, String::new())
                } else {
                    return None;
                }
            }
        };
        let (x, y, z) = if alt > 0.0 { self.view.project_alt(to_vec(la, lo), alt) } else { self.view.project(to_vec(la, lo)) };
        (z > 0.0).then_some(RetInfo { x, y, size, color, title, rows, foot })
    }

    /// Lock on to what is picked, so the camera follows it; or let go if it is
    /// already locked. F, or the LOCK line under the reticle.
    fn lock_toggle(&mut self) {
        let picked = self.picked();
        if self.follow && self.target.is_some() && (picked.is_none() || picked == self.target_pick()) {
            self.untrack();
            return;
        }
        let tg = match picked {
            Some(Pick::Plane(id)) => Some(Target::Plane(id)),
            Some(Pick::Ship(id)) => Some(Target::Ship(id)),
            Some(Pick::Sat(id)) => Some(Target::Sat(id)),
            Some(Pick::Event(id)) => Some(Target::Event(id)),
            _ => self.target.clone(),
        };
        match tg {
            Some(tg) => self.track(tg),
            None => self.note("PICK A PLANE, SHIP, SATELLITE OR PIN FIRST, THEN PRESS F TO LOCK ON"),
        }
    }

    /// The pin, satellite or plane under a screen point, if any.
    fn pick(&self, x: f64, y: f64) -> Option<Pick> {
        let d = self.data.as_ref()?;
        let t = now();
        let mut best: Option<(f64, Pick)> = None;
        let mut consider = |px: f64, py: f64, z: f64, reach: f64, bias: f64, what: Pick| {
            let dist = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            if z > 0.0 && dist < reach && best.as_ref().is_none_or(|b| dist + bias < b.0) {
                best = Some((dist + bias, what));
            }
        };
        for e in self.shown_events(t) {
            let (px, py, z) = self.view.project(to_vec(e.lat, e.lon));
            consider(px, py, z, 14.0, -3.0, Pick::Event(e.id.clone()));
        }
        if !self.off.contains("ships") {
            for sh in &d.ships {
                let (la, lo) = layers::ship_pos(sh, t);
                let (px, py, z) = self.view.project(to_vec(la, lo));
                consider(px, py, z, 9.0, 1.0, Pick::Ship(sh.id.clone()));
            }
        }
        if !self.off.contains("transit") {
            for v in &d.vehicles {
                let (px, py, z) = self.view.project(to_vec(v.lat, v.lon));
                consider(px, py, z, 8.0, 2.0, Pick::Misc(format!("vehicle:{}", v.id)));
            }
        }
        if !self.off.contains("cams") && self.view.zoom >= layers::CAMS_FULL_ZOOM {
            for c in &self.cams.cams {
                let (px, py, z) = self.view.project(to_vec(c.2, c.3));
                consider(px, py, z, 7.0, 3.5, Pick::Misc(format!("cam:{}", c.0)));
            }
        }
        if !self.off.contains("radio") {
            for r in &d.radios {
                let (px, py, z) = self.view.project(to_vec(r.lat, r.lon));
                consider(px, py, z, 6.0, 4.0, Pick::Misc(format!("radio:{}", r.id)));
            }
        }
        if !self.off.contains("bikes") && self.view.zoom >= layers::CAMS_FULL_ZOOM {
            for b in &d.bikes {
                let (px, py, z) = self.view.project(to_vec(b.lat, b.lon));
                consider(px, py, z, 8.0, 3.0, Pick::Misc(format!("bike:{}", b.id)));
            }
        }
        if !self.off.contains("wildlife") {
            for s in &d.sightings {
                let (px, py, z) = self.view.project(to_vec(s.lat, s.lon));
                consider(px, py, z, 8.0, 2.5, Pick::Misc(format!("wild:{}", s.id)));
            }
        }
        if !self.off.contains("places") && self.view.zoom >= 4.0 {
            for r in &d.pois {
                let (px, py, z) = self.view.project(to_vec(r.lat, r.lon));
                consider(px, py, z, 8.0, 3.0, Pick::Misc(format!("poi:{}", r.id)));
            }
        }
        if !self.off.contains("sats") {
            for s in &d.sats {
                if let Some((la, lo)) = motion::along_track(&s.track, t) {
                    let (px, py, z) = self.view.project(to_vec(la, lo));
                    consider(px, py, z, 10.0, 0.0, Pick::Sat(s.id));
                }
            }
        }
        if !self.off.contains("planes") {
            for pl in d.planes.iter().filter(|p| self.plane_shown(p)) {
                let (la, lo) = self.plane_pos(pl, t);
                let (px, py, z) = self.view.project_alt(to_vec(la, lo), pl.alt_m);
                consider(px, py, z, 10.0, 0.0, Pick::Plane(pl.id.clone()));
            }
        }
        if best.is_none() {
            // Nothing live there: a dam, a data center or a cable under the pointer.
            if let Some((k, _)) = self.infra.at(&self.view, |l| !self.off.contains(l), x, y) {
                return Some(Pick::Misc(k));
            }
            // Dots and lines come before the areas under them, or an airport inside a US alert area could not be opened.
            let on = |l: &str| !self.off.contains(l);
            let area = |l: &str| matches!(l, "usalerts" | "outlook");
            let small = self.hazmap.at(&self.view, |l| on(l) && !area(l), x, y);
            let small = small.or_else(|| avwx::at(&self.view, |l| on(l) && l == "metar", x, y));
            if let Some(k) = small.or_else(|| self.hazmap.at(&self.view, |l| on(l) && area(l), x, y)) {
                return Some(Pick::Misc(k));
            }
        }
        if best.is_none() && (self.off.contains("gnss") || layers::gnss_at(&self.view, &self.gnss, x, y).is_none()) {
            // Nothing smaller there: a flight hazard area.
            if let Some(k) = avwx::at(&self.view, |l| l == "avhaz" && !self.off.contains(l), x, y) {
                return Some(Pick::Misc(k));
            }
        }
        if best.is_none() && !self.off.contains("gnss") {
            // Nothing else there: a marked GPS interference cell opens its card.
            let c = layers::gnss_at(&self.view, &self.gnss, x, y)?;
            return Some(Pick::Misc(format!("gnss:{}", c.key())));
        }
        best.map(|b| b.1)
    }
}

/// A kind of pin in words for the alert-tuning notes ("FEWER RIVER FLOOD ALERTS").
fn alert_word(kind: &str) -> String {
    match kind {
        "news" => "HEADLINE".into(),
        "quake" => "EARTHQUAKE".into(),
        "hazard" => "FIRE AND VOLCANO".into(),
        "storm" => "STORM".into(),
        "river" => "RIVER FLOOD".into(),
        "flood" => "FLOOD MAP".into(),
        "alert" => "HOME WEATHER".into(),
        "wxalert" => "WEATHER WARNING".into(),
        "air" => "AIR QUALITY".into(),
        "squawk" => "PLANE EMERGENCY".into(),
        "buoy" => "OCEAN BUOY".into(),
        "volcano" => "VOLCANO".into(),
        "aurora" => "AURORA".into(),
        "tsunami" => "TSUNAMI".into(),
        "launch" => "ROCKET LAUNCH".into(),
        k => k.to_uppercase(),
    }
}

/// Detection boxes go round things a sensor or agency placed: not headlines
/// (pinned to a country, not a spot) and not plain weather.
fn boxed_kind(kind: &str) -> bool {
    !matches!(kind, "news" | "weather")
}

/// How many detection boxes, and how many of one kind, at a zoom and screen
/// width. The whole globe gets a few so it doesn't crowd, a phone fewer, and
/// a closer view more.
fn box_budget(zoom: f64, width: f64) -> (usize, usize) {
    match (zoom < 2.5, width < 700.0) {
        (_, true) => (2, 1),
        (true, false) => (4, 2),
        (false, false) => (8, 3),
    }
}

/// The HUD boxes (left, top, right, bottom) as label keep-out boxes (x, y, w, h).
fn label_keepout(hud: &[[f64; 4]]) -> Vec<[f64; 4]> {
    hud.iter().map(|b| [b[0], b[1], b[2] - b[0], b[3] - b[1]]).collect()
}

/// Where the panels, corners, cards and alerts sit on screen right now.
fn hud_boxes(root: &HtmlElement) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    let Ok(list) = root.query_selector_all(
        ".panel, .hud > *, .status, .card:not(.hidden), .toast, .opsbar, .mixhead > *, .mixhero, .mixdock, .timebar, .rail, .mixnote:not(.off), .drawbar, .attrib",
    ) else {
        return out;
    };
    for i in 0..list.length() {
        if let Some(el) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
            let r = el.get_bounding_client_rect();
            if r.width() > 0.0 && r.height() > 0.0 {
                out.push([r.left() - 4.0, r.top() - 4.0, r.right() + 4.0, r.bottom() + 4.0]);
            }
        }
    }
    out
}

fn load_texture(name: &str) {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    let img = HtmlImageElement::new().expect("image");
    let img2 = img.clone();
    let which = name.to_string();
    // Runs once and is then freed with the picture it holds: once on the GPU,
    // the browser can drop its own decoded copy (32 MB for a 4096-wide Earth picture).
    let onload = Closure::once_into_js(move || {
        img2.set_onload(None);
        let mut a = app.borrow_mut();
        if let Some(g) = a.earth.as_mut() {
            if let Err(e) = g.set_texture(&which, &img2) {
                web_sys::console::warn_1(&format!("Earth picture {which}: {e}").into());
            }
        }
    });
    img.set_onload(Some(onload.unchecked_ref()));
    img.set_src(&format!("/tex/{name}"));
}

/// Loads one cloud picture by its time.
fn load_cloud(t: i64) {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    let img = HtmlImageElement::new().expect("image");
    let img2 = img.clone();
    // Runs once and is then freed with the picture it holds: once on the GPU,
    // the browser can drop its own decoded copy (32 MB for a 4096-wide Earth picture).
    let onload = Closure::once_into_js(move || {
        img2.set_onload(None);
        let mut a = app.borrow_mut();
        if let Some(g) = a.earth.as_mut() {
            if let Err(e) = g.set_cloud(t, &img2) {
                web_sys::console::warn_1(&format!("Cloud picture {t}: {e}").into());
            }
        }
    });
    img.set_onload(Some(onload.unchecked_ref()));
    img.set_src(&format!("/tex/clouds-{t}"));
}

/// Loads the rain radar picture made at this time.
fn load_radar(t: i64) {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    let img = HtmlImageElement::new().expect("image");
    let img2 = img.clone();
    let onload = Closure::once_into_js(move || {
        img2.set_onload(None);
        let mut a = app.borrow_mut();
        // Switched off, or a newer one asked for, while this was on its way.
        if a.radar_asked != t {
            return;
        }
        if let Some(g) = a.earth.as_mut() {
            if let Err(e) = g.set_radar(&img2) {
                web_sys::console::warn_1(&format!("Radar picture {t}: {e}").into());
            }
        }
    });
    img.set_onload(Some(onload.unchecked_ref()));
    img.set_src(&format!("/tex/radar-{t}"));
}

/// Reads one infrastructure list from our own server and counts it in its layer row.
fn load_infra(key: &'static str) {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    wasm_bindgen_futures::spawn_local(async move {
        let got = net::get_text(infra::Infra::path(key)).await;
        let text = got.ok().filter(|r| r.0 == 200).map(|r| r.1);
        let mut a = app.borrow_mut();
        a.infra.take(key, text.as_deref(), now());
        let Some(n) = a.infra.count(key) else { return };
        if let Some((_, _, count)) = a.ui.layer_rows.iter().find(|r| r.0 == key) {
            count.set_text_content(Some(&n.to_string()));
        }
        a.open_infra_link();
    });
}

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

async fn load_places(app: Rc<RefCell<App>>) {
    let files = ["countries", "admin1", "cities", "land", "borders", "states", "facts"];
    let mut city_text = String::new();
    for f in files {
        if let Ok((200, t)) = net::get_text(&format!("/data/{f}.txt")).await {
            let mut a = app.borrow_mut();
            match f {
                "countries" => a.countries = data::countries(&t),
                "admin1" => a.states = data::admin1(&t),
                "cities" => {
                    a.cities = data::cities(&t);
                    city_text = t;
                }
                // Country facts for the Ask box (Natural Earth, public domain).
                "facts" => a.talk.facts = Some(globe_core::facts::Facts::parse(&t, &city_text)),
                "land" => a.land = data::land(&t),
                "borders" => a.borders = data::lines(&t),
                _ => a.state_lines = data::lines(&t),
            }
        }
    }
}

/// Reads the globe data once. On a locked server, says how to unlock it.
async fn fetch_globe(app: &Rc<RefCell<App>>) {
    let t0 = now();
    let got = net::get_text("/api/globe").await;
    // A .globe file opened while this was on its way stays: live data would mix into it.
    if app.borrow().file_mode {
        return;
    }
    match got {
        Ok((200, body)) => match serde_json::from_str::<GlobeData>(&body) {
            Ok(mut d) => {
                setup::apply_home(&mut d);
                let mut a = app.borrow_mut();
                a.latency = now() - t0;
                a.got_at = now();
                a.apply(d);
            }
            Err(_) => app.borrow_mut().note("THE SERVER SENT DATA THIS PAGE CAN'T READ"),
        },
        Ok((401, _)) => {
            let a = app.borrow();
            a.ui.live_chip.set_text_content(Some("LOCKED · OPEN THE ADDRESS WITH ?token=YOUR_TOKEN"));
            ui::set_class(&a.ui.live_chip, "warn", true);
        }
        _ => {
            let a = app.borrow();
            a.ui.live_chip.set_text_content(Some("SERVER UNREACHABLE"));
            ui::set_class(&a.ui.live_chip, "warn", true);
        }
    }
}

/// Reads the road camera list now and again after `cams_wait_ms`.
async fn poll_cams(app: Rc<RefCell<App>>) {
    loop {
        if !app.borrow().file_mode {
            if let Ok((200, body)) = net::get_text("/api/cameras").await {
                if let Ok(list) = serde_json::from_str::<CamList>(&body) {
                    let mut a = app.borrow_mut();
                    a.cams = list;
                    // A shared link that opens a camera's card, once that camera is here (or
                    // every camera feed has answered and it isn't).
                    let settled = cams_wait_ms(a.data.as_ref()) > 60_000;
                    let link = a.pending_inspect.as_deref().and_then(|k| k.strip_prefix("cam:"));
                    if link.is_some_and(|id| settled || a.cams.cams.iter().any(|c| c.0 == id)) {
                        if let Some(k) = a.pending_inspect.take() {
                            a.select_misc(&k);
                        }
                    }
                    let n = a.cams.cams.len().to_string();
                    if let Some((_, _, count)) = a.ui.layer_rows.iter().find(|r| r.0 == "cams") {
                        count.set_text_content(Some(&n));
                    }
                }
            }
        }
        let wait = cams_wait_ms(app.borrow().data.as_ref());
        sleep(wait).await;
    }
}

async fn poll(app: Rc<RefCell<App>>) {
    loop {
        if !app.borrow().file_mode {
            fetch_globe(&app).await;
        }
        sleep(REFRESH_MS).await;
    }
}

/// "While you were away": what the server saw since this browser last looked.
async fn fetch_away(app: Rc<RefCell<App>>) {
    let since = app.borrow().away_since;
    match net::get_text(&format!("/api/history?since={}", since as i64)).await {
        Ok((200, body)) => match serde_json::from_str::<History>(&body) {
            Ok(h) => {
                let mut a = app.borrow_mut();
                // A .globe file opened meanwhile brought its own week.
                if a.file_mode {
                    return;
                }
                a.away = h.events;
                let (items, since) = (a.away.clone(), a.away_since);
                a.ui.show_away(&items, since, now(), false);
            }
            Err(_) => app.borrow_mut().note("THE SERVER SENT HISTORY THIS PAGE CAN'T READ"),
        },
        _ => app.borrow_mut().note("COULDN'T REACH THE SERVER FOR HISTORY"),
    }
}

async fn refresh_now(app: Rc<RefCell<App>>) {
    if app.borrow().file_mode {
        app.borrow_mut().note("SHOWING A SAVED FILE · RELOAD THE PAGE FOR LIVE DATA");
        return;
    }
    let ok = matches!(net::post("/api/refresh").await, Ok((200, _)));
    app.borrow_mut().note(if ok { "REFRESHING FEEDS" } else { "REFRESH DIDN'T REACH THE SERVER" });
    if ok {
        sleep(5000).await;
        fetch_globe(&app).await;
        let mut a = app.borrow_mut();
        if !a.ui.health.class_list().contains("hidden") {
            if let Some(d) = a.data.clone() {
                a.ui.show_health(&d.sources, now());
            }
        }
        a.note("FEEDS UPDATED");
    }
}

async fn show_raw(app: Rc<RefCell<App>>, id: String) {
    let text = match net::get_text(&format!("/api/raw/{}", net::encode(&id))).await {
        Ok((200, t)) => t,
        Ok((_, t)) if !t.is_empty() => t,
        _ => "Couldn't reach the server for the raw copy.".into(),
    };
    app.borrow().ui.show_raw(&text);
}

/// Street photos around a place, asked for by a press. The answer is dropped if the
/// person has closed the drawer or opened something else in it meanwhile.
async fn fetch_photos(app: Rc<RefCell<App>>, at: String, label: String) {
    let Some((la, lo)) = at.split_once(',') else { return };
    let got = match net::get_text(&format!("/api/photos?lat={la}&lon={lo}")).await {
        Ok((200, t)) => {
            serde_json::from_str::<Vec<globe_core::photos::StreetPhoto>>(&t).map_err(|_| "The answer couldn't be read.".to_string())
        }
        Ok((_, t)) if !t.is_empty() => Err(t),
        _ => Err("Couldn't reach the server for street photos.".into()),
    };
    let s = app.borrow();
    if s.ui.waiting_for_photos(&at) {
        s.ui.show_photos(&at, &label, Some(&got), s.miles());
    }
}

fn wire(app: &Rc<RefCell<App>>) {
    let (canvas, ui_root) = {
        let a = app.borrow();
        (a.canvas.clone(), a.ui.root.clone())
    };
    let ct: &web_sys::EventTarget = canvas.as_ref();

    let a = app.clone();
    listen::<web_sys::PointerEvent>(ct, "pointerdown", move |e| {
        let mut s = a.borrow_mut();
        s.drag = Some((e.client_x() as f64, e.client_y() as f64));
        s.moved = false;
        s.hover = None;
        // Right button, or Shift with the left, turns and tilts instead of moving.
        s.rotating = e.button() == 2 || e.shift_key();
        if let Ok(t) = e.target().unwrap().dyn_into::<Element>() {
            t.set_pointer_capture(e.pointer_id()).ok();
        }
        s.input();
    });
    let a = app.clone();
    listen::<web_sys::PointerEvent>(ct, "pointermove", move |e| {
        let mut s = a.borrow_mut();
        let (x, y) = (e.client_x() as f64, e.client_y() as f64);
        if let Some((px, py)) = s.drag {
            let (dx, dy) = (x - px, y - py);
            if dx.abs() + dy.abs() > 2.0 {
                s.moved = true;
            }
            if s.rotating {
                let (h, t) = (s.view.hdg - dx * 0.3, s.view.tilt - dy * 0.3);
                s.view.orient(h, t);
            } else {
                let (dlat, dlon) = s.view.drag_to_move(dx, dy);
                let (lat, lon, z) = (s.view.lat + dlat, s.view.lon + dlon, s.view.zoom);
                s.view.set(lat, lon, z);
                if s.moved && s.follow {
                    // Moving the map by hand lets go of the target; the chip can pick it up again.
                    s.follow = false;
                }
            }
            s.drag = Some((x, y));
            s.input();
        } else {
            s.hover = s.pick(x, y);
            let over = s.hover.is_some();
            ui::set_class(&s.ui.root, "pointing", over);
        }
    });
    let a = app.clone();
    listen::<web_sys::PointerEvent>(ct, "pointerleave", move |_| {
        a.borrow_mut().hover = None;
    });
    let a = app.clone();
    listen::<web_sys::PointerEvent>(ct, "pointerup", move |e| {
        let mut s = a.borrow_mut();
        s.drag = None;
        if !s.muted && s.audio.is_none() {
            s.audio = web_sys::AudioContext::new().ok();
        }
        let (cx, cy) = (e.client_x() as f64, e.client_y() as f64);
        if !s.moved
            && !s.rotating
            && !s.draw_click(cx, cy, e.time_stamp())
            && !route::pick_click(&mut s, cx, cy)
            && !overhead::pick_click(&mut s, cx, cy)
            && !s.measure_click(cx, cy)
        {
            match s.pick(e.client_x() as f64, e.client_y() as f64) {
                Some(Pick::Event(id)) => s.select(&id, false),
                Some(Pick::Sat(sat)) => s.select_sat(sat),
                Some(Pick::Plane(id)) => s.select_plane(&id, false),
                Some(Pick::Ship(id)) => s.select_ship(&id, false),
                Some(Pick::Misc(key)) => s.select_misc(&key),
                None => s.close_card(),
            }
        }
        s.rotating = false;
    });
    listen::<web_sys::MouseEvent>(ct, "contextmenu", move |e| e.prevent_default());
    let a = app.clone();
    listen::<web_sys::WheelEvent>(ct, "wheel", move |e| {
        e.prevent_default();
        let mut s = a.borrow_mut();
        let k = (-e.delta_y() * 0.0015).exp();
        let (lat, lon, z) = (s.view.lat, s.view.lon, s.view.zoom * k);
        s.view.set(lat, lon, z);
        s.input();
    });
    let a = app.clone();
    listen::<web_sys::MouseEvent>(ct, "dblclick", move |e| {
        let mut s = a.borrow_mut();
        if s.draw.on() {
            s.draw_finish();
            return;
        }
        if let Some((lat, lon)) = s.view.unproject(e.client_x() as f64, e.client_y() as f64) {
            let z = s.view.zoom * 2.5;
            s.fly_to(lat, lon, z);
        }
    });

    // Buttons, layers, sensor modes, alert cards, the detail card: one listener.
    let a = app.clone();
    listen::<web_sys::MouseEvent>(ui_root.as_ref(), "click", move |e| {
        let ev: &web_sys::Event = e.as_ref();
        if route::click(&a, ev) {
            return;
        }
        if sentinel::click(&a, ev) {
            return;
        }
        if overhead::click(&a, ev) {
            return;
        }
        if find_attr(ev, "data-big3d").is_some() {
            let a = a.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let ok = matches!(net::post("/api/city-sheets").await, Ok((200, _)));
                match a.borrow_mut().ground.as_mut() {
                    Some(g) if ok => g.big_go(),
                    Some(g) => g.big_failed(),
                    None => {}
                }
            });
            return;
        }
        let mut s = a.borrow_mut();
        if !s.muted && s.audio.is_none() {
            s.audio = web_sys::AudioContext::new().ok();
        }
        if let Some(act) = find_attr(ev, "data-act") {
            match act.as_str() {
                "close" => s.close_card(),
                "close-drawer" => {
                    ui::set_class(&s.ui.drawer, "hidden", true);
                    s.close_near();
                }
                "close-health" => ui::set_class(&s.ui.health, "hidden", true),
                "close-answer" => {
                    s.talk.place_pin = None;
                    s.drop_matches();
                    s.ui.hide_answer();
                }
                _ => ui::set_class(&s.ui.credits, "hidden", true),
            }
            return;
        }
        if let Some(act) = find_attr(ev, "data-draw") {
            s.draw_act(&act, &find_attr(ev, "data-id").unwrap_or_default());
            return;
        }
        if let Some(act) = find_attr(ev, "data-talk") {
            let id = find_attr(ev, "data-id").unwrap_or_default();
            match act.as_str() {
                "ask-on" | "ask-off" => {
                    let on = act == "ask-on";
                    s.talk.ask_on = on;
                    storage_set("gd_ask_on", if on { "1" } else { "0" });
                    s.note(if on { "ASK BOX ON" } else { "ASK BOX OFF" });
                    s.ui.hide_answer();
                    if !s.ui.drawer.class_list().contains("hidden") {
                        drop(s);
                        wasm_bindgen_futures::spawn_local(talk::open_panel(a.clone()));
                    }
                }
                "place-go" => {
                    storage_set("gd_places_online", "1");
                    drop(s);
                    talk::search_online(&a);
                }
                "place-off" => {
                    storage_set("gd_places_online", "0");
                    s.talk.place_pin = None;
                    s.drop_matches();
                    s.note("ONLINE PLACE SEARCH OFF");
                    s.ui.hide_answer();
                }
                "voice-panel" => {
                    drop(s);
                    wasm_bindgen_futures::spawn_local(talk::open_panel(a.clone()));
                }
                "webspeech-ok" => {
                    storage_set("gd_webspeech_ok", "1");
                    drop(s);
                    talk::web_speech(a.clone());
                }
                "scenes-play" | "scenes-stop" | "scene-save" | "scene-go" | "scene-del" => {
                    match act.as_str() {
                        "scenes-play" => {
                            drop(s);
                            talk::submit(&a, "play scenes", false);
                        }
                        "scenes-stop" => {
                            drop(s);
                            talk::submit(&a, "stop scenes", false);
                        }
                        "scene-save" => {
                            drop(s);
                            talk::submit(&a, "save scene", false);
                        }
                        "scene-go" => {
                            if let Some(sc) = id.parse::<usize>().ok().and_then(|i| s.talk.scenes.get(i).cloned()) {
                                s.set_mode(sc.mode);
                                s.fly_full(sc.lat, sc.lon, sc.zoom, sc.hdg, sc.tilt);
                            }
                            drop(s);
                        }
                        _ => {
                            if let Ok(i) = id.parse::<usize>() {
                                if i < s.talk.scenes.len() {
                                    s.talk.scenes.remove(i);
                                    s.talk.save();
                                }
                            }
                            drop(s);
                        }
                    }
                    let s = a.borrow();
                    s.ui.show_scenes(&s.talk.scenes, s.talk.playing.is_some());
                }
                _ => {
                    drop(s);
                    wasm_bindgen_futures::spawn_local(talk::model_action(a.clone(), act, id));
                }
            }
            return;
        }
        if let Some(id) = find_attr(ev, "data-raw") {
            wasm_bindgen_futures::spawn_local(show_raw(a.clone(), id));
            return;
        }
        if let Some(key) = find_attr(ev, "data-track") {
            if let Some(tg) = Target::parse(&key) {
                if s.target.as_ref() == Some(&tg) {
                    s.untrack();
                } else {
                    s.track(tg);
                }
            }
            return;
        }
        if let Some(km) = find_attr(ev, "data-near-km") {
            if let (Ok(km), Some(n)) = (km.parse::<f64>(), s.near.clone()) {
                s.open_near(n.lat, n.lon, &n.label, km);
            }
            return;
        }
        if let Some(at) = find_attr(ev, "data-photos") {
            let label = find_attr(ev, "data-near-label").unwrap_or_default();
            // The Nearby list redraws itself in the same drawer, so it stops first.
            s.close_near();
            s.ui.show_photos(&at, &label, None, s.miles());
            wasm_bindgen_futures::spawn_local(fetch_photos(a.clone(), at, label));
            return;
        }
        if let Some(at) = find_attr(ev, "data-near") {
            let label = find_attr(ev, "data-near-label").unwrap_or_default();
            if let Some((la, lo)) = at.split_once(',').and_then(|(a, b)| Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))) {
                let km = s.near_km;
                s.open_near(la, lo, &label, km);
            }
            return;
        }
        if let Some(id) = find_attr(ev, "data-plane") {
            s.select_plane(&id, true);
            return;
        }
        if let Some(id) = find_attr(ev, "data-ship") {
            s.select_ship(&id, true);
            return;
        }
        if let Some(m) = find_attr(ev, "data-cam") {
            s.start_cam(&m);
            return;
        }
        if let Some(i) = find_attr(ev, "data-dossier") {
            if let Ok(i) = i.parse::<usize>() {
                s.open_dossier(i);
            }
            return;
        }
        if let Some(key) = find_attr(ev, "data-open") {
            s.open_key(&key);
            return;
        }
        if let Some(id) = find_attr(ev, "data-replay-id") {
            s.select(&id, true);
            return;
        }
        if let Some(id) = find_attr(ev, "data-sat") {
            if let Ok(id) = id.parse::<u64>() {
                s.select_sat(id);
                let at =
                    s.data.as_ref().and_then(|d| d.sats.iter().find(|x| x.id == id)).and_then(|x| motion::along_track(&x.track, now()));
                if let Some((la, lo)) = at {
                    let z = s.view.zoom.max(2.5);
                    let name = s.data.as_ref().and_then(|d| d.sats.iter().find(|x| x.id == id)).map(|x| x.name.clone()).unwrap_or_default();
                    s.aim(&name);
                    s.fly_to(la, lo, z);
                }
            }
            return;
        }
        if let Some(m) = find_attr(ev, "data-mode") {
            s.set_mode(m.parse().unwrap_or(0));
            return;
        }
        if let Some(i) = find_attr(ev, "data-i") {
            if let Some(h) = i.parse::<usize>().ok().and_then(|i| s.hits.get(i).cloned()) {
                s.aim(&h.name);
                s.fly_to(h.lat, h.lon, h.zoom);
                s.ui.search.set_value("");
                ui::clear(&s.ui.results);
                s.hits.clear();
                if std::mem::take(&mut s.talk.place_open) {
                    s.talk.place_pin = Some(talk::Note { lat: h.lat, lon: h.lon, text: h.name.clone() });
                    let place = if h.sub.is_empty() { h.name } else { format!("{}, {}", h.name, h.sub) };
                    s.answer(&format!("Flying to {place}."), talk::PLACE_CREDIT, false);
                }
            }
            return;
        }
        if let Some(id) = find_attr(ev, "data-id") {
            if id == "__more" {
                let ids = s.gate.folded.clone();
                s.gate.clear_folded();
                s.update_more();
                let items: Vec<Event> = ids.iter().filter_map(|i| s.event(i).cloned()).collect();
                let refs: Vec<&Event> = items.iter().collect();
                s.ui.show_list("NEW WHILE YOU WATCHED", &refs, now());
            } else {
                if let Some(t) =
                    ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).and_then(|t| t.closest(".toast").ok().flatten())
                {
                    t.set_attribute("data-opened", "1").ok();
                }
                s.select(&id, true);
            }
            return;
        }
        if let Some(k) = find_attr(ev, "data-key") {
            match k.as_str() {
                "reset" => s.reset(),
                "share" => s.share(),
                "north" => s.north_up(),
                "tilt" => s.toggle_tilt(),
                "near" => {
                    if s.near.is_some() {
                        s.close_near();
                        ui::set_class(&s.ui.drawer, "hidden", true);
                    } else {
                        let (la, lo, km) = (s.view.lat, s.view.lon, s.near_km);
                        s.open_near(la, lo, "View centre", km);
                    }
                }
                "follow" => {
                    if s.follow {
                        s.untrack();
                    } else if let Some(tg) = s.target.clone() {
                        s.track(tg);
                    }
                }
                "quiet" => {
                    let q = !s.quiet;
                    s.set_quiet(q);
                }
                "mute" => {
                    let m = !s.muted;
                    s.set_muted(m);
                }
                "health" => {
                    let t = now();
                    if let Some(d) = s.data.clone() {
                        s.ui.show_health(&d.sources, t);
                    }
                }
                "refresh" => {
                    wasm_bindgen_futures::spawn_local(refresh_now(a.clone()));
                }
                "passes" => overhead::open(&mut s),
                "voice" => {
                    drop(s);
                    wasm_bindgen_futures::spawn_local(talk::open_panel(a.clone()));
                    return;
                }
                "scenes" => s.ui.show_scenes(&s.talk.scenes, s.talk.playing.is_some()),
                "draw" => s.show_draw(),
                "dossiers" => s.open_dossiers(),
                "away" => {
                    if s.file_mode {
                        let (a2, since) = (s.away.clone(), s.away_since);
                        s.ui.show_away(&a2, since, now(), true);
                    } else {
                        wasm_bindgen_futures::spawn_local(fetch_away(a.clone()));
                    }
                }
                "replay" => s.start_replay(),
                "replay-stop" => s.stop_replay(),
                "cloud-play" => {
                    s.cloud_play = !s.cloud_play;
                    s.cloud_step_at = 0.0;
                    if !s.cloud_play {
                        if let Some(d) = s.data.clone() {
                            s.update_timebar(&d);
                        }
                    }
                    let on = s.cloud_play;
                    if let Some(b) = s.ui.button("cloud-play") {
                        b.set_text_content(Some(if on { "❚❚" } else { "▶" }));
                    }
                }
                "spin" => {
                    s.spin = !s.spin;
                    let on = s.spin;
                    if let Some(b) = s.ui.button("spin") {
                        ui::set_class(b, "on", on);
                    }
                }
                globe_core::command::MIL_ONLY => {
                    let on = !s.mil_only;
                    s.set_mil_only(on);
                }
                layer => s.toggle_layer(layer),
            }
            return;
        }
        let tgt: Option<Element> = ev.target().and_then(|t| t.dyn_into().ok());
        if let Some(t) = tgt {
            if t.class_list().contains("since") {
                let items: Vec<Event> = s.since.iter().filter_map(|i| s.event(i).cloned()).collect();
                let refs: Vec<&Event> = items.iter().collect();
                s.ui.show_list("SINCE YOU LAST LOOKED", &refs, now());
                ui::set_class(&s.ui.since_chip, "hidden", true);
            } else if t.class_list().contains("inspired") {
                s.ui.build_credits();
                ui::set_class(&s.ui.credits, "hidden", false);
            } else if t.class_list().contains("modal") {
                ui::set_class(&s.ui.credits, "hidden", true);
                ui::set_class(&s.ui.health, "hidden", true);
            }
        }
    });

    // The cloud time slider.
    let range = app.borrow().ui.time_range.clone();
    let a = app.clone();
    listen::<web_sys::Event>(range.as_ref(), "input", move |_| {
        let mut s = a.borrow_mut();
        s.cloud_play = false;
        let i = s.ui.time_range.value().parse::<usize>().unwrap_or(0);
        s.set_cloud_index(i);
    });

    // Opening a .globe file.
    let file_input = app.borrow().ui.file_input.clone();
    let a = app.clone();
    listen::<web_sys::Event>(file_input.as_ref(), "change", move |_| {
        let file = a.borrow().ui.file_input.files().and_then(|l| l.get(0));
        let Some(file) = file else { return };
        if file.size() > 60.0 * 1024.0 * 1024.0 {
            a.borrow_mut().note("THAT FILE IS TOO BIG FOR A .GLOBE FILE");
            return;
        }
        let a2 = a.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let text = wasm_bindgen_futures::JsFuture::from(file.text()).await.ok().and_then(|v| v.as_string());
            let mut s = a2.borrow_mut();
            match text {
                Some(t) => s.open_file(&t),
                None => s.note("COULDN'T READ THAT FILE"),
            }
            s.ui.file_input.set_value("");
        });
    });

    // A shared link pasted into this tab only changes what follows the "#", which loads nothing
    // by itself: open it like in a new tab. (The app's own address updates don't fire this.)
    listen::<web_sys::Event>(window().as_ref(), "hashchange", move |_| {
        if read_hash().is_some() {
            window().location().reload().ok();
        }
    });

    // Search as you type; Enter picks the first match.
    let input = app.borrow().ui.search.clone();
    let a = app.clone();
    listen::<web_sys::Event>(input.as_ref(), "input", move |_| {
        let mut s = a.borrow_mut();
        let q = s.ui.search.value();
        // The built-in list only: nothing goes online while typing.
        s.talk.place_open = false;
        let hits = search::find(&q, &s.countries, &s.states, &s.cities, 6);
        s.ui.show_results(&hits);
        s.hits = hits;
    });
    let a = app.clone();
    listen::<web_sys::KeyboardEvent>(input.as_ref(), "keydown", move |e| {
        if e.key() == "Enter" {
            // Commands first ("fly to Tokyo", "switch to thermal"), then plain place search.
            let q = a.borrow().ui.search.value();
            talk::submit(&a, &q, false);
            let mut s = a.borrow_mut();
            ui::clear(&s.ui.results);
            s.hits.clear();
            s.ui.search.blur().ok();
            return;
        }
        let mut s = a.borrow_mut();
        if e.key() == "Escape" {
            ui::clear(&s.ui.results);
            s.hits.clear();
            s.ui.search.blur().ok();
        }
    });

    // Keyboard shortcuts (not while typing).
    let a = app.clone();
    listen::<web_sys::KeyboardEvent>(window().as_ref(), "keydown", move |e| {
        let typing = e.target().and_then(|t| t.dyn_into::<Element>().ok()).is_some_and(|t| t.tag_name() == "INPUT");
        if !typing && (e.ctrl_key() || e.meta_key()) && !e.shift_key() && !e.alt_key() && e.key().eq_ignore_ascii_case("z") {
            let mut s = a.borrow_mut();
            if s.draw.on() || s.draw_panel_open() {
                e.prevent_default();
                s.draw_undo();
            }
            return;
        }
        if typing || e.ctrl_key() || e.meta_key() || e.alt_key() {
            return;
        }
        let on_button = e.target().and_then(|t| t.dyn_into::<Element>().ok()).is_some_and(|t| t.tag_name() == "BUTTON");
        let mut s = a.borrow_mut();
        let (lat, lon, z) = (s.view.lat, s.view.lon, s.view.zoom);
        let (h, ti) = (s.view.hdg, s.view.tilt);
        // A key that starts a camera flight (R, G, N, T) must keep it: only keys
        // that move the view by hand stop a flight in progress.
        let flight_before = s.fly.as_ref().map(|f| f.t0);
        let nudge = |s: &mut App, dx: f64, dy: f64| {
            let (dlat, dlon) = s.view.drag_to_move(dx, dy);
            let (la, lo, zz) = (s.view.lat + dlat, s.view.lon + dlon, s.view.zoom);
            s.view.set(la, lo, zz);
            s.follow = false;
        };
        match e.key().as_str() {
            "/" => {
                e.prevent_default();
                s.ui.search.focus().ok();
            }
            "Escape" => {
                if s.talk.playing.take().is_some() {
                    s.note("SCENES STOPPED");
                    return;
                }
                if s.draw_escape() {
                    return;
                }
                if s.measure.take().is_some() {
                    s.note("MEASURE OFF");
                    return;
                }
                if route::stop_picking(&mut s) || overhead::stop_picking(&mut s) {
                    return;
                }
                s.talk.place_pin = None;
                s.drop_matches();
                s.ui.hide_answer();
                if s.cam.is_some() {
                    s.untrack();
                    return;
                }
                s.close_card();
                ui::set_class(&s.ui.credits, "hidden", true);
                ui::set_class(&s.ui.drawer, "hidden", true);
                ui::set_class(&s.ui.health, "hidden", true);
            }
            "r" | "R" => s.reset(),
            "x" | "X" => s.toggle_measure(),
            "k" | "K" => s.toggle_draw(),
            // On a button, Enter already presses it.
            "Enter" if s.draw.on() && !on_button => s.draw_finish(),
            "Backspace" if s.draw.on() => s.draw_undo(),
            "y" | "Y" => route::open(&mut s, None),
            "g" | "G" => s.random_plane(),
            "q" | "Q" => {
                let q = !s.quiet;
                s.set_quiet(q);
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" => s.set_mode(e.key().parse::<usize>().unwrap_or(1) - 1),
            "ArrowLeft" => nudge(&mut *s, 60.0, 0.0),
            "ArrowRight" => nudge(&mut *s, -60.0, 0.0),
            "ArrowUp" => nudge(&mut *s, 0.0, 60.0),
            "ArrowDown" => nudge(&mut *s, 0.0, -60.0),
            "," | "<" => s.view.orient(h - 15.0, ti),
            "." | ">" => s.view.orient(h + 15.0, ti),
            "PageUp" => s.view.orient(h, ti + 5.0),
            "PageDown" => s.view.orient(h, ti - 5.0),
            "n" | "N" => s.north_up(),
            "t" | "T" => s.toggle_tilt(),
            "b" | "B" => {
                let km = s.near_km;
                s.open_near(lat, lon, "View centre", km);
            }
            "f" | "F" => s.lock_toggle(),
            "+" | "=" => s.view.set(lat, lon, z * 1.3),
            "-" | "_" => s.view.set(lat, lon, z / 1.3),
            _ => return,
        }
        if s.fly.as_ref().map(|f| f.t0).is_some_and(|t0| Some(t0) != flight_before) {
            s.last_input = now();
            s.hash_dirty = true;
        } else {
            s.input();
        }
    });
}

#[wasm_bindgen]
pub fn start() -> Result<(), JsValue> {
    let doc = ui::doc();
    let body = doc.body().ok_or("no body")?;
    let gl_canvas = canvas("earth");
    let overlay = canvas("overlay");
    body.append_child(&gl_canvas)?;
    body.append_child(&overlay)?;
    let root = ui::el("div", "hud-root", "");
    body.append_child(&root)?;
    let ui = Ui::build(&root);
    let attrib = ui::el("div", "attrib hidden", "");
    ui::add(&attrib, &ui::el("span", "", ATTRIB));
    root.append_child(&attrib)?;
    let load3d = ui::el("div", "load3d hidden", "");
    load3d.set_attribute("role", "status").ok();
    root.append_child(&load3d)?;
    let big3d = ui::el("button", "load3d big3d hidden", "");
    big3d.set_attribute("data-big3d", "1").ok();
    root.append_child(&big3d)?;
    let ctx: CanvasRenderingContext2d = overlay.get_context("2d")?.ok_or("no 2d")?.dyn_into()?;
    let t_gl = js_sys::Date::now();
    let earth = match gl::EarthGl::new(&gl_canvas) {
        Ok(g) => Some(g),
        Err(e) => {
            web_sys::console::warn_1(&format!("GPU Earth off, using dots: {e}").into());
            None
        }
    };
    let shared = read_hash();
    let had_hash = shared.is_some();
    let sh = shared.unwrap_or(Shared { lat: 25.0, lon: -40.0, zoom: 1.0, ..Default::default() });
    let (lat, lon, zoom, mode) = (sh.lat, sh.lon, sh.zoom, sh.mode);
    let mut first_view = View::new(lat, lon, zoom);
    first_view.orient(sh.hdg, sh.tilt);
    let mut off: HashSet<String> =
        storage_get("gd_layers_off").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect();
    // The rain radar covers the map in colour, so it starts off until a layer choice has been saved with it in the list.
    if storage_get("gd_radar_seen").is_none() {
        off.insert("radar".into());
    }
    // Undersea cables, data centers and dams start off in the same way.
    if storage_get("gd_infra_seen").is_none() {
        off.extend(infra::KEYS.map(String::from));
    }
    // The layers of hazmap.rs start off in the same way.
    if storage_get("gd_hazmap_seen").is_none() {
        off.extend(hazmap::KEYS.map(String::from));
    }
    // Wildlife sightings start off in the same way.
    if storage_get("gd_wildlife_seen").is_none() {
        off.insert("wildlife".into());
    }
    // Airport weather and flight hazard areas start off in the same way.
    if storage_get("gd_avwx_seen").is_none() {
        off.extend(avwx::KEYS.map(String::from));
    }
    let quiet = storage_get("gd_quiet").as_deref() == Some("1");
    let app = Rc::new(RefCell::new(App {
        view: first_view,
        fly: None,
        // A shared view stays put; a fresh start turns slowly.
        spin: !had_hash,
        last_input: 0.0,
        data: None,
        got_at: 0.0,
        latency: 0.0,
        countries: vec![],
        states: vec![],
        cities: vec![],
        land: vec![],
        borders: vec![],
        state_lines: vec![],
        off,
        mil_only: storage_get("gd_mil_only").as_deref() == Some("1"),
        gnss: vec![],
        mode: 0,
        selected: None,
        sel_sat: None,
        sel_plane: None,
        target: None,
        follow: false,
        trails: track::Trails::default(),
        glides: track::Glides::default(),
        last_trail: 0.0,
        near: None,
        near_km: storage_get("gd_near_km").and_then(|k| k.parse::<f64>().ok()).filter(|k| ui::NEAR_KM.contains(k)).unwrap_or(250.0),
        pending_track: sh.track.clone(),
        pending_inspect: sh.inspect.clone(),
        infra: infra::Infra::default(),
        hazmap: hazmap::Hazmap::default(),
        pending_near: sh.near,
        pending_near_at: sh.near_at,
        rotating: false,
        gate: {
            let mut g = Gate::new();
            g.tuning = globe_core::alerts::Tuning::parse(&storage_get("gd_tuning").unwrap_or_default());
            g
        },
        primed: false,
        quiet,
        hits: vec![],
        ui,
        ground: {
            let t_ground = js_sys::Date::now();
            let g = earth.as_ref().and_then(|g| match ground::Ground::new(g.context()) {
                Ok(x) => Some(x),
                Err(e) => {
                    web_sys::console::warn_1(&format!("3D close-up off: {e}").into());
                    None
                }
            });
            // Start-up timing for the CI feature test (console.debug only).
            let now = js_sys::Date::now();
            web_sys::console::debug_1(
                &format!("timing: globe GPU {:.0} ms, close-up GPU {:.0} ms", t_ground - t_gl, now - t_ground).into(),
            );
            g
        },
        earth,
        attrib,
        load3d,
        load3d_text: String::new(),
        big3d,
        big3d_text: "",
        attrib_extra: String::new(),
        tex_started: HashSet::new(),
        gl_canvas,
        canvas: overlay,
        ctx,
        dpr: 1.0,
        frame_ms: 16.0,
        lean: false,
        gl_scale: 1.0,
        last_frame: 0.0,
        last_hud: 0.0,
        drag: None,
        moved: false,
        // Sound starts off; the SOUND button in the menu turns it on.
        muted: storage_get("gd_muted").as_deref() != Some("0"),
        audio: None,
        hash_dirty: false,
        last_hash: 0.0,
        toasts: vec![],
        more: None,
        since: vec![],
        hud_boxes: vec![],
        sel_ship: None,
        sel_misc: None,
        cam: None,
        wind: layers::WindField::default(),
        clouds_started: HashSet::new(),
        radar_asked: 0,
        last_3d: 0.0,
        stand: follow::Follow::default(),
        cloud_at: None,
        cloud_follow_latest: true,
        cloud_play: false,
        cloud_step_at: 0.0,
        replay: None,
        away: vec![],
        away_since: 0.0,
        file_mode: false,
        dossier_ring: None,
        measure: None,
        draw: draw::Draw::load(),
        trip: route::Trip::default(),
        cams: CamList::default(),
        cam_pic_at: 0.0,
        hover: None,
        snap: (String::new(), 0.0),
        hover_snap: (String::new(), 0.0),
        fx_low: false,
        calm_motion: false,
        fly_label: String::new(),
        acquire_text: String::new(),
        acquire_until: 0.0,
        ops: false,
        talk: talk::Talk::load(),
    }));
    {
        let mut a = app.borrow_mut();
        a.set_mode(mode);
        let off = a.off.clone();
        for (k, row, _) in &a.ui.layer_rows {
            ui::set_class(row, "on", !off.contains(k));
        }
        ui::set_class(&a.ui.mil_row.0, "on", a.mil_only);
        let spin = a.spin;
        if let Some(b) = a.ui.button("spin") {
            ui::set_class(b, "on", spin);
        }
        if let Some(b) = a.ui.button("quiet") {
            ui::set_class(b, "on", quiet);
        }
        let muted = a.muted;
        if let Some(b) = a.ui.button("mute") {
            b.set_text_content(Some(if muted { "SOUND OFF" } else { "SOUND ON" }));
            ui::set_class(b, "on", !muted);
        }
    }
    APP.with(|s| *s.borrow_mut() = Some(app.clone()));
    wire(&app);
    talk::wire(&app);
    draw::wire(&app);
    sentinel::wire(&app);
    wasm_bindgen_futures::spawn_local(load_places(app.clone()));
    {
        let a = app.clone();
        wasm_bindgen_futures::spawn_local(async move { talk::refresh_voice(&a).await });
    }
    wasm_bindgen_futures::spawn_local(poll(app.clone()));
    wasm_bindgen_futures::spawn_local(poll_cams(app.clone()));

    // The draw loop.
    type FrameCb = Closure<dyn FnMut(f64)>;
    let f: Rc<RefCell<Option<FrameCb>>> = Rc::new(RefCell::new(None));
    let g = f.clone();
    let a = app.clone();
    *g.borrow_mut() = Some(Closure::new(move |t: f64| {
        if let Ok(mut s) = a.try_borrow_mut() {
            s.frame(t);
        }
        if let Some(cb) = f.borrow().as_ref() {
            window().request_animation_frame(cb.as_ref().unchecked_ref()).ok();
        }
    }));
    window().request_animation_frame(g.borrow().as_ref().unwrap().as_ref().unchecked_ref())?;
    Ok(())
}

/// Runs a closure on the app, if it has started and is not busy.
fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|s| {
        if let Some(a) = s.borrow().as_ref() {
            if let Ok(mut a) = a.try_borrow_mut() {
                f(&mut a);
            }
        }
    });
}

/// The opening move after the start-up screen: the Earth turns in from the
/// side and settles where the view starts. Skipped for a shared view, and
/// when less motion is asked for.
#[wasm_bindgen]
pub fn intro() {
    with_app(|a| {
        if a.calm_motion || a.fx_low || a.fly.is_some() || a.target.is_some() || a.pending_track.is_some() {
            return;
        }
        let v = &a.view;
        let (lat, lon, z, h, t) = (v.lat, v.lon, v.zoom, v.hdg, v.tilt);
        a.view.set(lat - 8.0, wrap_lon(lon - 70.0), view::MIN_ZOOM);
        a.fly_full(lat, lon, z, h, t);
        if let Some(f) = a.fly.as_mut() {
            f.dur = 2400.0;
            f.label.clear();
        }
    });
}

/// "Reduce effects" from the menu (`low`), and the OS asking for less
/// motion (`calm`): no snap-on, no turning ticks, short flat camera moves.
#[wasm_bindgen]
pub fn set_effects(low: bool, calm: bool) {
    with_app(|a| {
        a.fx_low = low;
        a.calm_motion = calm;
    });
}

/// The line under a close-up while its map pieces arrive: empty once most are in.
const ATTRIB: &str =
    "3D MAP © OPENSTREETMAP CONTRIBUTORS · OPENFREEMAP · OPENMAPTILES · TERRAIN: MAPZEN · USGS · NOAA · COPERNICUS AND OTHERS (SEE CREDITS) · IMAGERY: NASA GIBS";

fn load3d_line((drawn, wanted, loading, failed): (usize, usize, usize, usize)) -> String {
    if wanted == 0 || drawn * 10 >= wanted * 9 {
        return String::new();
    }
    if loading == 0 && failed > 0 {
        return if drawn == 0 {
            "3D map isn't available for this spot right now".into()
        } else {
            format!("3D map: {drawn} of {wanted} pieces here, the rest aren't available right now")
        };
    }
    format!("Loading 3D map · {drawn} of {wanted}")
}

/// True for a .globe file saved by the removed demo mode: its data was made up
/// (marked `demo` or `sample` by older versions), so it is not opened as a replay.
fn made_up(text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return false };
    let marked = |x: &serde_json::Value| x.get("sample").and_then(|s| s.as_bool()) == Some(true);
    let list = |path: &str| v.pointer(path).and_then(|a| a.as_array()).is_some_and(|a| a.iter().any(marked));
    v.pointer("/data/demo").and_then(|d| d.as_bool()) == Some(true) || list("/data/events") || list("/data/side")
}

#[cfg(test)]
mod tests {
    #[test]
    fn detection_boxes_stay_few_on_the_whole_globe() {
        use super::{box_budget, boxed_kind, label_keepout};
        // Headlines are pinned to a country, not a spot, so they get no box.
        assert!(!boxed_kind("news") && !boxed_kind("weather"));
        for k in ["quake", "river", "volcano", "buoy", "aurora", "storm", "tsunami", "squawk"] {
            assert!(boxed_kind(k), "{k}");
        }
        assert_eq!(super::alert_word("wxalert"), "WEATHER WARNING");
        assert_eq!(super::alert_word("river"), "RIVER FLOOD");
        assert_eq!(super::alert_word("lightning"), "LIGHTNING");
        let (whole, per) = box_budget(1.0, 1600.0);
        let (close, _) = box_budget(8.0, 1600.0);
        let (phone, _) = box_budget(1.0, 390.0);
        assert!(whole <= 4 && per <= 2 && close > whole && phone < whole);
        // Screen boxes (left, top, right, bottom) become (x, y, w, h).
        assert_eq!(label_keepout(&[[10.0, 20.0, 110.0, 70.0]]), vec![[10.0, 20.0, 100.0, 50.0]]);
    }

    #[test]
    fn every_layer_in_the_list_has_a_spoken_name() {
        let spoken = globe_core::command::layer_keys();
        for (key, name, _) in crate::ui::LAYERS {
            assert!(spoken.contains(key), "no spoken name for the {name} layer ({key})");
        }
    }

    #[test]
    fn old_demo_files_are_spotted() {
        assert!(made_up(r#"{"format":"globe-dashboard-replay","data":{"demo":true,"events":[]}}"#));
        assert!(made_up(r#"{"format":"globe-dashboard-replay","data":{"events":[{"id":"sample-q1","sample":true}]}}"#));
        assert!(!made_up(r#"{"format":"globe-dashboard-replay","data":{"events":[{"id":"usgs-1"}]}}"#));
    }
    use super::{flight_plan, live_words, load3d_line, made_up, pick_key, plane_flags, Pick};

    #[test]
    fn camera_flights_rise_on_long_jumps_and_stay_short_when_calm() {
        // New York to Tokyo, both close up: a long flight that pulls back on the way.
        let (dur, hop) = flight_plan([40.7, -74.0, 7.0, 0.0, 0.0], [35.7, 139.7, 7.0, 0.0, 0.0], false);
        assert!(hop > 1.0, "pulls back: {hop}");
        assert!((2000.0..=3200.0).contains(&dur), "takes a moment: {dur}");
        // A short hop across town: a glide, no pull-back.
        let (dur, hop) = flight_plan([40.7, -74.0, 7.0, 0.0, 0.0], [40.8, -73.9, 7.0, 0.0, 0.0], false);
        assert_eq!(hop, 0.0);
        assert!(dur < 1200.0, "{dur}");
        // Less motion asked for: short and flat.
        assert_eq!(flight_plan([40.7, -74.0, 7.0, 0.0, 0.0], [35.7, 139.7, 7.0, 0.0, 0.0], true), (350.0, 0.0));
    }

    #[test]
    fn reticle_keys_tell_picks_apart() {
        assert_eq!(pick_key(&Pick::Plane("a1b2c3".into())), "plane:a1b2c3");
        assert_eq!(pick_key(&Pick::Sat(25544)), "sat:25544");
        assert_ne!(pick_key(&Pick::Ship("1".into())), pick_key(&Pick::Event("1".into())));
    }
    use globe_core::model::{GlobeData, Plane, SourceStatus};

    #[test]
    fn emergency_squawk_shows_on_the_plane_card() {
        let pl = Plane { id: "a1b2c3".into(), sqk: "7700".into(), country: "United Kingdom".into(), ..Default::default() };
        let f = plane_flags(&pl);
        assert!(f.contains(&("SQUAWK".to_string(), "7700".to_string())), "{f:?}");
        assert!(f.contains(&("ALERT".to_string(), "GENERAL EMERGENCY".to_string())), "{f:?}");
        let quiet = plane_flags(&Plane { sqk: "1200".into(), ..Default::default() });
        assert_eq!(quiet, vec![("SQUAWK".to_string(), "1200".to_string())]);
        assert!(plane_flags(&Plane { mil: true, ..Default::default() }).contains(&("FLAGGED".to_string(), "MILITARY".to_string())));
    }

    fn with(feeds: &[(&str, &str, &str)]) -> GlobeData {
        let mut d = GlobeData::default();
        for (k, group, status) in feeds {
            d.sources.insert(k.to_string(), SourceStatus { group: group.to_string(), status: status.to_string(), ..Default::default() });
        }
        d
    }

    #[test]
    fn live_chip_says_when_nothing_live_loaded() {
        let down = with(&[("quakes", "world", "error"), ("news", "world", "error"), ("imagery", "world", "ok"), ("city3d", "Map", "ok")]);
        assert_eq!(live_words(&down), ("NO LIVE DATA YET: CHECK YOUR CONNECTION".to_string(), true));
        let up = with(&[("quakes", "world", "ok"), ("news", "world", "error")]);
        assert_eq!(live_words(&up), ("LIVE".to_string(), false));
        let old = with(&[("quakes", "world", "stale"), ("news", "world", "error")]);
        assert!(live_words(&old).1 && live_words(&old).0.contains("LAST SAVED"));
        assert_eq!(live_words(&with(&[("quakes", "world", "loading"), ("radio", "home", "off")])).0, "LOADING LIVE FEEDS");
        let mut rec = with(&[("quakes", "world", "ok")]);
        rec.recorded_at = 1_797_328_800_000.0;
        assert_eq!(live_words(&rec), ("RECORDED 2026-12-15 10:00 UTC · NOT LIVE".to_string(), true));
    }

    #[test]
    fn loading_line_says_what_is_happening() {
        assert_eq!(load3d_line((0, 0, 0, 0)), "");
        assert_eq!(load3d_line((12, 50, 8, 0)), "Loading 3D map · 12 of 50");
        assert_eq!(load3d_line((46, 50, 4, 0)), "");
        assert_eq!(load3d_line((0, 50, 0, 50)), "3D map isn't available for this spot right now");
        assert!(load3d_line((20, 50, 0, 30)).contains("20 of 50"));
    }

    #[test]
    fn a_camera_finds_its_feed_by_the_longest_key() {
        let mut feeds = std::collections::HashMap::new();
        for k in ["cam-nz", "cam-nz-volc", "cam-usgs"] {
            feeds.insert(k.to_string(), crate::CamFeed { label: k.to_string(), ..Default::default() });
        }
        assert_eq!(crate::cam_feed(&feeds, "cam-nz-volc-ngauruhoe").map(|f| f.label.as_str()), Some("cam-nz-volc"));
        assert_eq!(crate::cam_feed(&feeds, "cam-nz-00123").map(|f| f.label.as_str()), Some("cam-nz"));
        assert_eq!(crate::cam_feed(&feeds, "cam-usgs-akutan_aksd").map(|f| f.label.as_str()), Some("cam-usgs"));
        assert!(crate::cam_feed(&feeds, "cam-nzx-1").is_none());
    }

    #[test]
    fn camera_links() {
        let s = crate::parse_hash("#v=51.6,-0.01,5,0,0,0&inspect=cam:cam-tfl-00002.00865").unwrap();
        assert_eq!(s.inspect.as_deref(), Some("cam:cam-tfl-00002.00865"));
        assert!(crate::parse_hash("#v=1,2,3&inspect=cam:x<y").unwrap().inspect.is_none());
        assert_eq!(crate::parse_hash("#v=1,2,3&inspect=dam:NV10122").unwrap().inspect.as_deref(), Some("dam:NV10122"));
        assert_eq!(crate::parse_hash("#v=1,2,3&inspect=bike:yvr-0008").unwrap().inspect.as_deref(), Some("bike:yvr-0008"));
    }

    #[test]
    fn reads_shared_links() {
        let s = crate::parse_hash("#v=40.7,-74,6,4,30,45&track=plane:a1b2c3&inspect=sat:25544&near=250").unwrap();
        assert_eq!(s.inspect.as_deref(), Some("sat:25544"));
        assert_eq!((s.lat, s.lon, s.zoom, s.mode, s.hdg, s.tilt), (40.7, -74.0, 6.0, 4, 30.0, 45.0));
        assert_eq!(s.track.as_deref(), Some("plane:a1b2c3"));
        assert_eq!(s.near, Some(250.0));
        let old = crate::parse_hash("#v=1,2,3").unwrap();
        assert_eq!((old.mode, old.hdg, old.tilt, old.track, old.near), (0, 0.0, 0.0, None, None));
        let bad = crate::parse_hash("#v=1,2,3&track=boat:9&near=99999").unwrap();
        assert!(bad.track.is_none() && bad.near.is_none());
        assert!(crate::parse_hash("#v=1,2").is_none());
        assert_eq!(crate::flight_level(10_668.0, true), "FL350");
        assert_eq!(crate::short("abcdef", 4), "abc…");
    }

    #[test]
    fn close_up_links_open_on_the_same_street() {
        let far = crate::view_hash(40.70651, -74.01094, 6.0, 0, 0.0, 0.0);
        assert_eq!(far, "#v=40.707,-74.011,6.00,0");
        let h = crate::view_hash(40.70651, -74.01094, 30_000.0, 2, 30.0, 70.0);
        let s = crate::parse_hash(&h).unwrap();
        assert!(crate::distance_km(s.lat, s.lon, 40.70651, -74.01094) < 0.002, "{h}");
        assert_eq!((s.zoom, s.mode, s.hdg, s.tilt), (30_000.0, 2, 30.0, 70.0));
    }

    #[test]
    fn nearby_circles_travel_with_the_link() {
        let near = |n: &str| crate::parse_hash(&format!("#v=1,2,3{n}")).map(|s| (s.near, s.near_at)).unwrap();
        let link = crate::near_hash(50.0, (60.17, 24.94), Some((40.7, -74.0)));
        assert_eq!(near(&link), (Some(50.0), Some((60.17, 24.94))));
        assert_eq!(near(&crate::near_hash(0.5, (60.17, 24.94), None)).0, Some(0.5), "a small circle isn't dropped");
        assert_eq!(crate::near_hash(250.0, (40.7, -74.0), Some((40.7, -74.0))), "&near=250", "home stays out of the link");
        assert_eq!(near("&near=100"), (Some(100.0), None), "older links still open");
        assert_eq!(near("&near=100,95,0"), (Some(100.0), None));
    }

    #[test]
    fn the_camera_list_is_read_again_soon_while_feeds_load() {
        assert_eq!(crate::cams_wait_ms(None), 20_000);
        assert_eq!(crate::cams_wait_ms(Some(&with(&[("cam-tfl", "cameras", "loading"), ("quakes", "world", "ok")]))), 20_000);
        assert_eq!(crate::cams_wait_ms(Some(&with(&[("cam-tfl", "cameras", "ok"), ("cam-ge", "cameras", "error")]))), 900_000);
        assert_eq!(crate::cams_wait_ms(Some(&with(&[("cam-tfl", "cameras", "off"), ("quakes", "world", "loading")]))), 900_000);
    }

    #[test]
    fn only_dated_items_count_as_new_since_the_last_visit() {
        let e = |t: f64, kind: &str| crate::Event { t, level: 1, kind: kind.into(), fetched_at: 100_000.0, ..Default::default() };
        assert!(crate::new_since(&e(50_000.0, "quake"), 10_000.0, 110_000.0));
        assert!(!crate::new_since(&e(5_000.0, "quake"), 10_000.0, 110_000.0), "seen last time");
        assert!(!crate::new_since(&e(99_990.0, "river"), 10_000.0, 110_000.0), "a gauge dated by the fetch");
        assert!(!crate::new_since(&e(500_000.0, "wxalert"), 10_000.0, 110_000.0), "a warning for tomorrow");
    }

    /// CI checks the shaders with glslangValidator. This writes them out when asked.
    #[test]
    fn write_shaders_for_ci() {
        if let Ok(dir) = std::env::var("SHADER_OUT") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(format!("{dir}/earth.vert"), crate::gl::VERT).unwrap();
            std::fs::write(format!("{dir}/earth.frag"), crate::gl::FRAG).unwrap();
        }
        assert!(crate::gl::VERT.starts_with("#version 300 es"));
        assert!(crate::gl::FRAG.starts_with("#version 300 es"));
    }
}

/// A satellite's heading over the ground right now, from the next ten seconds of track.
fn sat_heading(s: &globe_core::model::Sat, t: f64) -> f64 {
    match (motion::along_track(&s.track, t), motion::along_track(&s.track, t + 10_000.0)) {
        (Some((a1, o1)), Some((a2, o2))) => {
            let (p1, p2, dl) = (a1 * globe_core::geo::RAD, a2 * globe_core::geo::RAD, (o2 - o1) * globe_core::geo::RAD);
            let y = dl.sin() * p2.cos();
            let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
            y.atan2(x).to_degrees().rem_euclid(360.0)
        }
        _ => 0.0,
    }
}

/// The card heading and credit for a train or bus, by the system that sent it.
fn vehicle_source(system: &str) -> (&'static str, &'static str) {
    let s = system.to_lowercase();
    if s.contains("subway") {
        ("NYC SUBWAY · MTA", "MTA")
    } else if s.contains("finland") {
        ("FINLAND TRAIN · FINTRAFFIC", "Fintraffic / digitraffic.fi, CC BY 4.0")
    } else if s.contains("ndov") {
        ("NETHERLANDS TRANSIT · NDOV", "ND-OV open data (CC0), NDOV loket best-effort KV6")
    } else if s.contains("netherlands") {
        ("NETHERLANDS TRANSIT · OVAPI", "OVapi (Stichting OpenGeo)")
    } else if s.contains("queensland") {
        ("QUEENSLAND TRANSIT · TRANSLINK", "Translink (Queensland Government), CC BY 4.0")
    } else if s.contains("norway") {
        ("NORWAY TRANSIT · ENTUR", "Data made available by Entur, NLOD")
    } else if s.contains("helsinki") {
        ("HELSINKI TRANSIT · HSL", "© HSL, CC BY 4.0 (live data)")
    } else if s.contains("adelaide") {
        ("ADELAIDE TRANSIT · ADELAIDE METRO", "Adelaide Metro – Department for Infrastructure and Transport, South Australia, CC BY 4.0")
    } else if s.contains("calgary") {
        ("CALGARY TRANSIT", "Contains information licensed under the Open Government Licence – City of Calgary")
    } else if s.contains("halifax") {
        ("HALIFAX TRANSIT", "Halifax Regional Municipality, Open Government Licence – Halifax")
    } else {
        ("BOSTON BUS · MBTA", "MBTA")
    }
}
