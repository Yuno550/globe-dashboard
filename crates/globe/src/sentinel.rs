//! SAT PHOTO: a recent Sentinel-2 satellite photo of the area on screen. Nothing is asked
//! until the button is pressed. The photo lies on the close-up map until it is taken off,
//! and the drawer shows it whole with its date and the credit the data's terms ask for.

use crate::ui::{self, add, el};
use crate::{find_attr, fmt, net, view, App};
use globe_core::satshot::{self, SatShot, HALF_KM};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use web_sys::{CanvasRenderingContext2d, HtmlImageElement};

/// The photo on the map now.
struct OnMap {
    shot: SatShot,
    img: HtmlImageElement,
}

thread_local! {
    static ON_MAP: RefCell<Option<OnMap>> = const { RefCell::new(None) };
    /// Counts presses, so an answer to an older one is dropped.
    static ASKED: Cell<u32> = const { Cell::new(0) };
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

/// Handles SAT PHOTO and the drawer's own button. False when the click was for something else.
pub fn click(app: &Rc<RefCell<App>>, ev: &web_sys::Event) -> bool {
    if find_attr(ev, "data-sentinel").is_some() {
        let mut s = app.borrow_mut();
        put(&mut s, None);
        ui::set_class(&s.ui.drawer, "hidden", true);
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
    let (lat, lon, seen) = (v.lat, v.lon, half_km(dist, fov, v.w, v.h));
    // The Nearby list redraws itself in the same drawer, so it stops first.
    s.close_near();
    let n = ASKED.with(|a| {
        a.set(a.get() + 1);
        a.get()
    });
    drawer(&s, None, seen);
    let wait = el("div", "empty", "LOOKING FOR A CLEAR PHOTO… THIS CAN TAKE HALF A MINUTE");
    wait.set_attribute("data-sentinel-wait", &n.to_string()).ok();
    add(&s.ui.drawer, &wait);
    drop(s);
    wasm_bindgen_futures::spawn_local(ask(app.clone(), n, lat, lon, seen));
    true
}

/// True while the drawer still waits for this press.
fn waiting(app: &App, n: u32) -> bool {
    !app.ui.drawer.class_list().contains("hidden")
        && app.ui.drawer.query_selector(&format!("[data-sentinel-wait=\"{n}\"]")).ok().flatten().is_some()
}

async fn ask(app: Rc<RefCell<App>>, n: u32, lat: f64, lon: f64, seen: f64) {
    let km = seen.clamp(HALF_KM.0, HALF_KM.1);
    let got = match net::post(&format!("/api/sentinel?lat={lat:.5}&lon={lon:.5}&km={km:.1}")).await {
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
    match got {
        Ok(m) => {
            drawer(&s, Some(&m), seen);
            put(&mut s, Some(m));
        }
        Err(why) => {
            drawer(&s, None, seen);
            add(&s.ui.drawer, &el("div", "empty", &why));
        }
    }
}

/// The drawer's head, and with a photo: the photo, its date, its credit and the button that takes it off.
fn drawer(app: &App, m: Option<&OnMap>, seen: f64) {
    let ui = &app.ui;
    ui.drawer_head("SATELLITE PHOTO · SENTINEL-2");
    let Some(OnMap { shot, img }) = m else { return };
    let wrap = el("div", "camwrap", "");
    if let Ok(pic) = img.clone_node().map(wasm_bindgen::JsCast::unchecked_into::<HtmlImageElement>) {
        pic.set_class_name("camimg satimg");
        pic.set_alt(&format!("Satellite photo taken {}", day(shot)));
        add(&wrap, &pic);
    }
    let stamp: String = fmt::utc_stamp(shot.t).chars().take(16).collect();
    let across = globe_core::geo::distance_km(shot.bounds[1], shot.bounds[0], shot.bounds[1], shot.bounds[2]);
    add(&wrap, &el("div", "ttitle", &format!("TAKEN {stamp} UTC")));
    let note = el(
        "div",
        "camnote",
        &format!("NORTH UP · {across:.0} KM ACROSS · {:.0} M A PIXEL · {:.0}% CLOUD IN THE WHOLE 110 KM SCENE", shot.m_px, shot.cloud),
    );
    add(&wrap, &note);
    if shot.covered < 0.98 {
        add(
            &wrap,
            &el(
                "div",
                "camnote",
                &format!("THE SCENE COVERS {:.0}% OF THIS AREA; THE REST IS THE USUAL MAP", (shot.covered * 100.0).max(1.0)),
            ),
        );
    }
    if seen > HALF_KM.1 * 1.1 {
        add(&wrap, &el("div", "camnote", "ONLY THE MIDDLE OF THE VIEW; ZOOM IN FOR A SHARPER ONE"));
    }
    let credit = el("div", "camnote", &format!("{} · FOUND WITH EARTH SEARCH BY ELEMENT 84 · ", credit_text(shot)));
    add(&credit, &ui::link(satshot::LICENSE_URL, "TERMS ↗"));
    add(&wrap, &credit);
    add(&ui.drawer, &wrap);
    let off = el("button", "btn small", "TAKE IT OFF THE MAP");
    off.set_attribute("data-sentinel", "off").ok();
    add(&ui.drawer, &off);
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
    fn says_when_it_was_taken() {
        let s = SatShot { t: 1_798_111_848_441.0, ..Default::default() };
        assert_eq!((day(&s).as_str(), credit_text(&s).as_str()), ("2026-12-24", "Contains modified Copernicus Sentinel data 2026"));
    }
}
