//! Directions between two places: the drawer that asks for them, and the route
//! drawn on the globe. Nothing is asked of the server until GET ROUTE is pressed.

use crate::render::{overlaps, Painter, MONO};
use crate::theme::{self, pick};
use crate::ui::{self, add, el, link};
use crate::{find_attr, net, App};
use globe_core::geo::{format_lat_lon, to_vec, wrap_lon, Vec3};
use globe_core::route::{length, time, Route, MODES};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_sys::HtmlElement;

thread_local! {
    /// The server has directions switched on (DIRECTIONS).
    static ON: Cell<bool> = const { Cell::new(false) };
}

pub fn set_on(on: bool) {
    ON.with(|c| c.set(on));
}

fn is_on() -> bool {
    ON.with(Cell::get)
}

#[derive(Clone, Debug, PartialEq)]
pub struct End {
    lat: f64,
    lon: f64,
    label: String,
}

/// Which end the next click on the globe sets.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Which {
    From,
    To,
}

#[derive(Default)]
pub struct Trip {
    from: Option<End>,
    to: Option<End>,
    /// Index into MODES.
    mode: usize,
    picking: Option<Which>,
    /// Counts changes to the trip, so an answer to an older question is dropped.
    turn: u32,
    busy: bool,
    /// Why there is no route.
    problem: String,
    found: Option<(Route, Vec<Vec3>)>,
}

impl Trip {
    /// The question changed: the old route no longer answers it.
    fn changed(&mut self) {
        self.turn += 1;
        self.busy = false;
        self.problem.clear();
        self.found = None;
    }

    fn set(&mut self, which: Which, end: Option<End>) {
        match which {
            Which::From => self.from = end,
            Which::To => self.to = end,
        }
        self.changed();
    }

    /// The server path for this trip, once both ends are set.
    fn path(&self) -> Option<String> {
        let (a, b) = (self.from.as_ref()?, self.to.as_ref()?);
        Some(format!("/api/directions?mode={}&flat={:.5}&flon={:.5}&tlat={:.5}&tlon={:.5}", MODES[self.mode].0, a.lat, a.lon, b.lat, b.lon))
    }
}

/// The DIRECTIONS button on a card, for places that stay put.
pub fn card_button(row: &HtmlElement, key: &str, lat: f64, lon: f64, label: &str) {
    if !is_on() || ["plane:", "sat:", "ship:"].iter().any(|k| key.starts_with(k)) {
        return;
    }
    let b = button("DIRECTIONS", "to", false);
    b.set_attribute("data-route-at", &format!("{lat:.5},{lon:.5}")).ok();
    b.set_attribute("data-route-label", label).ok();
    add(row, &b);
}

fn button(words: &str, act: &str, on: bool) -> HtmlElement {
    let b = el("button", if on { "btn small on" } else { "btn small" }, words);
    b.set_attribute("data-route", act).ok();
    b
}

fn home(app: &App) -> Option<End> {
    app.data.as_ref().map(|d| End {
        lat: d.home.lat,
        lon: d.home.lon,
        label: if d.home.name.is_empty() { "Home".into() } else { format!("Home, {}", d.home.name) },
    })
}

/// Opens the directions drawer, going to `to` when a place was picked.
pub fn open(app: &mut App, to: Option<End>) {
    if !is_on() {
        app.note("DIRECTIONS ARE OFF: SET DIRECTIONS=TRUE IN .ENV");
        return;
    }
    if app.trip.from.is_none() {
        app.trip.from = home(app);
    }
    if to.is_some() {
        app.trip.set(Which::To, to);
    }
    show(app);
}

