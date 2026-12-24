//! Things brought over from God's Eye View (https://github.com/bilawalsidhu/gods-eye-view,
//! MIT, Copyright (c) 2026 Bilawal Sidhu), redrawn in this app's own code:
//!
//! - shaded top-down sprites of planes and ships, cut from its aircraft and vessel
//!   view sheets (rendered from its MIT fleet models) by `tools/gev_sprites.py`;
//!   military planes in their own colour, as its Military Flights layer does;
//! - the picked satellite's footprint and sensor cone (its "sensor volume");
//! - a ring round the globe that shows where the sun and the moon are (its
//!   "celestial ring");
//! - a heading-up radar scope for a locked plane or ship (its Cockpit radar);
//! - north lock (Shift+N), a slow orbit of the view (O), the point under the
//!   pointer (its Intel HUD cursor line and the P key) and a frame-rate readout.
//!
//! Only things, never people: the scope and sprites show aircraft and vessels the
//! public feeds already publish.

use crate::layers;
use crate::models;
use crate::render::{Painter, MONO};
use crate::track::Target;
use globe_core::geo::{distance_km, gmst_rad, mul, to_vec, wrap_lon, EARTH_KM, RAD};
use globe_core::model::Plane;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as Ctx, HtmlCanvasElement, HtmlImageElement};

/// Sprite cell size in the strips, in pixels.
const CELL: f64 = 64.0;

/// The plane sprite strip, left to right (God's Eye View's aircraft view classes).
#[cfg_attr(not(test), allow(dead_code))]
pub const PLANE_CLASSES: [&str; 10] =
    ["airliner", "widebody", "quadjet", "turboprop", "light", "glider", "fastjet", "bizjet", "uav", "helicopter"];
/// The ship sprite strip, left to right (its vessel kinds).
pub const SHIP_KINDS: [&str; 10] =
    ["cargo", "tanker", "passenger", "highspeed", "fishing", "tug", "sailing", "pleasure", "military", "other"];

/// Plane colours: everyone, military (flagged in the open aircraft database), picked.
const PLANE_TINTS: [&str; 3] = ["#ffb547", "#ff6b4a", "#ffffff"];
/// The same in the light Atlas look: blue, red, navy (dark enough for the pale map).
const PLANE_TINTS_ATLAS: [&str; 3] = ["#1f5fa8", "#b3261e", "#0b2545"];

