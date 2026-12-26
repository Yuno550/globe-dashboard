//! SAT PHOTO: a recent Sentinel-2 satellite photo of the area on screen. Nothing is asked
//! until the button is pressed. The photo lies on the close-up map until it is taken off,
//! and the drawer shows it whole with its date and the credit the data's terms ask for.
//! From there a photo of an earlier day can take its place, or be laid beside it with a
//! slider: each is one more press, and one more picture fetched.

use crate::ui::{self, add, el};
use crate::{find_attr, fmt, listen, net, now, view, App};
use globe_core::satshot::{self, SatShot, HALF_KM};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlElement, HtmlImageElement, HtmlInputElement};

const DAY_MS: f64 = 86_400_000.0;

/// The photo on the map now, or the one compared with it.
#[derive(Clone)]
struct OnMap {
    shot: SatShot,
    img: HtmlImageElement,
}

thread_local! {
    static ON_MAP: RefCell<Option<OnMap>> = const { RefCell::new(None) };
    /// The photo compared with the one on the map.
    static OTHER: RefCell<Option<OnMap>> = const { RefCell::new(None) };
    /// What the photo on the map was asked for.
    static AREA: Cell<Option<Area>> = const { Cell::new(None) };
    /// Counts presses, so an answer to an older one is dropped.
    static ASKED: Cell<u32> = const { Cell::new(0) };
}

/// The middle of the view when SAT PHOTO was pressed, and half its width in km.
#[derive(Clone, Copy)]
struct Area {
    lat: f64,
    lon: f64,
    seen: f64,
}

/// What a press is for.
#[derive(Clone, PartialEq)]
enum Want {
    /// The newest clear photo.
    Newest,
    /// The newest clear one up to a day, in place of the one on the map.
    Day(String),
    /// The same, beside the one on the map.
    Beside(String),
}

/// Paints the photo's part of a map tile `pic` pixels wide. True when it fills the whole tile.
pub fn paint(ctx: &CanvasRenderingContext2d, pic: f64, z: u32, x: u32, y: u32) -> bool {
    ON_MAP.with(|m| {
        let m = m.borrow();
        let Some(m) = m.as_ref() else { return false };
        let Some(at) = satshot::on_tile(m.shot.bounds, z, x, y) else { return false };
        let done = ctx.draw_image_with_html_image_element_and_dw_and_dh(&m.img, at[0] * pic, at[1] * pic, at[2] * pic, at[3] * pic).is_ok();
        done && m.shot.covered > 0.98 && at[0] <= 0.0 && at[1] <= 0.0 && at[0] + at[2] >= 1.0 && at[1] + at[3] >= 1.0
    })
}

/// Whether the photo lies at this place.
pub fn over(lat: f64, lon: f64) -> bool {
    let inside = |b: [f64; 4]| (b[0]..=b[2]).contains(&lon) && (b[1]..=b[3]).contains(&lat);
    ON_MAP.with(|m| m.borrow().as_ref().is_some_and(|m| inside(m.shot.bounds)))
}

fn day(shot: &SatShot) -> String {
    fmt::utc_stamp(shot.t).chars().take(10).collect()
}

fn credit_text(shot: &SatShot) -> String {
    satshot::credit(&day(shot)[..4])
}

/// The on-screen credit while the photo is in view. `any` says whether a tile on screen passes a test.
pub fn credit(any: &dyn Fn(&dyn Fn(u32, u32, u32) -> bool) -> bool) -> Option<String> {
    ON_MAP.with(|m| {
        let m = m.borrow();
        let shot = &m.as_ref()?.shot;
        any(&|z, x, y| satshot::on_tile(shot.bounds, z, x, y).is_some())
            .then(|| format!("SATELLITE PHOTO OF {}: {}", day(shot), credit_text(shot).to_uppercase()))
    })
}

