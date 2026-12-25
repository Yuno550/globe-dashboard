//! Undersea cables, data centers and large US dams: read from our own server the first
//! time their layer is switched on, then kept. All three layers start switched off.

use crate::layers::{on_screen, poi_name_box, poi_name_w};
use crate::render::{overlaps, Painter, MONO};
use crate::theme;
use crate::ui::Inspect;
use crate::view::View;
use globe_core::cables::{publisher, CableList};
use globe_core::geo::{commas, format_lat_lon, from_vec, to_vec};
use globe_core::infra::{Cable, Carries, DamList, DataCenter};
use std::collections::HashSet;

/// The three layer keys, as the layer list names them.
pub const KEYS: [&str; 3] = ["cables", "datacenters", "dams"];

/// Power and unlabelled cables are mostly short coastal links: drawn from this zoom.
const SHORT_CABLE_ZOOM: f64 = 2.5;
const CABLE_NAME_ZOOM: f64 = 3.0;
const CENTER_NAME_ZOOM: f64 = 60.0;
const DAM_NAME_ZOOM: f64 = 12.0;
/// Dots and lines answer a click from this zoom; further out they sit too close together.
const PICK_ZOOM: f64 = 3.0;
/// After a failed read, wait this long before asking again.
const RETRY_MS: f64 = 30_000.0;
/// The server's added cables are asked for this often at most, then left until the page is opened again.
const MORE_TRIES: u32 = 20;

#[derive(Default)]
pub struct Infra {
    pub cables: Vec<Cable>,
    pub centers: Vec<DataCenter>,
    pub dams: DamList,
    /// The days the two OpenStreetMap copies were made.
    cables_at: String,
    centers_at: String,
    /// How many of the cables are from the copy; the rest are what the server added.
    copied: usize,
    /// When NOAA's and EMODnet's cables were read (ms).
    added_at: [f64; 2],
    /// When the added cables may be asked for (again), how often they were, and whether that is settled.
    more_due: f64,
    more_tries: u32,
    more_done: bool,
    /// When each list may be asked for (again); infinity once it is here or on its way.
    due: [f64; 3],
}

/// The layer an item key ("cable:1", "dc:n1", "dam:CA1") belongs to.
pub fn layer_of(key: &str) -> Option<&'static str> {
    match key.split_once(':')?.0 {
        "cable" => Some(KEYS[0]),
        "dc" => Some(KEYS[1]),
        "dam" => Some(KEYS[2]),
        _ => None,
    }
}