#[derive(Default)]
struct State {
    started: bool,
    planes: Vec<HtmlCanvasElement>,
    ships: Vec<HtmlCanvasElement>,
    north_lock: bool,
    orbit: bool,
    radar: Option<(HtmlCanvasElement, Ctx)>,
    radar_at: f64,
    radar_shown: bool,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

/// Which plane sprite a fleet model is drawn with (None: keep the arrow, for balloons and airships).
pub fn plane_class(model: &str) -> Option<usize> {
    Some(match model {
        "balloon" | "blimp" => return None,
        "a333" | "a359" | "b763" | "b77w" | "b789" | "md11" | "c17" => 1,
        "a343" | "a388" | "b744" => 2,
        "at72" | "be20" | "c30j" | "dh8d" | "pc12" | "tex2" | "v22" => 3,
        "c172" | "p28a" | "sr22" | "ultralight" => 4,
        "glider" => 5,
        "t38" => 6,
        "c56x" | "cl35" | "crj9" | "e55p" | "glf4" => 7,
        "mq9" => 8,
        "a139" | "as50" | "b06" | "b407" | "ec35" | "ec45" | "generic_heli" | "h47" | "h60" | "h64" | "r44" | "s76" => 9,
        _ => 0,
    })
}

/// Which ship sprite a ship kind is drawn with.
pub fn ship_class(kind: &str) -> usize {
    SHIP_KINDS.iter().position(|k| *k == kind).unwrap_or(9)
}

fn new_canvas(w: f64, h: f64) -> Option<(HtmlCanvasElement, Ctx)> {
    let c: HtmlCanvasElement = crate::ui::doc().create_element("canvas").ok()?.dyn_into().ok()?;
    c.set_width(w as u32);
    c.set_height(h as u32);
    let ctx: Ctx = c.get_context("2d").ok()??.dyn_into().ok()?;
    Some((c, ctx))
}

/// The grey strip multiplied by one colour per cell, keeping the sprite's own shading and edge.
fn tinted(img: &HtmlImageElement, colors: &[&str]) -> Option<HtmlCanvasElement> {
    let (w, h) = (img.natural_width() as f64, img.natural_height() as f64);
    let (c, x) = new_canvas(w, h)?;
    x.draw_image_with_html_image_element(img, 0.0, 0.0).ok()?;
    x.set_global_composite_operation("multiply").ok()?;
    for i in 0..(w / CELL) as usize {
        x.set_fill_style_str(colors[i.min(colors.len() - 1)]);
        x.fill_rect(i as f64 * CELL, 0.0, CELL, h);
    }
    x.set_global_composite_operation("destination-in").ok()?;
    x.draw_image_with_html_image_element(img, 0.0, 0.0).ok()?;
    x.set_global_composite_operation("source-over").ok()?;
    Some(c)
}

async fn load_sheets() {
    let get = |p: &'static str| async move {
        let s = crate::net::start_image(p).ok()?;
        crate::net::image_of(s, p).await.ok()
    };
    if let Some(img) = get("/models/plane-sprites.png").await {
        let list = if crate::theme::atlas() { PLANE_TINTS_ATLAS } else { PLANE_TINTS };
        let tints: Vec<HtmlCanvasElement> = list.iter().filter_map(|c| tinted(&img, &[c])).collect();
        if tints.len() == PLANE_TINTS.len() {
            ST.with(|s| s.borrow_mut().planes = tints);
        }
    }
    if let Some(img) = get("/models/ship-sprites.png").await {
        // Atlas: each kind's colour darkened to read on the pale map, and the picked one in ink.
        let kinds: Vec<_> = SHIP_KINDS.iter().map(|k| crate::theme::deepen(layers::ship_color(k), 3.0)).collect();
        let kinds: Vec<&str> = kinds.iter().map(|k| k.as_ref()).collect();
        let picked = crate::theme::pick("#ffffff", crate::theme::INK);
        if let (Some(a), Some(b)) = (tinted(&img, &kinds), tinted(&img, &[picked])) {
            ST.with(|s| s.borrow_mut().ships = vec![a, b]);
        }
    }
}

fn ensure_loaded() {
    let go = ST.with(|s| {
        let mut s = s.borrow_mut();
        !std::mem::replace(&mut s.started, true)
    });
    if go {
        wasm_bindgen_futures::spawn_local(load_sheets());
    }
}

fn sprite(c: &Ctx, sheet: &HtmlCanvasElement, cell: usize, x: f64, y: f64, a: f64, s: f64) {
    c.save();
    c.translate(x, y).ok();
    c.rotate(a).ok();
    c.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
        sheet,
        cell as f64 * CELL,
        0.0,
        CELL,
        CELL,
        -s / 2.0,
        -s / 2.0,
        s,
        s,
    )
    .ok();
    c.restore();
}

/// Planes as shaded top-down shapes of their type, turned to their heading. Returns false
/// (and draws nothing) when the arrows should be drawn instead: far out, in the 3D close-up,
/// with effects reduced, or before the sprites have loaded.
pub fn planes(p: &Painter, pts: &[(f64, f64, f64, &Plane)], marked: &dyn Fn(&str) -> bool, low: bool) -> bool {
    if low || p.view.is_3d() || p.view.zoom < 2.0 {
        return false;
    }
    ensure_loaded();
    ST.with(|s| {
        let s = s.borrow();
        if s.planes.len() < PLANE_TINTS.len() {
            return false;
        }
        let c = p.ctx;
        let base = (p.view.zoom.sqrt() * 2.6).clamp(2.6, 7.0);
        let (w, h) = (p.view.w, p.view.h);
        // Balloons and airships keep their arrow.
        let mut rest: Vec<(f64, f64, f64, bool, f64)> = Vec::new();
        for &(lat, lon, hdg, pl) in pts {
            let (x, y, z) = p.view.project(to_vec(lat, lon));
            if z <= 0.05 || x < -40.0 || y < -40.0 || x > w + 40.0 || y > h + 40.0 {
                continue;
            }
            let (model, len) = models::for_plane(&pl.typ, &pl.cat);
            let mark = marked(&pl.id);
            let Some(cell) = plane_class(model) else {
                rest.push((lat, lon, hdg, mark, pl.alt_m));
                continue;
            };
            let len = if len > 0.0 { len } else { 36.0 };
            // About the size of the old arrows, a little bigger for big planes.
            let mut size = (base * 3.0 * (len / 38.0).sqrt()).clamp(9.0, 30.0);
            if mark {
                size *= 1.5;
                if !crate::theme::atlas() {
                    c.set_shadow_color("rgba(255,200,120,0.9)");
                    c.set_shadow_blur(10.0);
                }
            }
            let tint = if mark {
                2
            } else if pl.mil {
                1
            } else {
                0
            };
            c.set_global_alpha(if pl.alt_m < 60.0 && !mark { 0.7 } else { 1.0 });
            let a = p.screen_bearing(lat, lon, hdg).unwrap_or(hdg * RAD);
            sprite(c, &s.planes[tint], cell, x, y, a, size);
            if mark {
                c.set_shadow_blur(0.0);
            }
        }
        c.set_global_alpha(1.0);
        if !rest.is_empty() {
            p.planes(&rest);
        }
        true
    })
}

