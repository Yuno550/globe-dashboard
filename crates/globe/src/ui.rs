//! The HUD panels, built as plain page elements (text only, never HTML
//! strings) and styled by styles.css.

use crate::fmt;
use globe_core::model::{Dossier, Event, Pass, SideItem, SourceStatus};
use globe_core::photos::StreetPhoto;
use globe_core::replay::Seen;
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

/// Asks for street photos of a place; nothing is fetched until it is pressed.
fn photos_button(lat: f64, lon: f64, label: &str) -> HtmlElement {
    let b = el("button", "btn small", "STREET PHOTOS");
    b.set_attribute("data-photos", &format!("{lat:.4},{lon:.4}")).ok();
    b.set_attribute("data-near-label", label).ok();
    b
}

pub const LAYERS: &[(&str, &str, &str)] = &[
    ("news", "Headlines", "bad"),
    ("quake", "Earthquakes", "bad"),
    ("hazard", "Fires & volcanoes", "bad"),
    ("storm", "Hurricanes & typhoons", "bad"),
    ("tsunami", "Tsunami messages", "bad"),
    ("flood", "Flood maps", "bad"),
    ("river", "Rivers in flood", "bad"),
    ("volcano", "Volcano alerts", "bad"),
    ("weather", "Weather", "weather"),
    ("alert", "Home alerts", "weather"),
    ("wxalert", "Weather warnings (Canada, Europe)", "weather"),
    ("air", "Air quality", "weather"),
    ("buoy", "Ocean buoys", "neutral"),
    ("aurora", "Aurora", "good"),
    ("launch", "Rocket launches", "neutral"),
    ("sats", "Satellites", "neutral"),
    ("planes", "Planes", "plane"),
    ("squawk", "Plane emergencies", "bad"),
    ("gnss", "GPS interference (estimate)", "bad"),
    ("airspace", "Restricted airspace (US)", "bad"),
    ("ships", "Ships", "ship"),
    ("lightning", "Lightning", "bolt"),
    ("clouds", "Clouds", "weather"),
    ("radar", "Rain radar (US)", "weather"),
    ("wind", "Wind", "neutral"),
    ("cones", "Storm cones", "bad"),
    ("transit", "Trains & buses", "plane"),
    ("bikes", "Bike share stations", "good"),
    ("wildlife", "Wildlife sightings", "good"),
    ("places", "Places near home", "neutral"),
    ("cables", "Undersea cables", "neutral"),
    ("datacenters", "Data centers", "neutral"),
    ("dams", "Large dams (US)", "neutral"),
    ("conflict", "Conflict reports (machine-coded)", "bad"),
    ("wrecks", "Shipwrecks", "neutral"),
    ("outlook", "Storm outlook (US)", "weather"),
    ("usalerts", "Weather alert areas (US)", "weather"),
    ("plates", "Plate boundaries", "neutral"),
    ("radio", "Radio stations", "good"),
    ("cams", "Road cameras", "neutral"),
    ("boxes", "Detection boxes", "neutral"),
    ("borders", "Borders", "neutral"),
    ("labels", "Place names", "neutral"),
    ("grid", "Lat / lon grid", "neutral"),
];

pub const MODES: &[&str] = &["NORMAL", "NVG", "THERMAL", "CRT", "TACTICAL", "NOIR", "ANIME"];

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
    pub raw: String,
    pub track: String,
    pub tracking: bool,
    pub lat: f64,
    pub lon: f64,
    /// Extra https links: (address, words).
    pub links: Vec<(String, String)>,
    /// Offer the chase and cockpit cameras (planes, when the 3D view works).
    pub cams: bool,
    /// Offer the station view (the ISS and Tiangong, when the 3D view works).
    pub station: bool,
    /// A road camera's latest still, from this server (/cam/<id>).
    pub image: String,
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
    /// Plain-text answers to commands and Ask box questions.
    pub answer: HtmlElement,
    pub mic: HtmlElement,
    pub clock: HtmlElement,
    pub coords: HtmlElement,
    pub buttons: Vec<(String, HtmlElement)>,
    pub layer_rows: Vec<(String, HtmlElement, HtmlElement)>,
    /// The "Military flights only" switch under Planes, and its count.
    pub mil_row: (HtmlElement, HtmlElement),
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
    pub timebar: HtmlElement,
    pub time_label: HtmlElement,
    pub time_range: HtmlInputElement,
    pub file_input: HtmlInputElement,
    pub replay_chip: HtmlElement,
    /// "ACQUIRING ▸ TOKYO" while the camera flies, then "ON TARGET".
    pub acquire: HtmlElement,
}

impl Ui {
    pub fn build(root: &HtmlElement) -> Ui {
        // Top left: name, sensor mode, live or recorded.
        let tl = el("div", "hud tl", "");
        let brand = el("div", "brand", "");
        add(&brand, &el("span", "logo", "◉"));
        add(&brand, &el("span", "name", "NORTHERN"));
        add(&brand, &el("span", "name dim", "LIGHTS"));
        add(&tl, &brand);
        let chips = el("div", "chips", "");
        let mode_chip = el("span", "chip modechip", "NORMAL");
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
        search.set_placeholder("SEARCH, OR TYPE A COMMAND: FLY TO TOKYO   ( / )");
        search.set_attribute("aria-label", "Search a place, or type a command like fly to Tokyo").ok();
        search.set_attribute("autocomplete", "off").ok();
        search.set_attribute("spellcheck", "false").ok();
        let bar = el("div", "bar", "");
        add(&bar, search.unchecked_ref());
        let mic = el("button", "mic", "🎙");
        mic.set_title("Talk to the globe");
        mic.set_attribute("aria-label", "Talk to the globe").ok();
        add(&bar, &mic);
        add(&tc, &bar);
        let results = el("div", "results", "");
        add(&tc, &results);
        let answer = el("div", "answer hidden", "");
        answer.set_attribute("aria-live", "polite").ok();
        add(&tc, &answer);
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
            ("mute", "SOUND OFF"),
            ("health", "HEALTH"),
        ] {
            let b = el("button", "btn", text);
            b.set_attribute("data-key", key).ok();
            add(&row, &b);
            buttons.push((key.to_string(), b));
        }
        add(&tr, &row);
        // Second row: the Phase 3 drawers and the replay file.
        let row2 = el("div", "tools", "");
        for (key, text) in [
            ("passes", "PASSES"),
            ("dossiers", "DOSSIERS"),
            ("away", "WHILE AWAY"),
            ("voice", "VOICE & ASK"),
            ("scenes", "SCENES"),
            ("draw", "DRAW"),
            ("sentinel", "SAT PHOTO"),
        ] {
            let b = el("button", "btn", text);
            b.set_attribute("data-key", key).ok();
            add(&row2, &b);
            buttons.push((key.to_string(), b));
        }
        let export = el("a", "btn", "EXPORT .GLOBE");
        export.set_attribute("href", "/api/export").ok();
        export.set_attribute("download", "").ok();
        export.set_title("Save the current globe and the last week into one file that replays offline. Your home, and the places and passes near it, are left out");
        add(&row2, &export);
        let open = el("label", "btn", "OPEN .GLOBE");
        open.set_title("Replay a saved .globe file, offline");
        let file_input: HtmlInputElement = doc().create_element("input").unwrap().dyn_into().unwrap();
        file_input.set_type("file");
        file_input.set_accept(".globe,application/json");
        file_input.set_class_name("hidden-file");
        add(&open, file_input.unchecked_ref());
        add(&row2, &open);
        add(root, &tr);

