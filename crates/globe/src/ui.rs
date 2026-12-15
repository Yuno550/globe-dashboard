//! The HUD panels, built as plain page elements (text only, never HTML
//! strings) and styled by styles.css.

use crate::fmt;
use globe_core::model::{Event, SideItem, SourceStatus};
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;
use web_sys::{Document, HtmlElement, HtmlInputElement};

pub fn doc() -> Document {
    web_sys::window().and_then(|w| w.document()).expect("document")
}

pub fn el(tag: &str, class: &str, text: &str) -> HtmlElement {
    let e: HtmlElement = doc().create_element(tag).expect("element").dyn_into().expect("html element");
    if !class.is_empty() {
        e.set_class_name(class);
    }
    if !text.is_empty() {
        e.set_text_content(Some(text));
    }
    e
}

pub fn add(parent: &HtmlElement, child: &HtmlElement) {
    parent.append_child(child).ok();
}

pub fn clear(e: &HtmlElement) {
    while let Some(c) = e.first_child() {
        e.remove_child(&c).ok();
    }
}

pub fn set_class(e: &HtmlElement, class: &str, on: bool) {
    e.class_list().toggle_with_force(class, on).ok();
}

/// A link that opens in a new tab and tells the other site nothing.
pub fn link(href: &str, text: &str) -> HtmlElement {
    let a = el("a", "ext", text);
    if href.starts_with("https://") {
        a.set_attribute("href", href).ok();
        a.set_attribute("target", "_blank").ok();
        a.set_attribute("rel", "noopener noreferrer").ok();
    }
    a
}

pub const LAYERS: &[(&str, &str, &str)] = &[
    ("news", "Headlines", "bad"),
    ("quake", "Earthquakes", "bad"),
    ("hazard", "Fires & volcanoes", "bad"),
    ("storm", "Hurricanes", "bad"),
    ("weather", "Weather", "weather"),
    ("alert", "Home alerts", "weather"),
    ("sats", "Satellites", "neutral"),
    ("planes", "Planes", "plane"),
    ("boxes", "Detection boxes", "neutral"),
    ("borders", "Borders", "neutral"),
    ("labels", "Place names", "neutral"),
    ("grid", "Lat / lon grid", "neutral"),
];

pub const MODES: &[&str] = &["NORMAL", "NVG", "THERMAL", "CRT", "TACTICAL"];

/// What an Inspect card shows for a plane or satellite. Every value is plain text.
#[derive(Default)]
pub struct Inspect {
    pub kind: String,
    pub mood: String,
    pub title: String,
    pub sub: String,
    pub fields: Vec<(String, String)>,
    pub note: String,
    pub prov: String,
    pub sample: bool,
    pub raw: String,
    pub track: String,
    pub tracking: bool,
    pub lat: f64,
    pub lon: f64,
}

/// One row of the Nearby list: the attribute that opens it, its text, how far.
pub struct NearRow {
    pub attr: &'static str,
    pub id: String,
    pub mood: String,
    pub title: String,
    pub sub: String,
    pub km: f64,
}

pub const NEAR_KM: &[f64] = &[100.0, 250.0, 500.0, 1000.0];

pub struct Ui {
    pub root: HtmlElement,
    pub track_chip: HtmlElement,
    pub mode_chip: HtmlElement,
    pub live_chip: HtmlElement,
    pub since_chip: HtmlElement,
    #[allow(dead_code)]
    pub credit_btn: HtmlElement,
    pub search: HtmlInputElement,
    pub results: HtmlElement,
    pub clock: HtmlElement,
    pub coords: HtmlElement,
    pub buttons: Vec<(String, HtmlElement)>,
    pub layer_rows: Vec<(String, HtmlElement, HtmlElement)>,
    pub mode_btns: Vec<HtmlElement>,
    pub tele: BTreeMap<&'static str, HtmlElement>,
    pub spark: web_sys::HtmlCanvasElement,
    pub sources: HtmlElement,
    pub cyber: HtmlElement,
    pub home_list: HtmlElement,
    pub status: HtmlElement,
    pub toasts: HtmlElement,
    pub card: HtmlElement,
    pub credits: HtmlElement,
    pub drawer: HtmlElement,
    pub health: HtmlElement,
}

