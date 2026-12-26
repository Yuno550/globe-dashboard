//! Conflict reports, shipwrecks, the US storm outlook, US alert areas and plate boundaries.
//! All five layers start switched off. The first four are asked for from our own server only
//! while their layer is on; the plate boundaries ship with the app.

use crate::layers::{on_screen, poi_name_box, poi_name_w};
use crate::render::{overlaps, Painter, MONO};
use crate::theme;
use crate::ui::Inspect;
use crate::view::View;
use crate::{fmt, net, now, App, APP};
use globe_core::geo::{commas, format_lat_lon, from_vec, to_vec, Vec3};
use globe_core::hazmap::{code_words, inside, plates, wreck_source, Boundary, Listed, Meet, Report, Wreck, Zone};
use std::collections::HashSet;

/// The layer keys, as the layer list names them: the four the server answers for, then the plates.
pub const KEYS: [&str; 5] = ["conflict", "wrecks", "outlook", "usalerts", "plates"];

/// While its layer is on, a list is asked for again this often...
const AGAIN_MS: f64 = 300_000.0;
/// ...the wrecks, 2 MB that change once a week, less often...
const AGAIN_WRECKS_MS: f64 = 3_600_000.0;
/// ...or this often while the server is still fetching it, more slowly after a few tries.
const WAIT_MS: f64 = 4_000.0;
const WAIT_LONG_MS: f64 = 30_000.0;
const QUICK_TRIES: u32 = 40;
/// Dots answer a click from this zoom; further out they sit too close together.
const PICK_ZOOM: f64 = 2.0;
const WRECK_NAME_ZOOM: f64 = 60.0;
const PLACE_NAME_ZOOM: f64 = 12.0;

struct Shape {
    zone: Zone,
    rings: Vec<Vec<Vec3>>,
    /// Its middle, for the card and to skip areas round the back.
    mid: Vec3,
}

#[derive(Default)]
pub struct Hazmap {
    conflict: Listed<Report>,
    wrecks: Listed<Wreck>,
    outlook: Vec<Shape>,
    alerts: Vec<Shape>,
    plates: Vec<Boundary>,
    /// Where each report and wreck is on the unit sphere.
    conflict_v: Vec<Vec3>,
    wrecks_v: Vec<Vec3>,
    /// When each list was read by the server; 0 until it is here.
    at: [f64; 5],
    /// When each list may be asked for (again); infinity while one is on its way.
    due: [f64; 5],
    tries: [u32; 5],
}

/// The layer an item key ("conf:a1", "wreck:Q5") belongs to.
pub fn layer_of(key: &str) -> Option<&'static str> {
    Some(match key.split_once(':')?.0 {
        "conf" => KEYS[0],
        "wreck" => KEYS[1],
        "spc" => KEYS[2],
        "wwa" => KEYS[3],
        "plate" => KEYS[4],
        _ => return None,
    })
}

fn path(key: &str) -> String {
    if key == "plates" {
        "/data/plates.txt".into()
    } else {
        format!("/api/hazmap/{key}")
    }
}

fn shapes(list: Vec<Zone>) -> Vec<Shape> {
    let mut out: Vec<Shape> = list
        .into_iter()
        .filter_map(|zone| {
            let rings: Vec<Vec<Vec3>> = zone.rings.iter().map(|r| r.iter().map(|p| to_vec(p[0], p[1])).collect()).collect();
            let first = zone.rings.first().filter(|r| r.len() > 2)?;
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in first {
                for i in 0..2 {
                    (lo[i], hi[i]) = (lo[i].min(p[i]), hi[i].max(p[i]));
                }
            }
            let mid = to_vec((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
            Some(Shape { zone, rings, mid })
        })
        .collect();
    // The gravest last, so it is drawn on top.
    out.sort_by_key(|s| s.zone.level);
    out
}

fn outlook_color(code: &str) -> &'static str {
    match code {
        "HIGH" => "#ff6be8",
        "MDT" => "#ff5f5f",
        "ENH" => "#ffa04d",
        "SLGT" => "#ffe066",
        "MRGL" => "#66c266",
        _ => "#a9dfb0",
    }
}

fn alert_color(code: &str) -> &'static str {
    match code {
        "W" => "#ff5f6b",
        "A" => "#ffb14d",
        "Y" => "#ffe27a",
        _ => "#8fd3ff",
    }
}