/// Ships as shaded top-down hulls of their kind, in the kind's colour. Same fallback rule as `planes`.
pub fn ships(p: &Painter, pts: &[(f64, f64, f64, &str, bool)], low: bool) -> bool {
    if low || p.view.is_3d() || p.view.zoom < 3.0 {
        return false;
    }
    ensure_loaded();
    ST.with(|s| {
        let s = s.borrow();
        if s.ships.len() < 2 {
            return false;
        }
        let c = p.ctx;
        let base = (p.view.zoom.sqrt() * 2.0).clamp(1.8, 6.0);
        let (w, h) = (p.view.w, p.view.h);
        for &(lat, lon, course, kind, mark) in pts {
            let (x, y, z) = p.view.project(to_vec(lat, lon));
            if z <= 0.05 || x < -30.0 || y < -30.0 || x > w + 30.0 || y > h + 30.0 {
                continue;
            }
            let a = p.screen_bearing(lat, lon, course).unwrap_or(course * RAD);
            let size = (base * 4.0).clamp(9.0, 24.0) * if mark { 1.6 } else { 1.0 };
            c.set_global_alpha(if mark { 1.0 } else { 0.92 });
            sprite(c, &s.ships[usize::from(mark)], ship_class(kind), x, y, a, size);
        }
        c.set_global_alpha(1.0);
        true
    })
}

/// Ground distance (km) from the point under a satellite to its horizon,
/// for a satellite `alt_km` up, seen at `elev_deg` above the horizon.
pub fn footprint_km(alt_km: f64, elev_deg: f64) -> f64 {
    let r = EARTH_KM;
    let e = elev_deg * RAD;
    // Earth central angle from the sub-point to where the satellite stands elev_deg high.
    let lam = (r / (r + alt_km.max(0.0)) * e.cos()).acos() - e;
    // At zero height the sum is zero bar rounding.
    if lam > 1e-9 {
        lam * r
    } else {
        0.0
    }
}