impl Ui {
    pub fn build(root: &HtmlElement) -> Ui {
        // Top left: name, sensor mode, live or sample.
        let tl = el("div", "hud tl", "");
        let brand = el("div", "brand", "");
        add(&brand, &el("span", "logo", "◉"));
        add(&brand, &el("span", "name", "GLOBE"));
        add(&brand, &el("span", "name dim", "//DASH"));
        add(&tl, &brand);
        let chips = el("div", "chips", "");
        let mode_chip = el("span", "chip", "NORMAL");
        let live_chip = el("span", "chip live", "CONNECTING");
        let since_chip = el("button", "chip since hidden", "");
        let track_chip = el("button", "chip track hidden", "");
        track_chip.set_attribute("data-key", "follow").ok();
        add(&chips, &mode_chip);
        add(&chips, &live_chip);
        add(&chips, &track_chip);
        add(&chips, &since_chip);
        add(&tl, &chips);
        let credit_btn = el("button", "inspired", "INSPIRED BY GOD'S EYE VIEW · CREDITS");
        add(&tl, &credit_btn);
        add(root, &tl);

        // Top centre: search.
        let tc = el("div", "hud tc", "");
        let search: HtmlInputElement = doc().create_element("input").unwrap().dyn_into().unwrap();
        search.set_class_name("search");
        search.set_placeholder("SEARCH PLACE OR LAT, LON   ( / )");
        search.set_attribute("aria-label", "Search a place or coordinates").ok();
        search.set_attribute("autocomplete", "off").ok();
        search.set_attribute("spellcheck", "false").ok();
        add(&tc, search.unchecked_ref());
        let results = el("div", "results", "");
        add(&tc, &results);
        add(root, &tc);

        // Top right: clock, coordinates, buttons.
        let tr = el("div", "hud tr", "");
        let clock = el("div", "clock", "--:--:--");
        add(&tr, &clock);
        let coords = el("div", "coords", "");
        add(&tr, &coords);
        let row = el("div", "btnrow", "");
        let mut buttons = Vec::new();
        for (key, text) in [
            ("reset", "RESET"),
            ("share", "SHARE"),
            ("north", "N-UP"),
            ("tilt", "TILT"),
            ("near", "NEARBY"),
            ("quiet", "QUIET"),
            ("spin", "SPIN"),
            ("mute", "MUTED"),
            ("health", "HEALTH"),
        ] {
            let b = el("button", "btn", text);
            b.set_attribute("data-key", key).ok();
            add(&row, &b);
            buttons.push((key.to_string(), b));
        }
        add(&tr, &row);
        add(root, &tr);

        // Left: layers and sensor looks.
        let left = el("div", "panel left", "");
        add(&left, &el("div", "ptitle", "LAYERS"));
        let mut layer_rows = Vec::new();
        for (key, name, mood) in LAYERS {
            let r = el("button", "lrow on", "");
            r.set_attribute("data-key", key).ok();
            add(&r, &el("span", &format!("dot {mood}"), ""));
            add(&r, &el("span", "lname", &name.to_uppercase()));
            let count = el("span", "lcount", "");
            add(&r, &count);
            add(&r, &el("span", "sw", ""));
            add(&left, &r);
            layer_rows.push((key.to_string(), r, count));
        }
        add(&left, &el("div", "ptitle", "SENSOR"));
        let modes = el("div", "modes", "");
        let mut mode_btns = Vec::new();
        for (i, m) in MODES.iter().enumerate() {
            let b = el("button", if i == 0 { "mbtn on" } else { "mbtn" }, m);
            b.set_attribute("data-mode", &i.to_string()).ok();
            add(&modes, &b);
            mode_btns.push(b);
        }
        add(&left, &modes);
        add(root, &left);

        // Right: telemetry, sources, cyber and home.
        let right = el("div", "panel right", "");
        add(&right, &el("div", "ptitle", "TELEMETRY"));
        let mut tele = BTreeMap::new();
        let grid = el("div", "tgrid", "");
        for k in ["VIEW", "ALT", "ZOOM", "HDG", "TILT", "PINS", "BAD", "GOOD", "SATS", "PLANES"] {
            let cell = el("div", "tcell", "");
            add(&cell, &el("span", "tk", k));
            let v = el("span", "tv", "--");
            add(&cell, &v);
            add(&grid, &cell);
            tele.insert(k, v);
        }
        add(&right, &grid);
        add(&right, &el("div", "ptitle small", "EVENTS · LAST 24 H"));
        let spark: web_sys::HtmlCanvasElement = doc().create_element("canvas").unwrap().dyn_into().unwrap();
        spark.set_class_name("spark");
        add(&right, spark.unchecked_ref());
        let st = el("div", "ptitle", "SOURCES ");
        let hb = el("button", "plink", "FEED HEALTH ›");
        hb.set_attribute("data-key", "health").ok();
        add(&st, &hb);
        add(&right, &st);
        let sources = el("div", "sources", "");
        add(&right, &sources);
        add(&right, &el("div", "ptitle", "HOME ALERTS"));
        let home_list = el("div", "side", "");
        add(&right, &home_list);
        add(&right, &el("div", "ptitle", "CYBER"));
        let cyber = el("div", "side cyber", "");
        add(&right, &cyber);
        let foot = el("div", "cfoot", "");
        add(&foot, &el("span", "", "Breaches from "));
        add(&foot, &link("https://haveibeenpwned.com/", "Have I Been Pwned"));
        add(&foot, &el("span", "", " (CC BY 4.0). "));
        add(&foot, &el("span", "", NVD_NOTICE));
        add(&right, &foot);
        add(root, &right);

        let status = el("div", "status", "");
        add(root, &status);
        let toasts = el("div", "toasts", "");
        add(root, &toasts);
        let card = el("div", "card hidden", "");
        add(root, &card);
        let credits = el("div", "modal hidden", "");
        add(root, &credits);
        let drawer = el("div", "drawer hidden", "");
        add(root, &drawer);
        let health = el("div", "modal health hidden", "");
        add(root, &health);

        Ui {
            root: root.clone(),
            track_chip,
            mode_chip,
            live_chip,
            since_chip,
            credit_btn,
            search,
            results,
            clock,
            coords,
            buttons,
            layer_rows,
            mode_btns,
            tele,
            spark,
            sources,
            cyber,
            home_list,
            status,
            toasts,
            card,
            credits,
            drawer,
            health,
        }
    }

