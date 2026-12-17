//! The globe page, all in Rust. `boot.js` only loads this module and calls `start`.

mod cam3;
mod city;
mod data;
mod fmt;
mod gl;
mod ground;
mod labels;
mod layers;
mod mesh;
mod models;
mod motion;
mod mvt;
mod net;
mod render;
mod search;
mod talk;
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
const TOAST_MS: f64 = 12_000.0;
const CAPTION: &str = "GLOBE//DASH · LIVE WORLD WATCH · PUBLIC FEEDS ONLY · ";

/// A camera move: lat, lon, zoom, heading, tilt.
struct Fly {
    from: [f64; 5],
    to: [f64; 5],
    t0: f64,
    dur: f64,
}

/// What a click landed on.
enum Pick {
    Event(String),
    Sat(u64),
    Plane(String),
    Ship(String),
    /// "radio:ID", "poi:ID" or "vehicle:ID": shown on a card, not tracked.
    Misc(String),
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
    pending_near: Option<f64>,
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
    /// The city model credit now added to the 3D map credit line.
    attrib_extra: String,
    tex_started: HashSet<String>,
    gl_canvas: HtmlCanvasElement,
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    dpr: f64,
    frame_ms: f64,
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
    /// Public road cameras, their feeds, and when the open card's picture last changed.
    cams: CamList,
    cam_pic_at: f64,
}