        // Left: layers and sensor looks.
        let left = el("div", "panel left", "");
        add(&left, &el("div", "ptitle", "LAYERS"));
        let mut layer_rows = Vec::new();
        // A filter, not a layer, so it has no lrow class: the layer lists and modes leave it alone.
        let mil_row = (el("button", "lfilter", ""), el("span", "lcount", ""));
        mil_row.0.set_attribute("data-key", globe_core::command::MIL_ONLY).ok();
        mil_row.0.set_title("Show only planes flagged as military in the open aircraft database adsb.lol uses");
        add(&mil_row.0, &el("span", "dot plane", ""));
        add(&mil_row.0, &el("span", "lname", "MILITARY FLIGHTS ONLY"));
        add(&mil_row.0, &mil_row.1);
        add(&mil_row.0, &el("span", "sw", ""));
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
            if *key == "planes" {
                add(&left, &mil_row.0);
            }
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
        add(&right, &el("div", "ptitle", "TOOLS"));
        add(&right, &row2);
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
        // Bottom centre: the cloud time scrub, and the replay clock.
        let timebar = el("div", "timebar hidden", "");
        let play = el("button", "btn small", "▶");
        play.set_attribute("data-key", "cloud-play").ok();
        add(&timebar, &play);
        buttons.push(("cloud-play".to_string(), play.clone()));
        let time_range: HtmlInputElement = doc().create_element("input").unwrap().dyn_into().unwrap();
        time_range.set_type("range");
        time_range.set_min("0");
        time_range.set_max("0");
        time_range.set_value("0");
        time_range.set_class_name("trange");
        time_range.set_attribute("aria-label", "Cloud picture time").ok();
        add(&timebar, time_range.unchecked_ref());
        let time_label = el("span", "tlabel", "CLOUDS");
        add(&timebar, &time_label);
        add(root, &timebar);
        let replay_chip = el("button", "chip replay hidden", "");
        replay_chip.set_attribute("data-key", "replay-stop").ok();
        add(root, &replay_chip);
        let acquire = el("div", "acquire hidden", "");
        acquire.set_attribute("aria-hidden", "true").ok();
        add(root, &acquire);

