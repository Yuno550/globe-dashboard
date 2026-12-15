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
    ("borders", "Borders", "neutral"),
    ("labels", "Place names", "neutral"),
    ("grid", "Lat / lon grid", "neutral"),
];

pub const MODES: &[&str] = &["NORMAL", "NVG", "THERMAL", "CRT", "NOIR"];

pub struct Ui {
    pub root: HtmlElement,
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
    pub side: HtmlElement,
    pub status: HtmlElement,
    pub toasts: HtmlElement,
    pub card: HtmlElement,
    pub credits: HtmlElement,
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
        add(&chips, &mode_chip);
        add(&chips, &live_chip);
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
        for (key, text) in [("reset", "RESET"), ("share", "SHARE"), ("quiet", "QUIET"), ("spin", "SPIN")] {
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
        for k in ["VIEW", "ALT", "ZOOM", "BAD", "GOOD", "PINS", "SATS", "PLANES"] {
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
        add(&right, &el("div", "ptitle", "SOURCES"));
        let sources = el("div", "sources", "");
        add(&right, &sources);
        add(&right, &el("div", "ptitle", "CYBER · HOME"));
        let side = el("div", "side", "");
        add(&right, &side);
        add(root, &right);

        let status = el("div", "status", "");
        add(root, &status);
        let toasts = el("div", "toasts", "");
        add(root, &toasts);
        let card = el("div", "card hidden", "");
        add(root, &card);
        let credits = el("div", "modal hidden", "");
        add(root, &credits);

        Ui {
            root: root.clone(),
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
            side,
            status,
            toasts,
            card,
            credits,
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
        clear(&self.side);
        if items.is_empty() {
            add(&self.side, &el("div", "empty", "NOTHING NEW"));
        }
        for s in items.iter().take(8) {
            let row = el("div", &format!("siderow lv{}", s.level.min(3)), "");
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
            let prov = el("div", "prov", &fmt::provenance(&s.source, s.fetched_at, s.sample, now));
            add(&row, &prov);
            add(&self.side, &row);
        }
    }

    fn badge_line(&self, parent: &HtmlElement, e: &Event, now: f64) {
        let p = el("div", "prov", "");
        if e.sample {
            add(&p, &el("span", "badge", "SAMPLE"));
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
        let t = el("button", "toast more", &format!("+{n} MORE NEW · OPEN LIST"));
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
    pub fn show_event(&self, e: &Event, now: f64) {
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
        add(&self.card, &el("div", "ctime", &format!("REPORTED {}", fmt::ago(now, e.t).to_uppercase())));
        self.badge_line(&self.card, e, now);
        if e.link.starts_with("https://") {
            add(&self.card, &link(&e.link, "OPEN SOURCE ↗"));
        }
    }

    /// A list card: new items since you last looked, or folded alerts.
    pub fn show_list(&self, title: &str, items: &[&Event], now: f64) {
        clear(&self.card);
        set_class(&self.card, "hidden", false);
        let head = el("div", "chead", "");
        add(&head, &el("span", "ckind", title));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close").ok();
        add(&head, &close);
        add(&self.card, &head);
        if items.is_empty() {
            add(&self.card, &el("div", "empty", "NOTHING NEW"));
        }
        for e in items.iter().take(30) {
            let r = el("button", &format!("crow {}", e.mood), "");
            r.set_attribute("data-id", &e.id).ok();
            add(&r, &el("div", "ttitle", &e.title));
            add(&r, &el("div", "prov", &format!("{} · {}", e.place, fmt::provenance(&e.source, e.fetched_at, e.sample, now))));
            add(&self.card, &r);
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
        let rows: &[(&str, &str)] = &[
            ("Earth pictures", "NASA Visible Earth: Blue Marble and Black Marble (public domain)"),
            ("Borders, places", "Natural Earth (public domain)"),
            ("Earthquakes", "USGS (US public domain)"),
            ("Fires, storms, volcanoes", "NASA EONET (public domain)"),
            ("Hurricanes", "NOAA NHC (US public domain)"),
            ("Home weather alerts", "NOAA NWS (US public domain)"),
            ("World weather", "Open-Meteo (CC BY 4.0; free API for non-commercial use)"),
            ("Satellites", "CelesTrak (US government origin; citation requested)"),
            ("Planes", "OpenSky Network (free for non-commercial use)"),
            ("Exploited bugs", "CISA KEV (US public domain)"),
            ("Headlines", "Each publisher's own RSS feed; every item links to its article"),
            ("Fonts", "Your system's monospace font"),
        ];
        let t = el("div", "ctable", "");
        for (a, b) in rows {
            let r = el("div", "crow2", "");
            add(&r, &el("span", "ck", a));
            add(&r, &el("span", "cv", b));
            add(&t, &r);
        }
        add(&boxe, &t);
        add(&boxe, &el("p", "dim", "Each person's copy fetches its own data straight from these sources. Nothing is resold or passed on."));
        add(&self.credits, &boxe);
    }
}