impl Infra {
    /// The lists to read now: wanted, not here and not asked for yet. Marks them asked.
    pub fn wanted(&mut self, want: impl Fn(&str) -> bool, now: f64) -> Vec<&'static str> {
        let mut out = vec![];
        for (i, key) in KEYS.into_iter().enumerate() {
            if now >= self.due[i] && want(key) {
                self.due[i] = f64::INFINITY;
                out.push(key);
            }
        }
        out
    }

    pub fn path(key: &str) -> &'static str {
        match key {
            "cables" => "/data/cables.txt",
            "datacenters" => "/data/datacenters.txt",
            _ => "/api/dams",
        }
    }

    /// Takes one answer; anything unusable (or a dam list the server is still waiting for)
    /// is asked for again a little later.
    pub fn take(&mut self, key: &str, text: Option<&str>, now: f64) {
        let ok = match (key, text) {
            ("cables", Some(t)) => {
                self.cables = globe_core::infra::cables(t);
                self.cables_at = globe_core::infra::as_of(t).into();
                self.copied = self.cables.len();
                !self.cables.is_empty()
            }
            ("datacenters", Some(t)) => {
                self.centers = globe_core::infra::data_centers(t);
                self.centers_at = globe_core::infra::as_of(t).into();
                !self.centers.is_empty()
            }
            ("dams", Some(t)) => {
                self.dams = serde_json::from_str(t).unwrap_or_default();
                !self.dams.dams.is_empty()
            }
            _ => false,
        };
        if let Some(i) = KEYS.iter().position(|k| *k == key).filter(|_| !ok) {
            self.due[i] = now + RETRY_MS;
        }
    }

    /// Whether to ask for the added cables now: the copy is here and they are not. Marks them asked.
    pub fn wants_more(&mut self, now: f64) -> bool {
        let ask = self.copied > 0 && !self.more_done && now >= self.more_due;
        if ask {
            self.more_due = f64::INFINITY;
            self.more_tries += 1;
        }
        ask
    }

    /// Takes the added cables. While a source is still to answer, asks again a little later.
    pub fn take_more(&mut self, text: Option<&str>, now: f64) {
        let list: Option<CableList> = text.and_then(|t| serde_json::from_str(t).ok());
        self.more_done = list.as_ref().is_some_and(|l| !l.waiting) || self.more_tries >= MORE_TRIES;
        self.more_due = now + RETRY_MS;
        if let Some(l) = list {
            self.cables.truncate(self.copied);
            self.cables.extend(globe_core::infra::cables(&l.rows.join("\n")).into_iter().filter(|c| publisher(&c.id).is_some()));
            self.added_at = [l.at_us, l.at_eu];
        }
    }

    /// Whether a shared link's item can be looked up now.
    pub fn ready(&self, key: &str) -> bool {
        let added = key.strip_prefix("cable:").is_some_and(|id| publisher(id).is_some());
        layer_of(key).is_some_and(|l| self.count(l).is_some()) && (!added || self.more_done || self.cables.iter().any(|c| key[6..] == c.id))
    }

    /// How many a layer holds; nothing until its list is here.
    pub fn count(&self, key: &str) -> Option<usize> {
        let n = match key {
            "cables" => self.cables.len(),
            "datacenters" => self.centers.len(),
            "dams" => self.dams.dams.len(),
            _ => 0,
        };
        (n > 0).then_some(n)
    }

    /// The nearest shown item within reach of a screen point: its key and distance in px.
    pub fn at(&self, v: &View, shown: impl Fn(&str) -> bool, x: f64, y: f64) -> Option<(String, f64)> {
        if v.zoom < PICK_ZOOM {
            return None;
        }
        let mut best: Option<(String, f64)> = None;
        let mut near = |d: f64, reach: f64, key: &dyn Fn() -> String| {
            if d < reach && best.as_ref().is_none_or(|b| d < b.1) {
                best = Some((key(), d));
            }
        };
        if shown("dams") {
            for d in &self.dams.dams {
                let (px, py, z) = v.project(to_vec(d.lat, d.lon));
                if z > 0.0 {
                    near((px - x).hypot(py - y), 8.0, &|| format!("dam:{}", d.id));
                }
            }
        }
        if shown("datacenters") {
            for d in &self.centers {
                let (px, py, z) = v.project(d.v);
                if z > 0.0 {
                    near((px - x).hypot(py - y), 8.0, &|| format!("dc:{}", d.id));
                }
            }
        }
        // A cable only where no dot answers: its line may run right under one.
        if best.is_none() && shown("cables") {
            for c in &self.cables {
                let mut last: Option<(f64, f64)> = None;
                for p in &c.path {
                    let (px, py, z) = v.project(*p);
                    let here = (z > 0.0).then_some((px, py));
                    if let (Some(a), Some(b)) = (last, here) {
                        let d = to_segment(a, b, (x, y));
                        if d < 6.0 && best.as_ref().is_none_or(|k| d < k.1) {
                            best = Some((format!("cable:{}", c.id), d));
                        }
                    }
                    last = here;
                }
            }
        }
        best
    }

    /// The card of one item.
    pub fn card(&self, key: &str, miles: bool, ago: impl Fn(f64) -> String) -> Option<Inspect> {
        let (kind, id) = key.split_once(':')?;
        let osm = |day: &str| format!("© OpenStreetMap contributors (ODbL) · AS OF {day}");
        let up = |s: &str| s.to_uppercase();
        match kind {
            "cable" => self.cables.iter().find(|c| c.id == id).map(|c| {
                let by = publisher(&c.id);
                let (lat, lon) = from_vec(c.path[c.path.len() / 2]);
                let what = match c.carries {
                    Carries::Telecom => "TELECOM",
                    Carries::Power => "POWER",
                    Carries::Unsaid => "NOT SAID ON THE MAP",
                };
                let mut fields = vec![("CARRIES".to_string(), what.to_string())];
                if !c.operator.is_empty() {
                    fields.push(("OPERATOR".into(), up(&c.operator)));
                }
                fields.push(("THIS PIECE".into(), crate::fmt::dist(c.km, miles)));
                fields.push(("ROUTE".into(), if c.rough { "APPROXIMATE" } else { "AS MAPPED" }.into()));
                Inspect {
                    kind: "UNDERSEA CABLE".into(),
                    mood: "neutral".into(),
                    title: if c.name.is_empty() { "Unnamed cable".into() } else { c.name.clone() },
                    fields,
                    note: match by {
                        Some(_) if c.id.starts_with("noaa-") => "As drawn on NOAA's nautical charts, which seldom name a cable and may show some no longer in use. Only the stretches OpenStreetMap lacks are added. Not for navigation.",
                        Some(_) => "Its published route. The same cable may be drawn a second time from OpenStreetMap, and some may be out of use by now. Not for navigation.",
                        None => "Drawn by OpenStreetMap volunteers. Many cables are missing or only roughly placed, and some shown may be out of use. Not for navigation.",
                    }
                    .into(),
                    prov: match by {
                        Some((who, _)) => format!("{who} · READ {}", ago(self.added_at[usize::from(!c.id.starts_with("noaa-"))])),
                        None => osm(&self.cables_at),
                    },
                    lat,
                    lon,
                    links: by
                        .map(|(_, page)| (page.to_string(), "ABOUT THIS DATA ↗".to_string()))
                        .or_else(|| globe_core::infra::osm_page(&format!("w{}", c.id)).map(|u| (u, "ON OPENSTREETMAP ↗".to_string())))
                        .into_iter()
                        .collect(),
                    ..Default::default()
                }
            }),
            "dc" => self.centers.iter().find(|c| c.id == id).map(|c| {
                let mut fields = vec![];
                if !c.operator.is_empty() {
                    fields.push(("OPERATOR".to_string(), up(&c.operator)));
                }
                fields.push(("POSITION".to_string(), format_lat_lon(c.lat, c.lon)));
                Inspect {
                    kind: "DATA CENTER".into(),
                    mood: "neutral".into(),
                    title: center_name(c).unwrap_or("Unnamed data center").into(),
                    fields,
                    note: "Mapped by OpenStreetMap volunteers; the list is not complete.".into(),
                    prov: osm(&self.centers_at),
                    lat: c.lat,
                    lon: c.lon,
                    links: globe_core::infra::osm_page(&c.id).map(|u| (u, "ON OPENSTREETMAP ↗".to_string())).into_iter().collect(),
                    ..Default::default()
                }
            }),
            "dam" => self.dams.dams.iter().find(|d| d.id == id).map(|d| {
                let mut fields = vec![];
                if d.height_ft > 0.0 {
                    fields.push(("HEIGHT".to_string(), crate::fmt::height(d.height_ft * 0.3048, miles)));
                }
                if d.storage_af > 0.0 {
                    fields.push(("STORAGE".into(), storage(d.storage_af, miles)));
                }
                if d.year > 0 {
                    fields.push(("COMPLETED".into(), d.year.to_string()));
                }
                if !d.river.is_empty() {
                    fields.push(("RIVER".into(), up(&d.river)));
                }
                fields.push(("FEDERAL ID".into(), d.id.clone()));
                fields.push(("POSITION".into(), format_lat_lon(d.lat, d.lon)));
                Inspect {
                    kind: "DAM".into(),
                    mood: "neutral".into(),
                    title: d.name.clone(),
                    sub: d.state.clone(),
                    fields,
                    prov: format!("National Inventory of Dams (USACE), via USDOT BTS · READ {}", ago(self.dams.at)),
                    lat: d.lat,
                    lon: d.lon,
                    links: vec![("https://nid.sec.usace.army.mil/".into(), "NATIONAL INVENTORY OF DAMS ↗".into())],
                    ..Default::default()
                }
            }),
            _ => None,
        }
    }
}

