//! Everything drawn over the Earth on a 2D canvas: borders, names, pins,
//! satellites, planes and the HUD reticle. Sizes are CSS pixels; the canvas
//! is scaled once per frame for sharp lines on high-DPI screens.

use crate::fmt;
use crate::labels::{font_px, Kind, Label};
use crate::motion;
use crate::theme::{self, pick};
use crate::view::View;
use globe_core::geo::{to_vec, Vec3, RAD};
use globe_core::model::Event;
use web_sys::CanvasRenderingContext2d as Ctx;

pub const CYAN: &str = "#36dcff";
pub const MONO: &str = "'JetBrains Mono','Cascadia Mono','SF Mono',Consolas,monospace";

pub struct Painter<'a> {
    pub ctx: &'a Ctx,
    pub view: &'a View,
    pub t: f64,
    /// Label tags already drawn this frame, so new ones don't land on top.
    pub tags: std::cell::RefCell<Vec<[f64; 4]>>,
    /// Reduced motion (the OS setting) or Reduce effects: nothing pulses.
    pub calm: bool,
    /// Place names drawn this frame (x, y, w, h): detection tags keep off them.
    pub names: std::cell::RefCell<Vec<[f64; 4]>>,
    /// No glow round dots and names: Reduce effects, or frames running slow (a software
    /// renderer blurs every glowing dot on the CPU, hundreds a frame).
    pub lean: bool,
}

/// How a reticle holds its item: under the pointer, picked, or locked on
/// (the camera follows it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Hover,
    Picked,
    Locked,
}

/// One reticle to draw: where, how big, its colour and its readout lines.
pub struct Reticle<'a> {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub color: &'a str,
    pub hold: Hold,
    pub title: &'a str,
    pub rows: &'a [String],
    /// The small line at the bottom: who published the data.
    pub foot: &'a str,
}

/// Overshoots a little and settles, so a box seems to snap into place.
pub fn ease_out_back(k: f64) -> f64 {
    let (c1, c3) = (1.2, 2.2);
    1.0 + c3 * (k - 1.0).powi(3) + c1 * (k - 1.0).powi(2)
}

/// Cuts text to fit a width, with an ellipsis.
fn clip(c: &Ctx, text: &str, max: f64) -> String {
    let width = |t: &str| c.measure_text(t).map(|m| m.width()).unwrap_or(0.0);
    if width(text) <= max {
        return text.to_string();
    }
    let mut out: String = text.to_string();
    while !out.is_empty() && width(&format!("{out}…")) > max {
        out.pop();
    }
    format!("{out}…")
}

pub(crate) fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