    pub fn button(&self, key: &str) -> Option<&HtmlElement> {
        self.buttons.iter().find(|(k, _)| k == key).map(|(_, b)| b)
    }

    pub fn set_tele(&self, k: &str, v: &str) {
        if let Some(e) = self.tele.get(k) {
            e.set_text_content(Some(v));
        }
    }

    pub fn set_sources(&self, sources: &BTreeMap<String, SourceStatus>, now: f64) {
        clear(&self.sources);
        for s in sources.values() {
            let row = el("div", "srow", "");
            add(&row, &el("span", &format!("sdot {}", s.status), ""));
            add(&row, &el("span", "sname", &s.label));
            let when = match s.status.as_str() {
                "ok" => fmt::ago(now, s.updated_at),
                "stale" => format!("STALE · {}", fmt::ago(now, s.updated_at)),
                "error" => "DOWN".into(),
                "off" => "OFF".into(),
                _ => "LOADING".into(),
            };
            let w = el("span", "swhen", &when.to_uppercase());
            if !s.note.is_empty() {
                w.set_title(&s.note);
            }
            add(&row, &w);
            add(&self.sources, &row);
        }
    }

    pub fn set_side(&self, items: &[SideItem], now: f64) {
        let (cy, home): (Vec<&SideItem>, Vec<&SideItem>) = items.iter().partition(|s| CYBER_KINDS.contains(&s.kind.as_str()));
        fill_side(&self.cyber, &cy, 10, now);
        fill_side(&self.home_list, &home, 5, now);
    }

    fn badge_line(&self, parent: &HtmlElement, e: &Event, now: f64) {
        let p = el("div", "prov", "");
        if e.sample {
            add(&p, &el("span", "badge", "SAMPLE"));
        }
        if e.stale {
            add(&p, &el("span", "badge stale", "STALE"));
        }
        add(&p, &el("span", "", &fmt::provenance(&e.source, e.fetched_at, false, now)));
        add(parent, &p);
    }

    /// A small alert card. Returns it so the caller can wire clicks.
    pub fn toast(&self, e: &Event, now: f64) -> HtmlElement {
        let t = el("button", &format!("toast {}", e.mood), "");
        t.set_attribute("data-id", &e.id).ok();
        add(&t, &el("div", "tkind", &format!("{} · {}", e.kind.to_uppercase(), fmt::level_word(e.level))));
        add(&t, &el("div", "ttitle", &e.title));
        if !e.place.is_empty() {
            add(&t, &el("div", "tplace", &e.place));
        }
        self.badge_line(&t, e, now);
        self.toasts.append_child(&t).ok();
        t
    }