fn plate_color(m: Meet) -> &'static str {
    match m {
        Meet::Subduction => "#ff6f91",
        Meet::Convergent => "#ffa94d",
        Meet::Spreading => "#ffe066",
        Meet::Transform => "#7cc7ff",
    }
}

/// The colour with an opacity, for the fill of an area.
fn wash(col: &str, a: f64) -> String {
    match theme::parse(col) {
        Some((c, _)) => format!("rgba({},{},{},{a})", c[0], c[1], c[2]),
        None => col.to_string(),
    }
}

impl Hazmap {
    /// The lists to ask for now. Marks them asked.
    fn wanted(&mut self, want: impl Fn(&str) -> bool, now: f64) -> Vec<&'static str> {
        let mut out = vec![];
        for (i, key) in KEYS.into_iter().enumerate() {
            if now >= self.due[i] && want(key) {
                self.due[i] = f64::INFINITY;
                out.push(key);
            }
        }
        out
    }

    /// Takes one answer; one that can't be used leaves what was here.
    fn take(&mut self, key: &str, text: Option<&str>, now: f64) {
        let Some(i) = KEYS.iter().position(|k| *k == key) else { return };
        fn read<T: serde::de::DeserializeOwned>(text: Option<&str>) -> Option<Listed<T>> {
            text.and_then(|t| serde_json::from_str(t).ok())
        }
        let mut waiting = true;
        match key {
            "conflict" => {
                if let Some(l) = read::<Report>(text) {
                    (waiting, self.at[i]) = (l.waiting, l.at);
                    self.conflict_v = l.items.iter().map(|r| to_vec(r.lat, r.lon)).collect();
                    self.conflict = l;
                }
            }
            "wrecks" => {
                if let Some(l) = read::<Wreck>(text) {
                    (waiting, self.at[i]) = (l.waiting, l.at);
                    self.wrecks_v = l.items.iter().map(|r| to_vec(r.lat, r.lon)).collect();
                    self.wrecks = l;
                }
            }
            "outlook" | "usalerts" => {
                if let Some(l) = read::<Zone>(text) {
                    (waiting, self.at[i]) = (l.waiting, l.at);
                    let s = shapes(l.items);
                    *(if key == "outlook" { &mut self.outlook } else { &mut self.alerts }) = s;
                }
            }
            _ => {
                self.plates = text.map(plates).unwrap_or_default();
                if !self.plates.is_empty() {
                    // It ships with the app and never changes.
                    (self.at[i], self.due[i]) = (now, f64::INFINITY);
                    return;
                }
            }
        }
        self.tries[i] = if waiting { self.tries[i] + 1 } else { 0 };
        self.due[i] = now
            + match (waiting, self.tries[i] > QUICK_TRIES) {
                (false, _) if key == "wrecks" => AGAIN_WRECKS_MS,
                (false, _) => AGAIN_MS,
                (true, false) => WAIT_MS,
                (true, true) => WAIT_LONG_MS,
            };
    }

    /// How many a layer holds; nothing until its list is here.
    pub fn count(&self, key: &str) -> Option<usize> {
        let i = KEYS.iter().position(|k| *k == key)?;
        let n = match key {
            "conflict" => self.conflict.items.len(),
            "wrecks" => self.wrecks.items.len(),
            "outlook" => self.outlook.len(),
            "usalerts" => self.alerts.len(),
            _ => self.plates.len(),
        };
        (self.at[i] > 0.0).then_some(n)
    }

    /// Whether a shared link's item can be looked up now.
    fn ready(&self, key: &str) -> bool {
        layer_of(key).is_some_and(|l| self.count(l).is_some())
    }

    /// The shown item under a screen point: a dot, then a boundary, then the gravest area.
    pub fn at(&self, v: &View, shown: impl Fn(&str) -> bool, x: f64, y: f64) -> Option<String> {
        let mut best: Option<(String, f64)> = None;
        if v.zoom >= PICK_ZOOM {
            let mut near = |p: &Vec3, key: &dyn Fn() -> String| {
                let (px, py, z) = v.project(*p);
                let d = (px - x).hypot(py - y);
                if z > 0.0 && d < 8.0 && best.as_ref().is_none_or(|b| d < b.1) {
                    best = Some((key(), d));
                }
            };
            if shown("conflict") {
                for (r, p) in self.conflict.items.iter().zip(&self.conflict_v) {
                    near(p, &|| format!("conf:{}", r.id));
                }
            }
            if shown("wrecks") {
                for (r, p) in self.wrecks.items.iter().zip(&self.wrecks_v) {
                    near(p, &|| format!("wreck:{}", r.id));
                }
            }
        }
        if best.is_none() && shown("plates") {
            for (n, b) in self.plates.iter().enumerate() {
                let mut last: Option<(f64, f64)> = None;
                for p in &b.path {
                    let (px, py, z) = v.project(*p);
                    let here = (z > 0.0).then_some((px, py));
                    if let (Some(a), Some(c)) = (last, here) {
                        let d = to_segment(a, c, (x, y));
                        if d < 6.0 && best.as_ref().is_none_or(|k| d < k.1) {
                            best = Some((format!("plate:{n}"), d));
                        }
                    }
                    last = here;
                }
            }
        }
        if best.is_some() {
            return best.map(|b| b.0);
        }
        let (lat, lon) = v.unproject(x, y)?;
        let hit =
            |list: &[Shape], tag: &str| list.iter().rev().find(|s| inside(&s.zone.rings, lat, lon)).map(|s| format!("{tag}:{}", s.zone.id));
        let alert = if shown("usalerts") { hit(&self.alerts, "wwa") } else { None };
        alert.or_else(|| if shown("outlook") { hit(&self.outlook, "spc") } else { None })
    }

    /// The card of one item.
    pub fn card(&self, key: &str, t: f64) -> Option<Inspect> {
        let (kind, id) = key.split_once(':')?;
        let layer = KEYS.iter().position(|k| Some(*k) == layer_of(key))?;
        let read = fmt::ago(t, self.at[layer]).to_uppercase();
        let up = |s: &str| s.to_uppercase();
        let link = |url: &str, words: &str| (url.to_string(), words.to_string());
        match kind {
            "conf" => self.conflict.items.iter().find(|r| r.id == id).map(|r| {
                let mut words: Vec<&str> = vec![];
                for c in &r.codes {
                    if !words.contains(&code_words(c)) {
                        words.push(code_words(c));
                    }
                }
                let mut links = vec![];
                if !r.link.is_empty() {
                    links.push(link(&r.link, "AN ARTICLE BEHIND THIS ↗"));
                }
                links.push(link("https://www.gdeltproject.org/", "THE GDELT PROJECT ↗"));
                Inspect {
                    kind: "CONFLICT REPORTS · MACHINE-CODED".into(),
                    mood: "bad".into(),
                    title: r.place.clone(),
                    sub: "News of the last 24 hours, sorted by software".into(),
                    fields: vec![
                        ("CODED AS".to_string(), up(&words.join(", "))),
                        ("CODED EVENTS".into(), commas(r.events as f64)),
                        ("ARTICLES COUNTED".into(), commas(r.articles as f64)),
                        ("LAST ADDED".into(), up(&fmt::ago(t, r.t))),
                        ("PLACE, NOT EXACT SPOT".into(), format_lat_lon(r.lat, r.lon)),
                    ],
                    note: "Software read news articles and guessed what happened and where. Nobody checked it, and it may be wrong: old events, the wrong place, one event counted many times, or no fighting at all. Read the article before you believe it.".into(),
                    prov: format!("Source: The GDELT Project (gdeltproject.org) · READ {read}"),
                    lat: r.lat,
                    lon: r.lon,
                    links,
                    ..Default::default()
                }
            }),
            "wreck" => self.wrecks.items.iter().find(|w| w.id == id).map(|w| {
                let wd = w.id.starts_with('Q');
                let mut fields = vec![];
                if let Some(y) = w.year {
                    fields.push(("SANK".to_string(), if y < 0 { format!("{} BC", -y) } else { y.to_string() }));
                }
                fields.push(("POSITION".into(), format_lat_lon(w.lat, w.lon)));
                Inspect {
                    kind: "SHIPWRECK".into(),
                    mood: "neutral".into(),
                    title: if w.name.is_empty() { "Unnamed wreck".into() } else { w.name.clone() },
                    fields,
                    note: "Many wrecks are protected or are graves. Positions can be rough. Not for navigation or diving.".into(),
                    prov: if wd {
                        format!("Wikidata (CC0 1.0) · READ {read}")
                    } else {
                        format!("EMODnet Human Activities, data from {} (CC BY 4.0) · READ {read}", wreck_source(w.from))
                    },
                    lat: w.lat,
                    lon: w.lon,
                    links: vec![if wd {
                        link(&format!("https://www.wikidata.org/wiki/{}", w.id), "ON WIKIDATA ↗")
                    } else {
                        link("https://emodnet.ec.europa.eu/en/human-activities", "ABOUT THIS DATA ↗")
                    }],
                    ..Default::default()
                }
            }),
            "spc" | "wwa" => {
                let spc = kind == "spc";
                let s = (if spc { &self.outlook } else { &self.alerts }).iter().find(|s| s.zone.id == id)?;
                let (lat, lon) = from_vec(s.mid);
                let z = &s.zone;
                let mut fields = vec![];
                if !z.office.is_empty() {
                    fields.push(("ISSUED BY".to_string(), up(&z.office)));
                }
                if z.from > 0.0 {
                    fields.push(("FROM".into(), fmt::utc_stamp(z.from)));
                }
                if z.until > 0.0 {
                    fields.push(("UNTIL".into(), fmt::utc_stamp(z.until)));
                }
                Some(Inspect {
                    kind: if spc { "STORM OUTLOOK, US · TODAY" } else { "WEATHER ALERT AREA, US" }.into(),
                    mood: if z.level >= 3 { "bad" } else { "weather" }.into(),
                    title: z.name.clone(),
                    fields,
                    note: if spc {
                        "How likely severe thunderstorms are today, as forecast. It is not a warning.".into()
                    } else {
                        "The area's shape is simplified here. For safety decisions read the alert itself at weather.gov.".into()
                    },
                    prov: format!("{} · READ {read}", if spc { "NOAA Storm Prediction Center" } else { "NOAA National Weather Service" }),
                    lat,
                    lon,
                    links: vec![if spc {
                        link("https://www.spc.noaa.gov/products/outlook/day1otlk.html", "THE FULL OUTLOOK ↗")
                    } else {
                        link("https://www.weather.gov/", "WEATHER.GOV ↗")
                    }],
                    ..Default::default()
                })
            }
            "plate" => self.plates.get(id.parse::<usize>().ok()?).map(|b| {
                let (lat, lon) = from_vec(b.path[b.path.len() / 2]);
                let (what, words) = match b.meet {
                    Meet::Subduction => ("SUBDUCTION ZONE", "One plate dives under the other here. The largest earthquakes happen at boundaries like this."),
                    Meet::Convergent => ("PLATES PUSH TOGETHER", "The two plates press into each other here."),
                    Meet::Spreading => ("PLATES MOVE APART", "New crust forms here as the two plates move apart."),
                    Meet::Transform => ("PLATES SLIDE PAST", "The two plates slide past each other here."),
                };
                Inspect {
                    kind: "PLATE BOUNDARY".into(),
                    mood: "neutral".into(),
                    title: format!("{} and {} plates", b.plates.0, b.plates.1),
                    fields: vec![("KIND".to_string(), what.to_string())],
                    note: format!("{words} From a 2003 model of the whole Earth; thinned for this map."),
                    prov: "Peter Bird (PB2002), Hugo Ahlenius, Nordpil · ODC-By 1.0".into(),
                    lat,
                    lon,
                    links: vec![link("https://github.com/fraxen/tectonicplates", "ABOUT THIS DATA ↗")],
                    ..Default::default()
                }
            }),
            _ => None,
        }
    }
}

