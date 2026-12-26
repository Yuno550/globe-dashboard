//! Airport weather (METAR) and flight hazard areas (SIGMET, G-AIRMET): two layers that start
//! switched off. Each list is read from our own server while its layer is on, every five minutes.

use crate::layers::on_screen;
use crate::render::{overlaps, Painter, MONO};
use crate::theme;
use crate::ui::Inspect;
use crate::view::View;
use crate::{fmt, net, now, APP};
use globe_core::avwx::{category_words, AirHazard, AvWx, Kind, Metar};
use globe_core::geo::{commas, distance_km, format_lat_lon, great_circle, to_vec, Vec3};
use std::cell::RefCell;
use std::collections::HashSet;

/// The two layer keys, as the layer list names them. An item's key is "metar:KJFK" or "avhaz:<id>".
pub const KEYS: [&str; 2] = ["metar", "avhaz"];

const EVERY_MS: f64 = 300_000.0;
/// After a failed read, or while the server's own first read is on its way.
const RETRY_MS: f64 = 15_000.0;
/// Airports are named from this zoom, and answer a click from the one after it.
const NAME_ZOOM: f64 = 14.0;
const PICK_ZOOM: f64 = 2.0;

#[derive(Default)]
struct State {
    /// When each list may be read (again); infinity while it is on its way.
    due: [f64; 2],
    metars_at: f64,
    /// Each report with its place on the globe.
    metars: Vec<(Vec3, Metar)>,
    hazards_at: f64,
    /// Each area with its outline, bent along the globe.
    hazards: Vec<(Vec<Vec3>, AirHazard)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// An outline with a point at least every 200 km, so that long sides follow the globe.
fn outline(ring: &[[f64; 2]]) -> Vec<Vec3> {
    let mut out = vec![];
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let steps = (distance_km(a[0], a[1], b[0], b[1]) / 200.0).ceil().max(1.0) as usize;
        out.extend(great_circle((a[0], a[1]), (b[0], b[1]), steps).into_iter().take(steps).map(|p| to_vec(p.0, p.1)));
    }
    out
}

impl State {
    /// The lists to read now. Marks them as on their way.
    fn wanted(&mut self, on: impl Fn(&str) -> bool, t: f64) -> Vec<usize> {
        let out: Vec<usize> = (0..KEYS.len()).filter(|&i| t >= self.due[i] && on(KEYS[i])).collect();
        for &i in &out {
            self.due[i] = f64::INFINITY;
        }
        out
    }

    fn take(&mut self, i: usize, text: Option<&str>, t: f64) {
        let got = text.and_then(|t| serde_json::from_str::<AvWx>(t).ok()).filter(|l| l.at > 0.0);
        self.due[i] = t + if got.is_some() { EVERY_MS } else { RETRY_MS };
        let Some(l) = got else { return };
        if i == 0 {
            self.metars_at = l.at;
            self.metars = l.metars.into_iter().map(|m| (to_vec(m.lat, m.lon), m)).collect();
        } else {
            self.hazards_at = l.at;
            self.hazards = l.hazards.into_iter().filter(|h| h.ring.len() >= 3).map(|h| (outline(&h.ring), h)).collect();
        }
    }

    fn count(&self, key: &str) -> Option<usize> {
        match key {
            "metar" => (self.metars_at > 0.0).then_some(self.metars.len()),
            "avhaz" => (self.hazards_at > 0.0).then_some(self.hazards.len()),
            _ => None,
        }
    }

    /// The airport under a screen point, or the smallest hazard area around it.
    fn at(&self, v: &View, on: impl Fn(&str) -> bool, x: f64, y: f64, t: f64) -> Option<String> {
        if on("metar") && v.zoom >= PICK_ZOOM {
            let near = self.metars.iter().filter_map(|(p, m)| {
                let (px, py, z) = v.project(*p);
                let d = (px - x).hypot(py - y);
                (z > 0.0 && d < 8.0).then_some((d, m))
            });
            if let Some((_, m)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
                return Some(format!("metar:{}", m.id));
            }
        }
        if !on("avhaz") {
            return None;
        }
        let around = self.hazards.iter().filter(|(_, h)| !over(h, t)).filter_map(|(ring, h)| {
            let pts = shown(v, ring);
            let size = pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs();
            inside(&pts, x, y).then_some((size, h))
        });
        around.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, h)| format!("avhaz:{}", h.id))
    }

    fn card(&self, key: &str, miles: bool, t: f64) -> Option<Inspect> {
        let (kind, id) = key.split_once(':')?;
        match kind {
            "metar" => self.metars.iter().find(|m| m.1.id == id).map(|m| airport_card(&m.1, self.metars_at, miles, t)),
            "avhaz" => self.hazards.iter().find(|h| h.1.id == id).map(|h| hazard_card(&h.1, self.hazards_at, t)),
            _ => None,
        }
    }
}