    pub fn more_toast(&self, n: usize) -> HtmlElement {
        let t = el("button", "toast more", &format!("+{n} MORE NEW · OPEN DRAWER"));
        t.set_attribute("data-id", "__more").ok();
        self.toasts.append_child(&t).ok();
        t
    }

    pub fn note_toast(&self, text: &str) -> HtmlElement {
        let t = el("div", "toast note", text);
        self.toasts.append_child(&t).ok();
        t
    }

    /// The detail card for one pin.
    pub fn show_event(&self, e: &Event, now: f64, tracking: bool) {
        clear(&self.card);
        set_class(&self.card, "hidden", false);
        let head = el("div", "chead", "");
        add(&head, &el("span", &format!("cdot {}", e.mood), ""));
        add(&head, &el("span", "ckind", &format!("{} · {}", e.kind.to_uppercase(), fmt::level_word(e.level))));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close").ok();
        close.set_attribute("aria-label", "Close").ok();
        add(&head, &close);
        add(&self.card, &head);
        add(&self.card, &el("div", "ctitle", &e.title));
        if !e.place.is_empty() {
            add(&self.card, &el("div", "cplace", &format!("{} · {}", e.place, globe_core::geo::format_lat_lon(e.lat, e.lon))));
        }
        if let Some(v) = e.value {
            add(&self.card, &el("div", "cvalue", &format!("{v} {}", e.unit)));
        }
        if !e.why.is_empty() {
            add(&self.card, &el("div", "cwhy", &e.why));
        }
        if !e.detail.is_empty() {
            add(&self.card, &el("div", "cdetail", &e.detail));
        }
        word_chips(&self.card, &e.words);
        add(&self.card, &el("div", "ctime", &format!("REPORTED {}", fmt::ago(now, e.t).to_uppercase())));
        self.badge_line(&self.card, e, now);
        let acts = el("div", "cacts", "");
        if e.link.starts_with("https://") {
            add(&acts, &link(&e.link, "OPEN SOURCE ↗"));
        }
        let raw = el("button", "btn small", "RAW PAYLOAD");
        raw.set_attribute("data-raw", &e.id).ok();
        add(&acts, &raw);
        add(&self.card, &acts);
        self.track_buttons(&format!("event:{}", e.id), tracking, e.lat, e.lon, &e.title);
    }

    fn track_buttons(&self, key: &str, tracking: bool, lat: f64, lon: f64, label: &str) {
        let row = el("div", "cacts", "");
        let t = el("button", if tracking { "btn small on" } else { "btn small" }, if tracking { "TRACKING ✓" } else { "TRACK" });
        t.set_attribute("data-track", key).ok();
        add(&row, &t);
        let n = el("button", "btn small", "NEARBY");
        n.set_attribute("data-near", &format!("{lat:.4},{lon:.4}")).ok();
        n.set_attribute("data-near-label", label).ok();
        add(&row, &n);
        add(&self.card, &row);
    }

    /// The Inspect card for a plane or satellite: a grid of facts, then Track, Nearby and Raw.
    pub fn show_inspect(&self, i: &Inspect) {
        clear(&self.card);
        set_class(&self.card, "hidden", false);
        let head = el("div", "chead", "");
        add(&head, &el("span", &format!("cdot {}", i.mood), ""));
        add(&head, &el("span", "ckind", &i.kind));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close").ok();
        close.set_attribute("aria-label", "Close").ok();
        add(&head, &close);
        add(&self.card, &head);
        add(&self.card, &el("div", "ctitle", &i.title));
        if !i.sub.is_empty() {
            add(&self.card, &el("div", "cplace", &i.sub));
        }
        let grid = el("div", "fgrid", "");
        for (k, v) in &i.fields {
            let cell = el("div", "fcell", "");
            add(&cell, &el("span", "fk", k));
            add(&cell, &el("span", "fv", v));
            add(&grid, &cell);
        }
        add(&self.card, &grid);
        if !i.note.is_empty() {
            add(&self.card, &el("div", "cwhy", &i.note));
        }
        let p = el("div", "prov", "");
        if i.sample {
            add(&p, &el("span", "badge", "SAMPLE"));
        }
        add(&p, &el("span", "", &i.prov));
        add(&self.card, &p);
        let acts = el("div", "cacts", "");
        let raw = el("button", "btn small", "RAW PAYLOAD");
        raw.set_attribute("data-raw", &i.raw).ok();
        add(&acts, &raw);
        add(&self.card, &acts);
        self.track_buttons(&i.track, i.tracking, i.lat, i.lon, &i.title);
    }