/// The picked satellite's footprint on the ground and the cone from the satellite down to it.
pub fn sat_footprint(p: &Painter, lat: f64, lon: f64, alt_km: f64, calm: bool) {
    if p.view.is_3d() || alt_km <= 0.0 {
        return;
    }
    let c = p.ctx;
    let v = &p.view;
    let k = 1.0 + alt_km / EARTH_KM;
    let q = mul(&v.m, to_vec(lat, lon));
    let r = v.r();
    let (ax, ay, az) = (v.gx + q[0] * r * k, v.gy - q[1] * r * k, q[2] * k);
    // Behind the globe: the satellite is hidden by the Earth itself.
    if az < 0.0 && (q[0] * q[0] + q[1] * q[1]).sqrt() * k < 1.0 {
        return;
    }
    let (sx, sy, sz) = v.project(to_vec(lat, lon));
    let horizon = footprint_km(alt_km, 0.0);
    let usable = footprint_km(alt_km, 10.0);
    let pulse = if calm { 0.0 } else { (p.t / 900.0).sin() * 0.08 };
    // Atlas: a dark green that reads on the pale map.
    let rgb = crate::theme::pick("125,255,176", "20,110,70");
    for (km, dash, alpha) in [(horizon, true, 0.45), (usable, false, 0.75 + pulse)] {
        let ring = crate::motion::ring(lat, lon, km, 96);
        c.set_stroke_style_str(&format!("rgba({rgb},{alpha:.2})"));
        c.set_line_width(1.0);
        if dash {
            c.set_line_dash(&js_sys::Array::of2(&3.0.into(), &5.0.into())).ok();
        }
        c.begin_path();
        let mut started = false;
        for (la, lo) in &ring {
            let (x, y, z) = v.project(to_vec(*la, *lo));
            if z <= 0.0 {
                started = false;
                continue;
            }
            if started {
                c.line_to(x, y);
            } else {
                c.move_to(x, y);
                started = true;
            }
        }
        c.stroke();
        c.set_line_dash(&js_sys::Array::new()).ok();
        // The cone: eight edges from the satellite down to the usable ring.
        if !dash {
            c.set_stroke_style_str(&format!("rgba({rgb},0.22)"));
            for i in (0..96).step_by(12) {
                let (la, lo) = ring[i];
                let (x, y, z) = v.project(to_vec(la, lo));
                if z > 0.0 {
                    c.begin_path();
                    c.move_to(ax, ay);
                    c.line_to(x, y);
                    c.stroke();
                }
            }
        }
    }
    // The nadir line and the satellite up at its height.
    if sz > 0.0 {
        c.set_stroke_style_str(&format!("rgba({rgb},0.7)"));
        c.set_line_dash(&js_sys::Array::of2(&1.0.into(), &3.0.into())).ok();
        c.begin_path();
        c.move_to(ax, ay);
        c.line_to(sx, sy);
        c.stroke();
        c.set_line_dash(&js_sys::Array::new()).ok();
    }
    c.set_fill_style_str(crate::theme::pick("#7dffb0", "#146e46"));
    c.begin_path();
    c.move_to(ax, ay - 5.0);
    c.line_to(ax + 5.0, ay);
    c.line_to(ax, ay + 5.0);
    c.line_to(ax - 5.0, ay);
    c.close_path();
    c.fill();
    c.set_font(&format!("600 10px {MONO}"));
    c.set_text_align("left");
    c.fill_text(&format!("FOOTPRINT {:.0} KM · 10° MASK {:.0} KM", horizon, usable), ax + 9.0, ay - 6.0).ok();
}

fn days_since_j2000(unix_ms: f64) -> f64 {
    unix_ms / 86_400_000.0 + 2_440_587.5 - 2_451_545.0
}

/// Where the moon is straight overhead, as (lat, lon). A short series (the mean
/// orbit and its largest perturbations), good to a few tenths of a degree, which
/// is plenty for a marker on a ring.
pub fn sublunar_point(unix_ms: f64) -> (f64, f64) {
    let d = days_since_j2000(unix_ms);
    let l = 218.316 + 13.176_396 * d;
    let m = (134.963 + 13.064_993 * d) * RAD;
    let f = (93.272 + 13.229_350 * d) * RAD;
    // The sun's mean anomaly and the moon's mean elongation, for the largest perturbations.
    let ms = (357.529 + 0.985_600_28 * d) * RAD;
    let e = (l - (280.459 + 0.985_647_36 * d)) * RAD;
    let lam = l + 6.289 * m.sin() - 1.274 * (m - 2.0 * e).sin() + 0.658 * (2.0 * e).sin()
        - 0.186 * ms.sin()
        - 0.059 * (2.0 * m - 2.0 * e).sin()
        - 0.057 * (m - 2.0 * e + ms).sin()
        + 0.053 * (m + 2.0 * e).sin()
        + 0.046 * (2.0 * e - ms).sin()
        + 0.041 * (m - ms).sin()
        - 0.035 * e.sin()
        - 0.031 * (m + ms).sin();
    let beta = 5.128 * f.sin() - 0.173 * (f - 2.0 * e).sin() - 0.055 * (m - f - 2.0 * e).sin() - 0.046 * (m + f - 2.0 * e).sin()
        + 0.033 * (f + 2.0 * e).sin();
    let (lam, beta) = (lam * RAD, beta * RAD);
    let eps = (23.439 - 0.000_000_4 * d) * RAD;
    let ra = (lam.sin() * eps.cos() - beta.tan() * eps.sin()).atan2(lam.cos()) / RAD;
    let dec = (beta.sin() * eps.cos() + beta.cos() * eps.sin() * lam.sin()).asin() / RAD;
    (dec, wrap_lon(ra - gmst_rad(unix_ms) / RAD))
}