/// A warning whose time has passed since the list was read. (A G-AIRMET is a picture of one moment.)
fn over(h: &AirHazard, t: f64) -> bool {
    h.to > h.from && h.to <= t
}

/// The part of an outline on this side of the globe, on the screen.
fn shown(v: &View, ring: &[Vec3]) -> Vec<(f64, f64)> {
    ring.iter().map(|p| v.project(*p)).filter(|p| p.2 > 0.0).map(|p| (p.0, p.1)).collect()
}

fn inside(pts: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut hit = false;
    for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            hit = !hit;
        }
    }
    hit && pts.len() > 2
}

const SOURCE: &str = "NOAA Aviation Weather Center";

fn airport_card(m: &Metar, at: f64, miles: bool, t: f64) -> Inspect {
    let mut fields = vec![("FLIGHT CATEGORY".to_string(), if m.cat.is_empty() { "NOT GIVEN".into() } else { m.cat.clone() })];
    if let Some(kt) = m.kt {
        let from = match m.dir {
            _ if kt < 0.5 => "CALM".to_string(),
            Some(d) => format!("FROM {d:03.0}° AT {kt:.0} KT"),
            None => format!("VARIABLE AT {kt:.0} KT"),
        };
        fields.push(("WIND".into(), m.gust.map_or(from.clone(), |g| format!("{from}, GUSTS {g:.0}"))));
    }
    // "10+" and "6+" are the most a station reports, not what can be seen.
    let far = m.vis.ends_with('+');
    if let Ok(mi) = m.vis.trim_end_matches('+').parse::<f64>() {
        let n = if miles { mi } else { mi * 1.609_344 };
        let n = if n < 10.0 { format!("{n:.1}") } else { format!("{n:.0}") };
        fields.push((
            "VISIBILITY".into(),
            format!("{}{} {}", if far { "OVER " } else { "" }, n.trim_end_matches(".0"), if miles { "MI" } else { "KM" }),
        ));
    }
    if let Some(ft) = m.ceiling_ft {
        fields.push(("CLOUD BASE".into(), if miles { format!("{} FT", commas(ft)) } else { fmt::height(ft * 0.3048, false) }));
    }
    let temp = |c: f64| if miles { format!("{:.0}°F", c * 1.8 + 32.0) } else { format!("{c:.0}°C") };
    if let Some(c) = m.temp_c {
        fields.push(("TEMPERATURE".into(), temp(c)));
    }
    if let Some(c) = m.dew_c {
        fields.push(("DEW POINT".into(), temp(c)));
    }
    if let Some(p) = m.in_hg {
        fields.push(("PRESSURE".into(), if miles { format!("{p:.2} INHG") } else { format!("{:.0} HPA", p * 33.8639) }));
    }
    fields.push(("POSITION".into(), format_lat_lon(m.lat, m.lon)));
    Inspect {
        kind: "AIRPORT WEATHER · METAR".into(),
        mood: "weather".into(),
        title: if m.name.is_empty() { m.id.clone() } else { format!("{} · {}", m.id, m.name) },
        sub: format!("Observed {}", fmt::ago(t, m.t)),
        fields,
        note: format!("{} As sent: {}", category_words(&m.cat), m.raw),
        prov: format!("{} · Not for flying", fmt::provenance(SOURCE, at, t)),
        lat: m.lat,
        lon: m.lon,
        ..Default::default()
    }
}

