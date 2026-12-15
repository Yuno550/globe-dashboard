//! The globe page, all in Rust. `boot.js` only loads this module and calls `start`.

mod data;
mod fmt;
mod gl;
mod labels;
mod motion;
mod net;
mod render;
mod search;
mod ui;
mod view;

use globe_core::alerts::Gate;
use globe_core::geo::{subsolar_point, to_vec, wrap_lon, Vec3};
use globe_core::model::{Event, GlobeData};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use ui::Ui;
use view::View;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, Element, HtmlCanvasElement, HtmlElement, HtmlImageElement};

const REFRESH_MS: i32 = 60_000;
const TOAST_MS: f64 = 12_000.0;
const CAPTION: &str = "GLOBE//DASH · LIVE WORLD WATCH · PUBLIC FEEDS ONLY · ";

struct Fly {
    from: (f64, f64, f64),
    to: (f64, f64, f64),
    t0: f64,
    dur: f64,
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
    gate: Gate,
    primed: bool,
    quiet: bool,
    hits: Vec<search::Hit>,
    ui: Ui,
    earth: Option<gl::EarthGl>,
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
}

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

/// "#v=40.68,-73.84,2.0,1" -> view and sensor mode.
fn read_hash() -> Option<(f64, f64, f64, usize)> {
    let h = window().location().hash().ok()?;
    let v = h.strip_prefix("#v=")?;
    let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
    if p.len() < 3 || !p.iter().all(|x| x.is_finite()) {
        return None;
    }
    Some((p[0], p[1], p[2], p.get(3).copied().unwrap_or(0.0).clamp(0.0, 4.0) as usize))
}

impl App {
    fn visible(&self, e: &Event) -> bool {
        !self.off.contains(e.kind.as_str())
    }

    fn event(&self, id: &str) -> Option<&Event> {
        self.data.as_ref()?.events.iter().find(|e| e.id == id)
    }

    fn input(&mut self) {
        self.last_input = now();
        self.fly = None;
        self.hash_dirty = true;
    }

    fn fly_to(&mut self, lat: f64, lon: f64, zoom: f64) {
        let v = &self.view;
        let mut to_lon = lon;
        // Turn the short way round.
        if to_lon - v.lon > 180.0 {
            to_lon -= 360.0;
        } else if v.lon - to_lon > 180.0 {
            to_lon += 360.0;
        }
        self.fly = Some(Fly { from: (v.lat, v.lon, v.zoom), to: (lat, to_lon, zoom), t0: now(), dur: 1400.0 });
        self.last_input = now();
        self.hash_dirty = true;
    }

    fn select(&mut self, id: &str, fly: bool) {
        let Some(e) = self.event(id).cloned() else { return };
        self.selected = Some(e.id.clone());
        self.sel_sat = None;
        self.ui.show_event(&e, now());
        if fly {
            let z = self.view.zoom.max(2.2);
            self.fly_to(e.lat, e.lon, z);
        }
    }

    fn select_sat(&mut self, id: u64) {
        let Some(d) = &self.data else { return };
        let Some(s) = d.sats.iter().find(|s| s.id == id) else { return };
        let (lat, lon) = motion::along_track(&s.track, now()).unwrap_or((0.0, 0.0));
        let e = Event {
            id: format!("sat-{}", s.id),
            kind: "satellite".into(),
            mood: "neutral".into(),
            title: s.name.clone(),
            place: format!("Height about {:.0} km · NORAD {}", s.alt_km, s.id),
            lat,
            lon,
            t: s.fetched_at,
            source: s.source.clone(),
            fetched_at: s.fetched_at,
            why: "Position worked out on this computer from the orbit data (SGP4).".into(),
            ..Default::default()
        };
        self.selected = None;
        self.sel_sat = Some(id);
        self.ui.show_event(&e, now());
    }

    fn close_card(&mut self) {
        self.selected = None;
        self.sel_sat = None;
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
        self.set_mode(0);
        self.fly_to(lat, lon, 1.0);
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
        let h = format!("#v={:.3},{:.3},{:.2},{}", v.lat, v.lon, v.zoom, self.mode);
        if let Ok(hist) = window().history() {
            hist.replace_state_with_url(&JsValue::NULL, "", Some(&h)).ok();
        }
        self.hash_dirty = false;
        self.last_hash = now();
    }