/// How much of the moon's face is lit, 0 to 1, from the angle between the sun and the moon.
pub fn moon_lit(sun: (f64, f64), moon: (f64, f64)) -> f64 {
    let a = distance_km(sun.0, sun.1, moon.0, moon.1) / EARTH_KM;
    (1.0 - a.cos()) / 2.0
}

/// A thin ring round the whole Earth with the sun and the moon on it, at the
/// side of the globe they are over. Filled when they are over the side you see.
pub fn sky_ring(p: &Painter, clock: f64) {
    let v = &p.view;
    if v.is_3d() || v.zoom > 1.6 {
        return;
    }
    let c = p.ctx;
    let rr = v.r() * 1.09;
    c.set_stroke_style_str(crate::theme::pick("rgba(140,200,230,0.22)", "rgba(40,60,80,0.25)"));
    c.set_line_width(1.0);
    c.begin_path();
    c.arc(v.gx, v.gy, rr, 0.0, std::f64::consts::TAU).ok();
    c.stroke();
    // Ticks every 15 degrees, longer every 90.
    for i in 0..24 {
        let a = i as f64 * 15.0 * RAD;
        let len = if i % 6 == 0 { 7.0 } else { 3.0 };
        let (s, co) = a.sin_cos();
        c.begin_path();
        c.move_to(v.gx + co * rr, v.gy + s * rr);
        c.line_to(v.gx + co * (rr + len), v.gy + s * (rr + len));
        c.stroke();
    }
    let sun = globe_core::geo::subsolar_point(clock);
    let moon = sublunar_point(clock);
    let lit = moon_lit(sun, moon);
    c.set_font(&format!("600 10px {MONO}"));
    let (sun_col, moon_col) = if crate::theme::atlas() { ("#8a5a00", crate::theme::INK_2) } else { ("#ffd36b", "#d8e6f0") };
    for (pt, label, col) in [(sun, "SUN".to_string(), sun_col), (moon, format!("MOON {:.0}%", lit * 100.0), moon_col)] {
        let q = mul(&v.m, to_vec(pt.0, pt.1));
        let (dx, dy) = (q[0], -q[1]);
        let n = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = if n > 1e-6 { (dx / n, dy / n) } else { (0.0, -1.0) };
        let (x, y) = (v.gx + ux * rr, v.gy + uy * rr);
        c.set_fill_style_str(col);
        c.set_stroke_style_str(col);
        c.begin_path();
        c.arc(x, y, 4.5, 0.0, std::f64::consts::TAU).ok();
        if q[2] > 0.0 {
            c.fill();
        } else {
            c.set_line_width(1.2);
            c.stroke();
        }
        // The name stays off the panels and bars (the dock, the time bar), like other names.
        // On a narrow screen the ring runs off the side: the name then sits on the inner side of the dot.
        let (mut lx, ly) = (x + ux * 10.0, y + uy * 10.0 + 3.0);
        let w = label.len() as f64 * 6.5;
        let mut right = ux >= 0.0;
        if right && lx + w > v.w - 4.0 {
            (right, lx) = (false, x - 10.0);
        } else if !right && lx - w < 4.0 {
            (right, lx) = (true, x + 10.0);
        }
        let rect = [if right { lx } else { lx - w }, ly - 10.0, w, 12.0];
        if p.tags.borrow().iter().any(|&t| crate::render::overlaps(t, rect)) {
            continue;
        }
        c.set_text_align(if right { "left" } else { "right" });
        c.fill_text(&label, lx, ly).ok();
    }
    c.set_text_align("left");
}

/// Radar range steps in nautical miles: planes, ships.
const PLANE_NM: f64 = 40.0;
const SHIP_NM: f64 = 12.0;
const NM_KM: f64 = 1.852;

/// A contact's place on a heading-up scope of `range_nm`, as (x, y) from -1 to 1
/// with up being the way the own craft points, or None when out of range.
pub fn scope_xy(own: (f64, f64, f64), other: (f64, f64), range_nm: f64) -> Option<(f64, f64)> {
    let d = distance_km(own.0, own.1, other.0, other.1) / NM_KM;
    if d > range_nm || d < 1e-6 {
        return None;
    }
    let b = (globe_core::geo::bearing_deg(own.0, own.1, other.0, other.1) - own.2) * RAD;
    let k = d / range_nm;
    Some((b.sin() * k, -b.cos() * k))
}