fn hazard_card(h: &AirHazard, at: f64, t: f64) -> Inspect {
    let clock = |ms: f64| format!("{} UTC", fmt::utc_clock(ms).get(..5).unwrap_or(""));
    let mut fields = vec![("WARNING".to_string(), h.product.clone())];
    if !h.heights().is_empty() {
        fields.push(("HEIGHTS".into(), h.heights().to_uppercase()));
    }
    fields.push(if h.to > h.from {
        ("VALID".into(), format!("{} TO {}", clock(h.from), clock(h.to)))
    } else {
        ("FORECAST FOR".into(), clock(h.from))
    });
    if !h.region.is_empty() {
        fields.push(("AREA".into(), h.region.to_uppercase()));
    }
    let n = h.ring.len().max(1) as f64;
    // Longitudes counted from the first point, for an area across the date line.
    let lon0 = h.ring.first().map_or(0.0, |p| p[1]);
    let lat = h.ring.iter().map(|p| p[0]).sum::<f64>() / n;
    let lon = globe_core::geo::wrap_lon(lon0 + h.ring.iter().map(|p| globe_core::geo::wrap_lon(p[1] - lon0)).sum::<f64>() / n);
    Inspect {
        kind: "FLIGHT HAZARD AREA".into(),
        mood: "bad".into(),
        title: h.title(),
        fields,
        note: if h.raw.is_empty() { String::new() } else { format!("As sent: {}", h.raw) },
        prov: format!("{} · Not for flying", fmt::provenance(SOURCE, at, t)),
        lat,
        lon,
        ..Default::default()
    }
}

/// Reads what the switched-on layers need. Called on every frame; does nothing most of the time.
pub fn tend(off: &HashSet<String>) {
    let due = STATE.with(|s| s.borrow_mut().wanted(|k| !off.contains(k), now()));
    for i in due {
        wasm_bindgen_futures::spawn_local(async move {
            let got = net::get_text(&format!("/api/avwx/{}", KEYS[i])).await;
            let text = got.ok().filter(|r| r.0 == 200).map(|r| r.1);
            let n = STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.take(i, text.as_deref(), now());
                s.count(KEYS[i])
            });
            let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
            let a = app.borrow();
            if let (Some(n), Some(row)) = (n, a.ui.layer_rows.iter().find(|r| r.0 == KEYS[i])) {
                row.2.set_text_content(Some(&n.to_string()));
            }
        });
    }
}

pub fn count(key: &str) -> Option<usize> {
    STATE.with(|s| s.borrow().count(key))
}

/// The key of what is under a screen point, of the layers `on` names.
pub fn at(v: &View, on: impl Fn(&str) -> bool, x: f64, y: f64) -> Option<String> {
    STATE.with(|s| s.borrow().at(v, on, x, y, now()))
}

pub fn card(key: &str, miles: bool) -> Option<Inspect> {
    STATE.with(|s| s.borrow().card(key, miles, now()))
}

/// Draws the switched-on layers. `mark` is the key of the open card.
pub fn draw(p: &Painter, off: &HashSet<String>, mark: Option<&str>) {
    STATE.with(|s| {
        let s = s.borrow();
        if !off.contains("avhaz") {
            let t = now();
            for (ring, h) in s.hazards.iter().filter(|h| !over(&h.1, t)) {
                p.air_hazard(ring, h, mark.and_then(|k| k.strip_prefix("avhaz:")) == Some(h.id.as_str()));
            }
        }
        if !off.contains("metar") {
            p.airports(&s.metars, mark.and_then(|k| k.strip_prefix("metar:")));
        }
    });
}

/// The usual colours of flight categories on weather maps, the worst drawn last (on top).
const CATEGORIES: [(&str, &str, f64); 5] =
    [("", "#93a4ad", 0.8), ("VFR", "#4fd67f", 0.8), ("MVFR", "#5aa2ff", 1.0), ("IFR", "#ff5f5f", 1.15), ("LIFR", "#ff6df0", 1.25)];

fn color(k: Kind) -> &'static str {
    match k {
        Kind::Storm => "#ff6b6b",
        Kind::Turbulence => "#ffb14d",
        Kind::Ice => "#6fc8ff",
        Kind::Ash => "#d59bff",
        Kind::Cloud => "#b9c6cf",
        Kind::Wind => "#ffe066",
        Kind::Other => "#e0e6ea",
    }
}

