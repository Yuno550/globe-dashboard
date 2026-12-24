//! The Phase 3 layers drawn over the Earth: ships, lightning, wind, hurricane
//! cones, trains and buses, places near home and radio stations. Satellites
//! get a colour per type.

use crate::motion;
use crate::render::{overlaps, Painter, MONO};
use crate::view::View;
use globe_core::geo::{distance_km, great_circle, to_vec, Vec3, RAD};
use globe_core::gnss::{Cell, Level};
use globe_core::model::{Area, BikeStation, Cone, Poi, Radio, Ship, Sighting, Vehicle, Wind};

/// Lightning stays on the globe this long, fading.
pub const STRIKE_MS: f64 = 15.0 * 60_000.0;
const WIND_PARTICLES: usize = 900;

/// Satellite colour by type.
pub fn sat_color(group: &str) -> &'static str {
    match group {
        "stations" => "#e8fbff",
        "weather" => "#7dffb0",
        "navigation" => "#ffd36b",
        "science" => "#c89bff",
        "imaging" => "#ff9f6b",
        _ => "#36dcff",
    }
}

/// Plain words for a satellite type.
pub fn sat_type(group: &str) -> &'static str {
    match group {
        "stations" => "SPACE STATION",
        "weather" => "WEATHER",
        "navigation" => "NAVIGATION (GPS, GALILEO...)",
        "science" => "SCIENCE",
        "imaging" => "EARTH IMAGING",
        "brightest" => "BRIGHT, EASY TO SEE",
        _ => "SATELLITE",
    }
}

pub fn ship_color(kind: &str) -> &'static str {
    match kind {
        "cargo" => "#5fd0ff",
        "tanker" => "#ff7a7a",
        "passenger" => "#ffffff",
        "fishing" => "#7dffb0",
        "tug" => "#ffd36b",
        "pleasure" => "#c89bff",
        _ => "#9fb3bf",
    }
}

/// Where a ship is now: pushed along its course at its last speed, for up to 20 minutes.
pub fn ship_pos(s: &Ship, now: f64) -> (f64, f64) {
    let secs = ((now - s.t) / 1000.0).clamp(0.0, 1200.0);
    let course = if s.cog.is_finite() && s.sog > 0.3 { s.cog } else { s.hdg };
    motion::dead_reckon(s.lat, s.lon, course, s.sog * 0.514_444, secs)
}

/// Wind at a point from the coarse grid, by bilinear mixing. (east, north) in m/s.
pub fn wind_at(w: &Wind, lat: f64, lon: f64) -> Option<(f64, f64)> {
    if w.nlat < 2 || w.nlon < 2 || w.u.len() != w.nlat * w.nlon || w.v.len() != w.u.len() || w.step <= 0.0 {
        return None;
    }
    let fy = ((lat - w.lat0) / w.step).clamp(0.0, (w.nlat - 1) as f64);
    let fx = (lon - w.lon0).rem_euclid(360.0) / w.step;
    let (y0, ty) = (fy.floor() as usize, fy.fract());
    let y1 = (y0 + 1).min(w.nlat - 1);
    let x0 = (fx.floor() as usize) % w.nlon;
    let x1 = (x0 + 1) % w.nlon;
    let tx = fx.fract();
    let at = |g: &[f32], y: usize, x: usize| g[y * w.nlon + x] as f64;
    let mix = |g: &[f32]| {
        let a = at(g, y0, x0) * (1.0 - tx) + at(g, y0, x1) * tx;
        let b = at(g, y1, x0) * (1.0 - tx) + at(g, y1, x1) * tx;
        a * (1.0 - ty) + b * ty
    };
    Some((mix(&w.u), mix(&w.v)))
}

/// Wind shown as drifting streaks. Cheap: a few hundred points moved each frame.
#[derive(Default)]
pub struct WindField {
    pts: Vec<(f64, f64, f64)>,
    seed: u64,
}