/// The radar scope beside a locked plane or ship: heading-up, range rings, a sweep and
/// every other plane (or ship) within range. Drawn into its own small canvas.
pub fn radar(app: &crate::App, clock: f64) {
    let want = match (&app.target, app.follow) {
        (Some(Target::Plane(_)) | Some(Target::Ship(_)), true) => !app.off.contains("planes") || !app.off.contains("ships"),
        _ => false,
    };
    ST.with(|cell| {
        let mut guard = cell.borrow_mut();
        let s = &mut *guard;
        if !want {
            if s.radar_shown {
                if let Some((c, _)) = &s.radar {
                    c.class_list().add_1("hidden").ok();
                }
                s.radar_shown = false;
            }
            return;
        }
        if clock - s.radar_at < 66.0 {
            return;
        }
        s.radar_at = clock;
        if s.radar.is_none() {
            let Some((c, x)) = new_canvas(1.0, 1.0) else { return };
            c.set_class_name("gevradar hidden");
            c.set_attribute("role", "img").ok();
            c.set_attribute("aria-label", "Radar scope round the locked craft").ok();
            app.ui.root.append_child(&c).ok();
            s.radar = Some((c, x));
        }
        let Some(d) = app.data.as_ref() else { return };
        // Own craft and the contacts round it.
        let (own, contacts, nm, name): ((f64, f64, f64), Vec<(f64, f64, String)>, f64, String) = match app.target.as_ref() {
            Some(Target::Plane(id)) => {
                let Some(pl) = app.plane(id) else { return };
                let (la, lo) = app.plane_pos(pl, clock);
                let others = d
                    .planes
                    .iter()
                    .filter(|o| o.id != pl.id && app.plane_shown(o))
                    .map(|o| {
                        let (a, b) = app.plane_pos(o, clock);
                        (a, b, if o.cs.is_empty() { o.id.to_uppercase() } else { o.cs.clone() })
                    })
                    .collect();
                let nm = if pl.cs.is_empty() { pl.id.to_uppercase() } else { pl.cs.clone() };
                ((la, lo, pl.hdg), others, PLANE_NM, nm)
            }
            Some(Target::Ship(id)) => {
                let Some(sh) = d.ships.iter().find(|x| &x.id == id) else { return };
                let (la, lo) = layers::ship_pos(sh, clock);
                let hdg = if (0.0..360.0).contains(&sh.hdg) { sh.hdg } else { sh.cog };
                let others = d
                    .ships
                    .iter()
                    .filter(|o| o.id != sh.id)
                    .map(|o| {
                        let (a, b) = layers::ship_pos(o, clock);
                        (a, b, if o.name.is_empty() { o.id.clone() } else { o.name.clone() })
                    })
                    .collect();
                ((la, lo, hdg), others, SHIP_NM, sh.name.clone())
            }
            _ => return,
        };
        let Some((cv, c)) = s.radar.as_ref() else { return };
        let dpr = web_sys::window().map(|w| w.device_pixel_ratio()).unwrap_or(1.0).clamp(1.0, 3.0);
        let size = 176.0;
        let px = (size * dpr) as u32;
        if cv.width() != px {
            cv.set_width(px);
            cv.set_height(px);
        }
        c.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0).ok();
        c.clear_rect(0.0, 0.0, size, size);
        let (cx, cy, r) = (size / 2.0, size / 2.0 + 6.0, size / 2.0 - 16.0);
        c.set_fill_style_str("rgba(4,12,16,0.78)");
        c.begin_path();
        c.arc(cx, cy, r, 0.0, std::f64::consts::TAU).ok();
        c.fill();
        c.set_stroke_style_str("rgba(54,220,255,0.35)");
        c.set_line_width(1.0);
        for i in 1..=4 {
            c.begin_path();
            c.arc(cx, cy, r * i as f64 / 4.0, 0.0, std::f64::consts::TAU).ok();
            c.stroke();
        }
        c.begin_path();
        c.move_to(cx - r, cy);
        c.line_to(cx + r, cy);
        c.move_to(cx, cy - r);
        c.line_to(cx, cy + r);
        c.stroke();
        // North, which turns as the craft turns (the scope is heading-up).
        let na = -own.2 * RAD;
        let (ns, nc) = na.sin_cos();
        c.set_fill_style_str("#36dcff");
        c.set_font(&format!("700 10px {MONO}"));
        c.set_text_align("center");
        c.fill_text("N", cx + ns * (r + 8.0), cy - nc * (r + 8.0) + 3.5).ok();
        // The sweep: a bright line and a fading wedge behind it.
        let calm = app.fx_low || app.calm_motion;
        let sweep = if calm { None } else { Some((clock / 2400.0).fract() * std::f64::consts::TAU) };
        if let Some(a) = sweep {
            for k in 0..12 {
                let b = a - k as f64 * 0.045;
                c.set_stroke_style_str(&format!("rgba(54,220,255,{:.3})", 0.5 * (1.0 - k as f64 / 12.0)));
                c.begin_path();
                c.move_to(cx, cy);
                c.line_to(cx + b.sin() * r, cy - b.cos() * r);
                c.stroke();
            }
        }
        // Contacts: nearest first, at most 60, names on the nearest three.
        let mut pts: Vec<(f64, f64, f64, &str)> = contacts
            .iter()
            .filter_map(|(la, lo, n)| scope_xy(own, (*la, *lo), nm).map(|(x, y)| (x * x + y * y, x, y, n.as_str())))
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        pts.truncate(60);
        c.set_font(&format!("500 9px {MONO}"));
        c.set_text_align("left");
        for (i, (_, x, y, n)) in pts.iter().enumerate() {
            let (qx, qy) = (cx + x * r, cy + y * r);
            // Brighter just after the sweep passes.
            let glow = sweep.map_or(0.85, |a| {
                let ang = x.atan2(-*y);
                let behind = (a - ang).rem_euclid(std::f64::consts::TAU);
                (1.0 - behind / std::f64::consts::TAU).powf(2.0) * 0.8 + 0.2
            });
            c.set_fill_style_str(&format!("rgba(255,181,71,{glow:.2})"));
            c.fill_rect(qx - 2.0, qy - 2.0, 4.0, 4.0);
            if i < 3 {
                c.fill_text(&n.chars().take(9).collect::<String>(), qx + 5.0, qy - 3.0).ok();
            }
        }
        // Own craft in the middle.
        c.set_fill_style_str("#ffffff");
        c.begin_path();
        c.move_to(cx, cy - 6.0);
        c.line_to(cx + 4.0, cy + 4.0);
        c.line_to(cx - 4.0, cy + 4.0);
        c.close_path();
        c.fill();
        c.set_fill_style_str("#36dcff");
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.fill_text(&format!("RADAR · {}", name.chars().take(12).collect::<String>().to_uppercase()), 4.0, 10.0).ok();
        c.set_text_align("right");
        c.fill_text(&format!("{} IN {:.0} NM", pts.len(), nm), size - 4.0, size - 3.0).ok();
        c.set_text_align("left");
        if !s.radar_shown {
            cv.class_list().remove_1("hidden").ok();
        }
        s.radar_shown = true;
    });
}

