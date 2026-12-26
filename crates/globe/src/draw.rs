//! Drawing on the globe (K): lines, areas and named pins with their length or area,
//! undo and clear, GeoJSON in and out, and KML and GPX in (geoimport.rs).
//!
//! Drawings are kept only in this browser's own storage; nothing here talks to the
//! server. Names are the user's own words, so they are only ever set as plain text.

use crate::render::{overlaps, Painter, MONO};
use crate::{geoimport, listen, sleep, storage_get, storage_set, theme, ui, App};
use globe_core::geo::{commas, distance_km, dot, format_lat_lon, from_vec, great_circle, to_vec, wrap_lon, Vec3, EARTH_KM};
use globe_core::regions::Patch;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, HtmlInputElement};

const STORE: &str = "gd_draw";
const MAX_SHAPES: usize = 500;
/// Points in all drawings together, so every frame stays quick.
const MAX_POINTS: usize = 10_000;
/// The same, counting the points added along long edges: without this, a small file of
/// lines right round the Earth could stall the page on every visit.
const MAX_PATH: usize = 60_000;
const MAX_UNDO: usize = 50;
const MAX_FILE: f64 = 5.0 * 1024.0 * 1024.0;
const NAME_LEN: usize = 60;
/// A point further off the screen than this is cut off rather than drawn to.
const FAR_PX: f64 = 20_000.0;

type Pt = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Line,
    Area,
    Pin,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Line => "Line",
            Kind::Area => "Area",
            Kind::Pin => "Pin",
        }
    }

    fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "line" => Kind::Line,
            "area" => Kind::Area,
            "pin" => Kind::Pin,
            _ => return None,
        })
    }

    /// The fewest points that make one.
    fn min(self) -> usize {
        match self {
            Kind::Line => 2,
            Kind::Area => 3,
            Kind::Pin => 1,
        }
    }
}

/// One finished drawing. The sums and the path are worked out once, when it is made.
#[derive(Clone, Debug)]
pub struct Shape {
    pub kind: Kind,
    pub name: String,
    pub pts: Vec<Pt>,
    /// Length of a line, or right round an area.
    km: f64,
    /// None for lines, pins and areas whose edges cross.
    km2: Option<f64>,
    /// The outline with extra points, so long edges follow the curve of the Earth.
    path: Vec<Vec3>,
}

impl Shape {
    fn new(kind: Kind, name: &str, pts: Vec<Pt>) -> Shape {
        let km = length_km(&pts, kind == Kind::Area);
        let km2 = if kind == Kind::Area { area_km2(&pts) } else { None };
        let path = curve(&pts, kind == Kind::Area);
        Shape { kind, name: clean_name(name), pts, km, km2, path }
    }

    /// The size in one unit, for the globe. Empty for a pin.
    fn size(&self, miles: bool) -> String {
        match (self.kind, self.km2) {
            (Kind::Pin, _) => String::new(),
            (Kind::Area, Some(a)) => area_one(a, miles),
            (Kind::Area, None) => "edges cross".into(),
            (Kind::Line, _) => len_one(self.km, miles),
        }
    }

    /// Everything measured, in both units, for the list and the bar.
    fn details(&self) -> String {
        match self.kind {
            Kind::Pin => self.pts.first().map(|p| format_lat_lon(p.0, p.1)).unwrap_or_default(),
            Kind::Line => len_both(self.km),
            Kind::Area => match self.km2 {
                Some(a) => format!("{} ({}) · {} round the edge", area_one(a, false), area_one(a, true), len_both(self.km)),
                None => format!("Edges cross, so no area · {} round the edge", len_both(self.km)),
            },
        }
    }

    /// The middle, and how far it reaches from there in radians.
    fn middle(&self) -> (Vec3, f64) {
        let mut m = [0.0; 3];
        for p in &self.pts {
            let v = to_vec(p.0, p.1);
            m = [m[0] + v[0], m[1] + v[1], m[2] + v[2]];
        }
        let m = unit(m).unwrap_or_else(|| self.pts.first().map(|p| to_vec(p.0, p.1)).unwrap_or([0.0, 0.0, 1.0]));
        let reach = self.path.iter().map(|v| dot(*v, m).clamp(-1.0, 1.0).acos()).fold(0.0, f64::max);
        (m, reach)
    }
}

fn unit(v: Vec3) -> Option<Vec3> {
    let l = dot(v, v).sqrt();
    (l > 1e-12).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Control characters and the invisible marks that flip text direction are dropped.
fn clean_name(s: &str) -> String {
    let odd = |c: char| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    s.chars().filter(|c| !odd(*c)).take(NAME_LEN).collect::<String>().trim().to_string()
}

fn length_km(pts: &[Pt], closed: bool) -> f64 {
    let open: f64 = pts.windows(2).map(|w| distance_km(w[0].0, w[0].1, w[1].0, w[1].1)).sum();
    match (closed && pts.len() > 2, pts.first(), pts.last()) {
        (true, Some(a), Some(b)) => open + distance_km(b.0, b.1, a.0, a.1),
        _ => open,
    }
}

/// The signed solid angle inside a ring, 0 to 4 pi: under 2 pi when it runs counterclockwise.
fn solid_angle(pts: &[Pt]) -> f64 {
    let v: Vec<Vec3> = pts.iter().map(|p| to_vec(p.0, p.1)).collect();
    let sum: f64 = (1..v.len().saturating_sub(1))
        .map(|i| {
            let (a, b, c) = (v[0], v[i], v[i + 1]);
            2.0 * dot(a, cross(b, c)).atan2(1.0 + dot(a, b) + dot(b, c) + dot(c, a))
        })
        .sum();
    sum.rem_euclid(4.0 * std::f64::consts::PI)
}

/// The area inside a ring on a round Earth (the smaller side), or nothing when its edges cross.
fn area_km2(pts: &[Pt]) -> Option<f64> {
    if pts.len() < 3 || edges_cross(pts) {
        return None;
    }
    let e = solid_angle(pts);
    Some(e.min(4.0 * std::f64::consts::PI - e) * EARTH_KM * EARTH_KM)
}

fn edges_cross(pts: &[Pt]) -> bool {
    let v: Vec<Vec3> = pts.iter().map(|p| to_vec(p.0, p.1)).collect();
    let n = v.len();
    // Each edge's plane once: most pairs are ruled out by two dot products.
    let planes: Vec<Vec3> = (0..n).map(|i| cross(v[i], v[(i + 1) % n])).collect();
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b, c, d) = (v[i], v[(i + 1) % n], v[j], v[(j + 1) % n]);
            let (ab, cd) = (planes[i], planes[j]);
            let acb = -dot(ab, c);
            if acb * dot(ab, d) <= 0.0 {
                continue;
            }
            if acb * -dot(cd, b) > 0.0 && acb * dot(cd, a) > 0.0 {
                return true;
            }
        }
    }
    false
}

/// How many pieces an edge is drawn in, about one a degree.
fn steps(a: Pt, b: Pt) -> usize {
    ((distance_km(a.0, a.1, b.0, b.1) / 111.195).ceil() as usize).clamp(1, 180)
}