/// Distance from a point to a line between two others.
fn to_segment(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx * dx + dy * dy;
    let t = if n > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / n).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

impl App {
    /// Asks for the lists whose layer is on, or whose card a shared link opens.
    pub(crate) fn tend_hazmap(&mut self) {
        let (off, link) = (&self.off, self.pending_inspect.as_deref().and_then(layer_of));
        for key in self.hazmap.wanted(|k| !off.contains(k) || link == Some(k), now()) {
            load(key);
        }
    }

    /// Opens the card a shared link asked for, once both its list and the globe's data are here.
    pub(crate) fn open_hazmap_link(&mut self) {
        let here = |k: &mut String| self.data.is_some() && self.hazmap.ready(k);
        if let Some(k) = self.pending_inspect.take_if(here) {
            self.select_misc(&k);
        }
    }
}

/// Reads one list from our own server and counts it in its layer row.
fn load(key: &'static str) {
    let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
    wasm_bindgen_futures::spawn_local(async move {
        let got = net::get_text(&path(key)).await;
        let text = got.ok().filter(|r| r.0 == 200).map(|r| r.1);
        let mut a = app.borrow_mut();
        a.hazmap.take(key, text.as_deref(), now());
        let Some(n) = a.hazmap.count(key) else { return };
        if let Some((_, _, count)) = a.ui.layer_rows.iter().find(|r| r.0 == key) {
            count.set_text_content(Some(&n.to_string()));
        }
        a.open_hazmap_link();
    });
}