        Ui {
            root: root.clone(),
            track_chip,
            mode_chip,
            live_chip,
            since_chip,
            credit_btn,
            search,
            results,
            answer,
            mic,
            clock,
            coords,
            buttons,
            layer_rows,
            mil_row,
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
            timebar,
            time_label,
            time_range,
            file_input,
            replay_chip,
            acquire,
        }
    }

    /// Shows an answer card under the command bar. Everything is plain text.
    pub fn show_answer(&self, text: &str, source: &str, acts: &[(&str, &str)]) {
        clear(&self.answer);
        set_class(&self.answer, "hidden", false);
        let x = el("button", "x", "✕");
        x.set_attribute("data-act", "close-answer").ok();
        x.set_attribute("aria-label", "Close").ok();
        add(&self.answer, &x);
        add(&self.answer, &el("p", "atext", text));
        if !source.is_empty() {
            add(&self.answer, &el("div", "asrc", &format!("SOURCE · {}", source.to_uppercase())));
        }
        if !acts.is_empty() {
            let row = el("div", "arow", "");
            for (act, label) in acts {
                let b = el("button", "btn small", label);
                b.set_attribute("data-talk", act).ok();
                add(&row, &b);
            }
            add(&self.answer, &row);
        }
    }

    pub fn hide_answer(&self) {
        set_class(&self.answer, "hidden", true);
    }

    /// Voice and Ask: local speech models, the Ask box switch and its optional model.
    pub fn show_voice_panel(
        &self,
        voice: Option<&serde_json::Value>,
        ask: Option<&serde_json::Value>,
        speaker: Option<&serde_json::Value>,
        ask_on: bool,
    ) {
        self.drawer_head("VOICE AND ASK");
        add(&self.drawer, &el("p", "dim", "Everything here runs on this computer. Models download once from Hugging Face, are checked against a fingerprint, and can be deleted any time. No account, no key."));
        let built = voice.and_then(|v| v.get("built")).and_then(|v| v.as_bool()) == Some(true);
        add(&self.drawer, &el("div", "dhead", "SPEECH TO TEXT"));
        if !built {
            add(&self.drawer, &el("p", "", "This copy of the app was built without local voice. The mic button can still use the browser's speech service (it asks first, because Chrome sends audio to Google), and typed commands always work. The full Windows download includes local voice."));
        } else if let Some(v) = voice {
            if let Some(hw) = v.get("hardware").and_then(|h| h.as_str()) {
                add(&self.drawer, &el("p", "dim", hw));
            }
            // x86 processors without VNNI: Parakeet's int8 files hear wrong words there.
            let cpu_note = v.get("cpu_note").and_then(|h| h.as_str()).unwrap_or("");
            if !cpu_note.is_empty() {
                let cpu = v.get("cpu").and_then(|h| h.as_str()).unwrap_or("");
                let p = el("p", "dim", &format!("PROCESSOR: {} · {cpu_note}", cpu.to_uppercase()));
                p.set_attribute("data-ft", "voice-cpu-note").ok();
                add(&self.drawer, &p);
            }
            let instead = v.get("instead_of").and_then(|h| h.as_str()).unwrap_or("");
            if !instead.is_empty() {
                let now = v.get("active").and_then(|h| h.as_str()).unwrap_or("");
                let words = if now.is_empty() {
                    format!("{} IS CHOSEN BUT CAN'T RUN WELL ON THIS PROCESSOR. DOWNLOAD WHISPER OR MOONSHINE.", instead.to_uppercase())
                } else {
                    format!(
                        "{} IS CHOSEN BUT CAN'T RUN WELL ON THIS PROCESSOR, SO {} HEARS THE MIC.",
                        instead.to_uppercase(),
                        now.to_uppercase()
                    )
                };
                add(&self.drawer, &el("p", "bad", &words));
            }
            let rec = v.get("recommended").and_then(|r| r.as_str()).unwrap_or("");
            if rec == "browser" {
                add(&self.drawer, &el("p", "dim", "Your browser's language isn't one these models cover (Parakeet knows 25 European languages, Moonshine English). For other languages the mic uses the browser's speech service, which asks first."));
            }
            let active = v.get("active").and_then(|r| r.as_str()).unwrap_or("");
            let dl = v.get("downloading").and_then(|d| d.as_object());
            for m in v.get("models").and_then(|m| m.as_array()).cloned().unwrap_or_default() {
                let s = |k: &str| m.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let id = s("id");
                let installed = m.get("installed").and_then(|x| x.as_bool()) == Some(true);
                // False only where the server says the model hears wrong words on this processor.
                let fits = m.get("fits").and_then(|x| x.as_bool()) != Some(false);
                let r = el("div", &format!("crow {}", if id == active { "good" } else { "neutral" }), "");
                let top = el("div", "ttitle", "");
                let tag = if id == active {
                    "IN USE"
                } else if !fits {
                    "NOT FOR THIS PROCESSOR"
                } else if id == rec {
                    "SUGGESTED"
                } else {
                    ""
                };
                add(&top, &el("span", "dist", tag));
                add(&top, &el("span", "", &s("name")));
                add(&r, &top);
                add(
                    &r,
                    &el(
                        "div",
                        "prov",
                        &format!(
                            "{} · {} MB · {} · {}",
                            s("langs"),
                            m.get("size_mb").and_then(|x| x.as_f64()).unwrap_or(0.0).round(),
                            s("license"),
                            s("note")
                        ),
                    ),
                );
                if !fits {
                    add(&r, &el("div", "dim", &s("why")));
                }
                let row = el("div", "arow", "");
                let busy = dl.and_then(|d| d.get("id")).and_then(|x| x.as_str()) == Some(id.as_str());
                if !fits {
                    if installed {
                        let b = el("button", "btn small", "DELETE");
                        b.set_attribute("data-talk", "voice-del").ok();
                        b.set_attribute("data-id", &id).ok();
                        add(&row, &b);
                    }
                } else if busy {
                    let pct = dl.and_then(|d| d.get("pct")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                    add(&row, &el("span", "dim", &format!("DOWNLOADING · {pct:.0}%")));
                } else if installed {
                    if id != active {
                        let b = el("button", "btn small", "USE");
                        b.set_attribute("data-talk", "voice-use").ok();
                        b.set_attribute("data-id", &id).ok();
                        add(&row, &b);
                    }
                    let b = el("button", "btn small", "DELETE");
                    b.set_attribute("data-talk", "voice-del").ok();
                    b.set_attribute("data-id", &id).ok();
                    add(&row, &b);
                } else {
                    let b = el("button", "btn small", "DOWNLOAD");
                    b.set_attribute("data-talk", "voice-get").ok();
                    b.set_attribute("data-id", &id).ok();
                    add(&row, &b);
                }
                let lic = s("license_url");
                if lic.starts_with("https://") {
                    let a = el("a", "btn small", "LICENSE ↗");
                    a.set_attribute("href", &lic).ok();
                    a.set_attribute("target", "_blank").ok();
                    a.set_attribute("rel", "noopener noreferrer").ok();
                    add(&row, &a);
                }
                add(&r, &row);
                add(&self.drawer, &r);
            }
            if let Some(e) = dl.and_then(|d| d.get("error")).and_then(|x| x.as_str()) {
                add(&self.drawer, &el("p", "bad", e));
            }
            if !active.is_empty() {
                let b = el("button", "btn", "3-SECOND MIC TEST");
                b.set_attribute("data-talk", "voice-test").ok();
                add(&self.drawer, &b);
            }
        }
        add(&self.drawer, &el("div", "dhead", "VOICE OUT"));
        let sp_built = speaker.and_then(|v| v.get("built")).and_then(|v| v.as_bool()) == Some(true);
        match speaker.filter(|_| sp_built) {
            None => {
                add(&self.drawer, &el("p", "dim", "Spoken answers use your browser's own voice. Typed commands answer in text only."));
            }
            Some(k) => {
                let s = |key: &str| k.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let installed = k.get("installed").and_then(|x| x.as_bool()) == Some(true);
                add(
                    &self.drawer,
                    &el(
                        "p",
                        "dim",
                        if installed {
                            "Spoken answers use the Kokoro voice on this computer. Typed commands answer in text only."
                        } else {
                            "Spoken answers use your browser's own voice until you add the Kokoro voice."
                        },
                    ),
                );
                let r = el("div", if installed { "crow good" } else { "crow neutral" }, "");
                let top = el("div", "ttitle", "");
                add(&top, &el("span", "dist", if installed { "IN USE" } else { "OPTIONAL" }));
                add(&top, &el("span", "", &s("name")));
                add(&r, &top);
                add(
                    &r,
                    &el(
                        "div",
                        "prov",
                        &format!(
                            "{} · {} MB · {} · {}",
                            s("langs"),
                            k.get("size_mb").and_then(|x| x.as_f64()).unwrap_or(0.0).round(),
                            s("license"),
                            s("note")
                        ),
                    ),
                );
                let row = el("div", "arow", "");
                if let Some(pct) = k.get("downloading").and_then(|d| d.get("pct")).and_then(|x| x.as_f64()) {
                    add(&row, &el("span", "dim", &format!("DOWNLOADING · {pct:.0}%")));
                } else if installed {
                    let b = el("button", "btn small", "TEST VOICE");
                    b.set_attribute("data-talk", "speak-test").ok();
                    add(&row, &b);
                    let b = el("button", "btn small", "DELETE");
                    b.set_attribute("data-talk", "speak-del").ok();
                    add(&row, &b);
                } else {
                    let b = el("button", "btn small", "DOWNLOAD");
                    b.set_attribute("data-talk", "speak-get").ok();
                    add(&row, &b);
                }
                add(&r, &row);
                add(&self.drawer, &r);
                add(&self.drawer, &el("p", "dim", "The Kokoro voice turns words into sounds with eSpeak NG, which is GPL-3.0. Because it is built in, this copy of the app is GPL-3.0 as a whole. See Credits."));
                if let Some(e) = k.get("downloading").and_then(|d| d.get("error")).and_then(|x| x.as_str()) {
                    add(&self.drawer, &el("p", "bad", e));
                }
            }
        }

        add(&self.drawer, &el("div", "dhead", "ASK BOX"));
        add(&self.drawer, &el("p", "", "Ask questions like \"how many people live in Japan\". Answers come first from bundled country facts (Natural Earth, public domain) and what's on the globe, with the source shown."));
        let b = el("button", if ask_on { "btn on" } else { "btn" }, if ask_on { "ASK BOX ON" } else { "ASK BOX OFF" });
        b.set_attribute("data-talk", if ask_on { "ask-off" } else { "ask-on" }).ok();
        add(&self.drawer, &b);
        let ask_built = ask.and_then(|v| v.get("built")).and_then(|v| v.as_bool()) == Some(true);
        if ask_built {
            let a = ask.unwrap();
            let s = |k: &str| a.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let installed = a.get("installed").and_then(|x| x.as_bool()) == Some(true);
            let r = el("div", "crow neutral", "");
            let top = el("div", "ttitle", "");
            add(&top, &el("span", "dist", "OPTIONAL"));
            add(&top, &el("span", "", &s("name")));
            add(&r, &top);
            add(
                &r,
                &el(
                    "div",
                    "prov",
                    &format!(
                        "{} MB · {} · ANSWERS MAY BE WRONG · NO INTERNET USED",
                        a.get("size_mb").and_then(|x| x.as_f64()).unwrap_or(0.0).round(),
                        s("license")
                    ),
                ),
            );
            let row = el("div", "arow", "");
            if let Some(pct) = a.get("downloading").and_then(|d| d.get("pct")).and_then(|x| x.as_f64()) {
                add(&row, &el("span", "dim", &format!("DOWNLOADING · {pct:.0}%")));
            } else if installed {
                let b = el("button", "btn small", "DELETE");
                b.set_attribute("data-talk", "ask-del").ok();
                add(&row, &b);
            } else {
                let b = el("button", "btn small", "DOWNLOAD");
                b.set_attribute("data-talk", "ask-get").ok();
                add(&row, &b);
            }
            add(&r, &row);
            add(&self.drawer, &r);
            if let Some(e) = a.get("downloading").and_then(|d| d.get("error")).and_then(|x| x.as_str()) {
                add(&self.drawer, &el("p", "bad", e));
            }
        } else {
            add(
                &self.drawer,
                &el(
                    "p",
                    "dim",
                    "This copy has no local model for other questions. The full Windows download includes one you can add here.",
                ),
            );
        }
    }

    /// Director mode: saved camera spots, played in order.
    pub fn show_scenes(&self, scenes: &[crate::talk::Scene], playing: bool) {
        self.drawer_head("SCENES · DIRECTOR MODE");
        add(
            &self.drawer,
            &el(
                "p",
                "dim",
                "Say or type \"save scene\" and a name to keep the current view. Play moves through them every 8 seconds. Esc stops.",
            ),
        );
        let row = el("div", "arow", "");
        let b = el("button", "btn small", if playing { "STOP" } else { "PLAY" });
        b.set_attribute("data-talk", if playing { "scenes-stop" } else { "scenes-play" }).ok();
        add(&row, &b);
        let b = el("button", "btn small", "SAVE THIS VIEW");
        b.set_attribute("data-talk", "scene-save").ok();
        add(&row, &b);
        add(&self.drawer, &row);
        if scenes.is_empty() {
            add(&self.drawer, &el("div", "empty", "NO SCENES SAVED YET"));
        }
        for (i, s) in scenes.iter().enumerate() {
            let r = el("div", "crow neutral", "");
            let top = el("div", "ttitle", "");
            add(&top, &el("span", "dist", &format!("{}", i + 1)));
            add(&top, &el("span", "", &s.name));
            add(&r, &top);
            add(
                &r,
                &el("div", "prov", &format!("{} · {}", globe_core::geo::format_lat_lon(s.lat, s.lon), MODES[s.mode.min(MODES.len() - 1)])),
            );
            let row = el("div", "arow", "");
            let b = el("button", "btn small", "GO");
            b.set_attribute("data-talk", "scene-go").ok();
            b.set_attribute("data-id", &i.to_string()).ok();
            add(&row, &b);
            let b = el("button", "btn small", "DELETE");
            b.set_attribute("data-talk", "scene-del").ok();
            b.set_attribute("data-id", &i.to_string()).ok();
            add(&row, &b);
            add(&r, &row);
            add(&self.drawer, &r);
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
        if e.stale {
            add(&p, &el("span", "badge stale", "STALE"));
        }
        add(&p, &el("span", "", &fmt::provenance(&e.source, e.fetched_at, now)));
        add(parent, &p);
    }

    /// A small alert card. Returns it so the caller can wire clicks.
    pub fn toast(&self, e: &Event, now: f64) -> HtmlElement {
        let t = el("button", &format!("toast {}", e.mood), "");
        t.set_attribute("data-id", &e.id).ok();
        t.set_attribute("data-kind", &e.kind).ok();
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
        add(&self.card, &el("div", "ctime", &fmt::event_time(now, e)));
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
        if !key.is_empty() {
            let t = el("button", if tracking { "btn small on" } else { "btn small" }, if tracking { "LOCKED ✓" } else { "LOCK ON · F" });
            t.set_attribute("data-track", key).ok();
            add(&row, &t);
        }
        let n = el("button", "btn small", "NEARBY");
        n.set_attribute("data-near", &format!("{lat:.4},{lon:.4}")).ok();
        n.set_attribute("data-near-label", label).ok();
        add(&row, &n);
        add(&self.card, &row);
        // Things in the air, in orbit or at sea have no street under them.
        if !["plane:", "sat:", "ship:"].iter().any(|k| key.starts_with(k)) {
            let row = el("div", "cacts", "");
            add(&row, &photos_button(lat, lon, label));
            crate::route::card_button(&row, key, lat, lon, label);
            add(&self.card, &row);
        }
    }

    /// True while the drawer still shows "looking for photos" of this place.
    pub fn waiting_for_photos(&self, at: &str) -> bool {
        !self.drawer.class_list().contains("hidden")
            && self.drawer.query_selector("[data-photos-wait]").ok().flatten().and_then(|e| e.get_attribute("data-photos-wait")).as_deref()
                == Some(at)
    }

    /// The street photos drawer: looking (None), what went wrong, or the photos, each
    /// with its author, license, server and date.
    pub fn show_photos(&self, at: &str, label: &str, got: Option<&Result<Vec<StreetPhoto>, String>>, miles: bool) {
        self.drawer_head(&format!("STREET PHOTOS · {}", label.to_uppercase()));
        let back = el("button", "btn small", "‹ NEARBY");
        back.set_attribute("data-near", at).ok();
        back.set_attribute("data-near-label", label).ok();
        add(&self.drawer, &back);
        let list = match got {
            None => {
                let wait = el("div", "empty", "LOOKING FOR PHOTOS…");
                wait.set_attribute("data-photos-wait", at).ok();
                add(&self.drawer, &wait);
                return;
            }
            Some(Err(why)) => {
                add(&self.drawer, &el("div", "empty", why));
                return;
            }
            Some(Ok(l)) => l,
        };
        if list.is_empty() {
            add(&self.drawer, &el("div", "empty", "NO OPEN STREET PHOTOS WITHIN ABOUT 250 M OF HERE"));
        } else {
            add(
                &self.drawer,
                &el(
                    "p",
                    "dim",
                    "From Panoramax servers that say they blur faces and number plates by default before publishing; some can be missed. \
                     Open a photo's page to see it in full or report it. This app does no face recognition.",
                ),
            );
        }
        for p in list {
            let wrap = el("div", "camwrap sphoto", "");
            let img: web_sys::HtmlImageElement = doc().create_element("img").expect("img").dyn_into().expect("img element");
            img.set_class_name("camimg");
            let day = if p.t > 0.0 { fmt::utc_stamp(p.t).chars().take(10).collect() } else { "date not given".to_string() };
            img.set_alt(&format!("Street photo by {}, {day}", p.author));
            img.set_attribute("loading", "lazy").ok();
            img.set_src(&format!("/photo/{}", p.id));
            add(&wrap, &img);
            let note = el("div", "camnote", &format!("{} AWAY · {day} · © {} · {} · ", fmt::height(p.m, miles), p.author, p.host));
            add(&note, &link(&p.license_url, &format!("{} ↗", p.license)));
            add(&note, &el("span", "", " · "));
            add(&note, &link(&p.page, "PHOTO PAGE ↗"));
            add(&wrap, &note);
            add(&self.drawer, &wrap);
        }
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
        if !i.image.is_empty() {
            let wrap = el("div", "camwrap", "");
            let img: web_sys::HtmlImageElement = doc().create_element("img").expect("img").dyn_into().expect("img element");
            img.set_class_name("camimg");
            img.set_alt(&format!("Latest picture from {}", i.title));
            let note = el("div", "camnote", "LOADING THE LATEST PICTURE…");
            let (n1, n2) = (note.clone(), note.clone());
            let ok = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
                n1.set_text_content(Some("LATEST STILL · A NEW ONE EVERY MINUTE"));
            });
            let bad = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
                n2.set_text_content(Some("NO PICTURE FROM THIS CAMERA RIGHT NOW"));
            });
            img.add_event_listener_with_callback("load", ok.as_ref().unchecked_ref()).ok();
            img.add_event_listener_with_callback("error", bad.as_ref().unchecked_ref()).ok();
            ok.forget();
            bad.forget();
            img.set_src(&i.image);
            add(&wrap, &img);
            add(&wrap, &note);
            add(&self.card, &wrap);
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
        add(&p, &el("span", "", &i.prov));
        add(&self.card, &p);
        let acts = el("div", "cacts", "");
        for (href, words) in &i.links {
            if href.starts_with("https://") {
                add(&acts, &link(href, words));
            }
        }
        if i.cams {
            for (m, words) in [("chase", "CHASE CAM"), ("cockpit", "COCKPIT")] {
                let b = el("button", "btn small", words);
                b.set_attribute("data-cam", m).ok();
                add(&acts, &b);
            }
        }
        if i.station {
            let b = el("button", "btn small", "STATION VIEW");
            b.set_attribute("data-cam", "station").ok();
            add(&acts, &b);
        }
        if !i.raw.is_empty() {
            let raw = el("button", "btn small", "RAW PAYLOAD");
            raw.set_attribute("data-raw", &i.raw).ok();
            add(&acts, &raw);
        }
        add(&self.card, &acts);
        self.track_buttons(&i.track, i.tracking, i.lat, i.lon, &i.title);
    }

    /// The Nearby drawer: everything within the circle, closest first.
    pub fn show_nearby(&self, label: &str, km: f64, rows: &[NearRow], units_mi: bool, at: (f64, f64)) {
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
        let acts = el("div", "cacts", "");
        add(&acts, &photos_button(at.0, at.1, label));
        add(&self.drawer, &acts);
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
            add(&r, &el("div", "prov", &format!("{} · {}", e.place, fmt::provenance(&e.source, e.fetched_at, now))));
            add(&self.drawer, &r);
        }
    }

    pub fn drawer_head(&self, title: &str) {
        clear(&self.drawer);
        set_class(&self.drawer, "hidden", false);
        let head = el("div", "chead", "");
        add(&head, &el("span", "ckind", title));
        let close = el("button", "x", "✕");
        close.set_attribute("data-act", "close-drawer").ok();
        close.set_attribute("aria-label", "Close").ok();
        add(&head, &close);
        add(&self.drawer, &head);
    }

    /// The next times the space stations and the brightest satellites cross the sky at home.
    pub fn show_passes(&self, passes: &[Pass], now: f64, have: &dyn Fn(u64) -> bool) {
        self.drawer_head("PASSES OVER HOME · NEXT 24 H");
        add(&self.drawer, &el("p", "dim", "Worked out on this computer from the orbit data. Higher passes are easier to see; the best are just after dusk or before dawn."));
        let next: Vec<&Pass> = passes.iter().filter(|p| p.set > now).collect();
        if next.is_empty() {
            add(&self.drawer, &el("div", "empty", "NO PASSES ABOVE 10° IN THE NEXT DAY"));
        }
        for p in next.iter().take(40) {
            let r = el("button", &format!("crow {}", if p.max_el >= 45.0 { "good" } else { "neutral" }), "");
            if have(p.sat) {
                r.set_attribute("data-sat", &p.sat.to_string()).ok();
            }
            let top = el("div", "ttitle", "");
            let when = if p.rise <= now { "UP NOW".to_string() } else { format!("IN {}", fmt::until(now, p.rise).to_uppercase()) };
            add(&top, &el("span", "dist", &when));
            add(&top, &el("span", "", &p.name));
            add(&r, &top);
            add(
                &r,
                &el(
                    "div",
                    "prov",
                    &format!(
                        "{} UTC · HIGHEST {:.0}° · RISES {} · SETS {} · {}",
                        fmt::utc_clock(p.rise),
                        p.max_el,
                        compass(p.az_rise),
                        compass(p.az_set),
                        fmt::span((p.set - p.rise) / 1000.0).to_uppercase()
                    ),
                ),
            );
            add(&self.drawer, &r);
        }
    }

    /// The list of incident dossiers.
    pub fn show_dossiers(&self, list: &[Dossier]) {
        self.drawer_head("INCIDENT DOSSIERS");
        add(
            &self.drawer,
            &el(
                "p",
                "dim",
                "When something big happens, the planes, ships, lightning, radio, places and news near it are put on one timeline.",
            ),
        );
        if list.is_empty() {
            add(&self.drawer, &el("div", "empty", "NOTHING BIG ENOUGH RIGHT NOW"));
        }
        for (i, d) in list.iter().enumerate() {
            let r = el("button", "crow bad", "");
            r.set_attribute("data-dossier", &i.to_string()).ok();
            add(&r, &el("div", "ttitle", &d.title));
            let counts: Vec<String> = d.counts.iter().filter(|(_, n)| **n > 0).map(|(k, n)| format!("{n} {}", k.to_uppercase())).collect();
            add(&r, &el("div", "prov", &format!("WITHIN {:.0} KM · {}", d.km, counts.join(" · "))));
            add(&self.drawer, &r);
        }
    }

    /// One dossier's timeline, newest first.
    pub fn show_dossier(&self, d: &Dossier, now: f64, miles: bool) {
        self.drawer_head("DOSSIER");
        add(&self.drawer, &el("div", "ctitle", &d.title));
        let back = el("button", "btn small", "‹ ALL DOSSIERS");
        back.set_attribute("data-key", "dossiers").ok();
        add(&self.drawer, &back);
        let counts: Vec<String> = d.counts.iter().filter(|(_, n)| **n > 0).map(|(k, n)| format!("{n} {}", k.to_uppercase())).collect();
        add(&self.drawer, &el("div", "prov", &counts.join(" · ")));
        for it in &d.items {
            let r = el("button", &format!("crow {}", item_mood(&it.kind)), "");
            if !it.open.is_empty() {
                r.set_attribute("data-open", &it.open).ok();
            }
            let top = el("div", "ttitle", "");
            add(&top, &el("span", "dist", &if it.t > 0.0 { fmt::ago(now, it.t).to_uppercase() } else { "NOW".into() }));
            add(&top, &el("span", "", &it.text));
            add(&r, &top);
            add(&r, &el("div", "prov", &format!("{} · {} AWAY", it.kind.to_uppercase(), fmt::dist(it.km, miles))));
            add(&self.drawer, &r);
        }
    }

    /// What showed up since you last looked, with a replay.
    pub fn show_away(&self, items: &[Seen], since: f64, now: f64, from_file: bool) {
        self.drawer_head(if from_file { "REPLAY FILE" } else { "WHILE YOU WERE AWAY" });
        let span =
            if since > 0.0 { format!("Since {} UTC ({}).", fmt::utc_clock(since), fmt::ago(now, since)) } else { "The last week.".into() };
        add(
            &self.drawer,
            &el("p", "dim", &format!("{span} {} new items. REPLAY plays them back on the globe in the order they showed up.", items.len())),
        );
        let play = el("button", "btn small on", "▶ REPLAY");
        play.set_attribute("data-key", "replay").ok();
        add(&self.drawer, &play);
        let mut list: Vec<&Seen> = items.iter().collect();
        list.sort_by(|a, b| b.event.level.cmp(&a.event.level).then(b.first_seen.total_cmp(&a.first_seen)));
        for s in list.iter().take(80) {
            let e = &s.event;
            let r = el("button", &format!("crow {}", e.mood), "");
            r.set_attribute("data-replay-id", &e.id).ok();
            let top = el("div", "ttitle", "");
            add(&top, &el("span", "dist", &fmt::ago(now, s.first_seen).to_uppercase()));
            add(&top, &el("span", "", &e.title));
            add(&r, &top);
            add(&r, &el("div", "prov", &format!("{} · {} · {}", e.kind.to_uppercase(), e.place, e.source)));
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
            ("Weather alerts, Canada", "Data Source: Environment and Climate Change Canada (ECCC Data Services End-use Licence)", "https://eccc-msc.github.io/open-data/licence/readme_en"),
            ("Weather warnings, Norway", "Data from MET Norway (NLOD 2.0 and CC BY 4.0)", "https://api.met.no/doc/License"),
            ("Weather warnings, Sweden", "Source: SMHI (CC BY 4.0), changed by this app (one pin per warned area, long text shortened)", "https://www.smhi.se/en/services/open-data/conditions-of-use-1.33347"),
            ("Weather warnings, Finland", "Source: Finnish Meteorological Institute (CC BY 4.0)", "https://en.ilmatieteenlaitos.fi/open-data-licence"),
            ("Weather warnings, Germany", "Source: Deutscher Wetterdienst (GeoNutzV), changed by this app (one pin per warned area, long text shortened); area shapes © GeoBasis-DE / BKG (Daten modifiziert), as named on each card", "https://www.gesetze-im-internet.de/geonutzv/BJNR054700013.html"),
            ("Weather warnings, Austria", "Source: GeoSphere Austria (CC BY 4.0); positions converted from Austria Lambert by this app", "https://data.hub.geosphere.at/en/dataset/warnungen-v1"),
            ("Weather warnings, Spain", "Fuente: AEMET, Agencia Estatal de Meteorología (reuse allowed with AEMET named; AEMET does not endorse this app)", "https://www.aemet.es/es/nota_legal"),
            ("Typhoons and cyclones", "Joint Typhoon Warning Center, US Navy and US Air Force (US government work, public domain)", "https://www.copyright.gov/title17/92chap1.html#105"),
            ("Tsunami messages", "NOAA Pacific and National Tsunami Warning Centers, tsunami.gov (US public domain)", "https://www.weather.gov/disclaimer"),
            ("Air quality", "Open-Meteo, from Copernicus Atmosphere Monitoring Service forecasts (CC BY 4.0; free API for non-commercial use)", "https://open-meteo.com/en/license"),
            ("World weather", "Open-Meteo (CC BY 4.0; free API for non-commercial use)", "https://open-meteo.com/en/license"),
            ("Satellites", "CelesTrak (orbit data; fetched once per update as its policy asks)", "https://celestrak.org/usage-policy.php"),
            ("Planes", "adsb.lol (ODbL 1.0)", "https://opendatacommons.org/licenses/odbl/1-0/"),
            ("GPS interference (estimate)", "Worked out by this app from the navigation accuracy in adsb.lol's plane data (ODbL 1.0); method after the gpsjam.org FAQ", "https://gpsjam.org/faq/"),
            ("Planes (opt-in, off)", "OpenSky Network (non-commercial only; off unless you turn it on)", "https://opensky-network.org/about/terms-of-use"),
            ("Exploited bugs", "CISA KEV (US public domain; mirror on GitHub is CC0)", "https://www.cisa.gov/known-exploited-vulnerabilities-catalog"),
            ("Attack chance", "EPSS by FIRST (free to use with credit)", "https://www.first.org/epss/"),
            ("Bug scores", NVD_NOTICE, "https://nvd.nist.gov/developers/terms-of-use"),
            ("Breaches", "Have I Been Pwned (CC BY 4.0)", "https://haveibeenpwned.com/"),
            ("Security news, headlines", "Each publisher's own RSS feed; every item links to its article", ""),
            ("Clouds over time", "GOES-East, GOES-West, Himawari infrared through NASA GIBS (no restrictions)", "https://www.earthdata.nasa.gov/learn/use-data/data-use-policy"),
            ("Ships (Baltic)", "Source: Fintraffic / digitraffic.fi, license CC 4.0 BY", "https://www.digitraffic.fi/en/terms-of-service/"),
            ("Ships off Norway (opt-in, off)", "Norwegian Coastal Administration (Kystverket) open AIS, NLOD 2.0", "https://data.norge.no/nlod/en/2.0"),
            ("Trains in Finland", "Source: Fintraffic / digitraffic.fi, license CC 4.0 BY", "https://www.digitraffic.fi/en/terms-of-service/"),
            ("Dutch buses and trains (opt-in, off)", "OVapi GTFS-realtime by Stichting OpenGeo (\"free to use\", best effort)", "https://gtfs.ovapi.nl/README"),
            ("Road cameras, Luxembourg, Geneva, Lyon", "CITA Luxembourg (CC0 1.0); Source: Office cantonal des transports, République et canton de Genève (opendata.swiss, open use with source); Métropole de Lyon (Licence Ouverte 2.0). Other agencies' credits are on each camera card and in Feed Health", "https://www.data.gouv.fr/fr/datasets/cameras-web-criter-de-la-metropole-de-lyon/"),
            ("Volcano cameras, New Zealand", "GeoNet, Earth Sciences New Zealand (CC BY 3.0 NZ). We acknowledge the New Zealand GeoNet programme and its sponsors NHC, Earth Sciences NZ, LINZ, NEMA and MBIE for providing data used here. Webcam images doi:10.21420/VQ6S-W222", "https://www.geonet.org.nz/data/types/camera"),
            ("Volcano cameras, Alaska and the US (opt-in, off)", "U.S. Geological Survey Ashcam (USGS pictures US public domain; FAA and partner cameras no stated license)", "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits"),
            ("Lightning", "NOAA GOES GLM (US public domain)", "https://registry.opendata.aws/noaa-goes/"),
            ("Lightning, Northern Europe", "Source: Finnish Meteorological Institute (FMI) open data, CC BY 4.0", "https://en.ilmatieteenlaitos.fi/open-data-licence"),
            ("Lightning, Denmark and nearby seas", "Source: Danish Meteorological Institute (DMI) open data, CC BY 4.0", "https://www.dmi.dk/friedata/dokumentation/terms-of-use"),
            ("Rain radar, US", "NOAA National Weather Service, MRMS radar mosaic (US public domain)", "https://www.weather.gov/disclaimer"),
            ("Wind", "Open-Meteo (CC BY 4.0; free API for non-commercial use)", "https://open-meteo.com/en/license"),
            ("Hurricane cones", "NOAA NHC (US public domain)", "https://www.nhc.noaa.gov/gis/"),
            ("Wildfire outlines (opt-in, off)", "National Interagency Fire Center (WFIGS); the layer states no license", "https://data-nifc.opendata.arcgis.com/datasets/nifc::wfigs-current-interagency-fire-perimeters/about"),
            ("Prohibited and restricted airspace, US", "Federal Aviation Administration, Aeronautical Information Services (\"for public use\"); not for navigation", "https://www.arcgis.com/home/item.html?id=dd0d1b726e504137ab3c41b21835d05b"),
            ("Rocket launches", "The Space Devs, Launch Library 2 (free to use)", "https://github.com/TheSpaceDevs/Tutorials/blob/main/faqs/faq_TSD.md"),
            ("Undersea cables, data centers", "© OpenStreetMap contributors (ODbL 1.0): a dated copy that ships with the app; the date is on each card", "https://www.openstreetmap.org/copyright"),
            ("Undersea cables on US charts", "NOAA Office of Coast Survey, ENC Direct to GIS (US public domain): only what OpenStreetMap lacks, a selection under the ODbL 1.0; not for navigation", "https://nauticalcharts.noaa.gov/learn/encdirect/"),
            ("Undersea cables, Europe (opt-in, off)", "EMODnet Human Activities (CC BY 4.0), data originator Cogea Srl, from Shom, SIGCables, BSH, CICA, University of Malta, Oil and Gas Authority and NVE; thinned, kept apart from OpenStreetMap", "https://emodnet.ec.europa.eu/en/human-activities"),
            ("Large dams, US", "National Inventory of Dams, U.S. Army Corps of Engineers; distributed by the Bureau of Transportation Statistics (\"available for unrestricted public use\")", "https://www.arcgis.com/home/item.html?id=7215635eed4241099d9b26a84ac9d6fa"),
            ("Conflict reports, machine-coded", "The GDELT Project, gdeltproject.org (\"available for unlimited and unrestricted use\"): coded by software from news articles, may be wrong. Names of people and groups are not read", "https://www.gdeltproject.org/about.html"),
            ("Shipwrecks", "Wikidata (CC0 1.0)", "https://www.wikidata.org/wiki/Wikidata:Licensing"),
            ("Shipwrecks, Europe", "EMODnet Human Activities (CC BY 4.0), data originator AND-International, from Shom, the National Monuments Service of Ireland, Historic England and the Oxford Roman Economy Project; only names, years and positions are kept", "https://emodnet.ec.europa.eu/en/human-activities"),
            ("Storm outlook, US", "NOAA Storm Prediction Center (US public domain)", "https://www.weather.gov/disclaimer"),
            ("Weather alert areas, US", "NOAA National Weather Service (US public domain); shapes simplified", "https://www.weather.gov/disclaimer"),
            ("Plate boundaries", "PB2002 by Peter Bird, GIS version by Hugo Ahlenius, Nordpil (ODC-By 1.0), thinned by this app", "https://github.com/fraxen/tectonicplates"),
            ("Places near home", "© OpenStreetMap contributors (ODbL 1.0), via Overpass", "https://www.openstreetmap.org/copyright"),
            ("Directions (opt-in, off)", "OSRM routing server run by FOSSGIS e.V., data © OpenStreetMap contributors (ODbL 1.0); fix the map: openstreetmap.org/fixthemap", "https://routing.openstreetmap.de/about.html"),
            ("Place and address search", "© OpenStreetMap contributors (ODbL 1.0), found with Photon by komoot; asked only when you press Enter on a place the built-in list lacks", "https://github.com/komoot/photon"),
            ("Subway, buses, radio (opt-in, off)", "MTA, MBTA and Radio Browser, each under its own terms; off unless you turn them on", ""),
            ("Close-up 3D city", "OpenFreeMap © OpenMapTiles Data from OpenStreetMap (ODbL 1.0)", "https://www.openstreetmap.org/copyright"),
            ("Real 3D buildings in Japan", "出典：国土交通省 PLATEAU 3D city models (PDL1.0, compatible with CC BY 4.0). Converted into simple meshes by this app, not made or checked by MLIT; model copyright: each city", "https://www.mlit.go.jp/plateau/site-policy/"),
            ("Real 3D buildings in North Rhine-Westphalia", "3D-Gebäudemodelle LoD2: Bezirksregierung Köln, Geobasis NRW (dl-de/zero-2-0). Converted into simple meshes by this app", "https://www.govdata.de/dl-de/zero-2-0"),
            ("Real 3D buildings in the Netherlands", "3DBAG by 3DGI and TU Delft (CC BY 4.0), from BAG and AHN. Converted into simple meshes by this app", "https://creativecommons.org/licenses/by/4.0/"),
            ("Real 3D buildings in Berlin", "3D-Gebäudemodelle LoD2: Geoportal Berlin (dl-de/zero-2-0). Converted into simple meshes by this app", "https://www.govdata.de/dl-de/zero-2-0"),
            ("Real 3D buildings in Bavaria", "3D-Gebäudemodelle (LoD2): Bayerische Vermessungsverwaltung – www.geodaten.bayern.de (CC BY 4.0). Converted into simple meshes by this app, data changed", "https://creativecommons.org/licenses/by/4.0/"),
            ("Real 3D buildings in Brandenburg", "3D-Gebäudemodelle LoD2: © GeoBasis-DE/LGB, dl-de/by-2-0 (Daten geändert: converted into simple meshes by this app)", "https://www.govdata.de/dl-de/by-2-0"),
            ("Real 3D buildings in Mecklenburg-Vorpommern", "3D-Gebäudemodelle LoD2: © GeoBasis-DE/M-V and the year of the data, shown on the map (CC BY 4.0). Converted into simple meshes by this app, data changed", "https://creativecommons.org/licenses/by/4.0/"),
            ("Real 3D buildings in New York City", "Source: NYC Open Data, BUILDING footprints by the NYC Office of Technology and Innovation (dataset 5zhs-2jue; no restrictions on use, NYC Admin. Code § 23-502(d)). Version: the day each square was fetched, shown on the map. Changed by this app: footprints stood up as blocks from ground elevation to roof height", "https://codelibrary.amlegal.com/codes/newyorkcity/latest/NYCadmin/0-0-0-204577"),
            ("Real 3D buildings in San Francisco", "Building Footprints: City and County of San Francisco, DataSF (ODC PDDL 1.0), with LiDAR heights. Stood up as blocks by this app", "https://opendatacommons.org/licenses/pddl/1-0/"),
            ("3D buildings in Hong Kong", "Buildings from the Lands Department, The Government of the Hong Kong SAR, through the CSDI Portal (free for commercial and non-commercial use with the source named; intellectual property of the Government and the relevant organisations). Footprints raised to their recorded heights by this app, data changed", "https://portal.csdi.gov.hk/csdi-webpage/doc/TNC"),
            ("3D buildings in France", "Source : IGN – BD TOPO® (Licence Ouverte / Open Licence 2.0), dated by the newest change among each square's buildings (BD TOPO's own modification dates), shown on the map. Stood up as blocks by this app, data changed", "https://www.etalab.gouv.fr/licence-ouverte-open-licence/"),
            ("3D buildings in Melbourne", "2023 Building Footprints: City of Melbourne (CC BY 4.0). Footprint parts stood up as blocks by this app, data changed", "https://creativecommons.org/licenses/by/4.0/"),
            ("3D buildings in Boston", "Boston Buildings with Roof Breaks: City of Boston Planning Department, Analyze Boston (ODC PDDL 1.0). Stood up as blocks by this app", "https://opendatacommons.org/licenses/pddl/1-0/"),
            ("3D buildings in Edmonton", "Rooflines (as of 2019): City of Edmonton, under the City of Edmonton Open Data Terms of Use. Stood up as blocks by this app; not endorsed by the City", "https://www.edmonton.ca/sites/default/files/public-files/assets/Web-version2.1-OpenDataAgreement.pdf"),
            ("3D buildings in Vienna", "Datenquelle: Stadt Wien – data.wien.gv.at, Baukörpermodell (CC BY 4.0). Building parts stood up as blocks from their lowest ground to their eaves by this app, data changed", "https://creativecommons.org/licenses/by/4.0/"),
            ("3D buildings in Belo Horizonte", "Edificação: Prefeitura de Belo Horizonte / Prodabel, dados.pbh.gov.br (Creative Commons Attribution), from the 2015 aerial survey. Stood up as blocks by this app, data changed", "https://dados.pbh.gov.br/dataset/edificacao"),
            ("Real 3D buildings in Zurich", "©swisstopo: swissBUILDINGS3D 3.0 Beta, Federal Office of Topography swisstopo (free use, commercial too, with the source named). Converted into simple meshes by this app, data changed", "https://www.swisstopo.admin.ch/ogd-conditions"),
            ("Close-up 3D ground", "Terrain Tiles on AWS (Mapzen / Tilezen Joerd, mixed open sources)", "https://github.com/tilezen/joerd/blob/master/docs/attribution.md"),
            ("Aerial photos (US), globe relief", "USDA, USGS The National Map: Orthoimagery (no use constraints). Globe relief and sea floor from the same Terrain Tiles on AWS as the close-up ground (ETOPO1 under the sea)", "https://catalog.data.gov/dataset/usgs-imagery-only-base-map-service-from-the-national-map"),
            ("3D vehicle models", "God's Eye View fleet models, MIT, Copyright (c) 2026 Bilawal Sidhu", "https://github.com/bilawalsidhu/gods-eye-view/blob/main/LICENSE"),
            ("Plane and ship symbols, extra looks and scopes", "Sprites cut from God's Eye View's plane and ship view sheets, and the Noir and Anime looks, satellite footprint, sun and moon ring, radar scope, cursor point and split-flap text ported from it (MIT, Copyright (c) 2026 Bilawal Sidhu)", "https://github.com/bilawalsidhu/gods-eye-view/blob/main/LICENSE"),
            ("Flood maps", "Copernicus Emergency Management Service, Rapid Mapping (free reuse with credit)", "https://mapping.emergency.copernicus.eu/terms-and-conditions/"),
            ("Country facts", "Natural Earth (public domain)", "https://www.naturalearthdata.com/about/terms-of-use/"),
            ("Speech to text (download on request)", "NVIDIA Parakeet TDT 0.6B v3 (CC BY 4.0); Moonshine base (MIT)", "https://creativecommons.org/licenses/by/4.0/"),
            ("Whisper (download on request)", "OpenAI Whisper base through whisper.cpp (MIT), in a separate helper program next to the app", "https://github.com/ggml-org/whisper.cpp/blob/master/LICENSE"),
            ("Read-aloud voice (download on request)", "Kokoro 82M v1.0 by hexgrad (Apache-2.0)", "https://huggingface.co/hexgrad/Kokoro-82M"),
            ("GPL-3.0 PART: words into sounds for Kokoro", "eSpeak NG, through its Rust port (GPL-3.0-or-later). It is built into copies with the Kokoro voice, so those copies are GPL-3.0 as a whole.", "https://github.com/espeak-ng/espeak-ng/blob/master/COPYING"),
            ("Space stations", "ISS and Tiangong models from the God's Eye View fleet (MIT), placed from CelesTrak orbit data", "https://github.com/bilawalsidhu/gods-eye-view/blob/main/LICENSE"),
            ("Shortwave receiver links", "ReceiverBook (OpenWebRX) and the rx-tx.info receiver map (KiwiSDR, WebSDR, OpenWebRX); links only", "https://rx-tx.info/map-sdr-points"),
            ("Ask box model (off, download on request)", "Qwen3 1.7B by the Qwen team (Apache-2.0)", "https://huggingface.co/Qwen/Qwen3-1.7B-GGUF"),
            ("Aurora and Kp", "NOAA Space Weather Prediction Center, OVATION aurora forecast and planetary K-index (US public domain)", "https://registry.opendata.aws/noaa-space-weather/"),
            ("Ocean buoys", "NOAA National Data Buoy Center, part of the National Weather Service (US public domain; some stations run by partners)", "https://www.weather.gov/disclaimer"),
            ("Volcano alerts, US", "USGS Volcano Hazards Program (US public domain)", "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits"),
            ("Volcanoes and felt quakes, New Zealand", "GeoNet, Earth Sciences New Zealand (CC BY 3.0 NZ). We acknowledge the New Zealand GeoNet programme and its sponsors NHC, Earth Sciences NZ, LINZ, NEMA and MBIE for providing data used here", "https://geonet.org.nz/policy"),
            ("Rivers in flood, US", "NOAA National Weather Service, National Water Prediction Service gauges (US public domain)", "https://www.weather.gov/disclaimer"),
            ("Flood warnings, England", "This uses Environment Agency flood and river level data from the real-time data API (Beta). Open Government Licence v3.0", "https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/"),
            ("Buses, trains and ferries, South East Queensland", "Translink, Queensland Government GTFS-realtime (CC BY 4.0)", "https://translink.com.au/about-translink/open-data/gtfs-rt"),
            ("Buses, trains and boats, Norway", "Data made available by Entur (NLOD)", "https://developer.entur.org/pages-intro-setup-and-access"),
            ("Buses, trams, metro, trains and ferries, Helsinki region", "© HSL, live GTFS-realtime (CC BY 4.0)", "https://www.hsl.fi/en/opendata"),
            ("Buses, trains and trams, Adelaide", "Adelaide Metro – Department for Infrastructure and Transport, South Australia (CC BY 4.0)", "https://data.sa.gov.au/data/dataset/adelaide-metro-real-time-passenger-information"),
            ("Buses and CTrains, Calgary", "Calgary Transit. Contains information licensed under the Open Government Licence – City of Calgary.", "https://data.calgary.ca/stories/s/Open-Calgary-Terms-of-Use/u45n-7awa"),
            ("Buses and ferries, Halifax", "Halifax Transit, Halifax Regional Municipality (Open Government Licence – Halifax)", "https://data-hrm.hub.arcgis.com/pages/open-data-licence"),
            ("Buses, trams and metros, Netherlands (opt-in, off)", "ND-OV open data (CC0) from the NDOV loket best-effort KV6 stream, as listed by GOVI", "https://govi.nu/realtime.html"),
            ("Bike share stations: Vancouver, Marseille", "Mobi by Rogers (Vancouver Bike Share) and levélo (Open Database License 1.0)", "https://opendatacommons.org/licenses/odbl/1-0/"),
            ("Bike share stations: Tokyo", "DOCOMO BIKESHARE, INC. / Association for Open Data of Public Transportation (CC BY 4.0); counts joined with their places by this app", "https://creativecommons.org/licenses/by/4.0/"),
            ("Bike share stations: Vienna, Zagreb, Gothenburg, Barcelona area", "WienMobil Rad, Bajs, Styr & Ställ and AMBici, through nextbike (CC0 1.0)", "https://creativecommons.org/publicdomain/zero/1.0/"),
            ("Bike share stations: Dublin, Lyon", "Source: JCDecaux (dublinbikes, Vélo'v), Licence Ouverte / Open Licence; each card gives the time of the last report", "https://developer.jcdecaux.com/files/Open-Licence-fr.pdf"),
            ("Wildlife sightings", "iNaturalist contributors: only records under CC0 1.0, CC BY 4.0 or CC BY-SA 4.0. Each card names the license and, where it asks for credit, the person. Changed by this app: places rounded to about 1 km, day only. Records whose place is hidden are left out", "https://www.inaturalist.org/pages/terms"),
            ("Street photos", "Panoramax contributors, through OpenStreetMap France (CC BY-SA 4.0) and IGN (Licence Ouverte 2.0). Asked only when you press STREET PHOTOS; each photo carries its author, license and date", "https://panoramax.fr/"),
            ("Satellite photos", "Contains modified Copernicus Sentinel data, with the year on each photo. Sentinel-2 true colour, found with Earth Search by Element 84 and read from the AWS open data bucket sentinel-cogs. Asked only when you press SAT PHOTO; cut out and fitted to the map by this app", globe_core::satshot::LICENSE_URL),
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
                    bits.push(backup_words(&s.backup));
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
/// A feed's backup as Feed Health shows it: the host of a backup address, or
/// the server's own words when the backup is not an address ("Tiles saved on
/// this computer").
pub fn backup_words(backup: &str) -> String {
    match host(backup) {
        Some(h) => format!("backup {h}"),
        None => format!("backup: {}", backup.to_lowercase()),
    }
}

pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let h = rest.split(['/', '?', '#']).next()?;
    (!h.is_empty()).then(|| h.to_string())
}

/// Compass word for a bearing.
pub fn compass(az: f64) -> &'static str {
    const W: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    W[(((az.rem_euclid(360.0) + 22.5) / 45.0) as usize) % 8]
}

fn item_mood(kind: &str) -> &'static str {
    match kind {
        "plane" | "ship" => "plane",
        "radio" | "place" => "neutral",
        "lightning" => "bad",
        "news" => "neutral",
        _ => "bad",
    }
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
        add(&prov, &el("span", "", &fmt::provenance(&s.source, s.fetched_at, now)));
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
        assert_eq!(super::backup_words("https://kev.example.org/x.json"), "backup kev.example.org");
        assert_eq!(super::backup_words("Tiles saved on this computer"), "backup: tiles saved on this computer");
        assert_eq!(super::compass(350.0), "N");
        assert_eq!(super::compass(225.0), "SW");
    }
}