/// How much water a dam can hold, from acre-feet.
fn storage(af: f64, miles: bool) -> String {
    if miles {
        return format!("{} ACRE-FT", commas(af));
    }
    let km3 = af * 1233.48 / 1e9;
    if km3 >= 0.1 {
        format!("{km3:.1} KM³")
    } else {
        format!("{} M³", commas(af * 1233.48))
    }
}

fn center_name(c: &DataCenter) -> Option<&str> {
    [c.name.as_str(), c.operator.as_str()].into_iter().find(|s| !s.is_empty())
}

/// Distance from a point to a line between two others.
fn to_segment(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx * dx + dy * dy;
    let t = if n > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / n).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

impl Painter<'_> {
    /// Undersea cables: green for telecom, orange for power, grey when the map doesn't
    /// say; dashed where the mappers call the route a guess.
    pub fn cables(&self, list: &[Cable], mark: Option<&str>) {
        let c = self.ctx;
        let zoom = self.view.zoom;
        let groups = [
            (Carries::Unsaid, "rgba(170,190,205,0.55)"),
            (Carries::Power, "rgba(255,166,77,0.75)"),
            (Carries::Telecom, "rgba(93,255,195,0.75)"),
        ];
        c.set_line_join("round");
        for (carries, col) in groups {
            if carries != Carries::Telecom && zoom < SHORT_CABLE_ZOOM {
                continue;
            }
            for rough in [false, true] {
                let width = if zoom >= SHORT_CABLE_ZOOM { 1.3 } else { 0.9 };
                if rough {
                    c.set_line_dash(&js_sys::Array::of2(&5.0.into(), &4.0.into())).ok();
                }
                c.begin_path();
                for cable in list.iter().filter(|k| k.carries == carries && k.rough == rough) {
                    self.trace(cable);
                }
                if theme::atlas() {
                    // The light look's sea is a deep blue: a white edge keeps the dark lines readable there.
                    c.set_stroke_style_str("rgba(255,255,255,0.6)");
                    c.set_line_width(width + 2.0);
                    c.stroke();
                }
                c.set_stroke_style_str(&theme::deepen(col, 3.0));
                c.set_line_width(width);
                c.stroke();
                c.set_line_dash(&js_sys::Array::new()).ok();
            }
        }
        if let Some(cable) = mark.and_then(|id| list.iter().find(|k| k.id == id)) {
            c.set_stroke_style_str(theme::pick("#ffffff", theme::INK));
            c.set_line_width(2.4);
            c.begin_path();
            self.trace(cable);
            c.stroke();
        }
        if zoom < CABLE_NAME_ZOOM {
            return;
        }
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        let mut named = HashSet::new();
        for cable in list.iter().filter(|k| !k.name.is_empty()) {
            if named.contains(&cable.name) {
                continue;
            }
            // By the middle of what shows of it.
            let seen: Vec<(f64, f64)> = cable
                .path
                .iter()
                .filter_map(|p| {
                    let (x, y, z) = self.view.project(*p);
                    on_screen(self, x, y, z).then_some((x, y))
                })
                .collect();
            let Some(&(x, y)) = seen.get(seen.len() / 2) else { continue };
            // Too short here to carry its name.
            let (a, b) = (seen[0], seen[seen.len() - 1]);
            if (a.0 - b.0).hypot(a.1 - b.1) < 40.0 {
                continue;
            }
            if self.name_beside(&cable.name, x, y) {
                named.insert(&cable.name);
            }
        }
    }

    /// Adds a cable to the path, lifting the pen where it is round the back.
    fn trace(&self, cable: &Cable) {
        let mut pen = false;
        for p in &cable.path {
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

    /// Writes a name right of a spot unless another name or tag is there.
    fn name_beside(&self, name: &str, x: f64, y: f64) -> bool {
        let c = self.ctx;
        let w = c.measure_text(name).map(|m| m.width()).unwrap_or_else(|_| poi_name_w(name));
        let r = poi_name_box(x, y, w);
        if self.names.borrow().iter().chain(self.tags.borrow().iter()).any(|&t| overlaps(t, r)) {
            return false;
        }
        self.names.borrow_mut().push(r);
        c.set_fill_style_str(theme::pick("rgba(220,240,248,0.85)", theme::INK_2));
        self.halo(name, x + 7.0, y);
        c.fill_text(name, x + 7.0, y).ok();
        true
    }

    /// Data centers: small violet squares, named up close.
    pub fn data_centers(&self, list: &[DataCenter], mark: Option<&str>) {
        let c = self.ctx;
        let zoom = self.view.zoom;
        let s = if zoom >= 20.0 {
            3.2
        } else if zoom >= 4.0 {
            2.0
        } else {
            1.2
        };
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        for d in list {
            let (x, y, z) = self.view.project(d.v);
            if !on_screen(self, x, y, z) {
                continue;
            }
            c.set_fill_style_str(&theme::deepen("#c89bff", 3.0));
            c.fill_rect(x - s, y - s, s * 2.0, s * 2.0);
            let marked = mark == Some(d.id.as_str());
            if marked {
                self.ring_mark(x, y);
            }
            if zoom >= CENTER_NAME_ZOOM || marked {
                if let Some(n) = center_name(d) {
                    self.name_beside(n, x, y);
                }
            }
        }
    }

    /// Dams: blue triangles, taller dams bigger, named up close (tallest first).
    pub fn dams(&self, list: &DamList, mark: Option<&str>) {
        let c = self.ctx;
        let zoom = self.view.zoom;
        let k = if zoom >= 8.0 {
            1.0
        } else if zoom >= 3.0 {
            0.7
        } else {
            0.45
        };
        c.set_font(&format!("600 9px {MONO}"));
        c.set_text_align("left");
        c.set_text_baseline("middle");
        for d in &list.dams {
            let (x, y, z) = self.view.project(to_vec(d.lat, d.lon));
            if !on_screen(self, x, y, z) {
                continue;
            }
            let s = k * (3.5 + (d.height_ft / 200.0).min(3.5));
            c.set_fill_style_str(&theme::deepen("#6fb7ff", 3.0));
            c.begin_path();
            c.move_to(x, y - s);
            c.line_to(x + s, y + s * 0.8);
            c.line_to(x - s, y + s * 0.8);
            c.close_path();
            c.fill();
            let marked = mark == Some(d.id.as_str());
            if marked {
                self.ring_mark(x, y);
            }
            if zoom >= DAM_NAME_ZOOM || marked {
                self.name_beside(&d.name, x + 2.0, y);
            }
        }
    }

    fn ring_mark(&self, x: f64, y: f64) {
        let c = self.ctx;
        c.set_stroke_style_str(theme::pick("#ffffff", theme::INK));
        c.set_line_width(1.5);
        c.begin_path();
        c.arc(x, y, 10.0, 0.0, std::f64::consts::TAU).ok();
        c.stroke();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::infra::Dam;

    fn full() -> Infra {
        let mut i = Infra::default();
        i.take("cables", Some("# as of 2026-12-24\nt~|7|Test Cable|BT|50.0,-30.0 50.0,-20.0\np|8|||50.0,-30.0 40.0,-30.0\n"), 0.0);
        i.take("datacenters", Some("# as of 2026-12-24\nn5|AM7|Equinix|52.0|4.0\n"), 0.0);
        let hoover = Dam {
            id: "NV10122".into(),
            name: "Hoover Dam".into(),
            river: "Colorado River".into(),
            state: "Nevada".into(),
            lat: 36.0163,
            lon: -114.7374,
            height_ft: 730.0,
            storage_af: 30_237_000.0,
            year: 1935,
        };
        let list = DamList { at: 1.0, dams: vec![hoover] };
        i.take("dams", Some(&serde_json::to_string(&list).unwrap()), 0.0);
        i
    }

    #[test]
    fn lists_are_read_once_and_only_when_wanted() {
        let mut i = Infra::default();
        assert!(i.wanted(|_| false, 1.0).is_empty(), "nothing is asked for while the layers are off");
        assert_eq!(i.wanted(|k| k == "dams", 1.0), vec!["dams"]);
        assert!(i.wanted(|k| k == "dams", 2.0).is_empty(), "already on its way");
        // The server has no list yet: ask again, but not at once.
        i.take("dams", Some("{\"at\":0,\"dams\":[]}"), 1000.0);
        assert!(i.wanted(|k| k == "dams", 1001.0).is_empty());
        assert_eq!(i.wanted(|k| k == "dams", 1000.0 + RETRY_MS), vec!["dams"]);
        assert_eq!(i.count("dams"), None);
        assert_eq!(full().count("cables"), Some(2));
    }

    #[test]
    fn a_click_finds_the_dot_or_the_line() {
        let i = full();
        let v = View::new(50.0, -25.0, 4.0);
        // Halfway along the first cable, on the line the globe draws.
        let (x, y, _) = v.project(i.cables[0].path[i.cables[0].path.len() / 2]);
        assert_eq!(i.at(&v, |_| true, x, y + 2.0).unwrap().0, "cable:7");
        assert!(i.at(&v, |k| k != "cables", x, y).is_none(), "a layer that is off can't be clicked");
        assert!(i.at(&v, |_| true, x, y + 40.0).is_none());
        assert!(i.at(&View::new(50.0, -25.0, 1.0), |_| true, x, y).is_none());
        let v = View::new(36.0, -114.7, 20.0);
        let (x, y, _) = v.project(to_vec(36.0163, -114.7374));
        assert_eq!(i.at(&v, |_| true, x + 3.0, y).unwrap().0, "dam:NV10122");
        assert_eq!(to_segment((0.0, 0.0), (10.0, 0.0), (13.0, 4.0)), 5.0);
        assert_eq!(to_segment((2.0, 2.0), (2.0, 2.0), (2.0, 5.0)), 3.0);
    }

    #[test]
    fn added_cables_come_after_the_copy_and_name_their_source() {
        let mut i = full();
        assert!(!Infra::default().wants_more(1.0), "not before the copy is here");
        assert!(i.wants_more(1.0) && !i.wants_more(1.0), "asked once");
        assert!(!i.ready("cable:noaa-c1") && i.ready("cable:7") && i.ready("dam:NV10122"));
        // NOAA has answered, EMODnet has not.
        i.take_more(Some(r#"{"at_us":5.0,"waiting":true,"rows":["t|noaa-c1|TGN G5 Cable||30.0,-150.0 30.0,-140.0"]}"#), 100.0);
        assert_eq!(i.count("cables"), Some(3));
        assert!(i.ready("cable:noaa-c1") && !i.ready("cable:sig-4"));
        assert!(!i.wants_more(101.0) && i.wants_more(100.0 + RETRY_MS));
        i.take_more(
            Some(r#"{"at_us":5.0,"at_eu":6.0,"rows":["t|noaa-c1|TGN G5 Cable||30.0,-150.0 30.0,-140.0","t|sig-4|LION S1||40.0,5.0 41.0,5.0","t|who-1|||1.0,1.0 2.0,2.0"]}"#),
            200.0,
        );
        assert_eq!(i.count("cables"), Some(4), "nothing twice, and nothing without a known publisher");
        assert!(!i.wants_more(f64::MAX) && i.ready("cable:sig-9"), "settled");
        let card = |k: &str| i.card(k, true, |at| format!("AT {at}")).unwrap();
        let c = card("cable:noaa-c1");
        assert!(
            c.prov.contains("NOAA") && c.prov.contains("ODbL") && c.prov.ends_with("READ AT 5") && c.note.contains("Not for navigation"),
            "{}",
            c.prov
        );
        let c = card("cable:sig-4");
        assert!(c.prov.contains("CC BY 4.0") && c.prov.ends_with("READ AT 6") && c.links[0].0.starts_with("https://emodnet.ec.europa.eu/"));
        assert!(card("cable:7").prov.contains("OpenStreetMap"));
    }

    #[test]
    fn cards_say_where_it_came_from() {
        let i = full();
        let card = |k: &str| i.card(k, true, |_| "2 DAYS AGO".into()).unwrap();
        let has = |c: &Inspect, k: &str, v: &str| c.fields.iter().any(|f| f.0 == k && f.1 == v);
        let c = card("cable:7");
        assert!(has(&c, "ROUTE", "APPROXIMATE") && has(&c, "CARRIES", "TELECOM"));
        assert!(c.prov.contains("OpenStreetMap contributors (ODbL)") && c.prov.contains("2026-12-24"));
        assert_eq!(c.links[0].0, "https://www.openstreetmap.org/way/7");
        assert!(card("cable:8").title.contains("Unnamed"));
        assert_eq!(card("dc:n5").links[0].0, "https://www.openstreetmap.org/node/5");
        let d = card("dam:NV10122");
        assert!(has(&d, "HEIGHT", "730 FT") && has(&d, "STORAGE", "30,237,000 ACRE-FT") && has(&d, "COMPLETED", "1935"));
        assert_eq!(storage(30_237_000.0, false), "37.3 KM³");
        assert!(i.card("dam:none", true, |_| String::new()).is_none() && i.card("bike:x", true, |_| String::new()).is_none());
        assert_eq!((layer_of("dc:n5"), layer_of("bike:x")), (Some("datacenters"), None));
    }
}