fn show(app: &mut App) {
    // The Nearby list redraws itself in this same drawer, so it stops first.
    app.close_near();
    let t = &app.trip;
    app.ui.drawer_head("DIRECTIONS");
    let d = &app.ui.drawer;
    // First, and kept in sight while the steps scroll under it (gev.css).
    let credit = el("div", "routetop", "");
    credit_links(&credit);
    add(d, &credit);
    for (word, end, home_act, pick_act) in [("FROM", &t.from, "home-from", "pick-from"), ("TO", &t.to, "home-to", "pick-to")] {
        add(d, &el("div", "dhead", word));
        match end {
            Some(e) => {
                add(d, &el("div", "ctitle", &e.label));
                add(d, &el("div", "cplace", &format_lat_lon(e.lat, e.lon)));
            }
            None => add(d, &el("div", "cplace", "Not picked yet")),
        }
        let row = el("div", "kmrow", "");
        add(&row, &button("PICK ON THE GLOBE", pick_act, false));
        add(&row, &button("HOME", home_act, false));
        add(d, &row);
    }
    let row = el("div", "kmrow", "");
    for (i, (_, word, _)) in MODES.iter().enumerate() {
        let b = button(word, "mode", i == t.mode);
        b.set_attribute("data-route-n", &i.to_string()).ok();
        b.set_attribute("aria-pressed", if i == t.mode { "true" } else { "false" }).ok();
        add(&row, &b);
    }
    add(&row, &button("SWAP", "swap", false));
    add(d, &row);
    let row = el("div", "kmrow", "");
    let go = button(if t.busy { "ASKING…" } else { "GET ROUTE" }, "go", false);
    if t.busy || t.path().is_none() {
        go.set_attribute("disabled", "").ok();
    }
    add(&row, &go);
    add(&row, &button("CLEAR", "clear", false));
    add(d, &row);
    add(
        d,
        &el(
            "p",
            "dim",
            "GET ROUTE sends the start and the end to routing.openstreetmap.de, a volunteer-run server that keeps them in its log. Nothing is sent before you press it.",
        ),
    );
    if !t.problem.is_empty() {
        add(d, &el("p", "bad", &t.problem));
    }
    if let Some((r, _)) = &t.found {
        let miles = app.miles();
        add(d, &el("div", "cvalue", &format!("{} · {}", length(r.km, miles), time(r.min))));
        add(d, &el("div", "cplace", "Time without live traffic. Follow the signs and the law on the road."));
        for (m, end) in r.off_m.iter().zip(["start", "end"]) {
            if *m > 150.0 {
                add(
                    d,
                    &el(
                        "div",
                        "cwhy",
                        &format!("The nearest road or path is {} from your {end}; the route {end}s there.", length(m / 1000.0, miles)),
                    ),
                );
            }
        }
        for (i, s) in r.steps.iter().enumerate().take(MAX_STEPS) {
            let b = el("button", "crow", "");
            b.set_attribute("data-route", "step").ok();
            b.set_attribute("data-route-n", &i.to_string()).ok();
            add(&b, &el("div", "ttitle", &s.text));
            if s.km > 0.0 {
                add(&b, &el("div", "prov", &length(s.km, miles)));
            }
            add(d, &b);
        }
        if r.steps.len() > MAX_STEPS {
            add(d, &el("div", "empty", &format!("{} MORE STEPS NOT LISTED", r.steps.len() - MAX_STEPS)));
        }
    }
}

/// What the routing server's rules ask to be on screen: the credit, and a link to fix the map.
fn credit_links(to: &HtmlElement) {
    add(to, &link("https://www.openstreetmap.org/copyright", "© OpenStreetMap contributors"));
    add(to, &link("https://routing.openstreetmap.de/about.html", "OSRM by FOSSGIS"));
    add(to, &link("https://www.openstreetmap.org/fixthemap", "Fix the map"));
}

/// The map's credit line: its own words in the close-up, and the route's credit with its links
/// for as long as a route is drawn, in every look and with the drawer closed.
pub fn tend_credit(line: &HtmlElement, trip: &Trip, three_d: bool) {
    let on = trip.found.is_some();
    ui::set_class(line, "hidden", !three_d && !on);
    if let Some(words) = line.first_element_child() {
        words.class_list().toggle_with_force("hidden", !three_d).ok();
    }
    if on == line.class_list().contains("onroute") {
        return;
    }
    ui::set_class(line, "onroute", on);
    if on {
        let own = el("div", "routecredit", "");
        credit_links(&own);
        add(line, &own);
    } else if let Some(own) = line.query_selector(".routecredit").ok().flatten() {
        own.remove();
    }
}

/// Steps listed in the drawer; a drive across a country has hundreds.
const MAX_STEPS: usize = 150;