/// The page's clock. While the program plays a recording (PLAY_FROM), boot.js
/// starts it at the moment the recording was made.
fn now() -> f64 {
    js_sys::Date::now()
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

/// "#v=40.68,-73.84,2.0,1,30,45&track=plane:a1b2c3&near=250" -> view, sensor, heading, tilt,
/// what is tracked and the Nearby radius.
fn read_hash() -> Option<Shared> {
    let h = window().location().hash().ok()?;
    parse_hash(&h)
}

/// "cam:<id>" with an id made only of letters, digits, '.', '_' and '-'.
fn is_cam_key(k: &str) -> bool {
    k.strip_prefix("cam:").is_some_and(|id| {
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
        mode: p.get(3).copied().unwrap_or(0.0).clamp(0.0, 4.0) as usize,
        hdg: p.get(4).copied().unwrap_or(0.0),
        tilt: p.get(5).copied().unwrap_or(0.0),
        ..Default::default()
    };
    for kv in parts {
        match kv.split_once('=') {
            Some(("track", t)) if Target::parse(t).is_some() => out.track = Some(t.to_string()),
            Some(("inspect", t)) if Target::parse(t).is_some() || is_cam_key(t) => out.inspect = Some(t.to_string()),
            Some(("near", k)) => out.near = k.parse::<f64>().ok().filter(|k| (10.0..=5000.0).contains(k)),
            _ => {}
        }
    }
    Some(out)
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
/// layers (Earth pictures, clouds, 3D tiles) don't count as live data.
fn live_words(d: &GlobeData) -> (String, bool) {
    if d.recorded_at > 0.0 {
        return (format!("RECORDED {} · NOT LIVE", fmt::utc_stamp(d.recorded_at)), true);
    }
    let feeds: Vec<&str> = d
        .sources
        .iter()
        .filter(|(k, s)| !matches!(k.as_str(), "imagery" | "clouds" | "city3d") && s.group != "Map" && s.status != "off")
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
        !self.off.contains(e.kind.as_str())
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
        self.fly = Some(Fly { from: [v.lat, v.lon, v.zoom, v.hdg, v.tilt], to, t0: now(), dur: 1400.0 });
        self.last_input = now();
        self.hash_dirty = true;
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
            self.note(&format!("{} ALERTS ARE BACK TO NORMAL.", e.kind.to_uppercase()));
        }
        self.save_tuning();
        if fly {
            let z = self.view.zoom.max(2.2);
            self.fly_to(e.lat, e.lon, z);
        }
    }

    fn plane(&self, id: &str) -> Option<&Plane> {
        self.data.as_ref()?.planes.iter().find(|p| p.id == id)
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
            for pl in &d.planes {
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
            self.fly_to(lat, lon, z);
        }
        self.refresh_card();
        let name = self.target_name();
        self.note(&format!("TRACKING {}", name.to_uppercase()));
        self.hash_dirty = true;
    }

    /// X: click two places to get the distance and heading between them.
    fn toggle_measure(&mut self) {
        if self.measure.take().is_some() {
            self.note("MEASURE OFF");
        } else {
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
            let air: Vec<&Plane> = d.planes.iter().filter(|p| p.alt_m > 300.0).collect();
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
            self.note("TRACKING OFF");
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
        self.ui.show_inspect(&self.inspect_plane(&pl));
        if fly {
            let (lat, lon) = self.plane_pos(&pl, now());
            let z = self.view.zoom.max(5.0);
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
        ui::Inspect {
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
        }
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
        let key = id.split('-').take(2).collect::<Vec<_>>().join("-");
        let feed = self.cams.feeds.get(&key).cloned().unwrap_or_default();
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
            kind: format!("ROAD CAMERA · {}", who.to_uppercase()),
            mood: "neutral".into(),
            title: c.1.clone(),
            fields: vec![
                ("POSITION".to_string(), globe_core::geo::format_lat_lon(c.2, c.3)),
                ("LICENSE".to_string(), short(&feed.license, 60)),
            ],
            note: format!("{}. A public camera that a road agency publishes; the picture is a still, not video.", feed.credit),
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
        self.ui.show_nearby(&n.label, n.km, &rows, self.miles());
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
            for pl in &d.planes {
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
            b.set_text_content(Some(if m { "MUTED" } else { "SOUND ON" }));
            ui::set_class(b, "on", !m);
        }
        storage_set("gd_muted", if m { "1" } else { "0" });
        if !m {
            // Browsers only allow sound after a click, which this is.
            if self.audio.is_none() {
                self.audio = web_sys::AudioContext::new().ok();
            }
            self.beep(660.0);
        }
    }

    /// A short, quiet tone for a big new alert.
    fn beep(&self, hz: f32) {
        if self.muted {
            return;
        }
        let Some(ac) = &self.audio else { return };
        let (Ok(osc), Ok(gain)) = (ac.create_oscillator(), ac.create_gain()) else { return };
        osc.frequency().set_value(hz);
        let t = ac.current_time();
        gain.gain().set_value(0.0);
        gain.gain().linear_ramp_to_value_at_time(0.06, t + 0.02).ok();
        gain.gain().linear_ramp_to_value_at_time(0.0, t + 0.22).ok();
        let node: &web_sys::AudioNode = osc.as_ref();
        if node.connect_with_audio_node(gain.as_ref()).is_err() {
            return;
        }
        let g: &web_sys::AudioNode = gain.as_ref();
        g.connect_with_audio_node(ac.destination().as_ref()).ok();
        let src: &web_sys::AudioScheduledSourceNode = osc.as_ref();
        src.start().ok();
        src.stop_with_when(t + 0.25).ok();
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
        if e.level >= 2 {
            self.beep(if e.level >= 3 { 880.0 } else { 660.0 });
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
        let mut h = format!("#v={:.3},{:.3},{:.2},{}", v.lat, v.lon, v.zoom, self.mode);
        if v.hdg.abs() > 0.05 || v.tilt > 0.05 {
            h.push_str(&format!(",{:.1},{:.1}", v.hdg, v.tilt));
        }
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
            h.push_str(&format!("&near={:.0}", n.km));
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

    fn open_passes(&mut self) {
        let Some(d) = &self.data else { return };
        let ids: HashSet<u64> = d.sats.iter().map(|s| s.id).collect();
        self.ui.show_passes(&d.passes, now(), &|id| ids.contains(&id));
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
            "radio" | "poi" | "vehicle" | "cam" => {
                self.select_misc(key);
                let cam = self.cams.cams.iter().find(|c| kind == "cam" && c.0 == id).map(|c| (c.2, c.3));
                let at = cam.or_else(|| {
                    self.data.as_ref().and_then(|d| match kind {
                        "radio" => d.radios.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
                        "poi" => d.pois.iter().find(|r| r.id == id).map(|r| (r.lat, r.lon)),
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
        self.cloud_follow_latest = false;
        self.cloud_at = None;
        self.replay = None;
        self.away = f.history.events.clone();
        self.away_since = f.history.span().map(|s| s.0).unwrap_or(0.0);
        self.apply(f.data);
        self.ui.live_chip.set_text_content(Some(&format!("REPLAY FILE · SAVED {} UTC · NOT LIVE", fmt::utc_clock(f.exported_at))));
        ui::set_class(&self.ui.live_chip, "warn", true);
        self.ui.show_away(&self.away, self.away_since, f.exported_at, true);
        self.start_replay();
    }

    fn apply(&mut self, d: GlobeData) {
        let t = now();
        let near = if (d.city3d || self.cam == Some("station")) && self.ground.is_some() { view::MAX_ZOOM } else { view::THREE_D };
        self.view.limit_zoom(near);
        self.prep_planes(&d, t);
        // Counts per layer.
        for (key, _, count) in &self.ui.layer_rows {
            let n = match key.as_str() {
                "sats" => d.sats.len(),
                "planes" => d.planes.len(),
                "ships" => d.ships.len(),
                "lightning" => d.strikes.len(),
                "clouds" => d.clouds.len(),
                "cones" => d.cones.len(),
                "transit" => d.vehicles.len(),
                "places" => d.pois.len(),
                "radio" => d.radios.len(),
                "cams" => self.cams.cams.len(),
                "borders" | "labels" | "grid" | "boxes" | "wind" => usize::MAX,
                k => d.events.iter().filter(|e| e.kind == k).count(),
            };
            count.set_text_content(Some(&if n == usize::MAX { String::new() } else { n.to_string() }));
        }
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
                let mut new: Vec<&Event> = d.events.iter().filter(|e| e.t > last && e.level >= 1 && e.kind != "weather").collect();
                new.sort_by_key(|e| std::cmp::Reverse(e.level));
                self.since = new.iter().map(|e| e.id.clone()).collect();
                if !self.since.is_empty() {
                    self.ui.since_chip.set_text_content(Some(&format!("SINCE YOU LAST LOOKED · {} NEW", self.since.len())));
                    ui::set_class(&self.ui.since_chip, "hidden", false);
                }
            }
            storage_set("gd_last_seen", &t.to_string());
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
            storage_set("gd_last_seen", &t.to_string());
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
        let cam_link = self.pending_inspect.as_deref().is_some_and(|k| k.starts_with("cam:"));
        if let Some(tg) = if cam_link { None } else { self.pending_inspect.take().and_then(|k| Target::parse(&k)) } {
            match tg {
                Target::Plane(id) => self.select_plane(&id, false),
                Target::Sat(id) => self.select_sat(id),
                Target::Event(id) => self.select(&id, false),
                Target::Ship(id) => self.select_ship(&id, false),
            }
        }
        if let Some(km) = self.pending_near.take() {
            let (lat, lon) = self.target_pos(t).unwrap_or((self.view.lat, self.view.lon));
            let label = if self.target.is_some() { self.target_name() } else { "View centre".into() };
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
            for c in [&self.canvas, &self.gl_canvas] {
                c.set_width((w * dpr) as u32);
                c.set_height((h * dpr) as u32);
            }
        }
    }

    fn frame(&mut self, t: f64) {
        let dt = if self.last_frame > 0.0 { t - self.last_frame } else { 16.0 };
        self.last_frame = t;
        self.frame_ms = self.frame_ms * 0.9 + dt * 0.1;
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
            let zoom = (f.from[2].ln() + (f.to[2].ln() - f.from[2].ln()) * e).exp();
            let (la, lo, h, ti) = (lerp(0), lerp(1), lerp(3), lerp(4));
            let done = k >= 1.0;
            self.view.set(la, lo, zoom);
            self.view.orient(h, ti);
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
        let show_clouds = !self.off.contains("clouds");
        let cloud_at = self.cloud_at;
        if let Some(g) = &mut self.earth {
            g.cloud = if show_clouds { cloud_at } else { None };
        }
        if !self.off.contains("wind") {
            if let Some(w) = self.data.as_ref().and_then(|d| d.wind.clone()) {
                self.wind.step(&w, dt / 1000.0);
            }
        }

        let (slat, slon) = subsolar_point(clock);
        let sun = to_vec(slat, slon);
        let dpr = self.dpr;
        let three_d = self.view.is_3d() && self.ground.is_some() && self.data.as_ref().is_some_and(|d| d.city3d);
        self.attrib.class_list().toggle_with_force("hidden", !three_d).ok();
        let objs = if three_d { self.model_objects(clock) } else { vec![] };
        if three_d {
            if let (Some(gr), Some(c)) = (self.ground.as_mut(), self.view.c3.as_ref()) {
                let mut c = c.clone();
                c.resize(self.view.w * dpr, self.view.h * dpr);
                let (day, night) = self.earth.as_ref().map(|g| (g.day_texture(), g.night_texture())).unwrap_or((None, None));
                gr.draw(&c, self.gl_canvas.width(), self.gl_canvas.height(), sun, day, night, self.mode as i32, clock / 1000.0, &objs);
            }
        } else if let Some(g) = &self.earth {
            let v = &self.view;
            g.draw(
                self.gl_canvas.width(),
                self.gl_canvas.height(),
                v.gx * dpr,
                v.gy * dpr,
                v.r() * dpr,
                &v.m,
                sun,
                self.mode as i32,
                clock / 1000.0,
            );
        }
        // Open city model credit, shown while their buildings are on screen.
        let extra = self.ground.as_ref().filter(|_| three_d).and_then(|g| g.map_credit()).unwrap_or_default();
        if extra != self.attrib_extra {
            let text = if extra.is_empty() { ATTRIB.to_string() } else { format!("{ATTRIB} · {extra}") };
            self.attrib.set_text_content(Some(&text));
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

        let p = render::Painter { ctx: &self.ctx, view: &self.view, t: clock, tags: Default::default() };
        p.clear(dpr);
        let has_photo = self.earth.as_ref().is_some_and(|g| g.has_day());
        if self.earth.is_none() {
            self.ctx.set_fill_style_str("#06121a");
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
            p.lines(&self.borders, "rgba(54,220,255,0.38)", 0.8);
            if self.view.zoom >= 2.6 {
                p.lines(&self.state_lines, "rgba(54,220,255,0.18)", 0.6);
            }
        }
        if !self.off.contains("labels") {
            let mut taken = self.hud_boxes.clone();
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
        if !self.talk.notes.is_empty() {
            let notes: Vec<(f64, f64, &str)> = self.talk.notes.iter().map(|n| (n.lat, n.lon, n.text.as_str())).collect();
            p.notes(&notes);
        }
        if let Some(n) = &self.near {
            let ring = motion::ring(n.lat, n.lon, n.km, 96);
            p.ring(&ring, &format!("NEARBY · {}", fmt::dist(n.km, self.miles())));
        }
        let boxes = !self.off.contains("boxes");
        let miles = self.miles();
        if let Some(d) = &self.data {
            // Phase 3 layers, under the planes and pins.
            if !self.off.contains("cones") {
                p.cones(&d.cones);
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
            if !self.off.contains("places") {
                p.pois(&d.pois);
            }
            if !self.off.contains("transit") {
                let mark = self.sel_misc.as_deref().and_then(|k| k.strip_prefix("vehicle:"));
                p.vehicles(&d.vehicles, mark);
            }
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
                p.ships(&pts);
            }
            if let Some((la, lo, km)) = self.dossier_ring {
                if !self.ui.drawer.class_list().contains("hidden") {
                    p.dossier_ring(la, lo, km);
                }
            }
            if let Some(pts) = &self.measure {
                p.measure(pts);
            }
            let tracked_plane = match &self.target {
                Some(Target::Plane(id)) => Some(id.as_str()),
                _ => None,
            };
            let mut plane_pts: Vec<(f64, f64, f64, &Plane)> = Vec::new();
            if !self.off.contains("planes") && !d.planes.is_empty() {
                plane_pts = d
                    .planes
                    .iter()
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
                let marks: Vec<(f64, f64, f64, bool, f64)> = plane_pts
                    .iter()
                    .map(|&(la, lo, h, pl)| {
                        (la, lo, h, Some(pl.id.as_str()) == tracked_plane || self.sel_plane.as_deref() == Some(pl.id.as_str()), pl.alt_m)
                    })
                    .collect();
                p.planes(&marks);
            }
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
            }
            let evs: Vec<&Event> = self.shown_events(clock);
            p.events(&evs, if boxes { None } else { self.selected.as_deref() });
            p.home(d.home.lat, d.home.lon);

            if let Some((la, lo)) = self.target_pos(clock) {
                let (x, y, z) = self.view.project(to_vec(la, lo));
                if z > 0.0 {
                    let l2 = match &self.target {
                        Some(Target::Plane(id)) => self
                            .plane(id)
                            .map(|pl| format!("{} · {} · {:03.0}°", flight_level(pl.alt_m, miles), fmt::knots(pl.speed_ms), pl.hdg))
                            .unwrap_or_default(),
                        Some(Target::Sat(id)) => {
                            d.sats.iter().find(|s| s.id == *id).map(|s| format!("{} UP", fmt::dist(s.alt_km, miles))).unwrap_or_default()
                        }
                        Some(Target::Ship(id)) => self
                            .ship(id)
                            .map(|s| format!("{} · {:.1} KT · {:03.0}°", s.kind.to_uppercase(), s.sog, s.cog))
                            .unwrap_or_default(),
                        _ => globe_core::geo::format_lat_lon(la, lo),
                    };
                    p.tag_box(x, y, 16.0, "#ffffff", &format!("TRK · {}", short(&self.target_name(), 22).to_uppercase()), &l2, true);
                }
            }
            // Detection boxes: big events, nearby planes up close, the selected item and the lock-on.
            if boxes {
                let on_screen = |x: f64, y: f64, z: f64| z > 0.0 && x > 0.0 && y > 0.0 && x < self.view.w && y < self.view.h;
                // The selected item.
                let sel: Option<(f64, f64, String, String)> = if let Some(id) = &self.selected {
                    self.event(id).map(|e| (e.lat, e.lon, e.kind.to_uppercase(), short(&e.title, 26)))
                } else if let Some(id) = &self.sel_plane {
                    plane_pts.iter().find(|p| &p.3.id == id).map(|&(la, lo, _, pl)| {
                        (
                            la,
                            lo,
                            format!("SEL · {}", if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() }),
                            format!("{} · {}", flight_level(pl.alt_m, miles), fmt::knots(pl.speed_ms)),
                        )
                    })
                } else if let Some(id) = self.sel_sat {
                    sat_now.iter().find(|s| s.0 == id).map(|s| (s.2, s.3, "SEL · SAT".to_string(), s.1.clone()))
                } else if let Some(sh) = self.sel_ship.as_deref().and_then(|id| d.ships.iter().find(|x| x.id == id)) {
                    let (la, lo) = layers::ship_pos(sh, clock);
                    Some((la, lo, format!("SEL · {}", ship_name(sh)), format!("{} · {:.1} KT", sh.kind.to_uppercase(), sh.sog)))
                } else {
                    None
                };
                if let Some((la, lo, l1, l2)) = sel {
                    let (x, y, z) = self.view.project(to_vec(la, lo));
                    if z > 0.0 && self.target.is_none() {
                        p.tag_box(x, y, 14.0, render::CYAN, &l1, &l2, false);
                    }
                }
                let mut big: Vec<&&Event> = evs.iter().filter(|e| e.level >= 2 && e.kind != "weather").collect();
                big.sort_by_key(|e| std::cmp::Reverse(e.level));
                let mut n = 0;
                for e in big {
                    let (x, y, z) = self.view.project(to_vec(e.lat, e.lon));
                    if !on_screen(x, y, z) || self.selected.as_deref() == Some(e.id.as_str()) {
                        continue;
                    }
                    let col = fmt::mood_color(&e.mood);
                    let l1 = format!("{} · {}", e.kind.to_uppercase(), fmt::level_word(e.level));
                    p.tag_box(x, y, 9.0 + e.level as f64, col, &l1, &short(&e.title, 26), false);
                    n += 1;
                    if n >= 8 {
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
        if !three_d {
            // The glass look has its own title; the turning caption only adds clutter there.
            let mixed = ui::doc().body().is_some_and(|b| b.class_list().contains("mixed"));
            p.reticle(if mixed { "" } else { CAPTION });
        }
        p.frame();
        if self.mode == 3 {
            p.scanlines();
        }

        // Expire alert cards.
        let mut i = 0;
        while i < self.toasts.len() {
            if self.toasts[i].1 < clock {
                let (el, _) = self.toasts.remove(i);
                // An alert that went by without a click teaches the tuning.
                if let (Some(kind), None) = (el.get_attribute("data-kind"), el.get_attribute("data-opened")) {
                    if self.gate.tuning.ignored(&kind) {
                        self.note(&format!("FEWER {} ALERTS NOW: THE LAST FEW WENT UNOPENED. OPEN ONE TO UNDO.", kind.to_uppercase()));
                    }
                    self.save_tuning();
                }
                el.remove();
            } else {
                i += 1;
            }
        }
        self.tick_scenes(clock);
        if clock - self.last_hud > 250.0 {
            self.last_hud = clock;
            self.hud(clock);
            self.hud_boxes = hud_boxes(&self.ui.root);
        }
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
            let text = if self.follow { format!("◎ TRACKING {name} · STOP") } else { format!("◎ {name} · FOLLOW") };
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
            for pl in &d.planes {
                let (la, lo) = self.plane_pos(pl, t);
                let (px, py, z) = self.view.project_alt(to_vec(la, lo), pl.alt_m);
                consider(px, py, z, 10.0, 0.0, Pick::Plane(pl.id.clone()));
            }
        }
        best.map(|b| b.1)
    }
}

/// Where the panels, corners, cards and alerts sit on screen right now.
fn hud_boxes(root: &HtmlElement) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    let Ok(list) = root.query_selector_all(".panel, .hud > *, .status, .card:not(.hidden), .toast") else { return out };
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
    let onload = Closure::<dyn FnMut()>::new(move || {
        let mut a = app.borrow_mut();
        if let Some(g) = a.earth.as_mut() {
            if let Err(e) = g.set_texture(&which, &img2) {
                web_sys::console::warn_1(&format!("Earth picture {which}: {e}").into());
            }
        }
    });
    img.set_onload(Some(onload.as_ref().unchecked_ref()));
    onload.forget();
    img.set_src(&format!("/tex/{name}"));
}

/// Loads one cloud picture by its time.
fn load_cloud(t: i64) {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    let img = HtmlImageElement::new().expect("image");
    let img2 = img.clone();
    let onload = Closure::<dyn FnMut()>::new(move || {
        let mut a = app.borrow_mut();
        if let Some(g) = a.earth.as_mut() {
            if let Err(e) = g.set_cloud(t, &img2) {
                web_sys::console::warn_1(&format!("Cloud picture {t}: {e}").into());
            }
        }
    });
    img.set_onload(Some(onload.as_ref().unchecked_ref()));
    onload.forget();
    img.set_src(&format!("/tex/clouds-{t}"));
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
    match net::get_text("/api/globe").await {
        Ok((200, body)) => match serde_json::from_str::<GlobeData>(&body) {
            Ok(d) => {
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

/// Reads the road camera list now and every 15 minutes (it changes slowly).
async fn poll_cams(app: Rc<RefCell<App>>) {
    loop {
        if !app.borrow().file_mode {
            if let Ok((200, body)) = net::get_text("/api/cameras").await {
                if let Ok(list) = serde_json::from_str::<CamList>(&body) {
                    let mut a = app.borrow_mut();
                    a.cams = list;
                    // A shared link that opens a camera's card, once the cameras are here.
                    if let Some(k) = a.pending_inspect.take_if(|k| k.starts_with("cam:")) {
                        a.select_misc(&k);
                    }
                    let n = a.cams.cams.len().to_string();
                    if let Some((_, _, count)) = a.ui.layer_rows.iter().find(|r| r.0 == "cams") {
                        count.set_text_content(Some(&n));
                    }
                }
            }
        }
        sleep(15 * 60_000).await;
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
            let over = s.pick(x, y).is_some();
            ui::set_class(&s.ui.root, "pointing", over);
        }
    });
    let a = app.clone();
    listen::<web_sys::PointerEvent>(ct, "pointerup", move |e| {
        let mut s = a.borrow_mut();
        s.drag = None;
        if !s.moved && !s.rotating && !s.measure_click(e.client_x() as f64, e.client_y() as f64) {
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
        if let Some((lat, lon)) = s.view.unproject(e.client_x() as f64, e.client_y() as f64) {
            let z = s.view.zoom * 2.5;
            s.fly_to(lat, lon, z);
        }
    });

    // Buttons, layers, sensor modes, alert cards, the detail card: one listener.
    let a = app.clone();
    listen::<web_sys::MouseEvent>(ui_root.as_ref(), "click", move |e| {
        let ev: &web_sys::Event = e.as_ref();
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
                "close-answer" => s.ui.hide_answer(),
                _ => ui::set_class(&s.ui.credits, "hidden", true),
            }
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
                s.fly_to(h.lat, h.lon, h.zoom);
                s.ui.search.set_value("");
                ui::clear(&s.ui.results);
                s.hits.clear();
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
                "passes" => s.open_passes(),
                "voice" => {
                    drop(s);
                    wasm_bindgen_futures::spawn_local(talk::open_panel(a.clone()));
                    return;
                }
                "scenes" => s.ui.show_scenes(&s.talk.scenes, s.talk.playing.is_some()),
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

    // Search as you type; Enter picks the first match.
    let input = app.borrow().ui.search.clone();
    let a = app.clone();
    listen::<web_sys::Event>(input.as_ref(), "input", move |_| {
        let mut s = a.borrow_mut();
        let q = s.ui.search.value();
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
        if typing || e.ctrl_key() || e.meta_key() || e.alt_key() {
            return;
        }
        let mut s = a.borrow_mut();
        let (lat, lon, z) = (s.view.lat, s.view.lon, s.view.zoom);
        let (h, ti) = (s.view.hdg, s.view.tilt);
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
                if s.measure.take().is_some() {
                    s.note("MEASURE OFF");
                    return;
                }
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
            "g" | "G" => s.random_plane(),
            "q" | "Q" => {
                let q = !s.quiet;
                s.set_quiet(q);
            }
            "1" | "2" | "3" | "4" | "5" => s.set_mode(e.key().parse::<usize>().unwrap_or(1) - 1),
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
            "f" | "F" => {
                if let Some(tg) = s.target.clone() {
                    s.track(tg);
                }
            }
            "+" | "=" => s.view.set(lat, lon, z * 1.3),
            "-" | "_" => s.view.set(lat, lon, z / 1.3),
            _ => return,
        }
        s.input();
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
    let attrib = ui::el("div", "attrib hidden", ATTRIB);
    root.append_child(&attrib)?;
    let load3d = ui::el("div", "load3d hidden", "");
    load3d.set_attribute("role", "status").ok();
    root.append_child(&load3d)?;
    let ctx: CanvasRenderingContext2d = overlay.get_context("2d")?.ok_or("no 2d")?.dyn_into()?;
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
    let off: HashSet<String> =
        storage_get("gd_layers_off").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect();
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
        pending_near: sh.near,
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
        ground: earth.as_ref().and_then(|g| match ground::Ground::new(g.context()) {
            Ok(x) => Some(x),
            Err(e) => {
                web_sys::console::warn_1(&format!("3D close-up off: {e}").into());
                None
            }
        }),
        earth,
        attrib,
        load3d,
        load3d_text: String::new(),
        attrib_extra: String::new(),
        tex_started: HashSet::new(),
        gl_canvas,
        canvas: overlay,
        ctx,
        dpr: 1.0,
        frame_ms: 16.0,
        last_frame: 0.0,
        last_hud: 0.0,
        drag: None,
        moved: false,
        // Sound starts off; the MUTED button turns it on.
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
        cams: CamList::default(),
        cam_pic_at: 0.0,
        talk: talk::Talk::load(),
    }));
    {
        let mut a = app.borrow_mut();
        a.set_mode(mode);
        let off = a.off.clone();
        for (k, row, _) in &a.ui.layer_rows {
            ui::set_class(row, "on", !off.contains(k));
        }
        let spin = a.spin;
        if let Some(b) = a.ui.button("spin") {
            ui::set_class(b, "on", spin);
        }
        if let Some(b) = a.ui.button("quiet") {
            ui::set_class(b, "on", quiet);
        }
        let muted = a.muted;
        if let Some(b) = a.ui.button("mute") {
            b.set_text_content(Some(if muted { "MUTED" } else { "SOUND ON" }));
            ui::set_class(b, "on", !muted);
        }
    }
    APP.with(|s| *s.borrow_mut() = Some(app.clone()));
    wire(&app);
    talk::wire(&app);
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
    fn old_demo_files_are_spotted() {
        assert!(made_up(r#"{"format":"globe-dashboard-replay","data":{"demo":true,"events":[]}}"#));
        assert!(made_up(r#"{"format":"globe-dashboard-replay","data":{"events":[{"id":"sample-q1","sample":true}]}}"#));
        assert!(!made_up(r#"{"format":"globe-dashboard-replay","data":{"events":[{"id":"usgs-1"}]}}"#));
    }
    use super::{live_words, load3d_line, made_up, plane_flags};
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
    fn camera_links() {
        let s = crate::parse_hash("#v=51.6,-0.01,5,0,0,0&inspect=cam:cam-tfl-00002.00865").unwrap();
        assert_eq!(s.inspect.as_deref(), Some("cam:cam-tfl-00002.00865"));
        assert!(crate::parse_hash("#v=1,2,3&inspect=cam:x<y").unwrap().inspect.is_none());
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
    } else if s.contains("netherlands") {
        ("NETHERLANDS TRANSIT · OVAPI", "OVapi (Stichting OpenGeo)")
    } else if s.contains("queensland") {
        ("QUEENSLAND TRANSIT · TRANSLINK", "Translink (Queensland Government), CC BY 4.0")
    } else if s.contains("norway") {
        ("NORWAY TRANSIT · ENTUR", "Data made available by Entur, NLOD")
    } else {
        ("BOSTON BUS · MBTA", "MBTA")
    }
}
