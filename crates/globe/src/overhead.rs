//! Satellites over any place: which stand above the horizon there right now, which of them can
//! be seen, and the passes of the next 24 hours.
//!
//! What is up now is worked out on the page from the satellites already on the globe. Passes
//! need the orbit data, so the program on this computer works them out (POST /api/passes);
//! home's come with the globe's data. The place picked stays in this page's memory: it goes
//! into no saved file, link or log, and to no outside server.

use crate::ui::{self, add, el};
use crate::{find_attr, fmt, motion, net, now, App};
use globe_core::geo::{compass, compass_word, format_lat_lon};
use globe_core::model::{GlobeData, Pass};
use globe_core::passes::{bright, sat_vec, see_now, see_word, sun_vec, where_to_look, Spot, DARK_SUN_EL, MIN_EL, YES};
use std::cell::RefCell;
use std::rc::Rc;
use web_sys::HtmlElement;

/// Rows listed of what is up now before SHOW ALL (the passes come under them), and of the passes.
const MAX_UP: usize = 6;
const MAX_ROWS: usize = 60;
const REFRESH_MS: i32 = 5_000;

#[derive(Clone, Debug, Default, PartialEq)]
struct Place {
    lat: f64,
    lon: f64,
    label: String,
    home: bool,
}

#[derive(Default)]
struct Sky {
    place: Place,
    picking: bool,
    /// Counts questions, so an answer to an older one is dropped.
    turn: u32,
    /// None while the program works them out, else the passes or why there are none.
    passes: Option<Result<Vec<Pass>, String>>,
    /// List the passes that can't be seen too.
    all: bool,
    /// List everything that is up now.
    all_up: bool,
    ticking: bool,
}

thread_local! {
    static SKY: RefCell<Sky> = RefCell::default();
}

fn sky<R>(f: impl FnOnce(&mut Sky) -> R) -> R {
    SKY.with(|s| f(&mut s.borrow_mut()))
}

/// Home, unless this is a saved file that leaves it out.
fn home(app: &App) -> Option<Place> {
    let h = &app.data.as_ref()?.home;
    let left_out = h.name.is_empty() && h.lat == 0.0 && h.lon == 0.0;
    (!left_out).then(|| Place { lat: h.lat, lon: h.lon, label: "HOME".into(), home: true })
}

fn view_centre(app: &App) -> Place {
    let (lat, lon) = match app.view.c3.as_ref() {
        Some(c) if app.view.is_3d() => (c.lat, c.lon),
        _ => (app.view.lat, app.view.lon),
    };
    Place { lat, lon, label: "THE VIEW'S CENTRE".into(), home: false }
}

/// The PASSES button: home's sky, or what the view looks at when a saved file names no home.
pub fn open(app: &mut App) {
    if app.data.is_none() {
        return;
    }
    let at = home(app).unwrap_or_else(|| view_centre(app));
    look_from(app, at);
}

/// The SATELLITES button on a card, for places that stay put.
pub fn card_button(row: &HtmlElement, lat: f64, lon: f64, label: &str) {
    let b = button("SATELLITES", "card", false);
    b.set_attribute("data-sky-at", &format!("{lat:.4},{lon:.4}")).ok();
    b.set_attribute("data-sky-label", label).ok();
    b.set_title("Satellites over this place: up now, and the next 24 hours");
    add(row, &b);
}

fn button(words: &str, act: &str, on: bool) -> HtmlElement {
    let b = el("button", if on { "btn small on" } else { "btn small" }, words);
    b.set_attribute("data-sky", act).ok();
    b
}

/// Opens the drawer for a place, and has its passes worked out.
fn look_from(app: &mut App, at: Place) {
    let turn = sky(|k| {
        k.turn += 1;
        k.picking = false;
        k.passes = if at.home {
            // Home's come with the data.
            app.data.as_ref().map(|d| {
                // No satellites at all is no orbit data, not an empty sky.
                if d.sats.is_empty() && d.passes.is_empty() {
                    Err("There is no orbit data yet. Try again in a minute.".into())
                } else {
                    Ok(d.passes.clone())
                }
            })
        } else if app.file_mode {
            Some(Err("A SAVED FILE HOLDS NO ORBIT DATA, SO ONLY WHAT IS UP NOW CAN BE SHOWN".into()))
        } else {
            None
        };
        let ask = k.passes.is_none();
        k.place = at.clone();
        ask.then_some(k.turn)
    });
    show(app);
    if let Some(turn) = turn {
        wasm_bindgen_futures::spawn_local(ask(at, turn));
    }
    if !sky(|k| std::mem::replace(&mut k.ticking, true)) {
        wasm_bindgen_futures::spawn_local(tick());
    }
}