/// True while the drawer shows directions (another list may have taken it over).
fn showing(app: &App) -> bool {
    !app.ui.drawer.class_list().contains("hidden") && app.ui.drawer.query_selector("[data-route=\"go\"]").ok().flatten().is_some()
}

/// Pixels at the right that the open drawer covers.
pub fn covered(drawer: &HtmlElement) -> f64 {
    if drawer.class_list().contains("hidden") {
        0.0
    } else {
        drawer.offset_width() as f64
    }
}

/// A click on one of this drawer's buttons, or a card's DIRECTIONS button.
pub fn click(app: &Rc<RefCell<App>>, ev: &web_sys::Event) -> bool {
    let Some(act) = find_attr(ev, "data-route") else { return false };
    let n = find_attr(ev, "data-route-n").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    if act == "go" {
        wasm_bindgen_futures::spawn_local(ask(app.clone()));
        return true;
    }
    let mut s = app.borrow_mut();
    match act.as_str() {
        "to" => {
            let at = find_attr(ev, "data-route-at").unwrap_or_default();
            let label = find_attr(ev, "data-route-label").unwrap_or_default();
            if let Some((lat, lon)) = crate::search::parse_coords(&at) {
                open(&mut s, Some(End { lat, lon, label }));
            }
            return true;
        }
        "step" => {
            let at = s.trip.found.as_ref().and_then(|(r, _)| r.steps.get(n)).map(|x| (x.lat, x.lon));
            if let Some((lat, lon)) = at {
                let z = s.view.zoom.max(STEP_ZOOM);
                s.fly_to(lat, lon, z);
            }
            return true;
        }
        "pick-from" | "pick-to" => {
            let from = act == "pick-from";
            // One tool at a time gets the clicks on the globe.
            s.draw_off();
            s.measure = None;
            s.drop_matches();
            crate::overhead::drop_pick();
            s.trip.picking = Some(if from { Which::From } else { Which::To });
            // Out of the way: on a phone the drawer covers the globe.
            ui::set_class(&s.ui.drawer, "hidden", true);
            s.note(if from { "CLICK THE START ON THE GLOBE" } else { "CLICK THE END ON THE GLOBE" });
            return true;
        }
        "home-from" | "home-to" => {
            let h = home(&s);
            s.trip.set(if act == "home-from" { Which::From } else { Which::To }, h);
        }
        "mode" => {
            s.trip.mode = n.min(MODES.len() - 1);
            s.trip.changed();
        }
        "swap" => {
            let t = &mut s.trip;
            std::mem::swap(&mut t.from, &mut t.to);
            t.changed();
        }
        "clear" => {
            let mode = s.trip.mode;
            let turn = s.trip.turn + 1;
            s.trip = Trip { mode, turn, from: home(&s), ..Default::default() };
        }
        _ => return true,
    }
    show(&mut s);
    true
}

/// How close a click on a step flies in.
const STEP_ZOOM: f64 = 9000.0;

/// A click on the globe while picking an end. False when not picking.
pub fn pick_click(app: &mut App, x: f64, y: f64) -> bool {
    let Some(which) = app.trip.picking else { return false };
    let Some((lat, lon)) = app.view.unproject(x, y) else {
        app.note("THAT IS OFF THE EARTH: CLICK ON THE GLOBE");
        return true;
    };
    app.trip.picking = None;
    app.trip.set(which, Some(End { lat, lon, label: "Picked on the globe".into() }));
    show(app);
    true
}

/// Another tool takes the clicks on the globe from here.
pub fn drop_pick(app: &mut App) {
    app.trip.picking = None;
    crate::overhead::drop_pick();
}

/// Esc while picking an end: back to the drawer.
pub fn stop_picking(app: &mut App) -> bool {
    if app.trip.picking.take().is_none() {
        return false;
    }
    show(app);
    true
}