impl Painter<'_> {
    /// A glow of `blur` px round what's drawn next, unless drawing lean.
    fn glow(&self, blur: f64) {
        self.ctx.set_shadow_blur(if self.lean { 0.0 } else { blur });
    }

    fn font(&self, px: f64, weight: &str) {
        self.ctx.set_font(&format!("{weight} {px}px {MONO}"));
    }

    pub fn clear(&self, dpr: f64) {
        let c = self.ctx;
        c.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0).ok();
        c.clear_rect(0.0, 0.0, self.view.w, self.view.h);
    }

    /// The globe as dots of land, used until the NASA picture arrives.
    pub fn land_dots(&self, land: &[Vec3]) {
        let c = self.ctx;
        let s = (self.view.r() / 260.0).clamp(0.8, 3.0);
        c.set_fill_style_str(pick("rgba(54,220,255,0.55)", "rgba(70,100,130,0.55)"));
        for v in land {
            let (x, y, z) = self.view.project(*v);
            if z > 0.0 && x > -5.0 && y > -5.0 && x < self.view.w + 5.0 && y < self.view.h + 5.0 {
                c.set_global_alpha(0.25 + 0.75 * z);
                c.fill_rect(x - s / 2.0, y - s / 2.0, s, s);
            }
        }
        c.set_global_alpha(1.0);
    }

    pub fn graticule(&self) {
        let c = self.ctx;
        c.set_stroke_style_str(pick("rgba(54,220,255,0.07)", "rgba(70,105,140,0.2)"));
        c.set_line_width(0.6);
        for lat in (-60..=60).step_by(30) {
            let pts: Vec<Vec3> = (0..=72).map(|i| to_vec(lat as f64, -180.0 + i as f64 * 5.0)).collect();
            self.poly(&pts);
        }
        for lon in (-180..180).step_by(30) {
            let pts: Vec<Vec3> = (0..=36).map(|i| to_vec(-90.0 + i as f64 * 5.0, lon as f64)).collect();
            self.poly(&pts);
        }
    }

    /// A line on the globe, broken where it goes round the back.
    fn poly(&self, pts: &[Vec3]) {
        let c = self.ctx;
        c.begin_path();
        let mut pen = false;
        for v in pts {
            let (x, y, z) = self.view.project(*v);
            if z > 0.0 {
                if pen {
                    c.line_to(x, y);
                } else {
                    c.move_to(x, y);
                    pen = true;
                }
            } else {
                pen = false;
            }
        }
        c.stroke();
    }

    pub fn lines(&self, lines: &[Vec<Vec3>], style: &str, width: f64) {
        self.ctx.set_stroke_style_str(style);
        self.ctx.set_line_width(width);
        for l in lines {
            self.poly(l);
        }
    }

    /// Atlas: a white edge round text drawn on the map, so dark names read on the sea too.
    pub(crate) fn halo(&self, text: &str, x: f64, y: f64) {
        if theme::atlas() {
            let c = self.ctx;
            c.set_stroke_style_str(theme::HALO);
            c.set_line_width(3.0);
            c.set_line_join("round");
            c.stroke_text(text, x, y).ok();
        }
    }

    pub fn labels(&self, labels: &[Label]) {
        let c = self.ctx;
        let atlas = theme::atlas();
        c.set_text_baseline("middle");
        for l in labels {
            c.set_global_alpha(l.alpha);
            match l.kind {
                Kind::Country => {
                    self.font(font_px(Kind::Country), "600");
                    c.set_text_align("left");
                    c.set_fill_style_str(pick("rgba(232,251,255,0.85)", theme::INK_2));
                    c.set_shadow_color("rgba(0,212,255,0.6)");
                    if !atlas {
                        self.glow(6.0);
                    }
                    // Spaced-out capitals, one letter at a time.
                    let step = font_px(Kind::Country) * 0.8;
                    let n = l.text.chars().count() as f64;
                    let mut x = l.x - n * step / 2.0;
                    for ch in l.text.chars() {
                        let ch = ch.to_string();
                        self.halo(&ch, x, l.y);
                        c.fill_text(&ch, x, l.y).ok();
                        x += step;
                    }
                    c.set_shadow_blur(0.0);
                }
                Kind::State => {
                    self.font(font_px(Kind::State), "400");
                    c.set_text_align("center");
                    c.set_fill_style_str(pick("rgba(150,215,235,0.7)", theme::INK_2));
                    self.halo(&l.text, l.x, l.y);
                    c.fill_text(&l.text, l.x, l.y).ok();
                }
                Kind::City => {
                    c.set_fill_style_str(pick("rgba(255,255,255,0.9)", theme::INK));
                    c.fill_rect(l.x - 1.5, l.y - 1.5, 3.0, 3.0);
                    self.font(font_px(Kind::City), "500");
                    c.set_text_align("left");
                    c.set_fill_style_str(pick("rgba(232,251,255,0.92)", theme::INK));
                    self.halo(&l.text, l.x + 6.0, l.y);
                    c.fill_text(&l.text, l.x + 6.0, l.y).ok();
                }
            }
        }
        c.set_global_alpha(1.0);
        // Remember where each name sits, so detection tags drawn later don't cover it.
        let mut names = self.names.borrow_mut();
        for l in labels {
            let px = font_px(l.kind);
            let w = crate::labels::text_w(&l.text, l.kind);
            let x0 = match l.kind {
                Kind::City => l.x - 3.0,
                Kind::Country => l.x - l.text.chars().count() as f64 * px * 0.4,
                Kind::State => l.x - w / 2.0,
            };
            let w = if l.kind == Kind::City { w + 10.0 } else { w + 2.0 };
            names.push([x0, l.y - px * 0.6, w, px * 1.2]);
        }
    }

    /// Which way a compass bearing points on screen, in radians clockwise from screen-up.
    pub fn screen_bearing(&self, lat: f64, lon: f64, brg: f64) -> Option<f64> {
        let (x0, y0, z0) = self.view.project(to_vec(lat, lon));
        let (la, lo) = motion::destination(lat, lon, brg, 5.0);
        let (x1, y1, _) = self.view.project(to_vec(la, lo));
        let (dx, dy) = (x1 - x0, y1 - y0);
        (z0 > 0.0 && dx.abs() + dy.abs() > 1e-9).then(|| dx.atan2(-dy))
    }

    /// Planes as small arrows along their heading. Marked ones are drawn white and larger.
    pub fn planes(&self, planes: &[(f64, f64, f64, bool, f64)]) {
        let c = self.ctx;
        let base = (self.view.zoom.sqrt() * 2.6).clamp(2.6, 7.0);
        for &(lat, lon, hdg, mark, alt) in planes {
            let (x, y, z) = self.view.project_alt(to_vec(lat, lon), alt);
            if z <= 0.05 || x < -20.0 || y < -20.0 || x > self.view.w + 20.0 || y > self.view.h + 20.0 {
                continue;
            }
            let a = self.screen_bearing(lat, lon, hdg).unwrap_or(hdg * RAD);
            let s = if mark { base * 1.7 } else { base };
            c.set_fill_style_str(match (mark, theme::atlas()) {
                (true, false) => "#ffffff",
                (false, false) => "rgba(255,181,71,0.85)",
                (true, true) => "#0b2545",
                (false, true) => "rgba(31,95,168,0.9)",
            });
            if mark && !theme::atlas() {
                c.set_shadow_color("rgba(255,200,120,0.95)");
                c.set_shadow_blur(10.0);
            }
            c.save();
            c.translate(x, y).ok();
            c.rotate(a).ok();
            c.begin_path();
            c.move_to(0.0, -s);
            c.line_to(s * 0.6, s * 0.8);
            c.line_to(0.0, s * 0.4);
            c.line_to(-s * 0.6, s * 0.8);
            c.close_path();
            c.fill();
            c.restore();
            c.set_shadow_blur(0.0);
        }
    }

    /// A path that fades out toward its oldest end. `rgb` is "r,g,b".
    pub fn trail(&self, pts: &[(f64, f64)], rgb: &str, width: f64) {
        let c = self.ctx;
        let n = pts.len();
        if n < 2 {
            return;
        }
        c.set_line_width(width);
        c.set_line_cap("round");
        // Atlas: every trail in the accent blue, which reads on the pale map.
        let rgb = if theme::atlas() { theme::ACCENT_RGB } else { rgb };
        let mut prev: Option<(f64, f64)> = None;
        for (i, (lat, lon)) in pts.iter().enumerate() {
            let (x, y, z) = self.view.project(to_vec(*lat, *lon));
            if z <= 0.0 {
                prev = None;
                continue;
            }
            if let Some((px, py)) = prev {
                let k = i as f64 / (n - 1) as f64;
                c.set_stroke_style_str(&format!("rgba({rgb},{:.3})", 0.08 + 0.85 * k * k));
                c.begin_path();
                c.move_to(px, py);
                c.line_to(x, y);
                c.stroke();
            }
            prev = Some((x, y));
        }
        c.set_line_cap("butt");
    }

    /// The Nearby circle: a dashed ring with its size written on it.
    pub fn ring(&self, pts: &[(f64, f64)], caption: &str) {
        let c = self.ctx;
        c.set_stroke_style_str(pick("rgba(54,220,255,0.7)", theme::ACCENT));
        c.set_line_width(1.2);
        c.set_line_dash(&js_sys::Array::of2(&6.0.into(), &5.0.into())).ok();
        let v: Vec<Vec3> = pts.iter().map(|p| to_vec(p.0, p.1)).collect();
        self.poly(&v);
        c.set_line_dash(&js_sys::Array::new()).ok();
        // Caption at the ring's northmost visible point.
        if let Some((x, y)) = pts
            .iter()
            .filter_map(|p| {
                let (x, y, z) = self.view.project(to_vec(p.0, p.1));
                (z > 0.0).then_some((x, y))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            self.font(9.5, "600");
            c.set_text_align("center");
            c.set_text_baseline("bottom");
            c.set_fill_style_str(pick(CYAN, theme::ACCENT));
            self.halo(caption, x, y - 4.0);
            c.fill_text(caption, x, y - 4.0).ok();
            c.set_text_baseline("middle");
        }
    }

    /// A detection box: corner brackets, and a tag with one or two lines of text.
    /// `lock` is the tracked target: brighter, with a closing-in animation.
    #[allow(clippy::too_many_arguments)]
    pub fn tag_box(&self, x: f64, y: f64, s: f64, col: &str, line1: &str, line2: &str, lock: bool) {
        let c = self.ctx;
        // Atlas: the same hue, dark enough for text on the white chip and the map.
        let deep = theme::deepen(col, 4.5);
        let col: &str = &deep;
        let s = if lock && !self.calm {
            let k = ((self.t / 1000.0) * 1.6).sin() * 0.5 + 0.5;
            s + 3.0 * k
        } else {
            s
        };
        self.brackets(x, y, s, col);
        if lock {
            c.set_stroke_style_str(col);
            c.set_line_width(1.0);
            for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                c.begin_path();
                c.move_to(x + dx * (s + 3.0), y + dy * (s + 3.0));
                c.line_to(x + dx * (s + 9.0), y + dy * (s + 9.0));
                c.stroke();
            }
        }
        if line1.is_empty() {
            return;
        }
        self.font(9.5, "600");
        let w1 = c.measure_text(line1).map(|m| m.width()).unwrap_or(60.0);
        self.font(9.0, "400");
        let w2 = if line2.is_empty() { 0.0 } else { c.measure_text(line2).map(|m| m.width()).unwrap_or(60.0) };
        let w = w1.max(w2) + 10.0;
        let h = if line2.is_empty() { 16.0 } else { 28.0 };
        // Right side first, then left, then below; if all are taken, brackets only.
        let tries = [
            (x + s + 6.0, y - s - h, x + s, y - s, 0.0),
            (x - s - 6.0 - w, y - s - h, x - s, y - s, w),
            (x + s + 6.0, y + s + 2.0, x + s, y + s, 0.0),
            (x - s - 6.0 - w, y + s + 2.0, x - s, y + s, w),
        ];
        let mut spot = None;
        {
            let taken = self.tags.borrow();
            for &(bx, by, ax, ay, edge) in &tries {
                let r = [bx - 2.0, by - 2.0, w + 4.0, h + 4.0];
                // On screen whole, so a tag near the edge never shows half its words.
                let fits = bx >= 2.0 && by >= 2.0 && bx + w <= self.view.w - 2.0 && by + h <= self.view.h - 2.0;
                // A name on the map wins over an unlocked tag; the locked one always shows.
                let on_name = !lock && self.names.borrow().iter().any(|&t| overlaps(t, r));
                if fits && !on_name && !taken.iter().any(|&t| overlaps(t, r)) {
                    spot = Some((bx, by, ax, ay, edge));
                    break;
                }
            }
        }
        let Some((bx, by, ax, ay, edge)) = spot else {
            return;
        };
        self.tags.borrow_mut().push([bx - 2.0, by - 2.0, w + 4.0, h + 4.0]);
        if lock {
            // Keep other tags off the lock-on brackets too.
            self.tags.borrow_mut().push([x - s - 10.0, y - s - 10.0, 2.0 * s + 20.0, 2.0 * s + 20.0]);
        }
        let ly = if by > y { by } else { by + h };
        c.set_stroke_style_str(col);
        c.set_line_width(1.0);
        c.begin_path();
        c.move_to(ax, ay);
        c.line_to(bx + edge, ly);
        c.stroke();
        c.set_fill_style_str(pick("rgba(2,10,16,0.78)", theme::CHIP));
        c.fill_rect(bx, by, w, h);
        c.stroke_rect(bx, by, w, h);
        c.set_text_align("left");
        c.set_text_baseline("middle");
        self.font(9.5, "600");
        c.set_fill_style_str(col);
        c.fill_text(line1, bx + 5.0, by + 8.5).ok();
        if !line2.is_empty() {
            self.font(9.0, "400");
            c.set_fill_style_str(pick("rgba(220,240,248,0.85)", theme::INK_2));
            c.fill_text(line2, bx + 5.0, by + 20.5).ok();
        }
    }

    /// Satellites: a dot each, names for the space stations, and the
    /// selected one's path for the next hour and a half.
    pub fn sats(&self, sats: &[(String, f64, f64, bool, &str)], track: Option<&[[f64; 3]]>) {
        let c = self.ctx;
        if let Some(tr) = track {
            // Where it has been in the last half hour, fading; where it goes next, dashed.
            let past: Vec<(f64, f64)> = tr.iter().filter(|p| p[0] < self.t && p[0] > self.t - 1_800_000.0).map(|p| (p[1], p[2])).collect();
            self.trail(&past, "54,220,255", 1.6);
            c.set_stroke_style_str(pick("rgba(54,220,255,0.5)", "rgba(31,95,168,0.6)"));
            c.set_line_width(1.0);
            c.set_line_dash(&js_sys::Array::of2(&4.0.into(), &4.0.into())).ok();
            let pts: Vec<Vec3> = tr.iter().filter(|p| p[0] >= self.t).map(|p| to_vec(p[1], p[2])).collect();
            self.poly(&pts);
            c.set_line_dash(&js_sys::Array::new()).ok();
        }
        self.font(9.5, "500");
        c.set_text_align("left");
        c.set_text_baseline("middle");
        // Names already written this frame: the ISS and Tiangong modules share one spot,
        // and two names on top of each other can't be read.
        let mut named: Vec<[f64; 4]> = Vec::new();
        for (name, lat, lon, station, col) in sats {
            let (x, y, z) = self.view.project(to_vec(*lat, *lon));
            if z <= 0.0 {
                continue;
            }
            if theme::atlas() {
                c.set_fill_style_str(&if *station { theme::INK.into() } else { theme::deepen(col, 3.0) });
            } else {
                c.set_fill_style_str(if *station { "#e8fbff" } else { col });
                c.set_shadow_color("rgba(0,212,255,0.9)");
                self.glow(if *station { 10.0 } else { 4.0 });
            }
            c.begin_path();
            c.arc(x, y, if *station { 3.0 } else { 1.7 }, 0.0, std::f64::consts::TAU).ok();
            c.fill();
            c.set_shadow_blur(0.0);
            // Names keep off the panels and bars (the painter starts with them taken).
            let rect = [x + 5.0, y - 6.0, name.len() as f64 * 6.5, 12.0];
            let under_hud = || self.tags.borrow().iter().any(|&t| overlaps(t, rect));
            let crowded = named.iter().any(|&t| overlaps(t, rect));
            let off_screen = rect[0] + rect[2] > self.view.w - 4.0;
            if (*station || self.view.zoom > 2.5) && !crowded && !off_screen && !under_hud() {
                c.set_fill_style_str(pick("rgba(180,236,250,0.8)", theme::INK));
                let up = name.to_uppercase();
                self.halo(&up, x + 6.0, y);
                c.fill_text(&up, x + 6.0, y).ok();
                named.push(rect);
            }
        }
    }

    /// News, quakes, storms and weather. Bigger items pulse.
    pub fn events(&self, events: &[&Event], selected: Option<&str>) {
        let c = self.ctx;
        // A steady ring instead of a pulse when motion is reduced.
        let pulse = if self.calm { 0.3 } else { (self.t / 1000.0 * 1.4) % 1.0 };
        for e in events {
            let (x, y, z) = self.view.project(to_vec(e.lat, e.lon));
            if z <= 0.0 {
                continue;
            }
            let col = fmt::kind_color(&e.kind).unwrap_or_else(|| fmt::mood_color(&e.mood));
            // Atlas: bright pins darkened to read on the pale land (3:1 for marks).
            let deep = theme::deepen(col, 3.0);
            let col: &str = &deep;
            let r = if e.kind == "buoy" { 1.8 + e.level as f64 } else { 2.5 + e.level as f64 * 1.3 };
            c.set_global_alpha((0.35 + z).min(1.0));
            if e.level >= 2 {
                c.set_stroke_style_str(col);
                c.set_line_width(1.2);
                c.set_global_alpha((1.0 - pulse) * 0.8 * z);
                c.begin_path();
                c.arc(x, y, r + pulse * 18.0, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
                c.set_global_alpha((0.35 + z).min(1.0));
            }
            c.set_fill_style_str(col);
            c.set_shadow_color(col);
            // Hundreds of buoys: no glow keeps the frame cheap. No glow on the light map.
            self.glow(if e.kind == "buoy" || theme::atlas() { 0.0 } else { 8.0 });
            c.begin_path();
            if e.kind == "weather" {
                c.rect(x - r * 0.7, y - r * 0.7, r * 1.4, r * 1.4);
            } else if e.kind == "volcano" {
                c.move_to(x, y - r * 1.2);
                c.line_to(x + r * 1.1, y + r * 0.8);
                c.line_to(x - r * 1.1, y + r * 0.8);
                c.close_path();
            } else if e.kind == "launch" {
                // A small rocket: a pointed body on two fins.
                c.move_to(x, y - r * 2.0);
                c.line_to(x + r * 0.7, y - r * 0.4);
                c.line_to(x + r * 1.2, y + r * 1.4);
                c.line_to(x, y + r * 0.8);
                c.line_to(x - r * 1.2, y + r * 1.4);
                c.line_to(x - r * 0.7, y - r * 0.4);
                c.close_path();
            } else if e.kind == "buoy" || e.kind == "river" {
                c.move_to(x, y - r);
                c.line_to(x + r, y);
                c.line_to(x, y + r);
                c.line_to(x - r, y);
                c.close_path();
            } else {
                c.arc(x, y, r, 0.0, std::f64::consts::TAU).ok();
            }
            c.fill();
            c.set_shadow_blur(0.0);
            if selected == Some(e.id.as_str()) {
                self.brackets(x, y, r + 9.0, pick(CYAN, theme::ACCENT));
            }
        }
        c.set_global_alpha(1.0);
    }

    pub fn home(&self, lat: f64, lon: f64) {
        let (x, y, z) = self.view.project(to_vec(lat, lon));
        if z <= 0.0 {
            return;
        }
        let c = self.ctx;
        let col = pick(CYAN, theme::ACCENT);
        c.set_stroke_style_str(col);
        c.set_line_width(1.4);
        c.begin_path();
        c.move_to(x, y - 7.0);
        c.line_to(x + 7.0, y);
        c.line_to(x, y + 7.0);
        c.line_to(x - 7.0, y);
        c.close_path();
        c.stroke();
        self.font(9.0, "600");
        c.set_fill_style_str(col);
        c.set_text_align("left");
        self.halo("HOME", x + 10.0, y);
        c.fill_text("HOME", x + 10.0, y).ok();
    }

    /// Corner brackets around a point.
    pub fn brackets(&self, x: f64, y: f64, s: f64, col: &str) {
        let c = self.ctx;
        let k = s * 0.45;
        c.set_stroke_style_str(col);
        c.set_line_width(1.4);
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            c.begin_path();
            c.move_to(x + sx * s, y + sy * (s - k));
            c.line_to(x + sx * s, y + sy * s);
            c.line_to(x + sx * (s - k), y + sy * s);
            c.stroke();
        }
    }

    /// The HUD ring around the globe: ticks, a slow-turning caption, and
    /// a crosshair with the centre's coordinates.
    pub fn reticle(&self, caption: &str) {
        let c = self.ctx;
        let v = self.view;
        let r = (v.r() + 26.0).min(v.w.min(v.h) * 0.47).max(60.0);
        // The ring sits on the globe; the crosshair stays on the point you look at.
        let (cx, cy) = (v.cx, v.gy.min(v.h * 0.5 + r * 0.6));
        c.set_stroke_style_str(pick("rgba(200,236,248,0.28)", "rgba(40,60,80,0.22)"));
        c.set_line_width(1.0);
        c.begin_path();
        c.arc(cx, cy, r, 0.0, std::f64::consts::TAU).ok();
        c.stroke();
        c.set_stroke_style_str(pick("rgba(200,236,248,0.12)", "rgba(40,60,80,0.1)"));
        c.begin_path();
        c.arc(cx, cy, r + 10.0, 0.0, std::f64::consts::TAU).ok();
        c.stroke();
        c.set_stroke_style_str(pick("rgba(200,236,248,0.45)", "rgba(40,60,80,0.38)"));
        for i in 0..72 {
            let a = i as f64 * 5.0 * RAD;
            let len = if i % 6 == 0 { 9.0 } else { 4.0 };
            c.begin_path();
            c.move_to(cx + a.cos() * r, cy + a.sin() * r);
            c.line_to(cx + a.cos() * (r - len), cy + a.sin() * (r - len));
            c.stroke();
        }
        // Caption running round the ring.
        self.font(9.0, "600");
        c.set_fill_style_str(pick("rgba(54,220,255,0.75)", theme::ACCENT));
        c.set_text_align("center");
        c.set_text_baseline("middle");
        // It turns slowly; on the lower half the letters run the other way so they never read upside down.
        let chars: Vec<char> = caption.chars().collect();
        let step = 7.2 / (r + 18.0);
        let span = chars.len() as f64 * step;
        let mid = (self.t / 1000.0 * 0.035 - std::f64::consts::FRAC_PI_2).rem_euclid(std::f64::consts::TAU);
        let lower = mid.sin() > 0.0;
        for (i, ch) in chars.iter().enumerate() {
            let k = (i as f64 + 0.5) * step;
            let (a, turn) = if lower {
                (mid + span / 2.0 - k, -std::f64::consts::FRAC_PI_2)
            } else {
                (mid - span / 2.0 + k, std::f64::consts::FRAC_PI_2)
            };
            c.save();
            c.translate(cx + a.cos() * (r + 18.0), cy + a.sin() * (r + 18.0)).ok();
            c.rotate(a + turn).ok();
            c.fill_text(&ch.to_string(), 0.0, 0.0).ok();
            c.restore();
        }
        // North marker on the ring, so a turned or tilted view still shows which way is north.
        if let Some(a) = self.screen_bearing(v.lat, v.lon, 0.0) {
            let (sx, sy) = (a.sin(), -a.cos());
            let (px, py) = (cx + sx * (r - 2.0), cy + sy * (r - 2.0));
            c.set_fill_style_str(pick("#ff5a4e", theme::ALERT));
            c.begin_path();
            c.move_to(px + sx * 12.0, py + sy * 12.0);
            c.line_to(px - sy * 5.0, py + sx * 5.0);
            c.line_to(px + sy * 5.0, py - sx * 5.0);
            c.close_path();
            c.fill();
            self.font(10.0, "700");
            c.set_text_align("center");
            c.fill_text("N", px - sx * 10.0, py - sy * 10.0).ok();
        }
        // Crosshair.
        let (hx, hy) = (v.cx, v.cy);
        c.set_stroke_style_str(pick("rgba(54,220,255,0.55)", "rgba(31,95,168,0.6)"));
        c.set_line_width(1.0);
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            c.begin_path();
            c.move_to(hx + dx * 6.0, hy + dy * 6.0);
            c.line_to(hx + dx * 16.0, hy + dy * 16.0);
            c.stroke();
        }
    }

    /// Thin corner frames on the screen edges.
    pub fn frame(&self) {
        let c = self.ctx;
        let (w, h) = (self.view.w, self.view.h);
        let m = 14.0;
        let k = 26.0;
        c.set_stroke_style_str("rgba(54,220,255,0.35)");
        c.set_line_width(1.0);
        for (x, y, sx, sy) in [(m, m, 1.0, 1.0), (w - m, m, -1.0, 1.0), (w - m, h - m, -1.0, -1.0), (m, h - m, 1.0, -1.0)] {
            c.begin_path();
            c.move_to(x, y + sy * k);
            c.line_to(x, y);
            c.line_to(x + sx * k, y);
            c.stroke();
        }
    }

    /// A targeting reticle that snaps onto a plane, ship, satellite, train,
    /// storm or quake: corner brackets that close in, and for a picked or
    /// locked item a small readout of what its public feed says.
    /// `snap` runs 0 to 1 over the first moments; `calm` drops the motion.
    pub fn reticle_on(&self, r: &Reticle<'_>, snap: f64, calm: bool) {
        let c = self.ctx;
        let (x, y) = (r.x, r.y);
        let k = if calm { 1.0 } else { ease_out_back(snap.clamp(0.0, 1.0)) };
        let fade = if calm { 1.0 } else { snap.clamp(0.0, 1.0).sqrt() };
        let s = r.size * (1.0 + 2.4 * (1.0 - k)).max(0.6);
        // Atlas: white and pale reticle colours darkened so they show on the light map.
        let deep = theme::deepen(r.color, 4.5);
        let col: &str = &deep;
        // Text on a solid bar of `col`: dark on the bright dark-look colours, white in Atlas.
        let on_col = pick("#05080b", "#ffffff");
        c.save();
        c.set_global_alpha(0.35 + 0.65 * fade);
        // While it snaps on, two faint lines cross the screen at the target.
        if !calm && snap < 1.0 && r.hold != Hold::Hover {
            c.set_global_alpha(0.32 * (1.0 - snap));
            c.set_stroke_style_str(col);
            c.set_line_width(1.0);
            c.begin_path();
            c.move_to(0.0, y);
            c.line_to(self.view.w, y);
            c.move_to(x, 0.0);
            c.line_to(x, self.view.h);
            c.stroke();
            c.set_global_alpha(0.35 + 0.65 * fade);
        }
        let (lw, arm) = match r.hold {
            Hold::Hover => (1.0, 0.38),
            Hold::Picked => (1.5, 0.42),
            Hold::Locked => (2.0, 0.5),
        };
        c.set_stroke_style_str(col);
        c.set_line_width(lw);
        let a = s * arm;
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            c.begin_path();
            c.move_to(x + sx * s, y + sy * (s - a));
            c.line_to(x + sx * s, y + sy * s);
            c.line_to(x + sx * (s - a), y + sy * s);
            c.stroke();
        }
        if r.hold != Hold::Hover {
            // A small centre mark.
            c.set_line_width(1.0);
            c.begin_path();
            c.move_to(x - 3.0, y);
            c.line_to(x + 3.0, y);
            c.move_to(x, y - 3.0);
            c.line_to(x, y + 3.0);
            c.stroke();
        }
        if r.hold == Hold::Locked {
            // Four ticks turning slowly round the box, and the LOCK tab on top.
            let turn = if calm { 0.0 } else { self.t / 1000.0 * 0.9 };
            let rr = s * std::f64::consts::SQRT_2 + 6.0;
            for i in 0..4 {
                let ang = turn + i as f64 * std::f64::consts::FRAC_PI_2 + std::f64::consts::FRAC_PI_4;
                c.begin_path();
                c.move_to(x + ang.cos() * rr, y + ang.sin() * rr);
                c.line_to(x + ang.cos() * (rr + 7.0), y + ang.sin() * (rr + 7.0));
                c.stroke();
            }
            self.font(8.5, "700");
            let tab = "LOCK";
            let tw = c.measure_text(tab).map(|m| m.width()).unwrap_or(24.0) + 8.0;
            c.set_fill_style_str(col);
            c.fill_rect(x - tw / 2.0, y - s - 14.0, tw, 11.0);
            c.set_fill_style_str(on_col);
            c.set_text_align("center");
            c.set_text_baseline("middle");
            c.fill_text(tab, x, y - s - 8.5).ok();
        }
        c.restore();
        if r.title.is_empty() {
            return;
        }
        // The readout. A hover shows its name only.
        let rows: &[String] = if r.hold == Hold::Hover { &[] } else { r.rows };
        self.font(10.5, "700");
        let mut w = c.measure_text(r.title).map(|m| m.width()).unwrap_or(80.0);
        self.font(9.5, "400");
        for row in rows {
            w = w.max(c.measure_text(row).map(|m| m.width()).unwrap_or(60.0));
        }
        if !rows.is_empty() && !r.foot.is_empty() {
            self.font(8.5, "400");
            w = w.max(c.measure_text(r.foot).map(|m| m.width()).unwrap_or(60.0));
        }
        let w = w.min(260.0) + 14.0;
        let head = 17.0;
        let line = 13.0;
        let foot = if rows.is_empty() || r.foot.is_empty() { 0.0 } else { 13.0 };
        let h = head + rows.len() as f64 * line + foot + if rows.is_empty() { 0.0 } else { 6.0 };
        let gap = 14.0;
        let tries = [
            (x + s + gap, y - s - 4.0, 1.0),
            (x - s - gap - w, y - s - 4.0, -1.0),
            (x + s + gap, y + s - h + 4.0, 1.0),
            (x - s - gap - w, y + s - h + 4.0, -1.0),
        ];
        let fits = |bx: f64, by: f64| bx >= 4.0 && by >= 4.0 && bx + w <= self.view.w - 4.0 && by + h <= self.view.h - 4.0;
        let spot = {
            let taken = self.tags.borrow();
            tries
                .iter()
                .copied()
                .find(|&(bx, by, _)| fits(bx, by) && !taken.iter().any(|&t| overlaps(t, [bx - 2.0, by - 2.0, w + 4.0, h + 4.0])))
                .or_else(|| tries.iter().copied().find(|&(bx, by, _)| fits(bx, by)))
        };
        let Some((bx, by, side)) = spot else { return };
        self.tags.borrow_mut().push([bx - 2.0, by - 2.0, w + 4.0, h + 4.0]);
        self.tags.borrow_mut().push([x - s - 8.0, y - s - 16.0, 2.0 * s + 16.0, 2.0 * s + 24.0]);
        c.save();
        c.set_global_alpha(fade);
        // Leader from the box corner to the readout.
        let (ax, ay) = (x + side * s, y - s);
        let lx = if side > 0.0 { bx } else { bx + w };
        c.set_stroke_style_str(col);
        c.set_line_width(1.0);
        c.begin_path();
        c.move_to(ax, ay);
        c.line_to(lx - side * 6.0, by + head / 2.0);
        c.line_to(lx, by + head / 2.0);
        c.stroke();
        // Header: the name on a solid bar; rows under it on dark glass.
        c.set_fill_style_str(pick("rgba(3,6,10,0.84)", theme::CHIP));
        c.fill_rect(bx, by, w, h);
        c.set_fill_style_str(col);
        c.fill_rect(bx, by, w, head);
        if !rows.is_empty() {
            c.set_stroke_style_str(col);
            c.set_global_alpha(fade * 0.55);
            c.stroke_rect(bx + 0.5, by + 0.5, w - 1.0, h - 1.0);
            c.set_global_alpha(fade);
        }
        c.set_text_align("left");
        c.set_text_baseline("middle");
        self.font(10.5, "700");
        c.set_fill_style_str(on_col);
        c.fill_text(&clip(c, r.title, w - 12.0), bx + 6.0, by + head / 2.0 + 0.5).ok();
        self.font(9.5, "400");
        for (i, row) in rows.iter().enumerate() {
            c.set_fill_style_str(pick("rgba(236,242,246,0.92)", theme::INK));
            c.fill_text(&clip(c, row, w - 12.0), bx + 6.0, by + head + 3.0 + line * (i as f64 + 0.5)).ok();
        }
        if foot > 0.0 {
            self.font(8.5, "400");
            c.set_fill_style_str(pick("rgba(236,242,246,0.5)", theme::INK_2));
            c.fill_text(&clip(c, r.foot, w - 12.0), bx + 6.0, by + h - 9.0).ok();
        }
        c.restore();
    }

    /// Faint scanlines for the CRT look.
    pub fn scanlines(&self) {
        let c = self.ctx;
        c.set_fill_style_str("rgba(0,0,0,0.18)");
        let mut y = 0.0;
        while y < self.view.h {
            c.fill_rect(0.0, y, self.view.w, 1.0);
            y += 3.0;
        }
    }
}