/// Puts a photo on the map, or takes it off, and has the tiles under the old and new one painted again.
fn put(app: &mut App, new: Option<OnMap>) {
    let mut areas: Vec<[f64; 4]> = new.iter().map(|m| m.shot.bounds).collect();
    let old = ON_MAP.with(|m| m.replace(new));
    // The credit line has to read on top of any photo.
    app.attrib.class_list().toggle_with_force("onphoto", !areas.is_empty()).ok();
    areas.extend(old.iter().map(|m| m.shot.bounds));
    if let Some(g) = app.ground.as_mut() {
        g.redo(&|z, x, y| areas.iter().any(|b| satshot::on_tile(*b, z, x, y).is_some()));
    }
}

/// Half the width of the ground on screen, in km, for a camera `dist` metres away.
fn half_km(dist: f64, fov: f64, w: f64, h: f64) -> f64 {
    dist * (fov.to_radians() / 2.0).tan() * (w / h.max(1.0)).max(1.0) / 1000.0
}

/// The day typed or picked in the drawer, when it is one there can be a photo of.
fn chosen(app: &App) -> Option<String> {
    let input = app.ui.drawer.query_selector(".satday").ok().flatten()?.dyn_into::<HtmlInputElement>().ok()?;
    Some(input.value()).filter(|d| satshot::day_number(d).is_some())
}

/// Handles SAT PHOTO and the drawer's own buttons. False when the click was for something else.
pub fn click(app: &Rc<RefCell<App>>, ev: &web_sys::Event) -> bool {
    if let Some(act) = find_attr(ev, "data-sentinel") {
        let mut s = app.borrow_mut();
        let day = find_attr(ev, "data-id").or_else(|| chosen(&s));
        match (act.as_str(), day, AREA.with(|a| a.get())) {
            ("off", ..) => {
                put(&mut s, None);
                OTHER.with(|o| o.replace(None));
                ui::set_class(&s.ui.drawer, "hidden", true);
            }
            ("swap", ..) => {
                let old = ON_MAP.with(|m| m.borrow().clone());
                let new = OTHER.with(|o| o.replace(old));
                put(&mut s, new);
                redraw(&s, "");
            }
            ("day" | "beside", None, _) => s.note("PICK A DAY FIRST, FROM JUNE 27, 2015 ON"),
            (act, Some(day), Some(area)) => {
                let want = if act == "day" { Want::Day(day) } else { Want::Beside(day) };
                drop(s);
                start(app, area, want);
            }
            _ => {}
        }
        return true;
    }
    if find_attr(ev, "data-key").as_deref() != Some("sentinel") {
        return false;
    }
    let mut s = app.borrow_mut();
    let v = &s.view;
    // From the globe a scene would be a speck; the close-up starts at this zoom.
    if v.zoom < view::THREE_D {
        s.note("ZOOM IN CLOSER FIRST: SAT PHOTO SHOWS AN AREA UP TO 80 KM ACROSS");
        return true;
    }
    let (dist, fov) = v.c3.as_ref().map_or((view::zoom_to_dist(v.zoom), 50.0), |c| (c.dist, c.fov));
    let area = Area { lat: v.lat, lon: v.lon, seen: half_km(dist, fov, v.w, v.h) };
    drop(s);
    start(app, area, Want::Newest);
    true
}

/// Shows that a photo is being looked for, and asks for it.
fn start(app: &Rc<RefCell<App>>, area: Area, want: Want) {
    let n = ASKED.with(|a| {
        a.set(a.get() + 1);
        a.get()
    });
    {
        let mut s = app.borrow_mut();
        // The Nearby list redraws itself in the same drawer, so it stops first.
        s.close_near();
        s.ui.drawer_head(HEAD);
        let wait = el("div", "empty", "LOOKING FOR A CLEAR PHOTO… THIS CAN TAKE HALF A MINUTE");
        wait.set_attribute("data-sentinel-wait", &n.to_string()).ok();
        add(&s.ui.drawer, &wait);
    }
    wasm_bindgen_futures::spawn_local(ask(app.clone(), n, area, want));
}

