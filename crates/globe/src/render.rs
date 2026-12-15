//! Everything drawn over the Earth on a 2D canvas: borders, names, pins,
//! satellites, planes and the HUD reticle. Sizes are CSS pixels; the canvas
//! is scaled once per frame for sharp lines on high-DPI screens.

use crate::fmt;
use crate::labels::{font_px, Kind, Label};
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
}

impl Painter<'_> {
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
        c.set_fill_style_str("rgba(54,220,255,0.55)");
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
        c.set_stroke_style_str("rgba(54,220,255,0.07)");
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

    pub fn labels(&self, labels: &[Label]) {
        let c = self.ctx;
        c.set_text_baseline("middle");
        for l in labels {
            c.set_global_alpha(l.alpha);
            match l.kind {
                Kind::Country => {
                    self.font(font_px(Kind::Country), "600");
                    c.set_text_align("left");
                    c.set_fill_style_str("rgba(232,251,255,0.85)");
                    c.set_shadow_color("rgba(0,212,255,0.6)");
                    c.set_shadow_blur(6.0);
                    // Spaced-out capitals, one letter at a time.
                    let step = font_px(Kind::Country) * 0.8;
                    let n = l.text.chars().count() as f64;
                    let mut x = l.x - n * step / 2.0;
                    for ch in l.text.chars() {
                        c.fill_text(&ch.to_string(), x, l.y).ok();
                        x += step;
                    }
                    c.set_shadow_blur(0.0);
                }
                Kind::State => {
                    self.font(font_px(Kind::State), "400");
                    c.set_text_align("center");
                    c.set_fill_style_str("rgba(150,215,235,0.7)");
                    c.fill_text(&l.text, l.x, l.y).ok();
                }
                Kind::City => {
                    c.set_fill_style_str("rgba(255,255,255,0.9)");
                    c.fill_rect(l.x - 1.5, l.y - 1.5, 3.0, 3.0);
                    self.font(font_px(Kind::City), "500");
                    c.set_text_align("left");
                    c.set_fill_style_str("rgba(232,251,255,0.92)");
                    c.fill_text(&l.text, l.x + 6.0, l.y).ok();
                }
            }
        }
        c.set_global_alpha(1.0);
    }

    pub fn planes(&self, planes: &[(f64, f64, f64)]) {
        let c = self.ctx;
        c.set_fill_style_str("rgba(255,181,71,0.85)");
        let s = (self.view.zoom.sqrt() * 2.6).clamp(2.6, 7.0);
        for &(lat, lon, hdg) in planes {
            let (x, y, z) = self.view.project(to_vec(lat, lon));
            if z <= 0.05 {
                continue;
            }
            c.save();
            c.translate(x, y).ok();
            c.rotate(hdg * RAD).ok();
            c.begin_path();
            c.move_to(0.0, -s);
            c.line_to(s * 0.6, s * 0.8);
            c.line_to(0.0, s * 0.4);
            c.line_to(-s * 0.6, s * 0.8);
            c.close_path();
            c.fill();
            c.restore();
        }
    }

    /// Satellites: a dot each, names for the space stations, and the
    /// selected one's path for the next hour and a half.
    pub fn sats(&self, sats: &[(String, f64, f64, bool)], track: Option<&[[f64; 3]]>) {
        let c = self.ctx;
        if let Some(tr) = track {
            c.set_stroke_style_str("rgba(54,220,255,0.5)");
            c.set_line_width(1.0);
            c.set_line_dash(&js_sys::Array::of2(&4.0.into(), &4.0.into())).ok();
            let pts: Vec<Vec3> = tr.iter().filter(|p| p[0] >= self.t).map(|p| to_vec(p[1], p[2])).collect();
            self.poly(&pts);
            c.set_line_dash(&js_sys::Array::new()).ok();
        }
        self.font(9.5, "500");
        c.set_text_align("left");
        c.set_text_baseline("middle");
        for (name, lat, lon, station) in sats {
            let (x, y, z) = self.view.project(to_vec(*lat, *lon));
            if z <= 0.0 {
                continue;
            }
            c.set_fill_style_str(if *station { "#e8fbff" } else { "rgba(54,220,255,0.8)" });
            c.set_shadow_color("rgba(0,212,255,0.9)");
            c.set_shadow_blur(if *station { 10.0 } else { 4.0 });
            c.begin_path();
            c.arc(x, y, if *station { 3.0 } else { 1.7 }, 0.0, std::f64::consts::TAU).ok();
            c.fill();
            c.set_shadow_blur(0.0);
            if *station || self.view.zoom > 2.5 {
                c.set_fill_style_str("rgba(180,236,250,0.8)");
                c.fill_text(&name.to_uppercase(), x + 6.0, y).ok();
            }
        }
    }

    /// News, quakes, storms and weather. Bigger items pulse.
    pub fn events(&self, events: &[&Event], selected: Option<&str>) {
        let c = self.ctx;
        let pulse = (self.t / 1000.0 * 1.4) % 1.0;
        for e in events {
            let (x, y, z) = self.view.project(to_vec(e.lat, e.lon));
            if z <= 0.0 {
                continue;
            }
            let col = fmt::mood_color(&e.mood);
            let r = 2.5 + e.level as f64 * 1.3;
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
            c.set_shadow_blur(8.0);
            c.begin_path();
            if e.kind == "weather" {
                c.rect(x - r * 0.7, y - r * 0.7, r * 1.4, r * 1.4);
            } else {
                c.arc(x, y, r, 0.0, std::f64::consts::TAU).ok();
            }
            c.fill();
            c.set_shadow_blur(0.0);
            if e.sample {
                // A hollow ring marks sample pins even before you open them.
                c.set_stroke_style_str("rgba(255,255,255,0.7)");
                c.set_line_width(1.0);
                c.begin_path();
                c.arc(x, y, r + 2.5, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
            }
            if selected == Some(e.id.as_str()) {
                self.brackets(x, y, r + 9.0, CYAN);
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
        c.set_stroke_style_str(CYAN);
        c.set_line_width(1.4);
        c.begin_path();
        c.move_to(x, y - 7.0);
        c.line_to(x + 7.0, y);
        c.line_to(x, y + 7.0);
        c.line_to(x - 7.0, y);
        c.close_path();
        c.stroke();
        self.font(9.0, "600");
        c.set_fill_style_str(CYAN);
        c.set_text_align("left");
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
        let (cx, cy) = (v.cx, v.cy);
        c.set_stroke_style_str("rgba(200,236,248,0.28)");
        c.set_line_width(1.0);
        c.begin_path();
        c.arc(cx, cy, r, 0.0, std::f64::consts::TAU).ok();
        c.stroke();
        c.set_stroke_style_str("rgba(200,236,248,0.12)");
        c.begin_path();
        c.arc(cx, cy, r + 10.0, 0.0, std::f64::consts::TAU).ok();
        c.stroke();
        c.set_stroke_style_str("rgba(200,236,248,0.45)");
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
        c.set_fill_style_str("rgba(54,220,255,0.75)");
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
        // Crosshair.
        c.set_stroke_style_str("rgba(54,220,255,0.55)");
        c.set_line_width(1.0);
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            c.begin_path();
            c.move_to(cx + dx * 6.0, cy + dy * 6.0);
            c.line_to(cx + dx * 16.0, cy + dy * 16.0);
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