fn the_app() -> Option<Rc<RefCell<App>>> {
    crate::APP.with(|a| a.borrow().clone())
}

async fn ask(at: Place, turn: u32) {
    let got = match net::post(&format!("/api/passes?lat={:.4}&lon={:.4}", at.lat, at.lon)).await {
        Ok((200, body)) => serde_json::from_str::<Vec<Pass>>(&body).map_err(|_| "The program sent an answer this page can't read.".into()),
        Ok((_, why)) if !why.is_empty() => Err(why),
        _ => Err("Couldn't reach the program.".into()),
    };
    let latest = sky(|k| {
        if k.turn == turn {
            k.passes = Some(got);
        }
        k.turn == turn
    });
    let Some(app) = the_app().filter(|_| latest) else { return };
    let mut s = app.borrow_mut();
    if up_list(&s).is_some() {
        show(&mut s);
    }
}

/// Keeps the "overhead now" list true for as long as the drawer shows it.
async fn tick() {
    loop {
        crate::sleep(REFRESH_MS).await;
        let Some(app) = the_app() else { break };
        let s = app.borrow();
        let Some(list) = up_list(&s) else { break };
        // Someone on one of its rows with the keyboard keeps it.
        let held = list.query_selector(":focus-visible").ok().flatten().is_some();
        if !held {
            fill_up(&s, &list);
        }
    }
    sky(|k| k.ticking = false);
}

/// The "overhead now" list, while the drawer shows this and nothing else took it over.
fn up_list(app: &App) -> Option<HtmlElement> {
    use wasm_bindgen::JsCast;
    let d = &app.ui.drawer;
    if d.class_list().contains("hidden") {
        return None;
    }
    d.query_selector("[data-sky-up]").ok().flatten()?.dyn_into().ok()
}

/// A satellite above the horizon now.
#[derive(Debug, PartialEq)]
struct Up {
    id: u64,
    name: String,
    el: f64,
    az: f64,
    km: f64,
    see: &'static str,
}

/// The satellites `MIN_EL` or more above the horizon of a place: what can be seen first, then the highest.
fn up_now(d: &GlobeData, spot: &Spot, t: f64) -> Vec<Up> {
    let sun = sun_vec(t);
    let mut out: Vec<(bool, Up)> = d
        .sats
        .iter()
        .filter_map(|s| {
            let (lat, lon) = motion::along_track(&s.track, t)?;
            let v = sat_vec(lat, lon, s.alt_km);
            let l = spot.look(v);
            (l.el >= MIN_EL).then(|| {
                let see = see_now(bright(s.id, &s.group), v, spot, sun);
                (s.group == "stations", Up { id: s.id, name: s.name.clone(), el: l.el, az: l.az, km: l.km, see })
            })
        })
        .collect();
    // Craft docked to a station have entries of their own: one line for the lot, the oldest part's.
    out.sort_by_key(|(_, u)| u.id);
    let mut kept: Vec<(bool, Up)> = Vec::new();
    for (station, u) in out {
        if !(station && kept.iter().any(|(st, k)| *st && (k.el - u.el).abs() < 0.5 && (k.km - u.km).abs() < 8.0)) {
            kept.push((station, u));
        }
    }
    let mut out: Vec<Up> = kept.into_iter().map(|k| k.1).collect();
    out.sort_by(|a, b| (b.see == YES).cmp(&(a.see == YES)).then(b.el.total_cmp(&a.el)));
    out
}

/// The passes still to come, a docked craft's left out (it goes with its station's).
fn ahead(passes: &[Pass], t: f64) -> Vec<&Pass> {
    let mut by_id: Vec<&Pass> = passes.iter().filter(|p| p.set > t).collect();
    by_id.sort_by_key(|p| p.sat);
    let mut out: Vec<&Pass> = Vec::new();
    let same = |a: &Pass, b: &Pass| {
        a.sat != b.sat && a.group == b.group && (a.rise - b.rise).abs() <= 60_000.0 && (a.max_el - b.max_el).abs() <= 2.0
    };
    for p in by_id {
        if p.group != "stations" || !out.iter().any(|q| same(p, q)) {
            out.push(p);
        }
    }
    out.sort_by(|a, b| a.rise.total_cmp(&b.rise));
    out
}