impl Painter<'_> {
    /// Every layer of this file that is on: areas first, then boundaries, then dots.
    pub fn hazmap(&self, h: &Hazmap, off: &HashSet<String>, mark: Option<&str>) {
        let on = |k: &str| !off.contains(k);
        let marked = |tag: &str| mark.and_then(|m| m.strip_prefix(tag));
        if on("outlook") {
            self.zones(&h.outlook, outlook_color, 0.24, marked("spc:"));
        }
        if on("usalerts") {
            self.zones(&h.alerts, alert_color, 0.2, marked("wwa:"));
        }
        if on("plates") {
            self.plates(&h.plates, marked("plate:").and_then(|n| n.parse().ok()));
        }
        self.ctx.set_font(&format!("600 9px {MONO}"));
        self.ctx.set_text_align("left");
        self.ctx.set_text_baseline("middle");
        if on("wrecks") {
            self.wrecks(h, marked("wreck:"));
        }
        if on("conflict") {
            self.conflict(h, marked("conf:"));
        }
    }

    fn zones(&self, list: &[Shape], color: fn(&str) -> &'static str, fill: f64, mark: Option<&str>) {
        let c = self.ctx;
        let (w, h) = (self.view.w, self.view.h);
        for s in list {
            // Round the back: nothing of an area this size shows.
            if !self.view.is_3d() && self.view.project(s.mid).2 < -0.5 {
                continue;
            }
            let mut pts: Vec<Vec<(f64, f64)>> = Vec::with_capacity(s.rings.len());
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for r in &s.rings {
                let mut p: Vec<(f64, f64)> = Vec::with_capacity(r.len());
                for v in r {
                    let (x, y, z) = self.view.project(*v);
                    // The US alerts have 50,000 points: those within a pixel of the last one add only work.
                    if z > 0.0 && p.last().is_none_or(|l| (l.0 - x).abs() + (l.1 - y).abs() >= 1.0) {
                        p.push((x, y));
                    }
                }
                if p.len() > 2 {
                    for &(x, y) in &p {
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                    }
                    pts.push(p);
                }
            }
            if pts.is_empty() || x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h || (x1 - x0).max(y1 - y0) < 1.5 {
                continue;
            }
            c.begin_path();
            for p in &pts {
                c.move_to(p[0].0, p[0].1);
                for &(x, y) in &p[1..] {
                    c.line_to(x, y);
                }
                c.close_path();
            }
            let col = color(&s.zone.code);
            c.set_fill_style_str(&wash(col, fill));
            c.fill();
            let hit = mark == Some(s.zone.id.as_str());
            let line = col_line(col);
            c.set_stroke_style_str(if hit { theme::pick("#ffffff", theme::INK) } else { &line });
            c.set_line_width(if hit { 2.0 } else { 0.8 });
            c.stroke();
        }
    }

    fn plates(&self, list: &[Boundary], mark: Option<usize>) {
        let c = self.ctx;
        c.set_line_join("round");
        for m in [Meet::Transform, Meet::Spreading, Meet::Convergent, Meet::Subduction] {
            c.begin_path();
            for b in list.iter().filter(|b| b.meet == m) {
                self.lift(&b.path);
            }
            if theme::atlas() {
                // The light look's sea is a deep blue: a white edge keeps the dark lines readable there.
                c.set_stroke_style_str("rgba(255,255,255,0.6)");
                c.set_line_width(3.4);
                c.stroke();
            }
            c.set_stroke_style_str(&theme::deepen(plate_color(m), 3.0));
            c.set_line_width(1.4);
            c.stroke();
        }
        if let Some(b) = mark.and_then(|n| list.get(n)) {
            c.set_stroke_style_str(theme::pick("#ffffff", theme::INK));
            c.set_line_width(2.6);
            c.begin_path();
            self.lift(&b.path);
            c.stroke();
        }
    }

    /// Adds a line to the path, lifting the pen where it is round the back.
    fn lift(&self, line: &[Vec3]) {
        let mut pen = false;
        for p in line {
            let (x, y, z) = self.view.project(*p);
            if z <= 0.0 {
                pen = false;
            } else if pen {
                self.ctx.line_to(x, y);
            } else {
                self.ctx.move_to(x, y);
                pen = true;
            }
        }
    }

    /// Shipwrecks: small sand-coloured crosses, named up close.
    fn wrecks(&self, h: &Hazmap, mark: Option<&str>) {
        let c = self.ctx;
        let zoom = self.view.zoom;
        let s = if zoom >= 20.0 {
            3.5
        } else if zoom >= 4.0 {
            2.2
        } else {
            1.2
        };
        let mut names = vec![];
        // Tens of thousands: one cross for each few pixels, or they'd be a slow, solid blot.
        let step = s * 2.5;
        let wide = (self.view.w / step) as usize + 2;
        let mut taken = vec![false; wide * ((self.view.h / step) as usize + 2)];
        c.begin_path();
        for (w, v) in h.wrecks.items.iter().zip(&h.wrecks_v) {
            let (x, y, z) = self.view.project(*v);
            if !on_screen(self, x, y, z) {
                continue;
            }
            let hit = mark == Some(w.id.as_str());
            let full = taken
                .get_mut((y.max(0.0) / step) as usize * wide + (x.max(0.0) / step) as usize)
                .is_none_or(|t| std::mem::replace(t, true));
            if full && !hit {
                continue;
            }
            c.move_to(x - s, y - s);
            c.line_to(x + s, y + s);
            c.move_to(x + s, y - s);
            c.line_to(x - s, y + s);
            if hit || (zoom >= WRECK_NAME_ZOOM && !w.name.is_empty()) {
                names.push((w.name.as_str(), x, y, hit));
            }
        }
        c.set_stroke_style_str(&theme::deepen("#e6c48a", 3.0));
        c.set_line_width(1.2);
        c.stroke();
        for (name, x, y, hit) in names {
            self.beside(name, x, y, hit);
        }
    }

    /// Conflict reports: hollow red squares, bigger with more articles, so they don't pass for exact, checked pins.
    fn conflict(&self, h: &Hazmap, mark: Option<&str>) {
        let c = self.ctx;
        let zoom = self.view.zoom;
        let k = if zoom >= 4.0 { 1.0 } else { 0.7 };
        let mut names = vec![];
        c.begin_path();
        for (r, v) in h.conflict.items.iter().zip(&h.conflict_v) {
            let (x, y, z) = self.view.project(*v);
            if !on_screen(self, x, y, z) {
                continue;
            }
            let s = k * (2.5 + (r.articles as f64).ln().clamp(0.0, 7.0) * 0.6);
            c.rect(x - s, y - s, s * 2.0, s * 2.0);
            let hit = mark == Some(r.id.as_str());
            if hit || zoom >= PLACE_NAME_ZOOM {
                names.push((r.place.split(',').next().unwrap_or(""), x, y, hit));
            }
        }
        c.set_fill_style_str("rgba(255,70,80,0.22)");
        c.fill();
        c.set_stroke_style_str(&theme::deepen("#ff5a63", 3.0));
        c.set_line_width(1.1);
        c.stroke();
        for (name, x, y, hit) in names {
            self.beside(name, x, y, hit);
        }
    }

    /// Rings a chosen dot, and writes a name right of it unless another name or tag is there.
    fn beside(&self, name: &str, x: f64, y: f64, ring: bool) {
        let c = self.ctx;
        if ring {
            c.set_stroke_style_str(theme::pick("#ffffff", theme::INK));
            c.set_line_width(1.5);
            c.begin_path();
            c.arc(x, y, 10.0, 0.0, std::f64::consts::TAU).ok();
            c.stroke();
        }
        if name.is_empty() {
            return;
        }
        let w = c.measure_text(name).map(|m| m.width()).unwrap_or_else(|_| poi_name_w(name));
        let r = poi_name_box(x, y, w);
        if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&t| overlaps(t, r)) {
            return;
        }
        self.names.borrow_mut().push(r);
        c.set_fill_style_str(theme::pick("rgba(220,240,248,0.85)", theme::INK_2));
        self.halo(name, x + 7.0, y);
        c.fill_text(name, x + 7.0, y).ok();
    }
}