    fn apply(&mut self, d: GlobeData) {
        let t = now();
        // Counts per layer.
        for (key, _, count) in &self.ui.layer_rows {
            let n = match key.as_str() {
                "sats" => d.sats.len(),
                "planes" => d.planes.len(),
                "borders" | "labels" | "grid" => usize::MAX,
                k => d.events.iter().filter(|e| e.kind == k).count(),
            };
            count.set_text_content(Some(&if n == usize::MAX { String::new() } else { n.to_string() }));
        }
        self.ui.set_sources(&d.sources, t);
        self.ui.set_side(&d.side, t);
        self.ui.live_chip.set_text_content(Some(if d.demo { "SAMPLE DATA" } else { "LIVE" }));
        ui::set_class(&self.ui.live_chip, "sample", d.demo);
        self.draw_spark(&d.events, t);
        // Earth pictures, once each.
        for name in &d.textures {
            if self.earth.is_some() && self.tex_started.insert(name.clone()) {
                load_texture(name);
            }
        }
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
        // Keep an open card current.
        if let Some(id) = self.selected.clone() {
            if let Some(e) = self.event(&id).cloned() {
                self.ui.show_event(&e, t);
            }
        }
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

        // Camera: a flight in progress, or a slow spin when idle.
        if let Some(f) = &self.fly {
            let k = ((clock - f.t0) / f.dur).clamp(0.0, 1.0);
            let e = ease(k);
            let zoom = (f.from.2.ln() + (f.to.2.ln() - f.from.2.ln()) * e).exp();
            self.view.set(f.from.0 + (f.to.0 - f.from.0) * e, f.from.1 + (f.to.1 - f.from.1) * e, zoom);
            if k >= 1.0 {
                self.fly = None;
            }
        } else if self.spin && self.drag.is_none() && clock - self.last_input > 8000.0 {
            let (lat, lon, z) = (self.view.lat, self.view.lon + dt / 1000.0 * 1.2, self.view.zoom);
            self.view.set(lat, wrap_lon(lon), z);
        }
        if self.hash_dirty && clock - self.last_hash > 600.0 && self.fly.is_none() && self.drag.is_none() {
            self.write_hash();
        }

        let (slat, slon) = subsolar_point(clock);
        let sun = to_vec(slat, slon);
        let dpr = self.dpr;
        if let Some(g) = &self.earth {
            let v = &self.view;
            g.draw(
                self.gl_canvas.width(),
                self.gl_canvas.height(),
                v.cx * dpr,
                v.cy * dpr,
                v.r() * dpr,
                &v.m,
                sun,
                self.mode as i32,
                clock / 1000.0,
            );
        }

        let p = render::Painter { ctx: &self.ctx, view: &self.view, t: clock };
        p.clear(dpr);
        let has_photo = self.earth.as_ref().is_some_and(|g| g.has_day());
        if self.earth.is_none() {
            self.ctx.set_fill_style_str("#06121a");
            self.ctx.begin_path();
            self.ctx.arc(self.view.cx, self.view.cy, self.view.r(), 0.0, std::f64::consts::TAU).ok();
            self.ctx.fill();
        }
        // Dots stand in for the photo; up close they only add noise, and borders take over.
        if !has_photo && self.view.zoom < 3.5 {
            p.land_dots(&self.land);
        }
        if !self.off.contains("grid") {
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
        if let Some(d) = &self.data {
            if !self.off.contains("planes") && !d.planes.is_empty() {
                let secs = (clock - d.planes_at) / 1000.0;
                let pts: Vec<(f64, f64, f64)> = d
                    .planes
                    .iter()
                    .map(|pl| {
                        let (la, lo) = motion::dead_reckon(pl.lat, pl.lon, pl.hdg, pl.speed_ms, secs);
                        (la, lo, pl.hdg)
                    })
                    .collect();
                p.planes(&pts);
            }
            if !self.off.contains("sats") {
                let pts: Vec<(String, f64, f64, bool)> = d
                    .sats
                    .iter()
                    .filter_map(|s| {
                        let (la, lo) = motion::along_track(&s.track, clock)?;
                        let station = s.name.contains("ISS") || s.name.contains("TIANHE") || s.name.contains("CSS");
                        Some((s.name.clone(), la, lo, station || self.sel_sat == Some(s.id)))
                    })
                    .collect();
                let track = self.sel_sat.and_then(|id| d.sats.iter().find(|s| s.id == id)).map(|s| s.track.as_slice());
                p.sats(&pts, track);
            }
            let evs: Vec<&Event> = d.events.iter().filter(|e| self.visible(e)).collect();
            p.events(&evs, self.selected.as_deref());
            p.home(d.home.lat, d.home.lon);
        }
        p.reticle(CAPTION);
        p.frame();
        if self.mode == 3 {
            p.scanlines();
        }

        // Expire alert cards.
        let mut i = 0;
        while i < self.toasts.len() {
            if self.toasts[i].1 < clock {
                let (el, _) = self.toasts.remove(i);
                el.remove();
            } else {
                i += 1;
            }
        }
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
        let (mut pins, mut sats, mut planes, mut srcs_ok, mut srcs) = (0, 0, 0, 0, 0);
        let mut updated = String::from("--:--:--");
        let mut demo = false;
        if let Some(d) = &self.data {
            pins = d.events.len();
            sats = d.sats.len();
            planes = d.planes.len();
            u.set_tele("BAD", &d.counts.get("bad").copied().unwrap_or(0).to_string());
            u.set_tele("GOOD", &d.counts.get("good").copied().unwrap_or(0).to_string());
            u.set_tele("PINS", &pins.to_string());
            u.set_tele("SATS", &sats.to_string());
            u.set_tele("PLANES", &planes.to_string());
            srcs = d.sources.values().filter(|s| s.status != "off").count();
            srcs_ok = d.sources.values().filter(|s| s.status == "ok").count();
            updated = fmt::utc_clock(self.got_at);
            demo = d.demo;
        }
        u.status.set_text_content(Some(&format!(
            "NODES {} │ SOURCES {}/{} │ FRAME {:.0} MS │ LATENCY {:.0} MS │ UPDATED {} UTC │ {}",
            pins + sats + planes,
            srcs_ok,
            srcs,
            self.frame_ms,
            self.latency,
            updated,
            if demo { "SAMPLE DATA · NOT LIVE" } else { "LIVE FEEDS" }
        )));
    }

    /// The pin or satellite under a screen point, if any.
    fn pick(&self, x: f64, y: f64) -> Option<Result<String, u64>> {
        let d = self.data.as_ref()?;
        let mut best: Option<(f64, Result<String, u64>)> = None;
        for e in d.events.iter().filter(|e| self.visible(e)) {
            let (px, py, z) = self.view.project(to_vec(e.lat, e.lon));
            let dist = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
            if z > 0.0 && dist < 14.0 && best.as_ref().is_none_or(|b| dist < b.0) {
                best = Some((dist, Ok(e.id.clone())));
            }
        }
        if best.is_none() && !self.off.contains("sats") {
            let t = now();
            for s in &d.sats {
                if let Some((la, lo)) = motion::along_track(&s.track, t) {
                    let (px, py, z) = self.view.project(to_vec(la, lo));
                    let dist = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
                    if z > 0.0 && dist < 10.0 && best.as_ref().is_none_or(|b| dist < b.0) {
                        best = Some((dist, Err(s.id)));
                    }
                }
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

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

async fn load_places(app: Rc<RefCell<App>>) {
    let files = ["countries", "admin1", "cities", "land", "borders", "states"];
    for f in files {
        if let Ok((200, t)) = net::get_text(&format!("/data/{f}.txt")).await {
            let mut a = app.borrow_mut();
            match f {
                "countries" => a.countries = data::countries(&t),
                "admin1" => a.states = data::admin1(&t),
                "cities" => a.cities = data::cities(&t),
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
            ui::set_class(&a.ui.live_chip, "sample", true);
        }
        _ => {
            let a = app.borrow();
            a.ui.live_chip.set_text_content(Some("SERVER UNREACHABLE"));
            ui::set_class(&a.ui.live_chip, "sample", true);
        }
    }
}

async fn poll(app: Rc<RefCell<App>>) {
    loop {
        fetch_globe(&app).await;
        sleep(REFRESH_MS).await;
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
            let k = s.view.deg_per_px();
            let (lat, lon, z) = (s.view.lat + dy * k, s.view.lon - dx * k, s.view.zoom);
            s.view.set(lat, lon, z);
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
        if !s.moved {
            match s.pick(e.client_x() as f64, e.client_y() as f64) {
                Some(Ok(id)) => s.select(&id, false),
                Some(Err(sat)) => s.select_sat(sat),
                None => s.close_card(),
            }
        }
    });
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
                "close-drawer" => ui::set_class(&s.ui.drawer, "hidden", true),
                "close-health" => ui::set_class(&s.ui.health, "hidden", true),
                _ => ui::set_class(&s.ui.credits, "hidden", true),
            }
            return;
        }
        if let Some(id) = find_attr(ev, "data-raw") {
            wasm_bindgen_futures::spawn_local(show_raw(a.clone(), id));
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
                s.select(&id, true);
            }
            return;
        }
        if let Some(k) = find_attr(ev, "data-key") {
            match k.as_str() {
                "reset" => s.reset(),
                "share" => s.share(),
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
        let mut s = a.borrow_mut();
        if e.key() == "Enter" {
            if let Some(h) = s.hits.first().cloned() {
                s.fly_to(h.lat, h.lon, h.zoom);
                ui::clear(&s.ui.results);
                s.hits.clear();
                s.ui.search.blur().ok();
            }
        } else if e.key() == "Escape" {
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
        let step = 10.0 / s.view.zoom;
        let (lat, lon, z) = (s.view.lat, s.view.lon, s.view.zoom);
        match e.key().as_str() {
            "/" => {
                e.prevent_default();
                s.ui.search.focus().ok();
            }
            "Escape" => {
                s.close_card();
                ui::set_class(&s.ui.credits, "hidden", true);
                ui::set_class(&s.ui.drawer, "hidden", true);
                ui::set_class(&s.ui.health, "hidden", true);
            }
            "r" | "R" => s.reset(),
            "q" | "Q" => {
                let q = !s.quiet;
                s.set_quiet(q);
            }
            "1" | "2" | "3" | "4" | "5" => s.set_mode(e.key().parse::<usize>().unwrap_or(1) - 1),
            "ArrowLeft" => s.view.set(lat, lon - step, z),
            "ArrowRight" => s.view.set(lat, lon + step, z),
            "ArrowUp" => s.view.set(lat + step, lon, z),
            "ArrowDown" => s.view.set(lat - step, lon, z),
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
    let ctx: CanvasRenderingContext2d = overlay.get_context("2d")?.ok_or("no 2d")?.dyn_into()?;
    let earth = match gl::EarthGl::new(&gl_canvas) {
        Ok(g) => Some(g),
        Err(e) => {
            web_sys::console::warn_1(&format!("GPU Earth off, using dots: {e}").into());
            None
        }
    };
    let shared = read_hash();
    let (lat, lon, zoom, mode) = shared.unwrap_or((25.0, -40.0, 1.0, 0));
    let off: HashSet<String> =
        storage_get("gd_layers_off").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect();
    let quiet = storage_get("gd_quiet").as_deref() == Some("1");
    let app = Rc::new(RefCell::new(App {
        view: View::new(lat, lon, zoom),
        fly: None,
        // A shared view stays put; a fresh start turns slowly.
        spin: shared.is_none(),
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
        gate: Gate::new(),
        primed: false,
        quiet,
        hits: vec![],
        ui,
        earth,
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
    wasm_bindgen_futures::spawn_local(load_places(app.clone()));
    wasm_bindgen_futures::spawn_local(poll(app.clone()));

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

#[cfg(test)]
mod tests {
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