/// How many points `curve` makes of these, without making them.
fn path_len(pts: &[Pt], closed: bool) -> usize {
    let open: usize = 1 + pts.windows(2).map(|w| steps(w[0], w[1])).sum::<usize>();
    match (closed && pts.len() > 2, pts.first(), pts.last()) {
        (true, Some(a), Some(b)) => open + steps(*b, *a),
        _ => open,
    }
}

/// The points with more between them, about one a degree, along the shortest way.
fn curve(pts: &[Pt], closed: bool) -> Vec<Vec3> {
    let Some(first) = pts.first() else { return vec![] };
    let mut all = pts.to_vec();
    if closed && pts.len() > 2 {
        all.push(*first);
    }
    let mut out = vec![to_vec(first.0, first.1)];
    for w in all.windows(2) {
        let steps = steps(w[0], w[1]);
        // The end point itself, not its rounded copy.
        let mid = great_circle(w[0], w[1], steps);
        out.extend(mid[1..steps].iter().map(|p| to_vec(p.0, p.1)));
        out.push(to_vec(w[1].0, w[1].1));
    }
    out
}

fn len_one(km: f64, miles: bool) -> String {
    let (n, small, big) = if miles { (km * 0.621_371, km * 3280.84, "mi") } else { (km, km * 1000.0, "km") };
    if n < if miles { 0.1 } else { 1.0 } {
        format!("{} {}", commas(small), if miles { "ft" } else { "m" })
    } else if n < 10.0 {
        format!("{n:.1} {big}")
    } else {
        format!("{} {big}", commas(n))
    }
}

fn len_both(km: f64) -> String {
    format!("{} ({})", len_one(km, false), len_one(km, true))
}

fn area_one(km2: f64, miles: bool) -> String {
    let (n, small, big) = if miles { (km2 * 0.386_102, km2 * 10_763_910.4, "mi²") } else { (km2, km2 * 1e6, "km²") };
    if n < 0.1 {
        format!("{} {}", commas(small), if miles { "ft²" } else { "m²" })
    } else if n < 10.0 {
        format!("{n:.2} {big}")
    } else {
        format!("{} {big}", commas(n))
    }
}