/// Can it be seen on this pass, now or later on?
fn still(p: &Pass, t: f64) -> bool {
    p.see == YES && p.see_to >= t
}

/// The answer for a pass, with its times and where to look while that still helps.
fn answer(p: &Pass, t: f64) -> String {
    let (from, to) = (hh_mm(p.see_from), hh_mm(p.see_to));
    if p.see != YES {
        return see_word(&p.see).to_string();
    }
    if !still(p, t) {
        return format!("NO: IT COULD BE SEEN UNTIL {to} UTC");
    }
    let when = if p.see_from <= t {
        format!("UNTIL {to}")
    } else if from == to {
        format!("AT {to}")
    } else {
        format!("{from} TO {to}")
    };
    let look = if p.see_at >= t { format!(" · {}", where_to_look(p)) } else { String::new() };
    format!("{} {when} UTC{look}", see_word(YES))
}

fn hh_mm(ms: f64) -> String {
    fmt::utc_clock(ms).chars().take(5).collect()
}

fn row(sat: Option<u64>, good: bool, lead: &str, name: &str, lines: &[String]) -> HtmlElement {
    let r = el("button", if good { "crow good" } else { "crow neutral" }, "");
    if let Some(id) = sat {
        r.set_attribute("data-sat", &id.to_string()).ok();
    }
    let top = el("div", "ttitle", "");
    add(&top, &el("span", "dist", lead));
    add(&top, &el("span", "", name));
    add(&r, &top);
    for l in lines.iter().filter(|l| !l.is_empty()) {
        add(&r, &el("div", "prov", l));
    }
    r
}

fn fill_up(app: &App, to: &HtmlElement) {
    ui::clear(to);
    let Some(d) = app.data.as_ref() else { return };
    let (t, (at, all)) = (now(), sky(|k| (k.place.clone(), k.all_up)));
    let spot = Spot::new(at.lat, at.lon);
    // A saved file or an answer gone old: the satellites' tracks don't reach this moment.
    if !d.sats.iter().any(|s| motion::along_track(&s.track, t).is_some()) {
        add(to, &el("div", "empty", "NO SATELLITE POSITIONS FOR THIS MOMENT"));
        return;
    }
    let up = up_now(d, &spot, t);
    let seen = up.iter().filter(|u| u.see == YES).count();
    let sky_word = if spot.sun_el(sun_vec(t)) > DARK_SUN_EL {
        "THE SKY THERE IS TOO BRIGHT TO SEE ANY NOW".to_string()
    } else if seen == 0 {
        "NONE YOU CAN SEE RIGHT NOW".to_string()
    } else {
        format!("YOU CAN SEE {seen} NOW IF THE SKY IS CLEAR")
    };
    let clock = fmt::utc_clock(t);
    add(to, &el("div", "cwhy", &format!("{} UP AT {clock} UTC · {sky_word}", up.len())));
    for u in up.iter().take(if all { up.len() } else { MAX_UP }) {
        let line = format!("{} · {} AWAY · {}", compass_word(u.az), fmt::dist(u.km, app.miles()), see_word(u.see));
        add(to, &row(Some(u.id), u.see == YES, &format!("{:.0}° UP", u.el), &u.name, &[line]));
    }
    if up.len() > MAX_UP {
        let bar = el("div", "kmrow", "");
        let words = if all { "SHOW FEWER".to_string() } else { format!("SHOW ALL {}", up.len()) };
        add(&bar, &button(&words, "up", false));
        add(to, &bar);
    }
}