/// True while the drawer still waits for this press.
fn waiting(app: &App, n: u32) -> bool {
    !app.ui.drawer.class_list().contains("hidden")
        && app.ui.drawer.query_selector(&format!("[data-sentinel-wait=\"{n}\"]")).ok().flatten().is_some()
}

fn address(area: Area, want: &Want) -> String {
    let km = area.seen.clamp(HALF_KM.0, HALF_KM.1);
    let day = match want {
        Want::Newest => String::new(),
        Want::Day(d) | Want::Beside(d) => format!("&day={}", d),
    };
    format!("/api/sentinel?lat={:.5}&lon={:.5}&km={km:.1}{day}", area.lat, area.lon)
}

async fn ask(app: Rc<RefCell<App>>, n: u32, area: Area, want: Want) {
    let got = match net::post(&address(area, &want)).await {
        Ok((200, t)) => serde_json::from_str::<SatShot>(&t).map_err(|_| "The answer couldn't be read.".to_string()),
        Ok((_, t)) if !t.is_empty() => Err(t),
        _ => Err("Couldn't reach the server for a satellite photo.".into()),
    };
    let got = match got {
        Ok(shot) => match net::load_image(&format!("/sentinel/{}", net::encode(&shot.pic))).await {
            Ok(img) => Ok(OnMap { shot, img }),
            Err(_) => Err("The photo didn't load. Press SAT PHOTO again.".into()),
        },
        Err(e) => Err(e),
    };
    let mut s = app.borrow_mut();
    // Closed, or something else opened in the drawer meanwhile: not wanted any more.
    if !waiting(&s, n) {
        return;
    }
    let new = match got {
        Ok(m) => m,
        // A press for another day leaves the photo there is; a new place starts over.
        Err(why) if want == Want::Newest => {
            s.ui.drawer_head(HEAD);
            add(&s.ui.drawer, &el("div", "empty", &why));
            return;
        }
        Err(why) => return redraw(&s, &why),
    };
    let same = ON_MAP.with(|m| m.borrow().as_ref().is_some_and(|m| m.shot.scene == new.shot.scene));
    if let (Want::Beside(_), true) = (&want, same) {
        return redraw(&s, "That is the photo you already have: there was no other clear one up to that day. Pick an earlier day.");
    }
    if matches!(want, Want::Beside(_)) {
        OTHER.with(|o| o.replace(Some(new)));
    } else {
        OTHER.with(|o| o.replace(None));
        AREA.with(|a| a.set(Some(area)));
        put(&mut s, Some(new));
    }
    redraw(&s, "");
}

const HEAD: &str = "SATELLITE PHOTO · SENTINEL-2";

fn redraw(app: &App, why: &str) {
    let (on, other) = (ON_MAP.with(|m| m.borrow().clone()), OTHER.with(|o| o.borrow().clone()));
    app.ui.drawer_head(HEAD);
    if let Some(on) = on {
        drawer(app, &on, other.as_ref(), why);
    } else if !why.is_empty() {
        add(&app.ui.drawer, &el("div", "empty", why));
    }
}

fn picture(m: &OnMap, class: &str) -> Option<HtmlImageElement> {
    let pic = m.img.clone_node().ok()?.unchecked_into::<HtmlImageElement>();
    pic.set_class_name(class);
    pic.set_alt(&format!("Satellite photo taken {}", day(&m.shot)));
    Some(pic)
}

fn taken(m: &OnMap) -> String {
    fmt::utc_stamp(m.shot.t).chars().take(16).collect()
}

/// How much of the earlier photo the slider leaves in view: the left `pct` percent.
fn cut(pct: f64) -> String {
    format!("inset(0 {:.1}% 0 0)", 100.0 - pct.clamp(0.0, 100.0))
}