/// The drawings as a GeoJSON file (RFC 7946): longitude first, area rings closed and
/// counterclockwise. A shape over the date line keeps counting past 180 degrees, so map
/// programs don't draw it the long way round.
fn to_geojson(shapes: &[Rc<Shape>]) -> String {
    let r7 = |x: f64| (x * 1e7).round() / 1e7;
    let coords = |pts: &[Pt]| -> Vec<Value> {
        let mut lon = pts.first().map(|p| p.1).unwrap_or(0.0);
        pts.iter()
            .map(|p| {
                lon += wrap_lon(p.1 - lon);
                json!([r7(lon), r7(p.0)])
            })
            .collect()
    };
    let list: Vec<Value> = shapes
        .iter()
        .map(|s| {
            let mut props = json!({ "name": s.name });
            let geometry = match s.kind {
                Kind::Pin => json!({ "type": "Point", "coordinates": coords(&s.pts)[0] }),
                Kind::Line => {
                    props["length_km"] = json!(r7(s.km));
                    json!({ "type": "LineString", "coordinates": coords(&s.pts) })
                }
                Kind::Area => {
                    props["edge_km"] = json!(r7(s.km));
                    if let Some(a) = s.km2 {
                        props["area_km2"] = json!(r7(a));
                    }
                    let mut pts = s.pts.clone();
                    if solid_angle(&pts) > 2.0 * std::f64::consts::PI {
                        pts.reverse();
                    }
                    let mut ring = coords(&pts);
                    ring.push(ring[0].clone());
                    json!({ "type": "Polygon", "coordinates": [ring] })
                }
            };
            json!({ "type": "Feature", "properties": props, "geometry": geometry })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": list }).to_string()
}

#[derive(Default)]
struct Import {
    shapes: Vec<Rc<Shape>>,
    /// Things in the file that couldn't be drawn.
    skipped: usize,
    /// Holes in areas, which this tool doesn't keep.
    holes: usize,
    points: usize,
    /// Points along the edges, and the most there may be.
    path: usize,
    max_path: usize,
    /// Long tracks with some of their points left out.
    thinned: usize,
}

impl Import {
    /// Starts from the drawings there already are, which count toward the limits.
    fn over(held: &[Rc<Shape>], max_path: usize) -> Import {
        Import {
            shapes: held.to_vec(),
            points: held.iter().map(|s| s.pts.len()).sum(),
            path: held.iter().map(|s| s.path.len()).sum(),
            max_path,
            ..Default::default()
        }
    }

    fn add(&mut self, kind: Kind, name: &str, coords: &Value) {
        let mut pts: Vec<Pt> = Vec::new();
        let list: Vec<&Value> =
            if kind == Kind::Pin { vec![coords] } else { coords.as_array().map(|a| a.iter().collect()).unwrap_or_default() };
        for c in list {
            let Some(p) = position(c) else {
                self.skipped += 1;
                return;
            };
            pts.push(p);
        }
        self.shape(kind, name, pts);
    }

    fn shape(&mut self, kind: Kind, name: &str, mut pts: Vec<Pt>) {
        pts.dedup();
        // GeoJSON and KML rings repeat their first point at the end.
        if kind == Kind::Area && pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        if pts.len() < kind.min() {
            self.skipped += 1;
            return;
        }
        let path = path_len(&pts, kind == Kind::Area);
        if self.shapes.len() >= MAX_SHAPES || self.points + pts.len() > MAX_POINTS || self.path + path > self.max_path {
            self.skipped += 1;
            return;
        }
        self.points += pts.len();
        self.path += path;
        self.shapes.push(Rc::new(Shape::new(kind, name, pts)));
    }

    fn polygon(&mut self, name: &str, rings: &Value) {
        let rings = rings.as_array().map(|a| a.as_slice()).unwrap_or_default();
        match rings.first() {
            Some(outer) => {
                let before = self.shapes.len();
                self.add(Kind::Area, name, outer);
                if self.shapes.len() > before {
                    self.holes += rings.len() - 1;
                }
            }
            None => self.skipped += 1,
        }
    }

    fn geometry(&mut self, g: &Value, name: &str) {
        let coords = &g["coordinates"];
        let each = || coords.as_array().map(|a| a.as_slice()).unwrap_or_default();
        match g["type"].as_str().unwrap_or("") {
            "Point" => self.add(Kind::Pin, name, coords),
            "LineString" => self.add(Kind::Line, name, coords),
            "Polygon" => self.polygon(name, coords),
            "MultiPoint" => each().iter().for_each(|c| self.add(Kind::Pin, name, c)),
            "MultiLineString" => each().iter().for_each(|c| self.add(Kind::Line, name, c)),
            "MultiPolygon" => each().iter().for_each(|c| self.polygon(name, c)),
            "GeometryCollection" => {
                for g in g["geometries"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
                    self.geometry(g, name);
                }
            }
            _ => self.skipped += 1,
        }
    }

    fn feature(&mut self, f: &Value) {
        let p = &f["properties"];
        let name = ["name", "title", "label"]
            .iter()
            .find_map(|k| match &p[*k] {
                Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        self.geometry(&f["geometry"], &name);
    }
}

/// One GeoJSON position, [lon, lat], when it is a real place on Earth in degrees.
fn position(c: &Value) -> Option<Pt> {
    let (lon, lat) = (c.get(0)?.as_f64()?, c.get(1)?.as_f64()?);
    ((-90.0..=90.0).contains(&lat) && (-360.0..=360.0).contains(&lon)).then(|| (lat, wrap_lon(lon)))
}

/// Reads a file of any kind this page knows, with the drawings there already are.
fn from_file(text: &str, held: &[Rc<Shape>]) -> Result<Import, &'static str> {
    if geoimport::is_zip(text) {
        return Err("THAT FILE IS ZIPPED (KMZ) · UNZIP IT AND IMPORT THE KML INSIDE");
    }
    if !geoimport::is_xml(text) {
        return from_geojson(text, held);
    }
    let got = geoimport::read(text)?;
    let mut out = Import::over(held, MAX_PATH);
    (out.skipped, out.holes, out.thinned) = (got.skipped, got.holes, got.thinned);
    for i in got.items {
        out.shape(i.kind, &i.name, i.pts);
    }
    out.shapes.drain(..held.len());
    Ok(out)
}

/// Reads a GeoJSON file. `held` is how many drawings and points there already are.
fn from_geojson(text: &str, held: &[Rc<Shape>]) -> Result<Import, &'static str> {
    read_geojson(text, held, MAX_PATH)
}

/// The drawings saved in this browser. They were in bounds when made, and rounding may have
/// added a step to an edge since, so the edge limit isn't applied again: nothing saved is lost.
fn saved() -> Option<Vec<Rc<Shape>>> {
    read_geojson(&storage_get(STORE)?, &[], usize::MAX).ok().map(|i| i.shapes)
}

fn read_geojson(text: &str, held: &[Rc<Shape>], max_path: usize) -> Result<Import, &'static str> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "THAT FILE ISN'T GEOJSON THIS PAGE CAN READ")?;
    let mut out = Import::over(held, max_path);
    match v["type"].as_str() {
        Some("FeatureCollection") => v["features"].as_array().map(|a| a.as_slice()).unwrap_or_default().iter().for_each(|f| out.feature(f)),
        Some("Feature") => out.feature(&v),
        Some(_) if v.get("coordinates").is_some() || v.get("geometries").is_some() => out.geometry(&v, ""),
        _ => return Err("THAT FILE ISN'T GEOJSON"),
    }
    out.shapes.drain(..held.len());
    Ok(out)
}

/// The parts of a path that show on screen, cut where it goes behind the Earth, the
/// camera or far off the side, and whether all of it shows. `eye` is where the camera
/// looks: up close, an edge can cross the view while both its ends are out of sight.
fn visible(path: &[Vec3], eye: Vec3, project: &dyn Fn(Vec3) -> (f64, f64, f64)) -> (Vec<Vec<Pt>>, bool) {
    let see = |v: Vec3| {
        let (x, y, z) = project(v);
        (z > 0.0 && x.abs() < FAR_PX && y.abs() < FAR_PX).then_some((x, y))
    };
    // The last point in sight going from one that shows to one that doesn't.
    let edge = |mut on: Vec3, mut off: Vec3| {
        for _ in 0..24 {
            let Some(m) = unit([on[0] + off[0], on[1] + off[1], on[2] + off[2]]) else { break };
            if see(m).is_some() {
                on = m;
            } else {
                off = m;
            }
        }
        see(on)
    };
    let mut runs: Vec<Vec<Pt>> = Vec::new();
    let mut run: Vec<Pt> = Vec::new();
    let mut all = true;
    let mut last: Option<(Vec3, Option<Pt>)> = None;
    for &v in path {
        let at = see(v);
        all &= at.is_some();
        if let Some((u, was)) = last {
            match (was, at) {
                (Some(_), None) => {
                    run.extend(edge(u, v));
                    runs.push(std::mem::take(&mut run));
                }
                (None, Some(_)) => run.extend(edge(v, u)),
                (None, None) => {
                    if let Some(q) = nearest(u, v, eye).filter(|q| see(*q).is_some()) {
                        runs.push([edge(q, u), see(q), edge(q, v)].into_iter().flatten().collect());
                    }
                }
                _ => {}
            }
        }
        run.extend(at);
        last = Some((v, at));
    }
    if !run.is_empty() {
        runs.push(run);
    }
    (runs, all)
}

/// The point between a and b (along the ground) nearest to `eye`, if it isn't one of the ends.
fn nearest(a: Vec3, b: Vec3, eye: Vec3) -> Option<Vec3> {
    let n = unit(cross(a, b))?;
    let k = dot(eye, n);
    let q = unit([eye[0] - n[0] * k, eye[1] - n[1] * k, eye[2] - n[2] * k])?;
    (dot(cross(a, q), n) > 0.0 && dot(cross(q, b), n) > 0.0).then_some(q)
}

/// The small bar that shows while a tool is on. Built once, so its name box keeps focus.
struct Bar {
    root: HtmlElement,
    text: HtmlElement,
    name: HtmlInputElement,
    finish: HtmlElement,
}

#[derive(Default)]
pub struct Draw {
    shapes: Vec<Rc<Shape>>,
    undo: Vec<Vec<Rc<Shape>>>,
    tool: Option<Kind>,
    /// The shape being drawn.
    now: Option<Shape>,
    /// The last click taken (x, y, ms), so a double click counts once.
    clicked: Option<(f64, f64, f64)>,
    bar: Option<Bar>,
}

impl Draw {
    pub fn load() -> Draw {
        Draw { shapes: saved().unwrap_or_default(), ..Default::default() }
    }

    pub fn on(&self) -> bool {
        self.tool.is_some()
    }

    fn pts(&self) -> &[Pt] {
        self.now.as_ref().map(|s| s.pts.as_slice()).unwrap_or_default()
    }

    fn set_pts(&mut self, pts: Vec<Pt>) {
        self.now = self.tool.filter(|_| !pts.is_empty()).map(|k| Shape::new(k, "", pts));
    }

    /// Keeps the list as it is now, for undo.
    fn remember(&mut self) {
        self.undo.push(self.shapes.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    /// "Line 3" for a drawing with no name of its own: the first number not in use.
    fn next_name(&self, kind: Kind) -> String {
        (1..).map(|n| format!("{} {n}", kind.word())).find(|n| !self.shapes.iter().any(|s| s.name == *n)).unwrap_or_default()
    }

    fn full(&self, more: usize) -> bool {
        let all = || self.shapes.iter().map(|s| s.as_ref()).chain(self.now.iter());
        // One more point adds two edges at most.
        self.shapes.len() >= MAX_SHAPES
            || all().map(|s| s.pts.len()).sum::<usize>() + more > MAX_POINTS
            || all().map(|s| s.path.len()).sum::<usize>() + more * 360 > MAX_PATH
    }

    fn status(&self) -> String {
        let n = self.pts().len();
        match (self.tool, &self.now) {
            (None, _) => String::new(),
            (Some(Kind::Pin), _) => "Pin · click where it goes".into(),
            (Some(k), Some(s)) if n >= k.min() => format!("{} · {n} points · {}", k.word(), s.details()),
            (Some(Kind::Area), _) => format!("Area · click its corners ({n} of at least 3)"),
            (Some(k), _) => format!("{} · {}", k.word(), if n == 0 { "click where it starts" } else { "click the next point" }),
        }
    }
}

/// A drawing's name tag on the screen: its words and box (x, y, w, h).
pub struct Tag {
    text: String,
    rect: [f64; 4],
}

impl Painter<'_> {
    /// Where the name tags go: newest first, none over another.
    pub fn draw_tags(&self, d: &Draw, miles: bool) -> Vec<Tag> {
        let c = self.ctx;
        let mut out: Vec<Tag> = Vec::new();
        c.set_font(&format!("600 11px {MONO}"));
        for s in d.now.iter().chain(d.shapes.iter().rev().map(|s| s.as_ref())) {
            if s.pts.len() < s.kind.min() {
                continue;
            }
            let at = match s.kind {
                Kind::Area => s.middle().0,
                _ => s.path[s.path.len() / 2],
            };
            let (x, y, z) = self.view.project(at);
            if z <= 0.0 || x < 0.0 || y < 0.0 || x > self.view.w || y > self.view.h {
                continue;
            }
            let size = s.size(miles);
            let text = [s.name.as_str(), size.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
            let w = c.measure_text(&text).map(|m| m.width()).unwrap_or(120.0) + 12.0;
            let rect = match s.kind {
                Kind::Area => [x - w / 2.0, y - 9.0, w, 18.0],
                Kind::Line => [x - w / 2.0, y - 26.0, w, 18.0],
                // Clear of the note that marks a place found by a search, for a pin put right on it.
                Kind::Pin => [x + 9.0, y - 2.0, w, 18.0],
            };
            if !out.iter().any(|t| overlaps(t.rect, rect)) {
                out.push(Tag { text, rect });
            }
        }
        out
    }

    /// Lines and areas, under the planes and pins. Also keeps the spots of the name tags free.
    pub fn drawings(&self, d: &Draw, tags: &[Tag]) {
        let c = self.ctx;
        let ink = theme::pick("#ff8ade", "#8f1560");
        let edge = theme::pick("rgba(4,10,16,0.85)", "rgba(255,255,255,0.9)");
        let fill = theme::pick("rgba(255,138,222,0.16)", "rgba(143,21,96,0.14)");
        let eye = to_vec(self.view.lat, self.view.lon);
        let project = |v: Vec3| self.view.project(v);
        c.save();
        c.set_line_join("round");
        for (s, open) in d.shapes.iter().map(|s| (s.as_ref(), false)).chain(d.now.iter().map(|s| (s, true))) {
            if s.kind == Kind::Pin {
                continue;
            }
            let (runs, all) = visible(&s.path, eye, &project);
            // Up close, an area with corners out of sight can't be filled truthfully.
            if s.kind == Kind::Area && s.pts.len() > 2 && (all || !self.view.is_3d()) {
                c.begin_path();
                for (i, p) in runs.iter().flatten().enumerate() {
                    if i == 0 {
                        c.move_to(p.0, p.1);
                    } else {
                        c.line_to(p.0, p.1);
                    }
                }
                c.close_path();
                c.set_fill_style_str(fill);
                c.fill();
            }
            c.begin_path();
            for r in &runs {
                for (i, p) in r.iter().enumerate() {
                    if i == 0 {
                        c.move_to(p.0, p.1);
                    } else {
                        c.line_to(p.0, p.1);
                    }
                }
            }
            // A dark (or, on Atlas, white) edge first, so the line reads over city lights.
            c.set_stroke_style_str(edge);
            c.set_line_width(4.0);
            c.stroke();
            if open {
                c.set_line_dash(&js_sys::Array::of2(&7.0.into(), &4.0.into())).ok();
            }
            c.set_stroke_style_str(ink);
            c.set_line_width(2.0);
            c.stroke();
            c.set_line_dash(&js_sys::Array::new()).ok();
        }
        c.restore();
        self.tags.borrow_mut().extend(tags.iter().map(|t| t.rect));
    }

    /// Pins, the corners of the shape being drawn and every name tag, over everything else.
    pub fn draw_marks(&self, d: &Draw, tags: &[Tag]) {
        let c = self.ctx;
        let ink = theme::pick("#ff8ade", "#8f1560");
        let edge = theme::pick("rgba(4,10,16,0.85)", "rgba(255,255,255,0.9)");
        c.save();
        for (s, open) in d.shapes.iter().map(|s| (s.as_ref(), false)).chain(d.now.iter().map(|s| (s, true))) {
            if s.kind == Kind::Pin || open {
                for p in &s.pts {
                    let (x, y, z) = self.view.project(to_vec(p.0, p.1));
                    if z > 0.0 {
                        c.begin_path();
                        c.arc(x, y, if open { 4.0 } else { 5.0 }, 0.0, std::f64::consts::TAU).ok();
                        c.set_fill_style_str(ink);
                        c.fill();
                        c.set_stroke_style_str(edge);
                        c.set_line_width(1.5);
                        c.stroke();
                    }
                }
            }
        }
        c.set_font(&format!("600 11px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        c.set_line_width(1.0);
        for t in tags {
            let [x, y, w, h] = t.rect;
            c.set_fill_style_str(theme::pick("rgba(18,6,15,0.86)", theme::CHIP));
            c.fill_rect(x, y, w, h);
            c.set_stroke_style_str(ink);
            c.stroke_rect(x, y, w, h);
            c.set_fill_style_str(theme::pick("#ffd3f3", "#8f1560"));
            c.fill_text(&t.text, x + 6.0, y + h / 2.0 + 0.5).ok();
        }
        c.restore();
    }
}

/// The tags as (left, top, right, bottom), for the place names to keep off.
pub fn keepout(tags: &[Tag]) -> impl Iterator<Item = [f64; 4]> + '_ {
    tags.iter().map(|t| [t.rect[0], t.rect[1], t.rect[0] + t.rect[2], t.rect[1] + t.rect[3]])
}

fn button(text: &str, act: &str) -> HtmlElement {
    let b = ui::el("button", "btn small", text);
    b.set_attribute("data-draw", act).ok();
    b
}

fn name_box(value: &str, label: &str) -> HtmlInputElement {
    let i: HtmlInputElement = ui::el("input", "drawname", "").unchecked_into();
    i.set_type("text");
    i.set_max_length(NAME_LEN as i32);
    i.set_value(value);
    i.set_attribute("aria-label", label).ok();
    i.set_attribute("autocomplete", "off").ok();
    i.set_attribute("spellcheck", "false").ok();
    i
}

impl App {
    /// K and the DRAW button: opens the panel, or closes it (and any tool in use).
    pub(crate) fn toggle_draw(&mut self) {
        if self.draw.on() {
            self.draw_stop();
        } else if self.draw_panel_open() {
            ui::set_class(&self.ui.drawer, "hidden", true);
        } else {
            self.show_draw();
        }
    }

    pub(crate) fn draw_panel_open(&self) -> bool {
        !self.ui.drawer.class_list().contains("hidden") && self.ui.drawer.query_selector(".drawpane").ok().flatten().is_some()
    }

    fn draw_start(&mut self, kind: Kind) {
        self.measure = None;
        crate::route::drop_pick(self);
        self.drop_matches();
        self.draw.tool = Some(kind);
        self.draw.now = None;
        self.draw.clicked = None;
        // Out of the way: the bar has all a tool needs, and on a phone the panel covers the globe.
        ui::set_class(&self.ui.drawer, "hidden", true);
        self.draw_bar();
    }

    /// Puts the tool away without opening the panel; an unfinished shape is dropped.
    pub(crate) fn draw_off(&mut self) {
        self.draw.tool = None;
        self.draw.now = None;
        self.draw_bar();
    }

    /// DONE: keeps a shape that has enough points, then back to the list.
    fn draw_stop(&mut self) {
        if self.draw.tool.is_some_and(|k| self.draw.pts().len() >= k.min()) {
            self.draw_finish();
        }
        self.draw_off();
        self.show_draw();
    }

    /// Esc: drops the unfinished shape first, then the tool. False when neither was there.
    pub(crate) fn draw_escape(&mut self) -> bool {
        if self.draw.now.take().is_some() {
            self.note("UNFINISHED SHAPE DROPPED");
            self.draw_bar();
        } else if self.draw.on() {
            self.draw_off();
            self.note("DRAWING OFF");
        } else {
            return false;
        }
        true
    }

    /// A click while a tool is on, `t` being the event's own time, so a slow frame doesn't
    /// split a double click. Returns false when no tool is on.
    pub(crate) fn draw_click(&mut self, x: f64, y: f64, t: f64) -> bool {
        let Some(kind) = self.draw.tool else { return false };
        let twice = self.draw.clicked.is_some_and(|(px, py, pt)| t - pt < 500.0 && (x - px).hypot(y - py) < 5.0);
        if twice {
            return true;
        }
        self.draw.clicked = Some((x, y, t));
        let Some(at) = self.view.unproject(x, y) else { return true };
        // Clicking an area's first corner again closes it.
        if let (Kind::Area, [first, _, _, ..]) = (kind, self.draw.pts()) {
            let (fx, fy, fz) = self.view.project(to_vec(first.0, first.1));
            if fz > 0.0 && (x - fx).hypot(y - fy) < 9.0 {
                self.draw_finish();
                return true;
            }
        }
        if self.draw.full(1) {
            self.note(&format!("DRAWING IS FULL ({MAX_SHAPES} SHAPES, {} POINTS OR TOO MANY LONG EDGES)", commas(MAX_POINTS as f64)));
            return true;
        }
        let mut pts = self.draw.pts().to_vec();
        pts.push(at);
        self.draw.set_pts(pts);
        if kind == Kind::Pin {
            self.draw_finish();
        }
        self.draw_bar();
        true
    }

    /// Enter, a double click or FINISH: keeps the shape being drawn. The tool stays on.
    pub(crate) fn draw_finish(&mut self) {
        let Some(kind) = self.draw.tool else { return };
        if self.draw.pts().len() < kind.min() {
            if kind != Kind::Pin {
                self.note(&format!("{} NEEDS AT LEAST {} POINTS", if kind == Kind::Area { "AN AREA" } else { "A LINE" }, kind.min()));
            }
            return;
        }
        let Some(mut s) = self.draw.now.take() else { return };
        let typed = self.draw.bar.as_ref().map(|b| clean_name(&b.name.value())).unwrap_or_default();
        s.name = if typed.is_empty() { self.draw.next_name(kind) } else { typed };
        if let Some(b) = &self.draw.bar {
            b.name.set_value("");
        }
        let said = format!("{} · {}", s.name, s.details());
        self.draw.remember();
        self.draw.shapes.push(Rc::new(s));
        self.draw_save();
        self.draw_bar();
        // As typed, not in capitals: it is their own name for it.
        self.note(&said);
    }

    /// Takes back the last point of the shape being drawn, else the last change to the list.
    pub(crate) fn draw_undo(&mut self) {
        let mut pts = self.draw.pts().to_vec();
        if pts.pop().is_some() {
            self.draw.set_pts(pts);
        } else if let Some(before) = self.draw.undo.pop() {
            self.draw.shapes = before;
            self.draw_save();
        } else {
            self.note("NOTHING TO UNDO");
        }
        self.draw_bar();
    }

    /// Saves in this browser, and shows the list again if it is open.
    fn draw_save(&mut self) {
        self.draw_store();
        if self.draw_panel_open() {
            self.show_draw();
        }
    }

    fn draw_store(&mut self) {
        let text = to_geojson(&self.draw.shapes);
        storage_set(STORE, &text);
        if storage_get(STORE).as_deref() != Some(text.as_str()) {
            self.note("THIS BROWSER COULDN'T SAVE THE DRAWING · EXPORT IT TO KEEP IT");
        }
    }

    /// Another tab saved its drawings: show those here too. Without this, the next save here
    /// would write over what was drawn there. Undo can take the change back.
    fn draw_sync(&mut self) {
        let Some(shapes) = saved() else { return };
        self.draw.remember();
        self.draw.shapes = shapes;
        if self.draw_panel_open() {
            self.show_draw();
        }
    }

    /// What the buttons with data-draw do.
    pub(crate) fn draw_act(&mut self, act: &str, id: &str) {
        let i = id.parse::<usize>().ok().filter(|i| *i < self.draw.shapes.len());
        match (act, i) {
            ("finish", _) => self.draw_finish(),
            ("stop", _) => self.draw_stop(),
            ("undo", _) => self.draw_undo(),
            ("clear", _) => {
                if self.draw.shapes.is_empty() {
                    self.note("NOTHING DRAWN YET");
                    return;
                }
                self.draw.remember();
                self.draw.shapes.clear();
                self.draw_save();
                self.note("DRAWINGS CLEARED · UNDO BRINGS THEM BACK UNTIL YOU CLOSE THE PAGE");
            }
            ("export", _) => {
                if self.draw.shapes.is_empty() {
                    self.note("NOTHING DRAWN YET");
                } else if download("northern-lights-drawing.geojson", &to_geojson(&self.draw.shapes)).is_some() {
                    self.note("DRAWINGS EXPORTED AS GEOJSON");
                } else {
                    self.note("COULDN'T MAKE THE FILE");
                }
            }
            ("del", Some(i)) => {
                self.draw.remember();
                self.draw.shapes.remove(i);
                self.draw_save();
            }
            ("go", Some(i)) => {
                let s = self.draw.shapes[i].clone();
                let (m, reach) = s.middle();
                let (lat, lon) = from_vec(m);
                let zoom = if s.kind == Kind::Pin { self.view.zoom.max(8.0) } else { (0.75 / reach.max(1e-6)).clamp(1.0, 20_000.0) };
                self.aim(&s.name);
                self.fly_to(lat, lon, zoom);
                if self.view.w < 900.0 {
                    ui::set_class(&self.ui.drawer, "hidden", true);
                }
            }
            ("count", Some(i)) => {
                let s = self.draw.shapes[i].clone();
                self.count_drawn(&s.name, s.km2.and_then(|_| Patch::new(&s.pts)));
                // The list would cover the answer on a phone.
                if self.view.w < 900.0 {
                    ui::set_class(&self.ui.drawer, "hidden", true);
                }
            }
            _ => {
                if let Some(k) = Kind::parse(act) {
                    self.draw_start(k);
                }
            }
        }
    }

    fn draw_rename(&mut self, i: usize, name: &str) {
        let name = clean_name(name);
        let Some(old) = self.draw.shapes.get(i).cloned() else { return };
        if name.is_empty() || name == old.name {
            return;
        }
        self.draw.remember();
        self.draw.shapes[i] = Rc::new(Shape { name, ..(*old).clone() });
        // Not draw_save: drawing the list again would take the box being typed in away.
        self.draw_store();
    }

    fn draw_import(&mut self, text: &str) {
        let got = match from_file(text, &self.draw.shapes) {
            Ok(g) => g,
            Err(why) => return self.note(why),
        };
        let n = got.shapes.len();
        if n > 0 {
            self.draw.remember();
            for s in got.shapes {
                let name = if s.name.is_empty() { self.draw.next_name(s.kind) } else { s.name.clone() };
                self.draw.shapes.push(if s.name == name { s } else { Rc::new(Shape { name, ..(*s).clone() }) });
            }
            self.draw_save();
        }
        let mut said = format!("{n} DRAWING{} IMPORTED", if n == 1 { "" } else { "S" });
        if got.skipped > 0 {
            said += &format!(" · {} LEFT OUT (NOT READABLE, OR NO ROOM)", got.skipped);
        }
        if got.holes > 0 {
            said += &format!(" · {} HOLE{} IN AREAS NOT KEPT", got.holes, if got.holes == 1 { "" } else { "S" });
        }
        if got.thinned > 0 {
            said += &format!(" · {} LONG TRACK{} DRAWN WITH FEWER POINTS", got.thinned, if got.thinned == 1 { "" } else { "S" });
        }
        self.note(&said);
    }

    /// An area drawn here, by its name as typed or said, for counting what is inside.
    pub(crate) fn drawn_area(&self, name: &str) -> Option<(String, Option<Patch>, f64, f64)> {
        let want = crate::search::norm(name);
        // The command bar drops marks like "#", so they don't count in the name either.
        let plain = |n: &str| crate::search::norm(&globe_core::command::normalize(n));
        let s = self.draw.shapes.iter().rev().find(|s| s.kind == Kind::Area && plain(&s.name) == want)?;
        let (lat, lon) = from_vec(s.middle().0);
        // Where edges cross there is no telling inside from outside.
        Some((s.name.clone(), s.km2.and_then(|_| Patch::new(&s.pts)), lat, lon))
    }

    /// Shows, hides and fills the bar.
    fn draw_bar(&mut self) {
        if self.draw.bar.is_none() {
            let root = ui::el("div", "drawbar hidden", "");
            root.set_attribute("role", "group").ok();
            root.set_attribute("aria-label", "Drawing").ok();
            let text = ui::el("div", "drawtext", "");
            text.set_attribute("aria-live", "polite").ok();
            let name = name_box("", "Name for this drawing");
            name.set_placeholder("Name (optional)");
            let finish = button("FINISH", "finish");
            ui::add(&root, &text);
            ui::add(&root, name.unchecked_ref());
            ui::add(&root, &finish);
            ui::add(&root, &button("UNDO", "undo"));
            ui::add(&root, &button("DONE", "stop"));
            // In the classic look the search bar is at the top too: there the drawing bar goes
            // under it and its answers, not over them.
            let classic = !self.ui.root.class_list().contains("mix");
            let under = self.ui.root.query_selector(".hud.tc").ok().flatten().filter(|_| classic);
            match under.and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                Some(t) => ui::add(&t, &root),
                None => ui::add(&self.ui.root, &root),
            }
            self.draw.bar = Some(Bar { root, text, name, finish });
        }
        let Some(b) = &self.draw.bar else { return };
        b.text.set_text_content(Some(&self.draw.status()));
        let ready = self.draw.tool.is_some_and(|k| k != Kind::Pin && self.draw.pts().len() >= k.min());
        ui::set_class(&b.finish, "hidden", !ready);
        ui::set_class(&b.root, "hidden", !self.draw.on());
    }

    pub(crate) fn show_draw(&mut self) {
        // The Nearby list redraws itself in this same drawer, so it stops first.
        self.close_near();
        self.ui.drawer_head("DRAW ON THE GLOBE");
        let d = ui::el("div", "drawpane", "");
        ui::add(&self.ui.drawer, &d);
        ui::add(
            &d,
            &ui::el(
                "p",
                "dim",
                "Pick a tool, then click the globe. Drawings are saved only in this browser, on this device. Nothing is sent anywhere.",
            ),
        );
        let row = ui::el("div", "arow", "");
        for (text, act) in [("LINE", "line"), ("AREA", "area"), ("PIN", "pin")] {
            ui::add(&row, &button(text, act));
        }
        ui::add(&d, &row);
        let row = ui::el("div", "arow", "");
        for (text, act) in [("UNDO", "undo"), ("CLEAR ALL", "clear"), ("EXPORT GEOJSON", "export")] {
            ui::add(&row, &button(text, act));
        }
        let open = ui::el("label", "btn small", "IMPORT FILE");
        let file: HtmlInputElement = ui::el("input", "hidden-file drawfile", "").unchecked_into();
        file.set_type("file");
        file.set_accept(
            ".geojson,.json,.kml,.gpx,application/geo+json,application/json,application/vnd.google-earth.kml+xml,application/gpx+xml",
        );
        ui::add(&open, file.unchecked_ref());
        ui::add(&row, &open);
        ui::add(&d, &row);
        if self.draw.shapes.is_empty() {
            ui::add(&d, &ui::el("div", "empty", "NOTHING DRAWN YET"));
        }
        for (i, s) in self.draw.shapes.iter().enumerate().rev() {
            let r = ui::el("div", "crow neutral", "");
            let name = name_box(&s.name, &format!("Name of {} {}", s.kind.word().to_lowercase(), i + 1));
            name.set_attribute("data-draw-name", &i.to_string()).ok();
            ui::add(&r, name.unchecked_ref());
            ui::add(&r, &ui::el("div", "prov", &format!("{} · {}", s.kind.word(), s.details())));
            let row = ui::el("div", "arow", "");
            let count = (s.kind == Kind::Area).then_some(("COUNT INSIDE", "count"));
            for (text, act) in [("GO", "go")].into_iter().chain(count).chain([("DELETE", "del")]) {
                let b = button(text, act);
                b.set_attribute("data-id", &i.to_string()).ok();
                ui::add(&row, &b);
            }
            ui::add(&r, &row);
            ui::add(&d, &r);
        }
        ui::add(
            &d,
            &ui::el("p", "dim", "IMPORT FILE reads GeoJSON, KML and GPX files up to 5 MB, here on this page. Links and pictures inside them are not opened."),
        );
        ui::add(
            &d,
            &ui::el("p", "dim", "Sizes are worked out along the ground of a perfectly round Earth, without hills, so lengths can be off by about half a percent and areas by about one."),
        );
    }
}

/// Hands the browser a file to save, made here on the page.
fn download(name: &str, text: &str) -> Option<()> {
    let blob = web_sys::Blob::new_with_str_sequence(&js_sys::Array::of1(&text.into())).ok()?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
    // Never put on the page: its click must not reach the page's own click handler.
    let a = ui::el("a", "", "");
    a.set_attribute("href", &url).ok();
    a.set_attribute("download", name).ok();
    a.click();
    wasm_bindgen_futures::spawn_local(async move {
        sleep(30_000).await;
        web_sys::Url::revoke_object_url(&url).ok();
    });
    Some(())
}

/// The name boxes, the import button, and drawings saved by another tab.
pub fn wire(app: &Rc<RefCell<App>>) {
    let root = app.borrow().ui.root.clone();
    let a = app.clone();
    listen::<web_sys::Event>(root.as_ref(), "change", move |e| {
        let Some(input) = e.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) else { return };
        if let Some(i) = input.get_attribute("data-draw-name").and_then(|i| i.parse::<usize>().ok()) {
            // Taking a box off the page can fire this too, while the app is busy doing it.
            if let Ok(mut s) = a.try_borrow_mut() {
                s.draw_rename(i, &input.value());
            }
            return;
        }
        if !input.class_list().contains("drawfile") {
            return;
        }
        let Some(file) = input.files().and_then(|l| l.get(0)) else { return };
        if file.size() > MAX_FILE {
            a.borrow_mut().note("THAT FILE IS OVER 5 MB, TOO BIG TO IMPORT");
            return;
        }
        let a2 = a.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let text = wasm_bindgen_futures::JsFuture::from(file.text()).await.ok().and_then(|v| v.as_string());
            input.set_value("");
            let mut s = a2.borrow_mut();
            match text {
                Some(t) => s.draw_import(&t),
                None => s.note("COULDN'T READ THAT FILE"),
            }
        });
    });
    let a = app.clone();
    // The browser sends this only to the other tabs, never to the one that saved.
    listen::<web_sys::StorageEvent>(crate::window().as_ref(), "storage", move |e| {
        if e.key().as_deref() == Some(STORE) {
            a.borrow_mut().draw_sync();
        }
    });
    listen::<web_sys::KeyboardEvent>(root.as_ref(), "keydown", move |e| {
        let input = e.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok());
        if let Some(i) = input.filter(|i| i.class_list().contains("drawname")) {
            if matches!(e.key().as_str(), "Enter" | "Escape") {
                i.blur().ok();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::View;

    fn near(a: f64, b: f64, share: f64) -> bool {
        (a - b).abs() <= b.abs() * share
    }

    #[test]
    fn areas_match_known_sizes() {
        let sphere = 4.0 * std::f64::consts::PI * EARTH_KM * EARTH_KM;
        // An eighth of the globe, whichever way round it is drawn.
        let eighth = [(0.0, 0.0), (0.0, 90.0), (90.0, 0.0)];
        assert!(near(area_km2(&eighth).unwrap(), sphere / 8.0, 1e-9));
        let back: Vec<Pt> = eighth.iter().rev().copied().collect();
        assert!(near(area_km2(&back).unwrap(), sphere / 8.0, 1e-9));
        // Colorado: 269,601 km² by the Census Bureau; its long edges bulge north a little here.
        let co = [(37.0, -109.05), (37.0, -102.05), (41.0, -102.05), (41.0, -109.05)];
        assert!(near(area_km2(&co).unwrap(), 269_601.0, 0.01), "{:?}", area_km2(&co));
        // A square 100 m a side, and one over the date line.
        let d = 0.1 / 111.194_93;
        let small = |lon: f64| [(0.0, lon), (0.0, wrap_lon(lon + d)), (d, wrap_lon(lon + d)), (d, lon)];
        assert!(near(area_km2(&small(10.0)).unwrap(), 0.01, 1e-4));
        assert!(near(area_km2(&small(180.0 - d / 2.0)).unwrap(), 0.01, 1e-4));
        // A dent (not convex) takes away from the area.
        let dent = [(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (1.0, 2.0), (4.0, 0.0)];
        let whole = area_km2(&[(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (4.0, 0.0)]).unwrap();
        assert!(near(area_km2(&dent).unwrap(), whole * (1.0 - 0.375), 0.01));
    }

    #[test]
    fn a_bow_tie_has_no_area() {
        let tie = [(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (0.0, 4.0)];
        assert!(edges_cross(&tie) && area_km2(&tie).is_none());
        let s = Shape::new(Kind::Area, "", tie.to_vec());
        assert_eq!(s.size(false), "edges cross");
        assert!(s.details().starts_with("Edges cross, so no area"), "{}", s.details());
        assert!(!edges_cross(&[(0.0, 0.0), (0.0, 4.0), (4.0, 0.0)]));
    }

    #[test]
    fn lengths_add_up_and_read_in_both_units() {
        let ny_ldn_paris = [(40.71, -74.01), (51.51, -0.13), (48.86, 2.35)];
        assert!(near(length_km(&ny_ldn_paris, false), 5570.0 + 344.0, 0.005));
        assert!(length_km(&ny_ldn_paris, true) > length_km(&ny_ldn_paris, false) + 5000.0);
        assert_eq!(len_both(0.05), "50 m (164 ft)");
        assert_eq!(len_both(5.56), "5.6 km (3.5 mi)");
        assert_eq!(len_both(5570.0), "5,570 km (3,461 mi)");
        assert_eq!(area_one(0.01, false), "10,000 m²");
        assert_eq!(area_one(2.5, false), "2.50 km²");
        assert_eq!(area_one(269_601.0, true), "104,093 mi²");
        assert_eq!(Shape::new(Kind::Pin, "", vec![(40.7128, -74.0)]).details(), "40.71°N 74.00°W");
    }

    #[test]
    fn drawings_survive_geojson_out_and_in() {
        let shapes: Vec<Rc<Shape>> = [
            Shape::new(Kind::Pin, "<b>Home</b> \"quoted\"", vec![(40.7128, -74.006)]),
            Shape::new(Kind::Line, "Over the date line", vec![(35.68, 139.69), (37.77, -122.42)]),
            // Clockwise, so the file turns it round.
            Shape::new(Kind::Area, "Box", vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]),
        ]
        .into_iter()
        .map(Rc::new)
        .collect();
        let text = to_geojson(&shapes);
        let v: Value = serde_json::from_str(&text).unwrap();
        // Longitude first, and on past 180 rather than back across the map.
        assert_eq!(v["features"][0]["geometry"]["coordinates"], json!([-74.006, 40.7128]));
        assert_eq!(v["features"][1]["geometry"]["coordinates"][1][0], json!(237.58));
        let ring = v["features"][2]["geometry"]["coordinates"][0].as_array().unwrap();
        assert_eq!((ring.len(), &ring[0]), (5, &ring[4]));
        let flat: Vec<Pt> = ring.iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
        let shoelace: f64 = flat.windows(2).map(|w| w[0].0 * w[1].1 - w[1].0 * w[0].1).sum();
        assert!(shoelace > 0.0, "an outer ring runs counterclockwise");
        let back = from_geojson(&text, &[]).unwrap();
        assert_eq!((back.shapes.len(), back.skipped, back.holes), (3, 0, 0));
        for (a, b) in shapes.iter().zip(&back.shapes) {
            assert_eq!((a.kind, &a.name, a.pts.len()), (b.kind, &b.name, b.pts.len()));
            assert!((a.km - b.km).abs() < 0.001 && (a.km2.unwrap_or(0.0) - b.km2.unwrap_or(0.0)).abs() < 0.1);
        }
        assert!((back.shapes[1].pts[1].1 - -122.42).abs() < 1e-6);
    }

    #[test]
    fn other_programs_files_are_read_and_bad_parts_counted() {
        let text = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"title":"Two parts"},"geometry":{"type":"MultiPolygon","coordinates":[
                [[[0,0],[1,0],[1,1],[0,0]],[[0.5,0.2],[0.6,0.2],[0.6,0.3],[0.5,0.2]]],[[[5,5],[6,5],[6,6],[5,5]]]]}},
            {"type":"Feature","properties":null,"geometry":{"type":"GeometryCollection","geometries":[
                {"type":"Point","coordinates":[10,20,300]},{"type":"MultiPoint","coordinates":[[1,2],[3,4]]}]}},
            {"type":"Feature","properties":{},"geometry":null},
            {"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[583960,4507523]}},
            {"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[1,1],[1,1]]}}]}"#;
        let got = from_geojson(text, &[]).unwrap();
        assert_eq!((got.shapes.len(), got.skipped, got.holes), (5, 3, 1));
        assert_eq!((got.shapes[0].name.as_str(), got.shapes[0].pts.len()), ("Two parts", 3));
        assert_eq!(got.shapes[2].pts, vec![(20.0, 10.0)]);
        // A bare geometry works; what isn't GeoJSON is refused.
        assert_eq!(from_geojson(r#"{"type":"Point","coordinates":[1,2]}"#, &[]).unwrap().shapes.len(), 1);
        assert!(
            from_geojson("not json", &[]).is_err() && from_geojson("[1]", &[]).is_err() && from_geojson(r#"{"type":"x"}"#, &[]).is_err()
        );
        // What is already drawn counts toward the limit, and isn't handed back.
        let held = vec![got.shapes[2].clone(); MAX_SHAPES - 1];
        let more = from_geojson(text, &held).unwrap();
        assert_eq!((more.shapes.len(), more.skipped), (1, 7));
    }

    #[test]
    fn kml_and_gpx_files_become_drawings() {
        let kml = "<kml><Placemark><name>Box</name><Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 4,0 4,4 0,4 0,0</coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark></kml>";
        let got = from_file(kml, &[]).unwrap();
        assert_eq!((got.shapes.len(), got.skipped), (1, 0));
        assert_eq!((got.shapes[0].kind, got.shapes[0].name.as_str(), got.shapes[0].pts.len()), (Kind::Area, "Box", 4));
        assert!(got.shapes[0].km2.is_some());
        // A track that stands still has no length to draw; what is held counts toward the limit.
        let gpx = r#"<gpx><trk><trkseg><trkpt lat="1" lon="2"/><trkpt lat="1" lon="2"/></trkseg></trk><wpt lat="1" lon="2"/></gpx>"#;
        let got = from_file(gpx, &[]).unwrap();
        assert_eq!((got.shapes.len(), got.skipped), (1, 1));
        let full = vec![got.shapes[0].clone(); MAX_SHAPES];
        assert_eq!(from_file(gpx, &full).map(|g| (g.shapes.len(), g.skipped)).ok(), Some((0, 2)));
        assert!(from_file("PK\u{3}\u{4}x", &[]).err().unwrap().contains("KMZ"));
        assert!(from_file("<html/>", &[]).is_err() && from_file(r#"{"type":"Point","coordinates":[1,2]}"#, &[]).is_ok());
    }

    #[test]
    fn long_edges_count_toward_the_limit() {
        for (pts, closed) in
            [(vec![(0.0, 0.0), (0.0, 90.0), (90.0, 0.0)], true), (vec![(10.0, 20.0), (-10.0, -159.0), (10.0, 20.0)], false)]
        {
            assert_eq!(path_len(&pts, closed), curve(&pts, closed).len());
        }
        // 5,000 points, each half the Earth from the last: few points, but a very long path.
        let zigzag: Vec<Value> = (0..5000).map(|i| json!([if i % 2 == 0 { 0 } else { 179 }, 0])).collect();
        let text = json!({ "type": "LineString", "coordinates": zigzag }).to_string();
        let got = from_geojson(&text, &[]).unwrap();
        assert_eq!((got.shapes.len(), got.skipped), (0, 1));
        // The same number of points close together is fine.
        let near: Vec<Value> = (0..5000).map(|i| json!([i as f64 * 0.01, 0])).collect();
        let text = json!({ "type": "LineString", "coordinates": near }).to_string();
        assert_eq!(from_geojson(&text, &[]).unwrap().shapes.len(), 1);
        // GeometryCollections inside each other without end are refused, not followed.
        let deep = format!("{}{}", r#"{"type":"GeometryCollection","geometries":["#.repeat(5000), "]}".repeat(5000));
        assert!(from_geojson(&deep, &[]).is_err());
    }

    #[test]
    fn names_stay_plain_and_short() {
        assert_eq!(clean_name("  a\u{202E}b\n\tc  "), "abc");
        assert_eq!(clean_name(&"x".repeat(200)).len(), NAME_LEN);
        let mut d = Draw::default();
        assert_eq!(d.next_name(Kind::Line), "Line 1");
        d.shapes.push(Rc::new(Shape::new(Kind::Line, "Line 1", vec![(0.0, 0.0), (1.0, 1.0)])));
        assert_eq!((d.next_name(Kind::Line), d.next_name(Kind::Pin)), ("Line 2".into(), "Pin 1".into()));
    }

    #[test]
    fn the_bar_says_what_to_do_next() {
        let mut d = Draw { tool: Some(Kind::Area), ..Default::default() };
        assert_eq!(d.status(), "Area · click its corners (0 of at least 3)");
        d.set_pts(vec![(0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
        assert!(d.status().starts_with("Area · 3 points · 6,1") && d.status().contains(" km² ("), "{}", d.status());
        d.tool = Some(Kind::Line);
        d.set_pts(vec![(0.0, 0.0)]);
        assert_eq!(d.status(), "Line · click the next point");
        d.set_pts(vec![]);
        assert!(d.now.is_none());
    }

    #[test]
    fn a_line_is_cut_where_it_goes_out_of_sight() {
        // Round the back of the globe: one piece, ending on the edge of the disc.
        let v = View::new(0.0, 0.0, 1.0);
        let path = curve(&[(0.0, 0.0), (0.0, 150.0)], false);
        let (runs, all) = visible(&path, to_vec(0.0, 0.0), &|p| v.project(p));
        assert!(!all && runs.len() == 1);
        let end = runs[0].last().unwrap();
        assert!(((end.0 - v.gx) - v.r()).abs() < 0.5, "{end:?}");
        // Close up, with both ends far over the horizon, it still crosses the view.
        let v = View::new(0.0, 30.4, 20_000.0);
        assert!(v.is_3d());
        let path = curve(&[(0.0, 0.0), (0.0, 60.0)], false);
        let (runs, _) = visible(&path, to_vec(0.0, 30.4), &|p| v.project(p));
        assert_eq!(runs.len(), 1);
        let (a, b) = (runs[0][0], *runs[0].last().unwrap());
        assert!(a.0 < 0.0 && b.0 > v.w && (a.1 - v.h / 2.0).abs() < 2.0, "{a:?} {b:?}");
        // An edge that passes nowhere near doesn't show.
        let path = curve(&[(40.0, 0.0), (40.0, 60.0)], false);
        assert!(visible(&path, to_vec(0.0, 30.4), &|p| v.project(p)).0.is_empty());
    }
}