fn fill_passes(app: &App, to: &HtmlElement, passes: &[Pass], all: bool) {
    let t = now();
    let list = ahead(passes, t);
    if list.is_empty() {
        add(to, &el("div", "empty", "NO PASSES ABOVE 10° IN THE NEXT DAY"));
        return;
    }
    let seen = list.iter().filter(|p| still(p, t)).count();
    add(to, &el("div", "cwhy", &format!("PASSES YOU CAN SEE IF THE SKY IS CLEAR: {seen}")));
    // With none to see there is nothing to filter down to.
    let all = all || seen == 0;
    if seen > 0 {
        let bar = el("div", "kmrow", "");
        for (words, act, on) in [("ONES I CAN SEE", "seen", !all), ("ALL PASSES", "all", all)] {
            let b = button(words, act, on);
            b.set_attribute("aria-pressed", if on { "true" } else { "false" }).ok();
            add(&bar, &b);
        }
        add(to, &bar);
    }
    let shown: Vec<&&Pass> = list.iter().filter(|p| all || still(p, t)).collect();
    for p in shown.iter().take(MAX_ROWS) {
        let when = if p.rise <= t { "UP NOW".to_string() } else { format!("IN {}", fmt::until(t, p.rise).to_uppercase()) };
        let path = format!(
            "{} UTC · HIGHEST {:.0}° · RISES {} · SETS {} · {}",
            fmt::utc_clock(p.rise),
            p.max_el,
            compass(p.az_rise),
            compass(p.az_set),
            fmt::span((p.set - p.rise) / 1000.0).to_uppercase()
        );
        // Not every one is on the globe to fly to.
        let on_globe = app.data.as_ref().is_some_and(|d| d.sats.iter().any(|s| s.id == p.sat));
        add(to, &row(on_globe.then_some(p.sat), still(p, t), &when, &p.name, &[answer(p, t), path]));
    }
    if shown.len() > MAX_ROWS {
        add(to, &el("div", "empty", &format!("{} LATER ONES NOT LISTED", shown.len() - MAX_ROWS)));
    }
}

fn show(app: &mut App) {
    // The Nearby list redraws itself in this same drawer, so it stops first.
    app.close_near();
    let (at, passes, all) = sky(|k| (k.place.clone(), k.passes.clone(), k.all));
    app.ui.drawer_head(&format!("SATELLITES OVER {}", at.label.to_uppercase()));
    let d = &app.ui.drawer;
    if !at.home {
        add(d, &el("div", "cplace", &format_lat_lon(at.lat, at.lon)));
    }
    let bar = el("div", "kmrow", "");
    if home(app).is_some() {
        add(&bar, &button("HOME", "home", at.home));
    }
    add(&bar, &button("VIEW CENTRE", "centre", false));
    add(&bar, &button("PICK ON THE GLOBE", "pick", false));
    add(d, &bar);
    add(d, &el("div", "dhead", "OVERHEAD NOW"));
    let up = el("div", "", "");
    up.set_attribute("data-sky-up", "").ok();
    add(d, &up);
    fill_up(app, &up);
    add(d, &el("div", "dhead", "NEXT 24 HOURS"));
    match &passes {
        None => add(d, &el("div", "empty", "WORKING OUT THE PASSES…")),
        Some(Err(why)) => add(d, &el("div", "empty", &why.to_uppercase())),
        Some(Ok(p)) => fill_passes(app, d, p, all),
    }
    add(
        d,
        &el(
            "p",
            "dim",
            "Worked out on this computer from CelesTrak's orbit data. \"You can see it\" means the satellite is in sunlight, the sun is \
             at least 6° under your horizon, it stands 10° or higher, and it is a space station or on CelesTrak's list of the brightest. \
             Clouds, city lights and hills are not counted.",
        ),
    );
}

/// A click on one of this drawer's buttons, or a card's SATELLITES button.
pub fn click(app: &Rc<RefCell<App>>, ev: &web_sys::Event) -> bool {
    let Some(act) = find_attr(ev, "data-sky") else { return false };
    let mut s = app.borrow_mut();
    match act.as_str() {
        "home" => {
            if let Some(h) = home(&s) {
                look_from(&mut s, h);
            }
        }
        "centre" => {
            let at = view_centre(&s);
            look_from(&mut s, at);
        }
        "card" => {
            let at = find_attr(ev, "data-sky-at").unwrap_or_default();
            let label = find_attr(ev, "data-sky-label").unwrap_or_default();
            if let Some((lat, lon)) = crate::search::parse_coords(&at) {
                look_from(&mut s, Place { lat, lon, label, home: false });
            }
        }
        "pick" => {
            // One tool at a time gets the clicks on the globe.
            s.draw_off();
            s.measure = None;
            s.drop_matches();
            crate::route::drop_pick(&mut s);
            sky(|k| k.picking = true);
            // Out of the way: on a phone the drawer covers the globe.
            ui::set_class(&s.ui.drawer, "hidden", true);
            s.note("CLICK A PLACE TO SEE THE SATELLITES OVER IT");
        }
        "up" => {
            sky(|k| k.all_up = !k.all_up);
            if let Some(list) = up_list(&s) {
                fill_up(&s, &list);
            }
        }
        "seen" | "all" => {
            sky(|k| k.all = act == "all");
            show(&mut s);
        }
        _ => {}
    }
    true
}