async fn ask(app: Rc<RefCell<App>>) {
    let (path, turn) = {
        let mut s = app.borrow_mut();
        let Some(path) = s.trip.path().filter(|_| !s.trip.busy) else { return };
        s.trip.changed();
        s.trip.busy = true;
        show(&mut s);
        (path, s.trip.turn)
    };
    let got = match net::post(&path).await {
        Ok((200, body)) => serde_json::from_str::<Route>(&body).map_err(|_| "The program sent an answer this page can't read.".to_string()),
        Ok((_, why)) if !why.is_empty() => Err(why),
        _ => Err("Couldn't reach the program.".into()),
    };
    let mut s = app.borrow_mut();
    if s.trip.turn != turn {
        return;
    }
    s.trip.busy = false;
    match got {
        Ok(r) => {
            if let Some((lat, lon, zoom)) = fit(&r.line) {
                s.untrack();
                s.spin = false;
                if let Some(b) = s.ui.button("spin") {
                    ui::set_class(b, "on", false);
                }
                s.aim("ROUTE");
                s.fly_to(lat, lon, zoom);
            }
            let line = r.line.iter().map(|p| to_vec(p[0], p[1])).collect();
            s.trip.found = Some((r, line));
        }
        Err(why) => s.trip.problem = why,
    }
    if showing(&s) {
        show(&mut s);
    } else if s.trip.found.is_some() {
        s.note("ROUTE READY: Y OPENS THE STEPS");
    } else {
        s.note("NO ROUTE: Y SHOWS WHY");
    }
}

/// The middle of a line and the zoom that shows all of it.
fn fit(line: &[[f64; 2]]) -> Option<(f64, f64, f64)> {
    let first = line.first()?;
    // Longitudes counted from the first point, so a line over the date line stays in one piece.
    let (mut lo, mut hi) = ([first[0], 0.0], [first[0], 0.0]);
    for p in line {
        let (la, lo_n) = (p[0], wrap_lon(p[1] - first[1]));
        lo = [lo[0].min(la), lo[1].min(lo_n)];
        hi = [hi[0].max(la), hi[1].max(lo_n)];
    }
    let lat = (lo[0] + hi[0]) / 2.0;
    let across = (hi[1] - lo[1]) * lat.to_radians().cos();
    let span = (hi[0] - lo[0]).max(across).to_radians().max(5e-5);
    // The globe's radius is 0.4 of the short side at zoom 1 (View::r): fill about half of it.
    Some((lat, wrap_lon(first[1] + (lo[1] + hi[1]) / 2.0), (0.5 / 0.4 / span).clamp(1.0, 20_000.0)))
}