impl Painter<'_> {
    fn airports(&self, list: &[(Vec3, Metar)], mark: Option<&str>) {
        let c = self.ctx;
        let zoom = self.view.zoom;
        let size = if zoom >= 8.0 {
            4.0
        } else if zoom >= 3.0 {
            2.8
        } else {
            1.6
        };
        for (cat, col, k) in CATEGORIES {
            c.begin_path();
            for (v, _) in list.iter().filter(|m| m.1.cat == cat) {
                let (x, y, z) = self.view.project(*v);
                if on_screen(self, x, y, z) {
                    c.move_to(x + size * k, y);
                    c.arc(x, y, size * k, 0.0, std::f64::consts::TAU).ok();
                }
            }
            c.set_fill_style_str(&theme::deepen(col, 3.0));
            c.fill();
            if size > 2.0 {
                c.set_stroke_style_str(theme::pick("rgba(4,10,16,0.8)", "rgba(255,255,255,0.9)"));
                c.set_line_width(1.0);
                c.stroke();
            }
        }
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        for (v, m) in list {
            let marked = mark == Some(m.id.as_str());
            if zoom < NAME_ZOOM && !marked {
                continue;
            }
            let (x, y, z) = self.view.project(*v);
            if !on_screen(self, x, y, z) {
                continue;
            }
            if marked {
                c.set_stroke_style_str(theme::pick("#ffffff", theme::INK));
                c.set_line_width(1.5);
                c.begin_path();
                c.arc(x, y, 9.0, 0.0, std::f64::consts::TAU).ok();
                c.stroke();
            }
            let text = if m.cat.is_empty() { m.id.clone() } else { format!("{} {}", m.id, m.cat) };
            let b = [x + 7.0, y - 7.0, text.len() as f64 * 5.6 + 4.0, 14.0];
            if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&t| overlaps(t, b)) {
                continue;
            }
            self.names.borrow_mut().push(b);
            c.set_fill_style_str(theme::pick("rgba(220,240,248,0.9)", theme::INK_2));
            self.halo(&text, x + 9.0, y);
            c.fill_text(&text, x + 9.0, y).ok();
        }
    }

    /// One hazard area: a light fill and a dashed outline, named once it is wide enough.
    fn air_hazard(&self, ring: &[Vec3], h: &AirHazard, marked: bool) {
        let c = self.ctx;
        let pts = shown(self.view, ring);
        if pts.len() < 3 {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in &pts {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        if x1 < 0.0 || y1 < 0.0 || x0 > self.view.w || y0 > self.view.h || (x1 - x0).max(y1 - y0) < 3.0 {
            return;
        }
        let col = color(h.kind());
        let line = theme::deepen(col, 3.0);
        c.begin_path();
        c.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            c.line_to(x, y);
        }
        c.close_path();
        c.set_global_alpha(if marked { 0.22 } else { 0.1 });
        c.set_fill_style_str(&line);
        c.fill();
        c.set_global_alpha(1.0);
        c.set_line_dash(&js_sys::Array::of2(&6.0.into(), &4.0.into())).ok();
        c.set_stroke_style_str(&line);
        c.set_line_width(if marked { 2.4 } else { 1.2 });
        c.stroke();
        c.set_line_dash(&js_sys::Array::new()).ok();
        if x1 - x0 < 80.0 && !marked {
            return;
        }
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("center");
        c.set_text_baseline("alphabetic");
        let text = h.title().to_uppercase();
        let (x, y) = ((x0 + x1) / 2.0, y0 - 5.0);
        let w = c.measure_text(&text).map(|m| m.width()).unwrap_or(160.0) + 6.0;
        let b = [x - w / 2.0, y - 10.0, w, 13.0];
        if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&r| overlaps(r, b)) {
            return;
        }
        self.names.borrow_mut().push(b);
        self.halo(&text, x, y);
        c.set_fill_style_str(&theme::deepen(col, 4.5));
        c.fill_text(&text, x, y).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> State {
        let mut s = State::default();
        let jfk = Metar {
            id: "KJFK".into(),
            name: "New York/JF Kennedy Intl".into(),
            lat: 40.6392,
            lon: -73.7639,
            t: 0.0,
            cat: "VFR".into(),
            dir: Some(260.0),
            kt: Some(14.0),
            vis: "10+".into(),
            temp_c: Some(1.7),
            dew_c: Some(-6.7),
            in_hg: Some(30.29),
            raw: "METAR KJFK 260751Z 26014KT 10SM CLR 02/M07 A3029".into(),
            ..Default::default()
        };
        let near = AirHazard {
            id: "a".into(),
            product: "SIGMET".into(),
            hazard: "TURB".into(),
            qual: "SEV".into(),
            base_ft: Some(0.0),
            top_ft: Some(7000.0),
            from: 0.0,
            to: 3_600_000.0,
            ring: vec![[10.0, 10.0], [10.0, 20.0], [20.0, 20.0], [20.0, 10.0]],
            ..Default::default()
        };
        let small = AirHazard { id: "b".into(), ring: vec![[14.0, 14.0], [14.0, 16.0], [16.0, 16.0], [16.0, 14.0]], ..near.clone() };
        s.take(0, Some(&serde_json::to_string(&AvWx { at: 5.0, metars: vec![jfk], ..Default::default() }).unwrap()), 10.0);
        s.take(1, Some(&serde_json::to_string(&AvWx { at: 5.0, hazards: vec![near, small], ..Default::default() }).unwrap()), 10.0);
        s
    }

    #[test]
    fn asked_for_only_while_on_and_again_later() {
        let mut s = State::default();
        assert!(s.wanted(|_| false, 1.0).is_empty());
        assert_eq!(s.wanted(|k| k == "avhaz", 1.0), [1]);
        assert!(s.wanted(|k| k == "avhaz", 2.0).is_empty(), "already on its way");
        // The server has not read it yet: soon again, and no count of nothing.
        s.take(1, Some(r#"{"at":0.0}"#), 10.0);
        assert_eq!(s.count("avhaz"), None);
        assert_eq!(s.wanted(|k| k == "avhaz", 10.0 + RETRY_MS), [1]);
        let mut s = full();
        assert_eq!((s.count("metar"), s.count("avhaz")), (Some(1), Some(2)));
        assert!(s.wanted(|_| true, 10.0 + RETRY_MS).is_empty());
        assert_eq!(s.wanted(|_| true, 10.0 + EVERY_MS), [0, 1]);
        s.take(0, None, 20.0);
        assert_eq!(s.count("metar"), Some(1), "a failed read keeps the last list");
    }

    #[test]
    fn a_click_finds_the_airport_or_the_smallest_area() {
        let s = full();
        let v = View::new(40.0, -73.0, 4.0);
        let (x, y, _) = v.project(to_vec(40.6392, -73.7639));
        assert_eq!(s.at(&v, |_| true, x + 3.0, y, 1.0).as_deref(), Some("metar:KJFK"));
        assert_eq!(s.at(&v, |k| k == "avhaz", x, y, 1.0), None);
        let v = View::new(15.0, 15.0, 4.0);
        let at = |la, lo, t| {
            let (x, y, _) = v.project(to_vec(la, lo));
            s.at(&v, |_| true, x, y, t)
        };
        assert_eq!(at(15.0, 15.0, 1.0).as_deref(), Some("avhaz:b"));
        assert_eq!(at(11.0, 11.0, 1.0).as_deref(), Some("avhaz:a"));
        assert_eq!(at(25.0, 15.0, 1.0), None);
        assert_eq!(at(15.0, 15.0, 3_600_001.0), None, "over by then");
    }

    #[test]
    fn cards_in_plain_words() {
        let s = full();
        let has = |c: &Inspect, k: &str, v: &str| c.fields.iter().any(|f| f.0 == k && f.1 == v);
        let c = s.card("metar:KJFK", true, 60_000.0).unwrap();
        assert_eq!(c.title, "KJFK · New York/JF Kennedy Intl");
        assert!(
            has(&c, "WIND", "FROM 260° AT 14 KT") && has(&c, "VISIBILITY", "OVER 10 MI") && has(&c, "TEMPERATURE", "35°F"),
            "{:?}",
            c.fields
        );
        assert!(c.note.starts_with("Good for flying by sight") && c.note.contains("260751Z") && c.prov.contains("Not for flying"));
        let c = s.card("metar:KJFK", false, 60_000.0).unwrap();
        assert!(has(&c, "VISIBILITY", "OVER 16 KM") && has(&c, "TEMPERATURE", "2°C") && has(&c, "PRESSURE", "1026 HPA"), "{:?}", c.fields);
        let c = s.card("avhaz:a", true, 60_000.0).unwrap();
        assert_eq!(c.title, "Severe turbulence");
        assert!(has(&c, "HEIGHTS", "SURFACE TO 7,000 FT") && has(&c, "VALID", "00:00 UTC TO 01:00 UTC"), "{:?}", c.fields);
        assert!((c.lat - 15.0).abs() < 1e-9 && (c.lon - 15.0).abs() < 1e-9);
        assert!(s.card("avhaz:zz", true, 0.0).is_none() && s.card("dam:a", true, 0.0).is_none());
    }
}