/// A click on the globe while picking a place. False when not picking.
pub fn pick_click(app: &mut App, x: f64, y: f64) -> bool {
    if !sky(|k| k.picking) {
        return false;
    }
    match app.view.unproject(x, y) {
        Some((lat, lon)) => look_from(app, Place { lat, lon, label: "THE PLACE YOU PICKED".into(), home: false }),
        None => app.note("THAT IS OFF THE EARTH: CLICK ON THE GLOBE"),
    }
    true
}

/// Another tool takes the clicks on the globe from here.
pub fn drop_pick() {
    sky(|k| k.picking = false);
}

/// Esc while picking: back to the drawer.
pub fn stop_picking(app: &mut App) -> bool {
    if !sky(|k| std::mem::take(&mut k.picking)) {
        return false;
    }
    show(app);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::model::Sat;

    /// 2026-12-21 17:00 UTC: the sun is high over the Americas.
    const T: f64 = 1_797_872_400_000.0;

    fn sat(id: u64, group: &str, lat: f64, lon: f64) -> Sat {
        Sat {
            id,
            group: group.into(),
            name: id.to_string(),
            alt_km: 420.0,
            track: vec![[T - 60_000.0, lat, lon], [T + 60_000.0, lat, lon]],
            ..Default::default()
        }
    }

    #[test]
    fn whats_up_now_by_what_can_be_seen_then_height() {
        // The north of Italy, an hour and a half after sunset.
        let (lat, lon) = (45.0, 15.0);
        let data = GlobeData {
            sats: vec![
                sat(3, "weather", lat, lon),
                sat(25544, "stations", lat, lon - 5.0),
                sat(49044, "stations", lat, lon - 5.0),
                sat(4, "brightest", lat, lon - 7.0),
                sat(5, "brightest", -lat, lon),
            ],
            ..Default::default()
        };
        let up = up_now(&data, &Spot::new(lat, lon), T);
        let ids: Vec<u64> = up.iter().map(|u| u.id).collect();
        assert_eq!(ids, [25544, 4, 3], "seen first, a docked craft folded into its station, none from the other side");
        assert_eq!((up[0].see, up[2].see), (YES, "faint"));
        assert_eq!(compass(up[0].az), "W");
        assert!(up_now(&data, &Spot::new(lat, lon), T + 3_600_000.0).is_empty(), "past the end of the tracks");
    }

    #[test]
    fn passes_ahead_leave_docked_craft_out() {
        let p = |sat: u64, group: &str, rise: f64| Pass {
            sat,
            group: group.into(),
            rise,
            set: rise + 300_000.0,
            max_el: 40.0,
            ..Default::default()
        };
        let list = [
            p(49044, "stations", T + 1000.0),
            p(25544, "stations", T),
            p(7, "brightest", T),
            p(8, "brightest", T),
            p(25544, "stations", T + 5_400_000.0),
            p(9, "brightest", T - 900_000.0),
        ];
        let got: Vec<(u64, f64)> = ahead(&list, T).iter().map(|p| (p.sat, p.rise - T)).collect();
        assert_eq!(got, [(7, 0.0), (8, 0.0), (25544, 0.0), (25544, 5_400_000.0)]);
        assert_eq!(hh_mm(T), "17:00");
    }

    #[test]
    fn a_pass_answers_for_the_moment_it_is_read() {
        let min = 60_000.0;
        let p = Pass {
            see: YES.into(),
            see_from: T,
            see_to: T + 4.0 * min,
            see_at: T + 2.0 * min,
            see_el: 40.0,
            see_az: 90.0,
            ..Default::default()
        };
        assert_eq!(answer(&p, T - min), "YOU CAN SEE IT 17:00 TO 17:04 UTC · LOOK EAST, 40° UP");
        assert_eq!(answer(&p, T + min), "YOU CAN SEE IT UNTIL 17:04 UTC · LOOK EAST, 40° UP");
        assert_eq!(answer(&p, T + 3.0 * min), "YOU CAN SEE IT UNTIL 17:04 UTC", "its best moment is over");
        assert_eq!(answer(&p, T + 5.0 * min), "NO: IT COULD BE SEEN UNTIL 17:04 UTC");
        assert!(still(&p, T + 4.0 * min) && !still(&p, T + 5.0 * min));
        let day = Pass { see: "day".into(), ..Default::default() };
        assert_eq!(answer(&day, T), "NO: THE SKY IS TOO BRIGHT");
    }
}