/// An area's outline: its colour, darkened on the light map.
fn col_line(col: &str) -> String {
    wash(&theme::deepen(col, 3.0), 0.85)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Hazmap {
        let mut h = Hazmap::default();
        h.take(
            "conflict",
            Some(r#"{"at":1000,"items":[{"id":"a1","place":"Testville, Nowhere","lat":10,"lon":20,"events":3,"articles":12,"codes":["193","190","191"],"t":900,"link":"https://news.example/a"}]}"#),
            1000.0,
        );
        h.take("wrecks", Some(r#"{"at":1000,"items":[["Q25173","Titanic",41.7258,-49.9469,1912,0],["e7","",50,-5,null,3]]}"#), 1000.0);
        let sq = |a: f64, b: f64| format!("[[{a},-{b}],[{a},-{a}],[{b},-{a}],[{b},-{b}]]");
        h.take(
            "outlook",
            Some(&format!(
                r#"{{"at":1000,"items":[{{"id":"1-SLGT","code":"SLGT","name":"Slight risk","level":3,"rings":[{}]}},{{"id":"1-TSTM","code":"TSTM","name":"Thunderstorms","level":1,"rings":[{}]}}]}}"#,
                sq(35.0, 38.0),
                sq(30.0, 45.0)
            )),
            1000.0,
        );
        h.take("plates", Some("@PA|Pacific\n@NA|North America\nt|PA|NA|35.00,-120.00 36.00,-121.00\n"), 1000.0);
        h
    }

    #[test]
    fn lists_are_asked_for_only_while_their_layer_is_on() {
        let mut h = Hazmap::default();
        assert!(h.wanted(|_| false, 1.0).is_empty());
        assert_eq!(h.wanted(|k| k == "outlook", 1.0), vec!["outlook"]);
        assert!(h.wanted(|k| k == "outlook", 2.0).is_empty(), "already on its way");
        // Still being fetched: asked again soon, and no count yet.
        h.take("outlook", Some(r#"{"at":0,"waiting":true,"items":[]}"#), 10.0);
        assert_eq!(h.count("outlook"), None);
        assert_eq!(h.wanted(|k| k == "outlook", 10.0 + WAIT_MS), vec!["outlook"]);
        // A day with no storms is an answer too.
        h.take("outlook", Some(r#"{"at":5,"items":[]}"#), 20.0);
        assert_eq!(h.count("outlook"), Some(0));
        assert!(h.wanted(|k| k == "outlook", 20.0 + WAIT_MS).is_empty());
        assert_eq!(h.wanted(|k| k == "outlook", 20.0 + AGAIN_MS), vec!["outlook"]);
        // A failed answer keeps what was here.
        let mut f = full();
        assert!(f.wanted(|k| k == "wrecks", 1000.0 + AGAIN_MS).is_empty(), "2 MB is not read again every 5 minutes");
        f.take("wrecks", None, 2000.0);
        assert_eq!(f.count("wrecks"), Some(2));
        assert!(f.wanted(|k| k == "plates", f64::MAX).is_empty(), "the plates never change");
    }

    #[test]
    fn a_click_finds_the_dot_the_line_and_the_gravest_area() {
        let h = full();
        let at = |v: &View, lat: f64, lon: f64, on: &dyn Fn(&str) -> bool| {
            let (x, y, _) = v.project(to_vec(lat, lon));
            h.at(v, on, x, y)
        };
        let v = View::new(36.0, -38.0, 4.0);
        assert_eq!(at(&v, 36.5, -36.5, &|_| true).as_deref(), Some("spc:1-SLGT"));
        assert_eq!(at(&v, 32.0, -40.0, &|_| true).as_deref(), Some("spc:1-TSTM"));
        assert_eq!(at(&v, 36.5, -36.5, &|k| k != "outlook"), None, "a layer that is off can't be clicked");
        assert_eq!(at(&View::new(41.0, -50.0, 6.0), 41.7258, -49.9469, &|_| true).as_deref(), Some("wreck:Q25173"));
        assert_eq!(at(&View::new(10.0, 20.0, 6.0), 10.0, 20.0, &|_| true).as_deref(), Some("conf:a1"));
        assert_eq!(at(&View::new(35.5, -120.5, 6.0), 35.0, -120.0, &|_| true).as_deref(), Some("plate:0"));
    }

    #[test]
    fn cards_say_what_they_are_and_where_from() {
        let h = full();
        let card = |k: &str| h.card(k, 1000.0).unwrap();
        let c = card("conf:a1");
        assert!(c.kind.contains("MACHINE-CODED") && c.note.contains("may be wrong") && c.prov.contains("GDELT Project (gdeltproject.org)"));
        assert_eq!(c.fields[0].1, "SMALL ARMS FIRE, MILITARY FORCE, BLOCKADE");
        assert_eq!(c.links[0].0, "https://news.example/a");
        assert_eq!(c.links[1].0, "https://www.gdeltproject.org/");
        let c = card("wreck:Q25173");
        assert!(c.prov.contains("CC0") && c.links[0].0.ends_with("/Q25173") && c.fields[0].1 == "1912");
        let c = card("wreck:e7");
        assert!(c.title == "Unnamed wreck" && c.prov.contains("Historic England (CC BY 4.0)"));
        assert!(card("spc:1-SLGT").note.contains("not a warning"));
        let c = card("plate:0");
        assert!(c.title == "Pacific and North America plates" && c.prov.contains("Peter Bird") && c.prov.contains("Nordpil"));
        assert!(h.card("plate:9", 0.0).is_none() && h.card("dam:x", 0.0).is_none());
        assert_eq!((layer_of("wwa:1"), layer_of("dam:1")), (Some("usalerts"), None));
        assert!(h.ready("conf:zz") && !h.ready("wwa:1"));
    }
}