    /// The Nearby drawer: everything within the circle, closest first.
    pub fn show_nearby(&self, label: &str, km: f64, rows: &[NearRow], units_mi: bool) {
        clear(&self.drawer);
        set_class(&self.drawer, "hidden", false);
        let head = el("div", "chead", "");
        add(&head, &el("span", "ckind", &format!("NEARBY · {}", label.to_uppercase())));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close-drawer").ok();
        close.set_attribute("aria-label", "Close").ok();
        add(&head, &close);
        add(&self.drawer, &head);
        let pick = el("div", "kmrow", "");
        for k in NEAR_KM {
            let b = el("button", if (*k - km).abs() < 0.5 { "btn small on" } else { "btn small" }, &fmt::dist(*k, units_mi));
            b.set_attribute("data-near-km", &k.to_string()).ok();
            add(&pick, &b);
        }
        add(&self.drawer, &pick);
        let planes = rows.iter().filter(|r| r.attr == "data-plane").count();
        let sats = rows.iter().filter(|r| r.attr == "data-sat").count();
        add(&self.drawer, &el("div", "prov", &format!("{} ITEMS · {planes} PLANES · {sats} SATELLITES", rows.len())));
        if rows.is_empty() {
            add(&self.drawer, &el("div", "empty", "NOTHING INSIDE THIS CIRCLE RIGHT NOW"));
        }
        for r in rows.iter().take(80) {
            let b = el("button", &format!("crow {}", r.mood), "");
            b.set_attribute(r.attr, &r.id).ok();
            let top = el("div", "ttitle", "");
            add(&top, &el("span", "dist", &fmt::dist(r.km, units_mi)));
            add(&top, &el("span", "", &r.title));
            add(&b, &top);
            add(&b, &el("div", "prov", &r.sub));
            add(&self.drawer, &b);
        }
    }

    /// Shows what the source sent, as plain text, under the card or the health panel.
    pub fn show_raw(&self, text: &str) {
        let host = if self.card.class_list().contains("hidden") { &self.health } else { &self.card };
        if let Ok(Some(old)) = host.query_selector("pre.raw") {
            old.remove();
        }
        let pre = el("pre", "raw", "");
        pre.set_text_content(Some(text));
        let target =
            host.query_selector(".mbox").ok().flatten().and_then(|b| b.dyn_into::<HtmlElement>().ok()).unwrap_or_else(|| host.clone());
        add(&target, &pre);
    }

    /// The More drawer: new items since you last looked, or alerts that were folded.
    pub fn show_list(&self, title: &str, items: &[&Event], now: f64) {
        clear(&self.drawer);
        set_class(&self.drawer, "hidden", false);
        let head = el("div", "chead", "");
        add(&head, &el("span", "ckind", title));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close-drawer").ok();
        add(&head, &close);
        add(&self.drawer, &head);
        if items.is_empty() {
            add(&self.drawer, &el("div", "empty", "NOTHING NEW"));
        }
        for e in items.iter().take(60) {
            let r = el("button", &format!("crow {}", e.mood), "");
            r.set_attribute("data-id", &e.id).ok();
            add(&r, &el("div", "ttitle", &e.title));
            add(&r, &el("div", "prov", &format!("{} · {}", e.place, fmt::provenance(&e.source, e.fetched_at, e.sample, now))));
            add(&self.drawer, &r);
        }
    }

    pub fn hide_card(&self) {
        set_class(&self.card, "hidden", true);
    }

    pub fn show_results(&self, hits: &[crate::search::Hit]) {
        clear(&self.results);
        for (i, h) in hits.iter().enumerate() {
            let b = el("button", "res", "");
            b.set_attribute("data-i", &i.to_string()).ok();
            add(&b, &el("span", "rname", &h.name));
            add(&b, &el("span", "rsub", &h.sub));
            add(&self.results, &b);
        }
    }