impl WindField {
    fn rand(&mut self) -> f64 {
        // xorshift: plenty for scattering particles.
        let mut x = self.seed.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    fn spawn(&mut self) -> (f64, f64, f64) {
        let lat = (self.rand() * 2.0 - 1.0).asin() / RAD;
        let lon = self.rand() * 360.0 - 180.0;
        let life = 2.0 + self.rand() * 4.0;
        (lat.clamp(-74.0, 74.0), lon, life)
    }

    /// Moves every streak along the wind for `dt` seconds.
    pub fn step(&mut self, w: &Wind, dt: f64) {
        if self.seed == 0 {
            self.seed = 0x9E37_79B9_7F4A_7C15;
        }
        while self.pts.len() < WIND_PARTICLES {
            let p = self.spawn();
            self.pts.push(p);
        }
        let dt = dt.clamp(0.0, 0.1);
        for i in 0..self.pts.len() {
            let (lat, lon, life) = self.pts[i];
            let next = wind_at(w, lat, lon).map(|(u, v)| {
                // About 0.12 degrees of travel per second for each m/s of wind.
                let k = 0.12 * dt;
                (lat + v * k, lon + u * k / lat.to_radians().cos().max(0.2), life - dt)
            });
            self.pts[i] = match next {
                Some(p) if p.2 > 0.0 && p.0.abs() < 76.0 => p,
                _ => self.spawn(),
            };
        }
    }

    pub fn draw(&self, p: &Painter, w: &Wind) {
        let c = p.ctx;
        c.set_line_width(1.1);
        c.set_line_cap("round");
        for &(lat, lon, life) in &self.pts {
            let Some((u, v)) = wind_at(w, lat, lon) else { continue };
            let speed = (u * u + v * v).sqrt();
            let (x, y, z) = p.view.project(to_vec(lat, lon));
            if z <= 0.05 {
                continue;
            }
            let back = 0.12 * 1.6;
            let (la0, lo0) = (lat - v * back, lon - u * back / lat.to_radians().cos().max(0.2));
            let (x0, y0, z0) = p.view.project(to_vec(la0, lo0));
            if z0 <= 0.0 {
                continue;
            }
            let fade = (life / 1.0).min(1.0) * z.min(1.0);
            let a = (0.12 + (speed / 20.0).min(1.0) * 0.5) * fade;
            c.set_stroke_style_str(&format!("rgba(200,235,255,{a:.3})"));
            c.begin_path();
            c.move_to(x0, y0);
            c.line_to(x, y);
            c.stroke();
        }
        c.set_line_cap("butt");
    }
}

/// Room, in pixels, that one lettered vehicle square needs (it is 12 px wide).
const VEHICLE_CELL: f64 = 14.0;

/// The room a bike station's numbered dot takes, and the zoom its number shows from.
const BIKE_CELL: f64 = 12.0;
const BIKES_COUNT_ZOOM: f64 = 100.0;
/// The zoom wildlife sightings are named from.
const WILDLIFE_NAMES_ZOOM: f64 = 6.0;

/// True (and the spot is kept) when nothing kept so far sits within `cell` pixels of (x, y).
fn room_for(taken: &mut std::collections::HashSet<(i64, i64)>, x: f64, y: f64, cell: f64) -> bool {
    let (cx, cy) = ((x / cell).floor() as i64, (y / cell).floor() as i64);
    for dx in -1..=1 {
        for dy in -1..=1 {
            if taken.contains(&(cx + dx, cy + dy)) {
                return false;
            }
        }
    }
    taken.insert((cx, cy));
    true
}

/// The room a place's name `w` px wide takes beside its symbol (x, y, w, h), with a little air.
pub(crate) fn poi_name_box(x: f64, y: f64, w: f64) -> [f64; 4] {
    [x + 5.0, y - 7.0, w + 4.0, 14.0]
}

/// A name's width when the canvas can't measure it: 9 px monospace is about 5.6 px a
/// letter, and a wide (CJK) letter about a full 9 px.
pub(crate) fn poi_name_w(name: &str) -> f64 {
    name.chars().map(|ch| if (ch as u32) >= 0x1100 { 9.0 } else { 5.6 }).sum()
}

pub(crate) fn on_screen(p: &Painter, x: f64, y: f64, z: f64) -> bool {
    z > 0.05 && x > -20.0 && y > -20.0 && x < p.view.w + 20.0 && y < p.view.h + 20.0
}

/// A cell's outline on the screen, or nothing when part of it is round the back.
fn cell_outline(v: &View, cell: &Cell) -> Option<Vec<(f64, f64)>> {
    cell.ring(6)
        .into_iter()
        .map(|(la, lo)| {
            let (x, y, z) = v.project(to_vec(la, lo));
            (z > 0.0).then_some((x, y))
        })
        .collect()
}

/// Whether the GPS interference cells are drawn: far closer than a cell is wide, the
/// fill would only tint the whole view.
fn gnss_shown(v: &View) -> bool {
    !v.is_3d() && v.zoom <= 40.0
}

/// The marked (not fine) GPS interference cell under a screen point, when cells are drawn.
pub fn gnss_at<'a>(v: &View, cells: &'a [Cell], x: f64, y: f64) -> Option<&'a Cell> {
    if !gnss_shown(v) {
        return None;
    }
    cells.iter().filter(|c| c.level() != Level::Fine).find(|c| cell_outline(v, c).is_some_and(|p| inside(&p, x, y)))
}