impl Painter<'_> {
    /// The route: a line with an edge, A and B at its ends, and its length and time with the credit.
    pub fn route(&self, trip: &Trip, covered: f64, miles: bool) {
        let c = self.ctx;
        let blue = pick("#7ab8ff", theme::ACCENT);
        let edge = pick("rgba(4,10,16,0.9)", "rgba(255,255,255,0.95)");
        if let Some((r, line)) = &trip.found {
            let at: Vec<(f64, f64, f64)> = line.iter().map(|v| self.view.project(*v)).collect();
            c.set_line_join("round");
            c.set_line_cap("round");
            c.begin_path();
            let mut last: Option<(f64, f64)> = None;
            for (i, &(x, y, z)) in at.iter().enumerate() {
                if z <= 0.0 {
                    last = None;
                    continue;
                }
                match last {
                    None => c.move_to(x, y),
                    // Points closer than a pixel or two add nothing but work.
                    Some((a, b)) if (x - a).hypot(y - b) < 1.5 && i + 1 < at.len() => continue,
                    Some(_) => c.line_to(x, y),
                }
                last = Some((x, y));
            }
            for (color, width) in [(edge, 7.0), (blue, 4.0)] {
                c.set_stroke_style_str(color);
                c.set_line_width(width);
                c.stroke();
            }
            c.set_line_cap("butt");
            self.route_chip(&format!("{} · {}", length(r.km, miles), time(r.min)), &at, covered);
        }
        for (end, letter) in [(&trip.from, "A"), (&trip.to, "B")] {
            // The start is home until something is picked: no mark for that alone.
            let Some(e) = end.as_ref().filter(|_| trip.to.is_some()) else { continue };
            let (x, y, z) = self.view.project(to_vec(e.lat, e.lon));
            if z <= 0.0 {
                continue;
            }
            c.begin_path();
            c.arc(x, y, 9.0, 0.0, std::f64::consts::TAU).ok();
            c.set_fill_style_str(blue);
            c.fill();
            c.set_stroke_style_str(edge);
            c.set_line_width(2.0);
            c.stroke();
            c.set_font(&format!("700 11px {MONO}"));
            c.set_text_align("center");
            c.set_text_baseline("middle");
            c.set_fill_style_str(pick("#04101a", "#ffffff"));
            c.fill_text(letter, x, y + 0.5).ok();
        }
    }

    /// Length and time beside the line, where no panel or tag is, with the data's credit under it.
    fn route_chip(&self, words: &str, at: &[(f64, f64, f64)], covered: f64) {
        const CREDIT: &str = "© OpenStreetMap contributors · OSRM by FOSSGIS";
        let c = self.ctx;
        c.set_font(&format!("9px {MONO}"));
        let w = c.measure_text(CREDIT).map(|m| m.width()).unwrap_or(250.0) + 14.0;
        let h = 34.0;
        let spot = [0.5, 0.35, 0.65, 0.2, 0.8].iter().find_map(|k| {
            let (x, y, z) = *at.get((at.len() as f64 * k) as usize)?;
            [[x + 12.0, y - h / 2.0, w, h], [x - 12.0 - w, y - h / 2.0, w, h]].into_iter().find(|r| {
                z > 0.0
                    && r[0] > 4.0
                    && r[1] > 4.0
                    && r[0] + w < self.view.w - covered - 4.0
                    && r[1] + h < self.view.h - 4.0
                    && !self.tags.borrow().iter().any(|t| overlaps(*t, *r))
            })
        });
        let Some(r) = spot else { return };
        self.tags.borrow_mut().push(r);
        c.set_fill_style_str(pick("rgba(4,12,18,0.9)", theme::CHIP));
        c.fill_rect(r[0], r[1], w, h);
        c.set_stroke_style_str(pick("#7ab8ff", theme::ACCENT));
        c.set_line_width(1.0);
        c.stroke_rect(r[0], r[1], w, h);
        c.set_text_align("left");
        c.set_text_baseline("alphabetic");
        c.set_fill_style_str(pick("#9fb4c0", theme::INK_2));
        c.fill_text(CREDIT, r[0] + 7.0, r[1] + 27.0).ok();
        c.set_font(&format!("700 12px {MONO}"));
        c.set_fill_style_str(pick("#ffffff", theme::INK));
        c.fill_text(words, r[0] + 7.0, r[1] + 14.0).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(lat: f64, lon: f64) -> Option<End> {
        Some(End { lat, lon, label: "x".into() })
    }

    #[test]
    fn a_trip_needs_both_ends_and_forgets_an_old_route() {
        let mut t = Trip::default();
        t.set(Which::From, end(40.7128, -74.006));
        assert_eq!(t.path(), None);
        t.set(Which::To, end(40.7359, -73.9904));
        t.mode = 2;
        assert_eq!(t.path().unwrap(), "/api/directions?mode=foot&flat=40.71280&flon=-74.00600&tlat=40.73590&tlon=-73.99040");
        t.found = Some((Route::default(), vec![]));
        let turn = t.turn;
        t.set(Which::To, end(41.0, -73.0));
        assert!(t.found.is_none() && t.turn > turn, "a late answer to the old question is dropped");
    }

    #[test]
    fn the_view_fits_the_route() {
        // 2.3 km north to south: 0.4 of the short side times zoom is the Earth's radius in pixels.
        let (lat, lon, z) = fit(&[[40.7122, -74.0056], [40.7387, -73.9910]]).unwrap();
        assert!((lat - 40.72545).abs() < 1e-6 && (lon + 73.9983).abs() < 1e-6);
        let share = 0.4 * z * (40.7387f64 - 40.7122).to_radians();
        assert!((share - 0.5).abs() < 0.01, "{share}");
        // Fiji: 179.5 east to 179.5 west is one degree, not 359.
        let (_, lon, z) = fit(&[[-17.0, 179.5], [-17.0, -179.5]]).unwrap();
        assert!((lon.abs() - 180.0).abs() < 1e-6 && z > 50.0, "{lon} {z}");
        assert!(fit(&[]).is_none());
    }
}