    pub fn build_credits(&self) {
        clear(&self.credits);
        let boxe = el("div", "mbox", "");
        let head = el("div", "chead", "");
        add(&head, &el("span", "ckind", "CREDITS AND LICENSES"));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close-credits").ok();
        add(&head, &close);
        add(&boxe, &head);
        add(
            &boxe,
            &el(
                "p",
                "",
                "Inspired by God's Eye View by Bilawal Sidhu (MIT License, Copyright 2026 Bilawal Sidhu). This app is its own code with its own name; God's Eye View is not affiliated with it.",
            ),
        );
        add(&boxe, &link("https://github.com/bilawalsidhu/gods-eye-view", "God's Eye View on GitHub ↗"));
        let rows: &[(&str, &str, &str)] = &[
            ("Earth pictures", "NASA GIBS (Blue Marble, Black Marble). We acknowledge the use of imagery provided by services from NASA's Global Imagery Browse Services (GIBS). Backup: NASA Visible Earth.", "https://www.earthdata.nasa.gov/gibs"),
            ("Borders, places", "Natural Earth (public domain)", "https://www.naturalearthdata.com/about/terms-of-use/"),
            ("Earthquakes", "USGS (US public domain)", "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits"),
            ("Fires, storms, volcanoes", "NASA EONET (public domain)", "https://www.earthdata.nasa.gov/learn/use-data/data-use-policy"),
            ("Hurricanes", "NOAA NHC (US public domain)", "https://www.weather.gov/disclaimer"),
            ("Home weather alerts", "NOAA NWS (US public domain)", "https://www.weather.gov/disclaimer"),
            ("World weather", "Open-Meteo (CC BY 4.0; free API for non-commercial use)", "https://open-meteo.com/en/license"),
            ("Satellites", "CelesTrak (orbit data; fetched once per update as its policy asks)", "https://celestrak.org/usage-policy.php"),
            ("Planes", "adsb.lol (ODbL 1.0)", "https://opendatacommons.org/licenses/odbl/1-0/"),
            ("Planes (opt-in, off)", "OpenSky Network (non-commercial only; off unless you turn it on)", "https://opensky-network.org/about/terms-of-use"),
            ("Exploited bugs", "CISA KEV (US public domain; mirror on GitHub is CC0)", "https://www.cisa.gov/known-exploited-vulnerabilities-catalog"),
            ("Attack chance", "EPSS by FIRST (free to use with credit)", "https://www.first.org/epss/"),
            ("Bug scores", NVD_NOTICE, "https://nvd.nist.gov/developers/terms-of-use"),
            ("Breaches", "Have I Been Pwned (CC BY 4.0)", "https://haveibeenpwned.com/"),
            ("Security news, headlines", "Each publisher's own RSS feed; every item links to its article", ""),
            ("Fonts", "Your system's monospace font", ""),
        ];
        let t = el("div", "ctable", "");
        for (a, b, url) in rows {
            let r = el("div", "crow2", "");
            add(&r, &el("span", "ck", a));
            let v = el("span", "cv", b);
            if !url.is_empty() {
                add(&v, &el("span", "", " "));
                add(&v, &link(url, "license ↗"));
            }
            add(&r, &v);
            add(&t, &r);
        }
        add(&boxe, &t);
        add(&boxe, &el("p", "dim", "Each person's copy fetches its own data straight from these sources. Nothing is resold or passed on."));
        add(&self.credits, &boxe);
    }