fn button(text: &str, act: &str, day: &str) -> HtmlElement {
    let b = el("button", "btn small", text);
    b.set_attribute("data-sentinel", act).ok();
    if !day.is_empty() {
        b.set_attribute("data-id", day).ok();
    }
    b
}

/// The photo with its date and credit, or two of them under a slider, and what can be done next.
fn drawer(app: &App, on: &OnMap, other: Option<&OnMap>, why: &str) {
    let ui = &app.ui;
    let shot = &on.shot;
    if !why.is_empty() {
        add(&ui.drawer, &el("div", "empty", why));
    }
    let wrap = el("div", "camwrap", "");
    let note = |text: &str| add(&wrap, &el("div", "camnote", text));
    if let Some(o) = other {
        let (old, new) = if o.shot.t < shot.t { (o, on) } else { (on, o) };
        let pair = el("div", "satpair", "");
        for (m, class) in [(new, "camimg satimg"), (old, "camimg satimg satold")] {
            if let Some(p) = picture(m, class) {
                add(&pair, &p);
            }
        }
        if let Some(p) = pair.query_selector(".satold").ok().flatten().and_then(|p| p.dyn_into::<HtmlElement>().ok()) {
            p.style().set_property("clip-path", &cut(50.0)).ok();
        }
        add(&wrap, &pair);
        let slide: HtmlInputElement = el("input", "satslide", "").unchecked_into();
        slide.set_type("range");
        slide.set_value("50");
        slide.set_attribute("aria-label", "How much of the earlier photo to show").ok();
        add(&wrap, slide.unchecked_ref());
        add(&wrap, &el("div", "ttitle", &format!("LEFT: TAKEN {} UTC · {:.0}% CLOUD", taken(old), old.shot.cloud)));
        add(&wrap, &el("div", "ttitle", &format!("RIGHT: TAKEN {} UTC · {:.0}% CLOUD", taken(new), new.shot.cloud)));
        note(&format!("ON THE MAP: THE ONE OF {}", day(shot)));
        note("LIGHT, HAZE AND THE SEASON CHANGE COLOURS TOO, NOT ONLY WHAT IS ON THE GROUND");
    } else {
        if let Some(p) = picture(on, "camimg satimg") {
            add(&wrap, &p);
        }
        add(&wrap, &el("div", "ttitle", &format!("TAKEN {} UTC", taken(on))));
    }
    let across = globe_core::geo::distance_km(shot.bounds[1], shot.bounds[0], shot.bounds[1], shot.bounds[2]);
    let cloud = if other.is_some() { "CLOUD IS FOR".to_string() } else { format!("{:.0}% CLOUD IN", shot.cloud) };
    note(&format!("NORTH UP · {across:.0} KM ACROSS · {:.0} M A PIXEL · {cloud} THE WHOLE 110 KM SCENE", shot.m_px));
    for m in [Some(on), other].into_iter().flatten().filter(|m| m.shot.covered < 0.98) {
        let pct = (m.shot.covered * 100.0).max(1.0);
        note(&format!("THE SCENE OF {} COVERS {pct:.0}% OF THIS AREA; THE REST IS THE USUAL MAP", day(&m.shot)));
    }
    if AREA.with(|a| a.get()).is_some_and(|a| a.seen > HALF_KM.1 * 1.1) {
        note("ONLY THE MIDDLE OF THE VIEW; ZOOM IN FOR A SHARPER ONE");
    }
    let mut credits = vec![credit_text(shot)];
    credits.extend(other.map(|o| credit_text(&o.shot)).filter(|c| *c != credits[0]));
    let credit = el("div", "camnote", &format!("{} · FOUND WITH EARTH SEARCH BY ELEMENT 84 · ", credits.join(" · ")));
    add(&credit, &ui::link(satshot::LICENSE_URL, "TERMS ↗"));
    add(&wrap, &credit);
    add(&ui.drawer, &wrap);

    let label = el("label", "satpick", "THE NEWEST CLEAR PHOTO UP TO ");
    let input: HtmlInputElement = el("input", "satday", "").unchecked_into();
    input.set_type("date");
    input.set_attribute("min", satshot::FIRST_DAY).ok();
    input.set_attribute("max", &fmt::utc_stamp(now()).chars().take(10).collect::<String>()).ok();
    let year_before = fmt::utc_stamp(shot.t - 365.0 * DAY_MS).chars().take(10).collect::<String>();
    input.set_value(if year_before.as_str() < satshot::FIRST_DAY { satshot::FIRST_DAY } else { &year_before });
    add(&label, input.unchecked_ref());
    add(&ui.drawer, &label);
    let row = el("div", "arow", "");
    add(&row, &button("COMPARE WITH IT", "beside", ""));
    add(&row, &button("SHOW IT INSTEAD", "day", ""));
    add(&ui.drawer, &row);
    let near: Vec<&String> = shot.days.iter().take(4).collect();
    if !near.is_empty() {
        add(&ui.drawer, &el("div", "camnote", "OTHER CLEAR DAYS, TO COMPARE WITH"));
        let row = el("div", "arow", "");
        near.iter().for_each(|d| add(&row, &button(d, "beside", d)));
        add(&ui.drawer, &row);
    }
    add(&ui.drawer, &el("div", "camnote", "EACH PRESS LOOKS UP AND FETCHES ONE PHOTO"));
    let row = el("div", "arow", "");
    if other.is_some() {
        add(&row, &button("PUT THE OTHER ONE ON THE MAP", "swap", ""));
    }
    add(&row, &button("TAKE IT OFF THE MAP", "off", ""));
    add(&ui.drawer, &row);
}