/// Camera helpers each frame: north lock keeps north up, orbit turns the view slowly.
pub fn steer(app: &mut crate::App, dt: f64) {
    let (lock, orbit) = ST.with(|s| {
        let s = s.borrow();
        (s.north_lock, s.orbit)
    });
    let ti = app.view.tilt;
    if orbit && !app.calm_motion && app.drag.is_none() && app.fly.is_none() {
        let h = (app.view.hdg + dt.clamp(0.0, 100.0) / 1000.0 * 5.0).rem_euclid(360.0);
        app.view.orient(h, ti);
    } else if lock && app.view.hdg.abs() > 1e-6 && app.cam.is_none() {
        app.view.orient(0.0, ti);
    }
}

/// North lock on or off (Shift+N). Returns the new state.
#[wasm_bindgen]
pub fn toggle_north_lock() -> bool {
    let on = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.north_lock = !s.north_lock;
        if s.north_lock {
            s.orbit = false;
        }
        s.north_lock
    });
    if on {
        crate::with_app(|a| {
            let ti = a.view.tilt;
            a.view.orient(0.0, ti);
        });
    }
    on
}

/// Slow orbit of the view round its centre on or off (O). Returns the new state.
#[wasm_bindgen]
pub fn toggle_orbit() -> bool {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.orbit = !s.orbit;
        if s.orbit {
            s.north_lock = false;
        }
        s.orbit
    })
}

/// The point under the pointer as "lat, lon" with five decimals, or "" off the Earth.
#[wasm_bindgen]
pub fn point_at(x: f64, y: f64) -> String {
    let mut out = String::new();
    crate::with_app(|a| {
        if let Some((la, lo)) = a.view.unproject(x, y) {
            out = format!("{la:.5}, {lo:.5}");
        }
    });
    out
}