    /// Feed Health: every source, how it's doing, and where its data comes from.
    pub fn show_health(&self, sources: &BTreeMap<String, SourceStatus>, now: f64) {
        clear(&self.health);
        set_class(&self.health, "hidden", false);
        let boxe = el("div", "mbox wide", "");
        let head = el("div", "chead", "");
        add(&head, &el("span", "ckind", "FEED HEALTH"));
        let refresh = el("button", "btn small", "REFRESH NOW");
        refresh.set_attribute("data-key", "refresh").ok();
        add(&head, &refresh);
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close-health").ok();
        add(&head, &close);
        add(&boxe, &head);
        add(&boxe, &el("p", "dim", "Refresh skips feeds that ask to be fetched rarely (satellites, CISA KEV, EPSS, NVD)."));
        let mut groups: BTreeMap<&str, Vec<(&String, &SourceStatus)>> = BTreeMap::new();
        for (k, s) in sources {
            groups.entry(if s.group.is_empty() { "other" } else { s.group.as_str() }).or_default().push((k, s));
        }
        for (g, rows) in groups {
            add(&boxe, &el("div", "ptitle", &g.to_uppercase()));
            for (_, s) in rows {
                let r = el("div", "hrow", "");
                let top = el("div", "htop", "");
                add(&top, &el("span", &format!("sdot {}", s.status), ""));
                add(&top, &el("span", "sname", &s.label));
                add(&top, &el("span", "hstate", &state_word(s)));
                add(&r, &top);
                let facts = el("div", "hfacts", "");
                let mut bits = vec![];
                if s.updated_at > 0.0 {
                    bits.push(format!("updated {}", fmt::ago(now, s.updated_at)));
                }
                if s.latency_ms > 0.0 {
                    bits.push(format!("{:.0} ms", s.latency_ms));
                }
                if let Some(h) = host(&s.url) {
                    bits.push(format!("from {h}"));
                }
                if s.fails > 0 {
                    bits.push(format!("{} failed in a row", s.fails));
                }
                if !s.breaker.is_empty() && s.breaker != "closed" {
                    bits.push(format!("breaker {}", s.breaker));
                }
                if s.next_at > now {
                    bits.push(format!("next try in {}", fmt::until(now, s.next_at)));
                }
                if s.ttl_s > 0.0 {
                    bits.push(format!("checks every {}", fmt::span(s.ttl_s)));
                }
                if s.cached {
                    bits.push("loaded from disk".into());
                }
                if !s.backup.is_empty() {
                    bits.push(format!("backup {}", host(&s.backup).unwrap_or_default()));
                }
                add(&facts, &el("span", "", &bits.join(" · ")));
                if s.license_url.starts_with("https://") {
                    add(&facts, &el("span", "", " · "));
                    add(&facts, &link(&s.license_url, &if s.license.is_empty() { "license".into() } else { s.license.clone() }));
                } else if !s.license.is_empty() {
                    add(&facts, &el("span", "", &format!(" · {}", s.license)));
                }
                add(&r, &facts);
                if !s.note.is_empty() {
                    add(&r, &el("div", "hnote", &s.note));
                }
                add(&boxe, &r);
            }
        }
        add(&self.health, &boxe);
    }
}

pub const CYBER_KINDS: &[&str] = &["cyber", "breach", "secnews"];
pub const NVD_NOTICE: &str = "This product uses the NVD API but is not endorsed or certified by the NVD.";

fn state_word(s: &SourceStatus) -> String {
    let w = match s.status.as_str() {
        "ok" => "OK",
        "stale" => "STALE",
        "error" => "DOWN",
        "off" => {
            if s.optin {
                "OFF · OPT-IN"
            } else {
                "OFF"
            }
        }
        _ => "LOADING",
    };
    w.to_string()
}

/// "earthquake.usgs.gov" from a full address.
pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let h = rest.split(['/', '?', '#']).next()?;
    (!h.is_empty()).then(|| h.to_string())
}

fn word_chips(parent: &HtmlElement, words: &[String]) {
    if words.is_empty() {
        return;
    }
    let w = el("div", "words", "");
    for x in words.iter().take(6) {
        add(&w, &el("span", "word", x));
    }
    add(parent, &w);
}

fn fill_side(target: &HtmlElement, items: &[&SideItem], max: usize, now: f64) {
    clear(target);
    if items.is_empty() {
        add(target, &el("div", "empty", "NOTHING NEW"));
    }
    for s in items.iter().take(max) {
        let row = el("div", &format!("siderow lv{} k-{}", s.level.min(3), s.kind), "");
        let head = el("div", "stitle", "");
        if s.link.starts_with("https://") {
            add(&head, &link(&s.link, &s.title));
        } else {
            head.set_text_content(Some(&s.title));
        }
        add(&row, &head);
        if !s.sub.is_empty() {
            add(&row, &el("div", "ssub", &s.sub));
        }
        word_chips(&row, &s.words);
        let prov = el("div", "prov", "");
        if s.stale {
            add(&prov, &el("span", "badge stale", "STALE"));
        }
        add(&prov, &el("span", "", &fmt::provenance(&s.source, s.fetched_at, s.sample, now)));
        let raw = el("button", "rawbtn", "RAW");
        raw.set_attribute("data-raw", &s.id).ok();
        add(&prov, &raw);
        add(&row, &prov);
        add(target, &row);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_of_url() {
        assert_eq!(super::host("https://earthquake.usgs.gov/a/b?x=1").as_deref(), Some("earthquake.usgs.gov"));
        assert_eq!(super::host("nothing"), None);
    }
}