/// The slider between two photos.
pub fn wire(app: &Rc<RefCell<App>>) {
    let root = app.borrow().ui.root.clone();
    let at = root.clone();
    listen::<web_sys::Event>(root.as_ref(), "input", move |e| {
        let Some(input) = e.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) else { return };
        if !input.class_list().contains("satslide") {
            return;
        }
        if let Some(p) = at.query_selector(".satold").ok().flatten().and_then(|p| p.dyn_into::<HtmlElement>().ok()) {
            p.style().set_property("clip-path", &cut(input.value().parse().unwrap_or(50.0))).ok();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_follows_the_view() {
        // Straight down from 10 km with a 50 degree lens: 9.3 km top to bottom, wider on a wide screen.
        assert!((half_km(10_000.0, 50.0, 900.0, 900.0) - 4.66).abs() < 0.01);
        assert!((half_km(10_000.0, 50.0, 1600.0, 900.0) - 8.29).abs() < 0.01);
        assert!((half_km(10_000.0, 50.0, 390.0, 844.0) - 4.66).abs() < 0.01);
    }

    #[test]
    fn asks_for_a_day_only_when_one_is_chosen() {
        let a = Area { lat: 38.71, lon: -9.15, seen: 90.0 };
        assert_eq!(address(a, &Want::Newest), "/api/sentinel?lat=38.71000&lon=-9.15000&km=40.0");
        assert!(address(a, &Want::Beside("2025-12-24".into())).ends_with("&km=40.0&day=2025-12-24"));
        assert_eq!(
            (cut(50.0), cut(0.0), cut(140.0)),
            ("inset(0 50.0% 0 0)".into(), "inset(0 100.0% 0 0)".into(), "inset(0 0.0% 0 0)".into())
        );
    }

    #[test]
    fn says_when_it_was_taken() {
        let s = SatShot { t: 1_798_111_848_441.0, ..Default::default() };
        assert_eq!((day(&s).as_str(), credit_text(&s).as_str()), ("2026-12-24", "Contains modified Copernicus Sentinel data 2026"));
    }
}