/// A short line in the app's own note toast (plain text, upper case).
#[wasm_bindgen]
pub fn hud_note(text: &str) {
    let t: String = text.chars().take(80).collect::<String>().to_uppercase();
    crate::with_app(|a| a.note(&t));
}

/// Frames a second, from the app's own smoothed frame time.
#[wasm_bindgen]
pub fn frame_rate() -> f64 {
    let mut fps = 0.0;
    crate::with_app(|a| {
        if a.frame_ms > 0.0 {
            fps = 1000.0 / a.frame_ms;
        }
    });
    fps
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::geo::subsolar_point;

    #[test]
    fn every_aircraft_model_has_a_sprite_class() {
        // The catalog copied from God's Eye View: each plane or helicopter model
        // gets the sprite that matches its own 2D icon class.
        let cat: serde_json::Value = serde_json::from_str(include_str!("../../../web/models/catalog.json")).unwrap();
        for (name, m) in cat.as_object().unwrap() {
            let kind = m["category"].as_str().unwrap();
            if kind != "aircraft" && kind != "helicopters" {
                continue;
            }
            let icon = m["icon"].as_str().unwrap();
            let class = plane_class(name).map(|i| PLANE_CLASSES[i]);
            let want = match (name.as_str(), icon) {
                ("glider", _) => "glider",
                ("mq9", _) => "uav",
                (_, "heli" | "heli_tandem") => "helicopter",
                (_, "widebody") => "widebody",
                (_, "quad") => "quadjet",
                (_, "turboprop") => "turboprop",
                (_, "light") => "light",
                (_, "rear_jet") => "bizjet",
                (_, "fighter") => "fastjet",
                _ => "airliner",
            };
            assert_eq!(class, Some(want), "{name} ({icon})");
        }
        assert_eq!(plane_class("balloon"), None);
        assert_eq!(ship_class("tanker"), 1);
        assert_eq!(ship_class("submarine?"), 9);
    }

    #[test]
    fn footprint_grows_with_height() {
        // The ISS at about 420 km sees about 2,250 km to its horizon.
        let iss = footprint_km(420.0, 0.0);
        assert!((2200.0..2320.0).contains(&iss), "{iss}");
        assert!(footprint_km(420.0, 10.0) < iss);
        // A GPS satellite sees almost half the world.
        assert!(footprint_km(20_200.0, 0.0) > 8000.0);
        assert_eq!(footprint_km(0.0, 10.0), 0.0);
    }

    #[test]
    fn moon_covers_the_sun_in_the_2024_eclipse() {
        // 8 April 2024, 18:17 UTC: greatest total solar eclipse, over Mexico and Texas.
        let t = 1_712_600_220_000.0;
        let (s, m) = (subsolar_point(t), sublunar_point(t));
        let km = distance_km(s.0, s.1, m.0, m.1);
        assert!(km < 150.0, "sun {s:?} moon {m:?} apart {km} km");
        // 21 August 2017, 18:25 UTC: greatest total eclipse, over Kentucky.
        let t2 = 1_503_339_900_000.0;
        let km2 = distance_km(subsolar_point(t2).0, subsolar_point(t2).1, sublunar_point(t2).0, sublunar_point(t2).1);
        assert!(km2 < 150.0, "{km2} km");
        assert!(moon_lit(s, m) < 0.01);
        // Two weeks later the moon is full and on the far side of the Earth.
        let f = t + 14.75 * 86_400_000.0;
        assert!(moon_lit(subsolar_point(f), sublunar_point(f)) > 0.95);
    }

    #[test]
    fn scope_is_heading_up() {
        // Heading east: a contact to the east is straight ahead (up), one to the north is to the left.
        let own = (40.0, -74.0, 90.0);
        let (x, y) = scope_xy(own, (40.0, -73.7), 40.0).unwrap();
        // 0.3° of longitude at 40° N is about 13.8 nm: 0.345 of the 40 nm scope.
        assert!(x.abs() < 0.02 && (-0.36..-0.33).contains(&y), "{x} {y}");
        let (x, y) = scope_xy(own, (40.3, -74.0), 40.0).unwrap();
        assert!(x < -0.4 && y.abs() < 0.05, "{x} {y}");
        assert_eq!(scope_xy(own, (45.0, -74.0), 40.0), None);
    }
}