/// Whether a point is inside a closed outline (even-odd rule).
fn inside(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut hit = false;
    let mut b = ring.len().wrapping_sub(1);
    for a in 0..ring.len() {
        let ((ax, ay), (bx, by)) = (ring[a], ring[b]);
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            hit = !hit;
        }
        b = a;
    }
    hit
}

impl Painter<'_> {
    /// Ships as small hulls pointing along their course, coloured by type.
    pub fn ships(&self, ships: &[(f64, f64, f64, &str, bool)]) {
        let c = self.ctx;
        let base = (self.view.zoom.sqrt() * 2.0).clamp(1.8, 6.0);
        for &(lat, lon, course, kind, mark) in ships {
            let (x, y, z) = self.view.project(to_vec(lat, lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            let a = self.screen_bearing(lat, lon, course).unwrap_or(course * RAD);
            let s = if mark { base * 1.8 } else { base };
            if crate::theme::atlas() {
                c.set_fill_style_str(&if mark {
                    crate::theme::INK.into()
                } else {
                    crate::theme::deepen(crate::layers::ship_color(kind), 3.0)
                });
            } else {
                c.set_fill_style_str(if mark { "#ffffff" } else { crate::layers::ship_color(kind) });
            }
            c.set_global_alpha(if mark { 1.0 } else { 0.85 });
            c.save();
            c.translate(x, y).ok();
            c.rotate(a).ok();
            c.begin_path();
            c.move_to(0.0, -s * 1.2);
            c.line_to(s * 0.55, -s * 0.2);
            c.line_to(s * 0.55, s);
            c.line_to(-s * 0.55, s);
            c.line_to(-s * 0.55, -s * 0.2);
            c.close_path();
            c.fill();
            c.restore();
        }
        c.set_global_alpha(1.0);
    }

    /// Lightning: bright when new, fading over 15 minutes. The newest flash with a ring.
    pub fn strikes(&self, strikes: &[[f64; 3]]) {
        let c = self.ctx;
        // Atlas: a dark gold that shows on the pale map.
        let rgb = crate::theme::pick("255,240,150", "150,105,0");
        for s in strikes {
            let age = self.t - s[0];
            if !(0.0..STRIKE_MS).contains(&age) {
                continue;
            }
            let (x, y, z) = self.view.project(to_vec(s[1], s[2]));
            if !on_screen(self, x, y, z) {
                continue;
            }
            let k = 1.0 - age / STRIKE_MS;
            c.set_fill_style_str(&format!("rgba({rgb},{:.3})", 0.15 + 0.8 * k * k));
            c.begin_path();
            c.arc(x, y, 1.2 + 1.6 * k, 0.0, std::f64::consts::TAU).ok();
            c.fill();
            if age < 60_000.0 {
                let r = (age / 60_000.0) * 16.0;
                c.set_stroke_style_str(&format!("rgba({rgb},{:.3})", 0.7 * (1.0 - age / 60_000.0)));
                c.set_line_width(1.0);
                c.begin_path();
                c.arc(x, y, 3.0 + r, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
            }
        }
    }

    /// GPS interference cells: red or amber where planes report poor accuracy, a faint
    /// outline where enough planes report and all is well, nothing where too few fly.
    pub fn gnss(&self, cells: &[Cell]) {
        if !gnss_shown(self.view) {
            return;
        }
        let c = self.ctx;
        for cell in cells {
            let Some(pts) = cell_outline(self.view, cell) else { continue };
            c.begin_path();
            c.move_to(pts[0].0, pts[0].1);
            for &(x, y) in &pts[1..] {
                c.line_to(x, y);
            }
            c.close_path();
            let rgb = match cell.level() {
                Level::High => crate::theme::pick("255,70,80", "179,38,30"),
                Level::Some => crate::theme::pick("255,190,70", "150,105,0"),
                Level::Fine => {
                    c.set_stroke_style_str(crate::theme::pick("rgba(125,255,176,0.22)", "rgba(20,110,70,0.35)"));
                    c.set_line_width(0.7);
                    c.stroke();
                    continue;
                }
            };
            c.set_fill_style_str(&format!("rgba({rgb},0.24)"));
            c.fill();
            c.set_stroke_style_str(&format!("rgba({rgb},0.85)"));
            c.set_line_width(1.1);
            c.stroke();
            let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            // The label hangs in the cell's north-west corner, on a chip so names don't show through.
            let (x, y) = pts[18];
            let chip = [x + 3.0, y + 3.0, 152.0, 28.0];
            if hi - lo > 150.0 && on_screen(self, x, y, 1.0) && !self.tags.borrow().iter().any(|&r| overlaps(r, chip)) {
                c.set_font(&format!("600 9px {MONO}"));
                c.set_text_align("left");
                c.set_text_baseline("middle");
                let lines = ["GPS ACCURACY LOW · EST.".to_string(), format!("{} OF {} PLANES", cell.low, cell.planes)];
                c.set_fill_style_str(crate::theme::pick("rgba(4,10,16,0.82)", crate::theme::CHIP));
                c.fill_rect(x + 3.0, y + 3.0, 152.0, 28.0);
                self.names.borrow_mut().push(chip);
                c.set_fill_style_str(crate::theme::pick("rgba(255,225,215,0.95)", crate::theme::ALERT));
                for (i, text) in lines.iter().enumerate() {
                    c.fill_text(text, x + 8.0, y + 11.0 + 12.0 * i as f64).ok();
                }
            }
        }
    }

    /// Wildfire outlines: a soft orange fill. Named once a fire is big enough to read.
    pub fn perimeters(&self, fires: &[Cone]) {
        let c = self.ctx;
        for fire in fires {
            let pts: Vec<(f64, f64)> = fire
                .ring
                .iter()
                .filter_map(|p| {
                    let (x, y, z) = self.view.project(to_vec(p[0], p[1]));
                    (z > 0.0).then_some((x, y))
                })
                .collect();
            if pts.len() < 3 {
                continue;
            }
            c.begin_path();
            c.move_to(pts[0].0, pts[0].1);
            for &(x, y) in &pts[1..] {
                c.line_to(x, y);
            }
            c.close_path();
            c.set_fill_style_str("rgba(255,140,40,0.22)");
            c.fill();
            c.set_stroke_style_str("rgba(255,150,50,0.9)");
            c.set_line_width(1.2);
            c.stroke();
            let (mut lo, mut hi) = ((f64::MAX, f64::MAX), f64::MIN);
            for &(x, y) in &pts {
                if y < lo.1 {
                    lo = (x, y);
                }
                hi = hi.max(y);
            }
            if hi - lo.1 > 40.0 && !fire.name.is_empty() {
                let text = fire.name.to_uppercase();
                c.set_font(&format!("600 9px {MONO}"));
                let w = c.measure_text(&text).map(|m| m.width()).unwrap_or(140.0) + 6.0;
                let rect = [lo.0 - w / 2.0, lo.1 - 16.0, w, 13.0];
                if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&r| overlaps(r, rect)) {
                    continue;
                }
                self.names.borrow_mut().push(rect);
                c.set_text_align("center");
                c.set_text_baseline("alphabetic");
                c.set_fill_style_str(crate::theme::pick("rgba(255,180,110,0.95)", crate::theme::ALERT));
                self.halo(&text, lo.0, lo.1 - 6.0);
                c.fill_text(&text, lo.0, lo.1 - 6.0).ok();
            }
        }
    }

    /// Prohibited (red) and restricted (violet) airspace: outlines, named once an
    /// area is wide enough to read and its name covers no other name, panel or bar.
    /// Tags keep off them too.
    pub fn airspace(&self, areas: &[Area]) {
        let c = self.ctx;
        for a in areas {
            let pts: Vec<(f64, f64)> = a
                .ring
                .iter()
                .filter_map(|p| {
                    let (x, y, z) = self.view.project(to_vec(p[0], p[1]));
                    (z > 0.0).then_some((x, y))
                })
                .collect();
            if pts.len() < 3 {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for &(x, y) in &pts {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            // Off the screen, or too small to be more than a speck.
            if x1 < 0.0 || y1 < 0.0 || x0 > self.view.w || y0 > self.view.h || (x1 - x0).max(y1 - y0) < 3.0 {
                continue;
            }
            let banned = a.kind == "prohibited";
            c.begin_path();
            c.move_to(pts[0].0, pts[0].1);
            for &(x, y) in &pts[1..] {
                c.line_to(x, y);
            }
            c.close_path();
            if banned {
                c.set_fill_style_str("rgba(255,80,90,0.14)");
                c.fill();
            }
            c.set_stroke_style_str(match (banned, crate::theme::atlas()) {
                (true, false) => "rgba(255,95,105,0.9)",
                (true, true) => crate::theme::ALERT,
                (false, false) => "rgba(190,150,255,0.7)",
                (false, true) => "rgba(104,62,170,0.8)",
            });
            // Set each time: a name's halo leaves a wider line behind.
            c.set_line_width(1.0);
            c.stroke();
            if a.name.is_empty() || x1 - x0 < 60.0 {
                continue;
            }
            c.set_font(&format!("600 9px {MONO}"));
            c.set_text_align("center");
            c.set_text_baseline("alphabetic");
            let text = a.name.to_uppercase();
            let (x, y) = ((x0 + x1) / 2.0, y0 - 5.0);
            let w = c.measure_text(&text).map(|m| m.width()).unwrap_or(240.0) + 6.0;
            let rect = [x - w / 2.0, y - 10.0, w, 13.0];
            if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&r| overlaps(r, rect)) {
                continue;
            }
            c.set_fill_style_str(match (banned, crate::theme::atlas()) {
                (true, false) => "rgba(255,160,165,0.95)",
                (true, true) => crate::theme::ALERT,
                (false, false) => "rgba(214,190,255,0.95)",
                (false, true) => "#53318a",
            });
            self.halo(&text, x, y);
            c.fill_text(&text, x, y).ok();
            self.names.borrow_mut().push(rect);
        }
    }

    /// Hurricane forecast cones: a soft fill with a dashed edge.
    pub fn cones(&self, cones: &[Cone]) {
        let c = self.ctx;
        for cone in cones {
            let pts: Vec<(f64, f64)> = cone
                .ring
                .iter()
                .filter_map(|p| {
                    let (x, y, z) = self.view.project(to_vec(p[0], p[1]));
                    (z > 0.0).then_some((x, y))
                })
                .collect();
            if pts.len() < 3 {
                continue;
            }
            c.begin_path();
            c.move_to(pts[0].0, pts[0].1);
            for &(x, y) in &pts[1..] {
                c.line_to(x, y);
            }
            c.close_path();
            c.set_fill_style_str("rgba(255,90,90,0.13)");
            c.fill();
            c.set_stroke_style_str("rgba(255,120,120,0.75)");
            c.set_line_width(1.2);
            c.set_line_dash(&js_sys::Array::of2(&5.0.into(), &4.0.into())).ok();
            c.stroke();
            c.set_line_dash(&js_sys::Array::new()).ok();
            if let Some(&(x, y)) = pts.iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
                c.set_font(&format!("600 9px {MONO}"));
                c.set_text_align("center");
                c.set_fill_style_str(crate::theme::pick("rgba(255,160,160,0.95)", crate::theme::ALERT));
                let text = format!("{} · FORECAST CONE", cone.name.to_uppercase());
                self.halo(&text, x, y - 6.0);
                c.fill_text(&text, x, y - 6.0).ok();
            }
        }
    }

    /// Trains and buses: small squares, with the route letter up close.
    pub fn vehicles(&self, list: &[Vehicle], mark: Option<&str>) {
        let c = self.ctx;
        let near = self.view.zoom >= 6.0;
        c.set_font(&format!("700 8px {MONO}"));
        c.set_text_align("center");
        c.set_text_baseline("middle");
        // Whole-country feeds (Norway, Queensland) send thousands: a lettered square only where
        // there's room for one, small dots for the rest, so a region doesn't turn into one block.
        let mut taken = std::collections::HashSet::new();
        for v in list {
            let (x, y, z) = self.view.project(to_vec(v.lat, v.lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            let marked = mark == Some(v.id.as_str());
            let big = near && (marked || room_for(&mut taken, x, y, VEHICLE_CELL));
            // Unlettered ones stay small dots, so thousands of them read as a scatter, not a slab.
            let s = if big {
                6.0
            } else if list.len() > 1500 {
                1.4
            } else {
                2.2
            };
            let col = if v.system.to_lowercase().contains("subway") { "#ffd36b" } else { "#7dffb0" };
            if crate::theme::atlas() {
                c.set_fill_style_str(&if marked { crate::theme::INK.into() } else { crate::theme::deepen(col, 3.0) });
            } else {
                c.set_fill_style_str(if marked { "#ffffff" } else { col });
            }
            c.fill_rect(x - s, y - s, s * 2.0, s * 2.0);
            if big {
                c.set_fill_style_str("#041016");
                c.fill_text(&v.route.chars().take(2).collect::<String>(), x, y + 0.5).ok();
            }
        }
    }

    /// Airports, power plants and hospitals near home, once you're close enough to care.
    pub fn pois(&self, list: &[Poi]) {
        if self.view.zoom < 4.0 {
            return;
        }
        let c = self.ctx;
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        let mut shown: Vec<(f64, f64, &Poi)> = list
            .iter()
            .filter_map(|p| {
                let (x, y, z) = self.view.project(to_vec(p.lat, p.lon));
                on_screen(self, x, y, z).then_some((x, y, p))
            })
            .collect();
        // Lowest on the screen first: in a tilted close-up those are the nearest,
        // so they keep their names when the far ones crowd toward the horizon.
        shown.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let named = self.view.zoom >= 7.0;
        for (x, y, p) in shown {
            let (sym, col) = match p.kind.as_str() {
                "airport" => ("✈", "#9fe6ff"),
                "power" => ("⚡", "#ffd36b"),
                "hospital" => ("✚", "#ff8f8f"),
                _ => ("•", "#cfe8f0"),
            };
            c.set_fill_style_str(&crate::theme::deepen(col, 3.0));
            c.fill_text(sym, x - 4.0, y).ok();
            if named && !p.name.is_empty() {
                // A name only where no place name, plane tag or other name already is.
                // Measured, so names in Chinese or Japanese (twice as wide a letter) keep apart too.
                let w = c.measure_text(&p.name).map(|m| m.width()).unwrap_or_else(|_| poi_name_w(&p.name));
                let r = poi_name_box(x, y, w);
                let free = !self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&t| overlaps(t, r));
                if free {
                    self.names.borrow_mut().push(r);
                    c.set_fill_style_str(crate::theme::pick("rgba(220,240,248,0.8)", crate::theme::INK_2));
                    self.halo(&p.name, x + 7.0, y);
                    c.fill_text(&p.name, x + 7.0, y).ok();
                }
            }
        }
    }

    /// Radio stations: small green dots.
    pub fn radios(&self, list: &[Radio]) {
        let c = self.ctx;
        c.set_fill_style_str("rgba(125,255,176,0.7)");
        let r = if self.view.zoom >= 4.0 { 2.4 } else { 1.3 };
        for s in list {
            let (x, y, z) = self.view.project(to_vec(s.lat, s.lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            c.begin_path();
            c.arc(x, y, r, 0.0, std::f64::consts::TAU).ok();
            c.fill();
        }
    }

    /// Bike share stations: green dots, grey when empty or closed, with the number of
    /// bikes inside where there's room for it.
    pub fn bikes(&self, list: &[BikeStation], mark: Option<&str>) {
        let zoom = self.view.zoom;
        if zoom < CAMS_SHOW_ZOOM {
            return;
        }
        let c = self.ctx;
        c.set_font(&format!("700 9px {MONO}"));
        c.set_text_align("center");
        c.set_text_baseline("middle");
        let (some, none) = (crate::theme::deepen("#3ee6a0", 4.5), crate::theme::deepen("#8a9aa5", 4.5));
        let dot = if zoom >= CAMS_FULL_ZOOM { 2.4 } else { 1.0 };
        let mut taken = std::collections::HashSet::new();
        for s in list {
            let (x, y, z) = self.view.project(to_vec(s.lat, s.lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            let marked = mark == Some(s.id.as_str());
            let big = zoom >= BIKES_COUNT_ZOOM && (marked || room_for(&mut taken, x, y, BIKE_CELL));
            c.set_fill_style_str(if s.renting && s.bikes > 0 { &some } else { &none });
            c.begin_path();
            c.arc(x, y, if big { 8.0 } else { dot }, 0.0, std::f64::consts::TAU).ok();
            c.fill();
            if big {
                c.set_fill_style_str(crate::theme::pick("#041016", "#ffffff"));
                c.fill_text(&s.bikes.to_string(), x, y + 0.5).ok();
            }
            if marked {
                c.set_stroke_style_str(crate::theme::pick("#ffffff", crate::theme::INK));
                c.set_line_width(1.5);
                c.begin_path();
                c.arc(x, y, 11.0, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
            }
        }
    }

    /// Wildlife sightings: pink diamonds, named once you're close and there's room.
    pub fn sightings(&self, list: &[Sighting], mark: Option<&str>) {
        let c = self.ctx;
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        let named = self.view.zoom >= WILDLIFE_NAMES_ZOOM;
        let r = if self.view.zoom >= 4.0 { 4.0 } else { 3.0 };
        let fill = crate::theme::deepen("#ff9ad5", 3.0);
        for s in list {
            let (x, y, z) = self.view.project(to_vec(s.lat, s.lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            c.set_fill_style_str(&fill);
            c.begin_path();
            c.move_to(x, y - r);
            c.line_to(x + r, y);
            c.line_to(x, y + r);
            c.line_to(x - r, y);
            c.close_path();
            c.fill();
            if mark == Some(s.id.as_str()) {
                c.set_stroke_style_str(crate::theme::pick("#ffffff", crate::theme::INK));
                c.set_line_width(1.5);
                c.begin_path();
                c.arc(x, y, 9.0, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
            }
            if named {
                let name = if s.name.is_empty() { &s.species } else { &s.name };
                let w = c.measure_text(name).map(|m| m.width()).unwrap_or_else(|_| poi_name_w(name));
                let rect = poi_name_box(x, y, w);
                if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&t| overlaps(t, rect)) {
                    continue;
                }
                self.names.borrow_mut().push(rect);
                c.set_fill_style_str(crate::theme::pick("rgba(255,205,235,0.95)", crate::theme::INK_2));
                self.halo(name, x + 7.0, y);
                c.fill_text(name, x + 7.0, y).ok();
            }
        }
    }

    /// Road cameras: small cyan squares, a ring on the one whose card is open.
    pub fn cameras(&self, list: impl Iterator<Item = (f64, f64, bool)>) {
        let c = self.ctx;
        // Thousands of cameras: faint dust from far away, clear squares once you're close.
        let z = self.view.zoom;
        if z < CAMS_SHOW_ZOOM {
            return;
        }
        let (r, fill) = if z >= 20.0 {
            (3.0, "rgba(110,231,255,0.9)")
        } else if z >= CAMS_FULL_ZOOM {
            (2.2, "rgba(110,231,255,0.8)")
        } else {
            (0.8, "rgba(110,231,255,0.35)")
        };
        let fill = crate::theme::deepen(fill, 3.0);
        c.set_fill_style_str(&fill);
        for (lat, lon, mark) in list {
            let (x, y, z) = self.view.project(to_vec(lat, lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            c.fill_rect(x - r, y - r, r * 2.0, r * 2.0);
            if mark {
                c.set_stroke_style_str(crate::theme::pick("rgba(110,231,255,0.95)", crate::theme::ACCENT));
                c.set_line_width(1.5);
                c.begin_path();
                c.arc(x, y, 9.0, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
            }
        }
    }

    /// A dossier's area: a soft ring around the incident.
    pub fn dossier_ring(&self, lat: f64, lon: f64, km: f64) {
        let pts: Vec<Vec3> = motion::ring(lat, lon, km, 72).iter().map(|p| to_vec(p.0, p.1)).collect();
        let c = self.ctx;
        c.set_stroke_style_str("rgba(255,181,71,0.65)");
        c.set_line_width(1.0);
        c.set_line_dash(&js_sys::Array::of2(&2.0.into(), &4.0.into())).ok();
        c.begin_path();
        let mut started = false;
        for v in &pts {
            let (x, y, z) = self.view.project(*v);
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
    }

    /// The measuring tool: the clicked places, the shortest path between them, and its length.
    pub fn measure(&self, pts: &[(f64, f64)]) {
        let c = self.ctx;
        // Atlas: a dark amber that reads on the pale map, on a white edge.
        let amber = crate::theme::pick("#ffb547", "#8a5a00");
        let edge = crate::theme::pick("rgba(4,10,16,0.85)", "rgba(255,255,255,0.9)");
        if let [a, b] = pts {
            let path = great_circle(*a, *b, 96);
            c.set_stroke_style_str(amber);
            c.set_line_width(1.6);
            c.set_line_dash(&js_sys::Array::of2(&8.0.into(), &5.0.into())).ok();
            c.begin_path();
            let mut started = false;
            for p in &path {
                let (x, y, z) = self.view.project(to_vec(p.0, p.1));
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
            let mid = path[path.len() / 2];
            let (x, y, z) = self.view.project(to_vec(mid.0, mid.1));
            if z > 0.0 {
                let km = distance_km(a.0, a.1, b.0, b.1);
                let text = if km < 10.0 { format!("{km:.1} km") } else { format!("{} km", globe_core::geo::commas(km)) };
                c.set_font(&format!("600 11px {MONO}"));
                c.set_text_align("center");
                c.set_text_baseline("bottom");
                c.set_fill_style_str(edge);
                c.fill_text(&text, x + 1.0, y - 7.0).ok();
                self.halo(&text, x, y - 8.0);
                c.set_fill_style_str(amber);
                c.fill_text(&text, x, y - 8.0).ok();
                c.set_text_baseline("middle");
            }
        }
        for p in pts {
            let (x, y, z) = self.view.project(to_vec(p.0, p.1));
            if z > 0.0 {
                c.set_fill_style_str(amber);
                c.begin_path();
                c.arc(x, y, 4.0, 0.0, std::f64::consts::TAU).ok();
                c.fill();
                c.set_stroke_style_str(edge);
                c.set_line_width(1.5);
                c.stroke();
            }
        }
    }

    /// Notes pinned on the map by voice or typing. Plain text on the canvas.
    pub fn notes(&self, notes: &[(f64, f64, &str)]) {
        let c = self.ctx;
        c.set_font("11px ui-monospace, Menlo, Consolas, monospace");
        for &(lat, lon, text) in notes {
            let (x, y, z) = self.view.project(to_vec(lat, lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            let w = c.measure_text(text).map(|m| m.width()).unwrap_or(60.0) + 12.0;
            c.set_fill_style_str("rgba(255,214,102,0.92)");
            c.begin_path();
            c.arc(x, y, 3.0, 0.0, std::f64::consts::TAU).ok();
            c.fill();
            c.set_fill_style_str(crate::theme::pick("rgba(20,16,4,0.85)", crate::theme::CHIP));
            c.fill_rect(x + 6.0, y - 20.0, w, 17.0);
            c.set_stroke_style_str(crate::theme::pick("rgba(255,214,102,0.8)", "#8a5a00"));
            c.set_line_width(1.0);
            c.stroke_rect(x + 6.0, y - 20.0, w, 17.0);
            c.set_fill_style_str(crate::theme::pick("#ffd666", "#6b4600"));
            c.fill_text(text, x + 12.0, y - 8.0).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn place_names_side_by_side_overlap_only_when_close() {
        use super::{poi_name_box, poi_name_w};
        use crate::render::overlaps;
        let at = |x: f64, y: f64, name: &str| poi_name_box(x, y, poi_name_w(name));
        let a = at(100.0, 100.0, "Holy Name Medical Center");
        // The same row a few px on: the second name would sit on the first.
        assert!(overlaps(a, at(140.0, 104.0, "Generating Station")));
        // A line lower, or past the end of the first name: room for both.
        assert!(!overlaps(a, at(100.0, 116.0, "Generating Station")));
        assert!(!overlaps(a, at(100.0 + a[2] + 8.0, 100.0, "Generating Station")));
        // A wide-letter name takes about a full letter height per letter.
        assert!(poi_name_w("香港國際機場") > poi_name_w("HKGAIR") * 1.5);
    }

    #[test]
    fn lettered_vehicles_never_overlap() {
        let mut taken = std::collections::HashSet::new();
        // A dense country feed: a vehicle every 3 px along a line.
        let kept: Vec<f64> =
            (0..200).map(|i| i as f64 * 3.0).filter(|&x| super::room_for(&mut taken, x, 50.0, super::VEHICLE_CELL)).collect();
        assert!(kept.len() > 5 && kept.len() < 60, "{}", kept.len());
        for w in kept.windows(2) {
            assert!(w[1] - w[0] >= 12.0, "squares overlap: {w:?}");
        }
        // Spread-out city vehicles all keep their letters.
        let mut taken = std::collections::HashSet::new();
        assert!((0..20).all(|i| super::room_for(&mut taken, i as f64 * 40.0, 10.0, super::VEHICLE_CELL)));
    }

    use super::*;

    #[test]
    fn a_marked_gps_cell_is_found_under_the_pointer() {
        let v = View::new(40.0, 30.0, 4.0);
        let (row, col) = globe_core::gnss::cell_of(40.0, 30.0);
        let bad = Cell { row, col, planes: 10, low: 6 };
        let (la, lo) = bad.center();
        let (x, y, _) = v.project(to_vec(la, lo));
        assert_eq!(gnss_at(&v, std::slice::from_ref(&bad), x, y), Some(&bad));
        assert_eq!(gnss_at(&v, std::slice::from_ref(&bad), x + 400.0, y), None);
        // Too close for the cells to be drawn: nothing to click either.
        let close = View::new(la, lo, 50.0);
        let (cx, cy, _) = close.project(to_vec(la, lo));
        assert_eq!(gnss_at(&close, std::slice::from_ref(&bad), cx, cy), None);
        let fine = Cell { low: 1, ..bad };
        assert_eq!(gnss_at(&v, &[fine], x, y), None);
        assert!(inside(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)], 1.0, 3.0));
        assert!(!inside(&[], 1.0, 1.0));
    }

    #[test]
    fn wind_mixes_between_grid_points() {
        let w = Wind {
            lat0: 0.0,
            lon0: 0.0,
            step: 10.0,
            nlat: 2,
            nlon: 36,
            u: (0..72).map(|i| if i < 36 { 0.0 } else { 10.0 }).collect(),
            v: vec![1.0; 72],
            ..Default::default()
        };
        let (u, v) = wind_at(&w, 5.0, 3.0).unwrap();
        assert!((u - 5.0).abs() < 1e-9 && (v - 1.0).abs() < 1e-9);
        // Wraps across the date line.
        assert!(wind_at(&w, 0.0, -5.0).is_some());
        assert!(wind_at(&Wind::default(), 0.0, 0.0).is_none());
        let mut f = WindField::default();
        f.step(&w, 0.05);
        assert_eq!(f.pts.len(), WIND_PARTICLES);
    }

    #[test]
    fn ships_move_along_course() {
        let s = Ship { lat: 60.0, lon: 24.0, sog: 10.0, cog: 0.0, t: 0.0, ..Default::default() };
        let (la, lo) = ship_pos(&s, 600_000.0);
        assert!(la > 60.0 && (lo - 24.0).abs() < 1e-6);
        // Capped at 20 minutes.
        assert_eq!(ship_pos(&s, 1e9), ship_pos(&s, 1_200_000.0));
        assert_eq!(sat_color("weather"), "#7dffb0");
    }
}

/// Road cameras start to show (faintly) from this zoom...
pub const CAMS_SHOW_ZOOM: f64 = 3.0;
/// ...and become clear, clickable squares from this one.
pub const CAMS_FULL_ZOOM: f64 = 8.0;
