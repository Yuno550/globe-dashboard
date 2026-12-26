//! The command bar, the Ask box, voice in and out, map notes and saved scenes.
//!
//! Typed and spoken commands go through the same plain-Rust parser
//! (globe_core::command). Nothing here guesses with AI: the only AI is the
//! optional local model behind the Ask box, and only when the user turns it on.
//! Every answer is shown as plain text with where it came from.

use crate::{distance_km, listen, net, now, search, sleep, storage_get, storage_set, ui, window, App, Target};
use globe_core::command::{self, Command, Thing};
use globe_core::facts::{self, Facts};
use globe_core::model::GlobeData;
use globe_core::regions::{Patch, Regions};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// One saved camera spot for director mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    pub hdg: f64,
    pub tilt: f64,
    pub mode: usize,
}

/// A note pinned on the map (the voice whiteboard).
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub lat: f64,
    pub lon: f64,
    pub text: String,
}

#[derive(Default)]
pub struct Talk {
    pub facts: Option<Facts>,
    /// The Ask box answers questions. Off until the user turns it on.
    pub ask_on: bool,
    pub scenes: Vec<Scene>,
    /// Director mode: which scene is showing and when to move on.
    pub playing: Option<(usize, f64)>,
    pub notes: Vec<Note>,
    /// Recording from the microphone right now.
    pub listening: bool,
    pub stop_rec: bool,
    /// The server's voice and Ask status, as last read.
    pub voice: Option<serde_json::Value>,
    pub ask_model: Option<serde_json::Value>,
    /// The Kokoro read-aloud voice's status, as last read.
    pub speaker: Option<serde_json::Value>,
    /// The last typed place the built-in list doesn't have, for the answer's search button.
    pub place_q: String,
    /// Set when `place_q` should be looked up online now; `submit` or the button sends it.
    pub place_go: bool,
    /// The command came through the assistant, which never looks places up online.
    pub from_assistant: bool,
    /// Counts what was asked, so a late answer never moves the view after something newer.
    pub asked: u32,
    /// The results list shows online matches (they need OpenStreetMap's credit when picked).
    pub place_open: bool,
    /// Marks the online match the view flew to; never saved, gone with its answer or the next place.
    pub place_pin: Option<Note>,
    /// Country and US state borders, read the first time something is counted inside one.
    pub regions: Option<Rc<Regions>>,
}

/// What an online result is credited to, on every answer that uses one.
pub const PLACE_CREDIT: &str = "© OpenStreetMap contributors (ODbL), via Photon by komoot";

/// Online place search is on unless the user switched it off (web/places.js has the menu switch).
pub fn places_online() -> bool {
    storage_get("gd_places_online").as_deref() != Some("0")
}

thread_local! {
    /// The Kokoro voice is downloaded and built in, so answers are read with it.
    static KOKORO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const SCENE_MS: f64 = 8000.0;
const MAX_SCENES: usize = 30;

/// "Scene 4": the next number no saved scene has, so saving never writes over another one.
fn free_name(scenes: &[Scene]) -> String {
    let taken = |n: &str| scenes.iter().any(|s| s.name.eq_ignore_ascii_case(n));
    (scenes.len() + 1..).map(|i| format!("Scene {i}")).find(|n| !taken(n)).unwrap_or_default()
}

/// Adds a scene, in place of one with the same name. False when the list is full.
fn keep_scene(scenes: &mut Vec<Scene>, sc: Scene) -> bool {
    let same = |s: &Scene| s.name.to_lowercase() == sc.name.to_lowercase();
    if scenes.len() >= MAX_SCENES && !scenes.iter().any(same) {
        return false;
    }
    scenes.retain(|s| !same(s));
    scenes.push(sc);
    true
}

/// Whether the feed behind a count has data: false when it is down, off or still loading.
fn has_feed(d: &globe_core::model::GlobeData, what: Thing) -> bool {
    let keys: &[&str] = match what {
        Thing::Planes => &["planes", "opensky"],
        Thing::Ships => &["ships", "ships-no"],
        Thing::Quakes => &["quakes"],
        Thing::Lightning => &["lightning", "lightning-fmi", "lightning-dmi"],
        Thing::Fires => &["hazards"],
    };
    let mut known = keys.iter().filter_map(|k| d.sources.get(*k)).peekable();
    known.peek().is_none() || known.any(|s| matches!(s.status.as_str(), "ok" | "stale"))
}

/// What a count of none leaves open: planes and ships are only fetched around some places, so
/// an empty circle far from every one of them is a gap in the feed, not an empty sky.
fn none_but(what: Thing, nearest_km: Option<f64>, km: f64, miles: bool) -> String {
    let (one, feed) = match what {
        Thing::Planes => ("plane", "plane"),
        Thing::Ships => ("ship", "ship"),
        Thing::Lightning => return " The lightning feeds cover the Americas and northern Europe only.".into(),
        _ => return String::new(),
    };
    match nearest_km {
        Some(n) if n <= km + 300.0 => String::new(),
        Some(n) => {
            format!(" The {feed} feed doesn't cover everywhere, though: the nearest {one} it has is {} away.", crate::fmt::dist(n, miles))
        }
        None => format!(" The {feed} feed has none anywhere at the moment, though."),
    }
}

fn feed_name(what: Thing) -> &'static str {
    match what {
        Thing::Planes => "plane",
        Thing::Ships => "ship",
        Thing::Quakes => "earthquake",
        Thing::Lightning => "lightning",
        Thing::Fires => "wildfire",
    }
}

fn no_feed(what: Thing) -> String {
    let feed = feed_name(what);
    format!("The {feed} feed isn't loaded right now, so I can't count. Feed health in Tools says why.")
}

/// How many of a thing the globe has where `inside` says yes, its words for one and for more,
/// and who counted them.
fn tally(d: &GlobeData, what: Thing, t: f64, inside: &dyn Fn(f64, f64) -> bool) -> (usize, (&'static str, &'static str), String) {
    match what {
        Thing::Planes => (d.planes.iter().filter(|p| inside(p.lat, p.lon)).count(), ("plane", "planes"), d.planes_source.clone()),
        Thing::Ships => (d.ships.iter().filter(|s| inside(s.lat, s.lon)).count(), ("ship", "ships"), d.ships_source.clone()),
        Thing::Quakes => (
            // New Zealand's list goes back weeks.
            d.events.iter().filter(|e| e.kind == "quake" && t - e.t <= QUAKE_HOURS * 3_600_000.0 && inside(e.lat, e.lon)).count(),
            ("earthquake in the last day", "earthquakes in the last day"),
            "USGS and GeoNet (NZ)".to_string(),
        ),
        Thing::Lightning => (
            d.strikes.iter().filter(|s| t - s[0] < 15.0 * 60_000.0 && inside(s[1], s[2])).count(),
            ("lightning flash in the last 15 minutes", "lightning flashes in the last 15 minutes"),
            "NOAA GOES, FMI open data and DMI open data lightning".to_string(),
        ),
        Thing::Fires => (
            d.events.iter().filter(|e| e.kind == "hazard" && e.title.to_lowercase().contains("fire") && inside(e.lat, e.lon)).count(),
            ("wildfire", "wildfires"),
            "NASA EONET".to_string(),
        ),
    }
}

fn say(n: usize, noun: (&str, &str)) -> String {
    format!("{} {}", globe_core::geo::commas(n as f64), if n == 1 { noun.0 } else { noun.1 })
}

/// What a count inside borders leaves out, whatever the number: no feed here sees everything.
fn in_but(what: Thing, borders: bool) -> &'static str {
    match what {
        Thing::Planes => " The plane feed only looks around some places, so there may be more.",
        Thing::Ships if borders => {
            " Borders follow the coast, so ships out at sea aren't in it, and the ship feed covers only some waters."
        }
        Thing::Ships => " The ship feed covers only some waters, so there may be more.",
        Thing::Lightning => " The lightning feeds cover the Americas and northern Europe only.",
        _ => "",
    }
}

/// The USGS feed the app reads holds one day.
const QUAKE_HOURS: f64 = 24.0;

/// "today", "in the last hour", "in the last 6 hours".
fn quake_span(hours: f64) -> String {
    if hours >= QUAKE_HOURS {
        "today".into()
    } else if hours <= 1.0 {
        "in the last hour".into()
    } else {
        format!("in the last {hours} hours")
    }
}

fn clean(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control() && *c != '|').take(n).collect::<String>().trim().to_string()
}

impl Talk {
    pub fn load() -> Talk {
        let mut t = Talk { ask_on: storage_get("gd_ask_on").as_deref() == Some("1"), ..Default::default() };
        for line in storage_get("gd_scenes").unwrap_or_default().lines() {
            let p: Vec<&str> = line.split('|').collect();
            if p.len() == 7 {
                let n: Vec<f64> = p[1..6].iter().filter_map(|x| x.parse().ok()).collect();
                if n.len() == 5 && n.iter().all(|x| x.is_finite()) {
                    t.scenes.push(Scene {
                        name: clean(p[0], 40),
                        lat: n[0],
                        lon: n[1],
                        zoom: n[2],
                        hdg: n[3],
                        tilt: n[4],
                        mode: p[6].parse().unwrap_or(0).min(crate::ui::MODES.len() - 1),
                    });
                }
            }
        }
        for line in storage_get("gd_notes").unwrap_or_default().lines() {
            let p: Vec<&str> = line.splitn(3, '|').collect();
            if let [la, lo, text] = p[..] {
                if let (Ok(lat), Ok(lon)) = (la.parse::<f64>(), lo.parse::<f64>()) {
                    t.notes.push(Note { lat, lon, text: clean(text, 120) });
                }
            }
        }
        t
    }

    pub(crate) fn save(&self) {
        let s: Vec<String> = self
            .scenes
            .iter()
            .map(|s| format!("{}|{:.5}|{:.5}|{:.3}|{:.1}|{:.1}|{}", s.name, s.lat, s.lon, s.zoom, s.hdg, s.tilt, s.mode))
            .collect();
        storage_set("gd_scenes", &s.join("\n"));
        let n: Vec<String> = self.notes.iter().map(|n| format!("{:.5}|{:.5}|{}", n.lat, n.lon, n.text)).collect();
        storage_set("gd_notes", &n.join("\n"));
    }
}

/// Short names people say for big cities that the place list spells out.
const NICKNAMES: &[(&str, &str)] = &[
    ("nyc", "new york"),
    ("new york city", "new york"),
    ("la", "los angeles"),
    ("sf", "san francisco"),
    ("dc", "washington"),
    ("philly", "philadelphia"),
    ("vegas", "las vegas"),
    ("rio", "rio de janeiro"),
    ("uk", "united kingdom"),
    ("usa", "united states"),
    ("us", "united states"),
    ("the us", "united states"),
    ("america", "united states"),
    ("uae", "united arab emirates"),
];

fn no_inside(name: &str) -> String {
    format!("I can't tell what is inside \"{name}\": its edges cross, or it reaches too far round the globe.")
}

impl App {
    /// A place by name or "lat, lon": where it is, a good zoom, and its name.
    pub(crate) fn find_place(&self, q: &str) -> Option<(f64, f64, f64, String)> {
        let q = q.trim().trim_end_matches(['?', '.', '!']).trim();
        let q = NICKNAMES.iter().find(|(k, _)| *k == q.to_lowercase()).map(|(_, v)| *v).unwrap_or(q);
        let hit = search::find(q, &self.countries, &self.states, &self.cities, 1).into_iter().next()?;
        Some((hit.lat, hit.lon, hit.zoom, hit.name))
    }

    fn home(&self) -> (f64, f64, String) {
        self.data.as_ref().map(|d| (d.home.lat, d.home.lon, d.home.name.clone())).unwrap_or((40.71, -74.01, "home".into()))
    }

    /// Shows an answer under the command bar, and says it out loud if it was asked out loud.
    pub(crate) fn answer(&mut self, text: &str, source: &str, spoken: bool) {
        self.ui.show_answer(text, source, &[]);
        if spoken {
            speak(text);
        }
    }

    fn answer_with(&mut self, text: &str, source: &str, acts: &[(&str, &str)], spoken: bool) {
        self.ui.show_answer(text, source, acts);
        if spoken {
            speak(text);
        }
    }

    /// Runs a parsed command. Returns false when it needs the server (the Ask model).
    fn run(&mut self, cmd: Command, spoken: bool) -> Option<String> {
        match cmd {
            Command::FlyTo(place) => match self.find_place(&place) {
                Some((lat, lon, zoom, name)) => {
                    self.aim(&name);
                    self.fly_to(lat, lon, zoom);
                    self.answer(&format!("Flying to {name}."), "", spoken);
                }
                None => self.place_miss(&place, spoken),
            },
            Command::CountNear { what, place, km } => {
                let (lat, lon, name) = match &place {
                    Some(p) => match self.find_place(p) {
                        Some((la, lo, _, n)) => (la, lo, n),
                        None => {
                            self.answer(&format!("I couldn't find \"{}\" in the place list.", clean(p, 60)), "", spoken);
                            return None;
                        }
                    },
                    None => self.home(),
                };
                let Some(d) = self.data.clone() else {
                    self.answer("The live data hasn't arrived yet.", "", spoken);
                    return None;
                };
                let miles = self.miles();
                if !has_feed(&d, what) {
                    self.answer(&no_feed(what), "", spoken);
                    return None;
                }
                let (n, noun, src) = tally(&d, what, now(), &|la, lo| distance_km(lat, lon, la, lo) <= km);
                let dist = crate::fmt::dist(km, miles);
                let mut text = format!("{} within {dist} of {name} right now.", say(n, noun));
                if n == 0 {
                    let far = |la: f64, lo: f64| distance_km(lat, lon, la, lo);
                    let nearest = match what {
                        Thing::Planes => d.planes.iter().map(|p| far(p.lat, p.lon)).min_by(f64::total_cmp),
                        Thing::Ships => d.ships.iter().map(|s| far(s.lat, s.lon)).min_by(f64::total_cmp),
                        _ => None,
                    };
                    text.push_str(&none_but(what, nearest, km, miles));
                }
                if d.recorded_at > 0.0 {
                    text.push_str(&format!(" This is a recording from {}, not live.", crate::fmt::utc_stamp(d.recorded_at)));
                }
                self.open_near(lat, lon, &name, km);
                self.fly_to(lat, lon, self.view.zoom.max(5.0));
                self.answer(&text, &src, spoken);
            }
            Command::CountIn { what, place } => return self.count_in(what, place, spoken),
            Command::BiggestQuake { hours } => {
                let Some(d) = &self.data else { return None };
                let since = now() - hours.min(QUAKE_HOURS) * 3_600_000.0;
                let best = d
                    .events
                    .iter()
                    .filter(|e| e.kind == "quake" && e.t >= since)
                    .max_by(|a, b| a.value.partial_cmp(&b.value).unwrap_or(std::cmp::Ordering::Equal))
                    .cloned();
                let span = quake_span(hours);
                let short = if hours > QUAKE_HOURS { "The earthquake feed only goes back one day. " } else { "" };
                match best {
                    Some(e) => {
                        let mag = e.value.map(|m| format!("M{m:.1}")).unwrap_or_default();
                        let ago = crate::fmt::ago(now(), e.t);
                        let text = format!("{short}The biggest quake {span} is {mag}, {}, {ago}.", e.place.trim());
                        let src = e.source.clone();
                        self.select(&e.id, true);
                        self.answer(&text, &src, spoken);
                    }
                    None => self.answer(&format!("{short}No earthquakes on the globe {span}."), "USGS", spoken),
                }
            }
            Command::LatestKev => {
                let Some(d) = &self.data else { return None };
                let kev = d.side.iter().filter(|s| s.source == "CISA KEV").max_by(|a, b| a.t.partial_cmp(&b.t).unwrap()).cloned();
                match kev {
                    Some(k) => {
                        let text =
                            format!("Newest on CISA's must-fix list: {}, {}. Added {}.", k.title, k.sub, crate::fmt::ago(now(), k.t));
                        self.answer(&text, "CISA KEV", spoken);
                    }
                    None => self.answer("Nothing new on CISA's must-fix list this week.", "CISA KEV", spoken),
                }
            }
            Command::Mode(m) => {
                self.set_mode(m as usize);
                self.answer(&format!("Switched to {}.", ui::MODES[self.mode].to_lowercase()), "", spoken);
            }
            Command::Layer { key: globe_core::command::MIL_ONLY, on } => {
                self.set_mil_only(on);
                self.answer(if on { "Showing military flights only." } else { "Showing all flights." }, "", spoken);
            }
            Command::Layer { key, on } => {
                if self.off.contains(key) == on {
                    self.toggle_layer(key);
                }
                let name = ui::LAYERS.iter().find(|l| l.0 == key).map(|l| l.1).unwrap_or(key);
                self.answer(&format!("{} {}.", name, if on { "on" } else { "off" }), "", spoken);
            }
            Command::Zoom(f) => {
                let (la, lo, z) = (self.view.lat, self.view.lon, self.view.zoom);
                self.fly_to(la, lo, z * f);
                self.ui.hide_answer();
            }
            Command::Reset => {
                self.reset();
                self.ui.hide_answer();
            }
            Command::Home => {
                let (la, lo, _) = self.home();
                self.fly_to(la, lo, self.view.zoom.max(6.0));
                self.ui.hide_answer();
            }
            Command::Spin(on) => {
                self.spin = on;
                if let Some(b) = self.ui.button("spin") {
                    ui::set_class(b, "on", on);
                }
                self.ui.hide_answer();
            }
            Command::Quiet(q) => {
                self.set_quiet(q);
                self.ui.hide_answer();
            }
            Command::Track(name) => {
                let q = name.trim().to_lowercase().replace(' ', "");
                let Some(d) = &self.data else { return None };
                let plane = d.planes.iter().find(|p| p.cs.trim().to_lowercase() == q || p.id.to_lowercase() == q).map(|p| p.id.clone());
                let ship = d.ships.iter().find(|s| s.name.trim().to_lowercase().replace(' ', "") == q || s.id == q).map(|s| s.id.clone());
                if let Some(id) = plane {
                    self.select_plane(&id, false);
                    self.track(Target::Plane(id));
                    self.ui.hide_answer();
                } else if let Some(id) = ship {
                    self.select_ship(&id, false);
                    self.track(Target::Ship(id));
                    self.ui.hide_answer();
                } else {
                    self.answer(&format!("No plane or ship called \"{}\" on the globe right now.", clean(&name, 30)), "", spoken);
                }
            }
            Command::StopTracking => {
                self.untrack();
                self.ui.hide_answer();
            }
            Command::Cam(mode) => {
                if self.sel_plane.is_none() {
                    if let Some(Target::Plane(id)) = self.target.clone() {
                        self.sel_plane = Some(id);
                    }
                }
                if self.sel_plane.is_some() {
                    self.start_cam(mode);
                    self.ui.hide_answer();
                } else {
                    self.answer("Pick a plane first, or say \"track\" and its call sign.", "", spoken);
                }
            }
            Command::Station(which) => {
                let id = self
                    .data
                    .as_ref()
                    .and_then(|d| d.sats.iter().find(|s| crate::models::for_station(&s.name) == Some(which)).map(|s| s.id));
                match id {
                    Some(id) if self.ground.is_some() => {
                        self.select_sat(id);
                        self.start_station_cam();
                        self.ui.hide_answer();
                    }
                    Some(id) => {
                        self.select_sat(id);
                        self.track(crate::track::Target::Sat(id));
                        self.answer("The station view needs WebGL2, so the globe follows it from above instead.", "", spoken);
                    }
                    None => {
                        let name = if which == "iss" { "The ISS" } else { "Tiangong" };
                        self.answer(&format!("{name} isn't in the satellite data right now."), "", spoken);
                    }
                }
            }
            Command::SaveScene(name) => {
                let v = &self.view;
                let name = if name.trim().is_empty() { free_name(&self.talk.scenes) } else { clean(&name, 40) };
                let sc = Scene { name: name.clone(), lat: v.lat, lon: v.lon, zoom: v.zoom, hdg: v.hdg, tilt: v.tilt, mode: self.mode };
                if !keep_scene(&mut self.talk.scenes, sc) {
                    self.answer(&format!("Not saved: {MAX_SCENES} scenes is the most. Delete one under Scenes first."), "", spoken);
                    return None;
                }
                self.talk.save();
                let n = self.talk.scenes.len();
                self.answer(&format!("Saved \"{name}\". {n} scene{} saved.", if n == 1 { "" } else { "s" }), "", spoken);
            }
            Command::PlayScenes => {
                if self.talk.scenes.is_empty() {
                    self.answer("No scenes saved yet. Say \"save scene\" and a name.", "", spoken);
                } else {
                    self.talk.playing = Some((usize::MAX, 0.0));
                    self.answer("Playing your scenes. Say \"stop scenes\" or press Esc to stop.", "", spoken);
                }
            }
            Command::StopScenes => {
                self.talk.playing = None;
                self.ui.hide_answer();
            }
            Command::Note(text) => {
                let (la, lo) = (self.view.lat, self.view.lon);
                self.talk.notes.push(Note { lat: la, lon: lo, text: clean(&text, 120) });
                if self.talk.notes.len() > 50 {
                    self.talk.notes.remove(0);
                }
                self.talk.save();
                self.answer("Pinned your note here. Say \"clear notes\" to remove them.", "", spoken);
            }
            Command::ClearNotes => {
                self.talk.notes.clear();
                self.talk.save();
                self.answer("Notes cleared.", "", spoken);
            }
            Command::Help => {
                let text = format!("Try: {}.", command::HELP.join(" · "));
                self.answer(&text, "", false);
            }
            Command::Ask(q) => return self.ask(&q, spoken),
            Command::Unknown(q) => {
                // Not a command: treat it as a place search, like before.
                if let Some(h) = self
                    .hits
                    .first()
                    .cloned()
                    .or_else(|| search::find(&q, &self.countries, &self.states, &self.cities, 1).into_iter().next())
                {
                    self.aim(&h.name);
                    self.fly_to(h.lat, h.lon, h.zoom);
                    self.ui.hide_answer();
                } else if !spoken && search::looks_like_address(&q) {
                    self.place_miss(&q, spoken);
                } else if self.talk.ask_on {
                    return self.ask(&q, spoken);
                } else if !spoken && places_online() {
                    self.talk.place_q = clean(&q, 160);
                    self.answer_with(
                        "I didn't catch that. Type \"help\" to see what I understand, or look it up as a place online.",
                        "",
                        &[("place-go", "SEARCH ONLINE")],
                        spoken,
                    );
                } else {
                    self.answer("I didn't catch that. Type \"help\" to see what I understand.", "", spoken);
                }
            }
        }
        None
    }

    /// Counts inside a drawn area, a country or a US state. Any other place has no borders here,
    /// so it is counted around instead, and the answer says so.
    fn count_in(&mut self, what: Thing, place: String, spoken: bool) -> Option<String> {
        let drawn = self.drawn_area(&place);
        let regions = self.talk.regions.clone();
        let region = regions.as_ref().filter(|_| drawn.is_none()).and_then(|r| r.find(&search::norm(&place)));
        if drawn.is_none() && region.is_none() {
            return self.run(Command::CountNear { what, place: Some(place), km: 100.0 }, spoken);
        }
        let Some(d) = self.data.clone() else {
            self.answer("The live data hasn't arrived yet.", "", spoken);
            return None;
        };
        if !has_feed(&d, what) {
            self.answer(&no_feed(what), "", spoken);
            return None;
        }
        let (n, noun, src, name, at) = if let Some((name, patch, lat, lon)) = drawn {
            let Some(patch) = patch else {
                self.answer(&no_inside(&name), "", spoken);
                return None;
            };
            let (n, noun, src) = tally(&d, what, now(), &|la, lo| patch.holds(la, lo));
            (n, noun, src, format!("your area \"{name}\""), (lat, lon, self.view.zoom))
        } else {
            let r = region?;
            let (n, noun, src) = tally(&d, what, now(), &|la, lo| r.holds(la, lo));
            let (lat, lon, reach) = r.middle();
            (n, noun, format!("{src}; borders from Natural Earth"), r.title(), (lat, lon, (0.75 / reach).clamp(1.0, 400.0)))
        };
        let borders = src.contains("Natural Earth");
        let mut text = format!("{} in {name} right now.{}", say(n, noun), in_but(what, borders));
        if d.recorded_at > 0.0 {
            text.push_str(&format!(" This is a recording from {}, not live.", crate::fmt::utc_stamp(d.recorded_at)));
        }
        self.aim(&name);
        self.fly_to(at.0, at.1, at.2);
        self.answer(&text, &src, spoken);
        None
    }

    /// COUNT INSIDE on a drawn area: everything that can be counted, in one answer.
    pub(crate) fn count_drawn(&mut self, name: &str, patch: Option<Patch>) {
        let Some(patch) = patch else { return self.answer(&no_inside(name), "", false) };
        let Some(d) = self.data.clone() else { return self.answer("The live data hasn't arrived yet.", "", false) };
        let all = [Thing::Planes, Thing::Ships, Thing::Quakes, Thing::Lightning, Thing::Fires];
        let (have, not): (Vec<Thing>, Vec<Thing>) = all.into_iter().partition(|w| has_feed(&d, *w));
        let mut src: Vec<String> = Vec::new();
        let counts: Vec<String> = have
            .iter()
            .map(|w| {
                let (n, noun, from) = tally(&d, *w, now(), &|la, lo| patch.holds(la, lo));
                src.extend((!from.is_empty()).then_some(from));
                say(n, noun)
            })
            .collect();
        let mut text =
            format!("Inside \"{name}\" right now: {}.", if counts.is_empty() { "nothing to count".into() } else { counts.join(", ") });
        if !not.is_empty() {
            let names: Vec<&str> = not.iter().map(|w| feed_name(*w)).collect();
            text.push_str(&format!(" Not loaded, so not counted: {}.", names.join(", ")));
        }
        text.push_str(" The plane, ship and lightning feeds don't cover everywhere, so there may be more.");
        if d.recorded_at > 0.0 {
            text.push_str(&format!(" This is a recording from {}, not live.", crate::fmt::utc_stamp(d.recorded_at)));
        }
        self.answer(&text, &src.join("; "), false);
    }

    /// A place the built-in list doesn't have. Typed ones are looked up online, if
    /// that's on, and the answer says so; spoken ones never are, since speech can be misheard,
    /// and neither are the assistant's.
    fn place_miss(&mut self, place: &str, spoken: bool) {
        let name = clean(place, 60);
        if spoken || self.talk.from_assistant {
            self.answer(&format!("I couldn't find \"{name}\" in the place list. Type it in the search bar to search online."), "", spoken);
            return;
        }
        self.talk.place_q = clean(place, 160);
        if places_online() {
            self.talk.place_go = true;
        } else {
            self.answer_with(
                &format!("I couldn't find \"{name}\" in the place list. Online place search is off."),
                "",
                &[("place-go", "TURN ON AND SEARCH ONLINE")],
                spoken,
            );
        }
    }

    /// Takes the list of online matches away, if it is up: it covers much of a small screen.
    pub(crate) fn drop_matches(&mut self) {
        if std::mem::take(&mut self.talk.place_open) {
            ui::clear(&self.ui.results);
            self.hits.clear();
        }
    }

    /// The answer of an online search: flies to the best match and lists the others.
    fn place_found(&mut self, q: &str, mut hits: Vec<search::Hit>) {
        // More rows than this would cover the middle of the view, where the place is.
        hits.truncate(3);
        let off = [("place-off", "TURN OFF ONLINE SEARCH")];
        let Some(h) = hits.first().cloned() else {
            self.answer_with(&format!("Nothing found online for \"{}\".", clean(q, 60)), PLACE_CREDIT, &off, false);
            return;
        };
        self.aim(&h.name);
        self.fly_to(h.lat, h.lon, h.zoom);
        self.talk.place_pin = Some(Note { lat: h.lat, lon: h.lon, text: clean(&h.name, 60) });
        let place = if h.sub.is_empty() { h.name.clone() } else { format!("{}, {}", h.name, h.sub) };
        let more = if hits.len() > 1 { " Other matches are in the list." } else { "" };
        self.answer_with(&format!("Found online. Flying to {place}.{more}"), PLACE_CREDIT, &off, false);
        if hits.len() > 1 {
            self.ui.show_results(&hits);
            self.hits = hits;
            self.talk.place_open = true;
        }
    }

    /// Layer 1 of the Ask box: bundled facts. Returns the question when it
    /// should go on to the local model (Layer 2), if that's switched on.
    fn ask(&mut self, q: &str, spoken: bool) -> Option<String> {
        if !self.talk.ask_on {
            self.answer_with(
                "The Ask box is off. Turn it on to get answers from country facts, and from a small local model if you add one.",
                "",
                &[("ask-on", "TURN ON")],
                spoken,
            );
            return None;
        }
        if let Some(a) = self.talk.facts.as_ref().and_then(|f| f.answer(q)) {
            self.answer(&a.text, &a.source, spoken);
            return None;
        }
        let model_ready = self.talk.ask_model.as_ref().and_then(|v| v.get("ready")).and_then(|v| v.as_bool()) == Some(true);
        if model_ready {
            self.ui.show_answer("Thinking on this computer…", "", &[]);
            return Some(q.to_string());
        }
        self.answer_with(
            "I only know country facts and what's on the globe. Add the small local model in Voice and Ask to answer other questions.",
            facts::SOURCE,
            &[("voice-panel", "VOICE AND ASK")],
            spoken,
        );
        None
    }

    /// Director mode: moves to the next saved scene every few seconds.
    pub(crate) fn tick_scenes(&mut self, t: f64) {
        let Some((i, next)) = self.talk.playing else { return };
        if t < next {
            return;
        }
        let n = self.talk.scenes.len();
        if n == 0 {
            self.talk.playing = None;
            return;
        }
        let i = if i == usize::MAX { 0 } else { (i + 1) % n };
        let s = self.talk.scenes[i].clone();
        self.set_mode(s.mode);
        self.fly_full(s.lat, s.lon, s.zoom, s.hdg, s.tilt);
        self.note(&format!("SCENE {} OF {} · {}", i + 1, n, s.name.to_uppercase()));
        self.talk.playing = Some((i, t + SCENE_MS));
    }
}

/// Runs what was typed or said. Async only when the local model has to answer.
pub fn submit(app: &Rc<RefCell<App>>, text: &str, spoken: bool) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let cmd = command::parse(text);
    if matches!(cmd, Command::CountIn { .. }) && app.borrow().talk.regions.is_none() {
        wasm_bindgen_futures::spawn_local(load_regions(app.clone(), text.to_string(), spoken));
        return;
    }
    let pending = {
        let mut a = app.borrow_mut();
        a.talk.asked += 1;
        if matches!(cmd, Command::FlyTo(_) | Command::ClearNotes | Command::Home | Command::Reset) {
            a.talk.place_pin = None;
        }
        // Matches of the last online search are not what this one is about.
        a.drop_matches();
        a.run(cmd, spoken)
    };
    if std::mem::take(&mut app.borrow_mut().talk.place_go) {
        search_online(app);
    }
    if let Some(q) = pending {
        wasm_bindgen_futures::spawn_local(ask_model(app.clone(), q, spoken));
    }
}

/// Reads the borders, then runs the count that needs them, unless something newer was asked.
async fn load_regions(app: Rc<RefCell<App>>, text: String, spoken: bool) {
    let n = {
        let mut a = app.borrow_mut();
        a.talk.asked += 1;
        a.talk.asked
    };
    let got = net::get_text("/data/regions.txt").await;
    {
        let mut a = app.borrow_mut();
        match got {
            Ok((200, t)) => a.talk.regions = Some(Rc::new(Regions::parse(&t))).filter(|r| !r.is_empty()),
            _ => a.talk.regions = None,
        }
        if a.talk.asked != n {
            return;
        }
        if a.talk.regions.is_none() {
            a.answer("The borders didn't load, so I can't count inside a place. Try again, or ask \"near\" instead of \"in\".", "", spoken);
            return;
        }
    }
    submit(&app, &text, spoken);
}

/// Looks the last missed place up online (POST /api/places) and says that it does.
pub fn search_online(app: &Rc<RefCell<App>>) {
    let (q, n) = {
        let mut a = app.borrow_mut();
        let q = a.talk.place_q.clone();
        if q.is_empty() {
            return;
        }
        a.talk.asked += 1;
        a.ui.show_answer(&format!("\"{}\" isn't in the built-in place list. Searching online with Photon…", clean(&q, 60)), "", &[]);
        (q, a.talk.asked)
    };
    let app = app.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let body = serde_json::json!({ "q": q }).to_string();
        let r = net::post_body("/api/places", "application/json", body.as_bytes()).await;
        let mut a = app.borrow_mut();
        if a.talk.asked != n {
            return;
        }
        let v: serde_json::Value = r.as_ref().ok().and_then(|(_, b)| serde_json::from_str(b).ok()).unwrap_or_default();
        match r {
            Ok((200, _)) => a.place_found(&q, search::online_hits(&v)),
            _ => {
                let why = v.get("error").and_then(|e| e.as_str()).unwrap_or("the program didn't answer");
                a.answer(&format!("The online place search didn't work: {}.", clean(why, 160)), "", false);
            }
        }
    });
}

async fn ask_model(app: Rc<RefCell<App>>, q: String, spoken: bool) {
    let body = serde_json::json!({ "q": q }).to_string();
    let r = net::post_body("/api/ask", "application/json", body.as_bytes()).await;
    let mut a = app.borrow_mut();
    match r {
        Ok((200, b)) => {
            let v: serde_json::Value = serde_json::from_str(&b).unwrap_or_default();
            let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
            let src = v.get("source").and_then(|t| t.as_str()).unwrap_or("local model").to_string();
            let text = if text.is_empty() { "The local model gave no answer.".to_string() } else { text };
            // Plain text only, with the warning the model's answers always carry.
            a.answer(&format!("{text} (May be wrong: a small model on this computer wrote this.)"), &src, spoken);
        }
        _ => a.answer("The local model didn't answer. Check Voice and Ask in Tools.", "", spoken),
    }
}

/// Says text out loud: with the Kokoro voice when it is downloaded, else the
/// browser's own voice (on this computer for most systems).
pub fn speak(text: &str) {
    if KOKORO.with(|k| k.get()) {
        let text = text.to_string();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = speak_kokoro(&text).await {
                web_sys::console::warn_1(&format!("Kokoro voice: {e}; using the browser's voice").into());
                speak_browser(&text);
            }
        });
        return;
    }
    speak_browser(text);
}

thread_local! {
    static PLAYER: RefCell<Option<(web_sys::AudioContext, Option<web_sys::AudioBufferSourceNode>)>> = const { RefCell::new(None) };
}

async fn speak_kokoro(text: &str) -> Result<(), String> {
    let body = serde_json::json!({ "text": text.chars().take(1500).collect::<String>() }).to_string();
    let wav = net::post_for_bytes("/api/speak", &body).await?;
    let ctx = PLAYER.with(|p| {
        let mut p = p.borrow_mut();
        if p.is_none() {
            *p = web_sys::AudioContext::new().ok().map(|c| (c, None));
        }
        p.as_ref().map(|(c, _)| c.clone())
    });
    let ctx = ctx.ok_or("no audio")?;
    let arr = js_sys::Uint8Array::from(wav.as_slice());
    let promise = ctx.decode_audio_data(&arr.buffer()).map_err(|_| "couldn't read the audio")?;
    let buf: web_sys::AudioBuffer =
        wasm_bindgen_futures::JsFuture::from(promise).await.map_err(|_| "couldn't read the audio")?.dyn_into().map_err(|_| "bad audio")?;
    let src = ctx.create_buffer_source().map_err(|_| "no audio")?;
    src.set_buffer(Some(&buf));
    src.connect_with_audio_node(&ctx.destination()).map_err(|_| "no audio")?;
    // A new answer cuts off the one still playing.
    PLAYER.with(|p| {
        if let Some((_, old)) = p.borrow_mut().as_mut() {
            if let Some(o) = old.take() {
                #[allow(deprecated)]
                o.stop().ok();
            }
            *old = Some(src.clone());
        }
    });
    if let Ok(s) = window().speech_synthesis() {
        s.cancel();
    }
    #[allow(deprecated)]
    let played = src.start();
    played.map_err(|_| "couldn't play".to_string())
}

fn speak_browser(text: &str) {
    let Ok(synth) = window().speech_synthesis() else { return };
    let Ok(u) = web_sys::SpeechSynthesisUtterance::new_with_text(text) else { return };
    u.set_rate(1.05);
    synth.cancel();
    synth.speak(&u);
}

// ---------------------------------------------------------------- voice in

/// Linear resampling to 16 kHz mono, which the speech models expect.
pub fn to_16k(input: &[f32], rate: f64) -> Vec<f32> {
    if (rate - 16_000.0).abs() < 1.0 || input.is_empty() {
        return input.to_vec();
    }
    let step = rate / 16_000.0;
    let n = (input.len() as f64 / step) as usize;
    (0..n)
        .map(|i| {
            let x = i as f64 * step;
            let j = x.floor() as usize;
            let f = (x - j as f64) as f32;
            let a = input[j.min(input.len() - 1)];
            let b = input[(j + 1).min(input.len() - 1)];
            a + (b - a) * f
        })
        .collect()
}

/// Records from the microphone until `max_ms` passes or the user presses
/// the mic again. Audio stays in memory and goes only to our own server.
pub async fn record(app: &Rc<RefCell<App>>, max_ms: f64) -> Result<Vec<f32>, String> {
    let err = |e: JsValue| e.as_string().unwrap_or_else(|| "microphone error".into());
    let md = window().navigator().media_devices().map_err(|_| "This browser can't use a microphone here.".to_string())?;
    let c = web_sys::MediaStreamConstraints::new();
    c.set_audio(&JsValue::TRUE);
    let p = md.get_user_media_with_constraints(&c).map_err(err)?;
    let stream: web_sys::MediaStream =
        wasm_bindgen_futures::JsFuture::from(p).await.map_err(|_| "The microphone wasn't allowed.".to_string())?.dyn_into().map_err(err)?;
    let ctx = web_sys::AudioContext::new().map_err(err)?;
    let rate = ctx.sample_rate() as f64;
    let src = ctx.create_media_stream_source(&stream).map_err(err)?;
    let proc =
        ctx.create_script_processor_with_buffer_size_and_number_of_input_channels_and_number_of_output_channels(4096, 1, 1).map_err(err)?;
    let buf = Rc::new(RefCell::new(Vec::<f32>::new()));
    let b2 = buf.clone();
    let cb = Closure::<dyn FnMut(web_sys::AudioProcessingEvent)>::new(move |e: web_sys::AudioProcessingEvent| {
        if let Ok(ib) = e.input_buffer() {
            if let Ok(ch) = ib.get_channel_data(0) {
                b2.borrow_mut().extend_from_slice(&ch);
            }
        }
    });
    proc.set_onaudioprocess(Some(cb.as_ref().unchecked_ref()));
    let s_node: &web_sys::AudioNode = src.as_ref();
    s_node.connect_with_audio_node(proc.as_ref()).map_err(err)?;
    let p_node: &web_sys::AudioNode = proc.as_ref();
    p_node.connect_with_audio_node(ctx.destination().as_ref()).map_err(err)?;
    let t0 = now();
    app.borrow_mut().talk.stop_rec = false;
    while now() - t0 < max_ms && !app.borrow().talk.stop_rec {
        sleep(100).await;
    }
    proc.set_onaudioprocess(None);
    drop(cb);
    for t in stream.get_tracks().iter() {
        if let Ok(t) = t.dyn_into::<web_sys::MediaStreamTrack>() {
            t.stop();
        }
    }
    ctx.close().ok();
    let samples = buf.borrow().clone();
    Ok(to_16k(&samples, rate))
}

fn f32_bytes(s: &[f32]) -> Vec<u8> {
    s.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Sends 16 kHz audio to the server's local speech model and returns the words.
pub async fn transcribe(samples: &[f32]) -> Result<String, String> {
    match net::post_body("/api/voice/stt", "application/octet-stream", &f32_bytes(samples)).await? {
        (200, b) => {
            let v: serde_json::Value = serde_json::from_str(&b).map_err(|_| "bad answer".to_string())?;
            Ok(v.get("text").and_then(|t| t.as_str()).unwrap_or("").trim().to_string())
        }
        (_, b) => Err(if b.len() < 200 { b } else { "The speech model failed.".into() }),
    }
}

/// The mic button: local model if one is installed, otherwise the browser's
/// speech service (after a one-time warning), otherwise the typed bar.
pub async fn listen_once(app: Rc<RefCell<App>>) {
    if app.borrow().talk.listening {
        app.borrow_mut().talk.stop_rec = true;
        return;
    }
    refresh_voice(&app).await;
    let local = app.borrow().talk.voice.as_ref().and_then(|v| v.get("ready")).and_then(|v| v.as_bool()) == Some(true);
    if local {
        set_listening(&app, true);
        let r = record(&app, 8000.0).await;
        set_listening(&app, false);
        match r {
            Ok(s) if s.len() > 4000 => {
                app.borrow().ui.show_answer("Listening done. Working out the words on this computer…", "", &[]);
                match transcribe(&s).await {
                    Ok(t) if !t.is_empty() => {
                        app.borrow().ui.search.set_value(&t);
                        submit(&app, &t, true);
                    }
                    Ok(_) => app.borrow_mut().answer("I didn't hear any words.", "", false),
                    Err(e) => app.borrow_mut().answer(&format!("Speech model error: {e}"), "", false),
                }
            }
            Ok(_) => app.borrow_mut().answer("That was too short. Press the mic, talk, then press it again.", "", false),
            Err(e) => app.borrow_mut().answer(&e, "", false),
        }
        return;
    }
    if !has_web_speech() {
        app.borrow_mut().answer_with(
            "No speech model is installed and this browser has no speech service. You can type commands, or add a free local model in Voice and Ask.",
            "",
            &[("voice-panel", "VOICE AND ASK")],
            false,
        );
        return;
    }
    if storage_get("gd_webspeech_ok").as_deref() != Some("1") {
        app.borrow_mut().answer_with(
            "No local speech model yet. The browser's speech service can listen instead, but Chrome sends your voice to Google (Safari to Apple). A free local model keeps it on this computer.",
            "",
            &[("webspeech-ok", "USE BROWSER SPEECH"), ("voice-panel", "GET LOCAL MODEL")],
            false,
        );
        return;
    }
    web_speech(app);
}

fn has_web_speech() -> bool {
    let w = window();
    ["SpeechRecognition", "webkitSpeechRecognition"]
        .iter()
        .any(|k| js_sys::Reflect::get(&w, &JsValue::from_str(k)).is_ok_and(|v| v.is_function()))
}

/// The browser's speech service (not on this computer in most browsers).
pub fn web_speech(app: Rc<RefCell<App>>) {
    let w = window();
    let ctor = ["SpeechRecognition", "webkitSpeechRecognition"]
        .iter()
        .find_map(|k| js_sys::Reflect::get(&w, &JsValue::from_str(k)).ok().filter(|v| v.is_function()));
    let Some(ctor) = ctor else { return };
    let Ok(rec) = js_sys::Reflect::construct(ctor.unchecked_ref(), &js_sys::Array::new()) else { return };
    let set = |k: &str, v: &JsValue| {
        js_sys::Reflect::set(&rec, &JsValue::from_str(k), v).ok();
    };
    set("lang", &JsValue::from_str(&window().navigator().language().unwrap_or_else(|| "en-US".into())));
    set("interimResults", &JsValue::FALSE);
    set("maxAlternatives", &JsValue::from_f64(1.0));
    let a = app.clone();
    let on_result = Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| {
        // event.results[0][0].transcript
        let text = js_sys::Reflect::get(&e, &"results".into())
            .and_then(|r| js_sys::Reflect::get(&r, &0.into()))
            .and_then(|r| js_sys::Reflect::get(&r, &0.into()))
            .and_then(|r| js_sys::Reflect::get(&r, &"transcript".into()))
            .ok()
            .and_then(|t| t.as_string())
            .unwrap_or_default();
        if !text.is_empty() {
            a.borrow().ui.search.set_value(&text);
            submit(&a, &text, true);
        }
    });
    let a = app.clone();
    let on_end = Closure::<dyn FnMut(JsValue)>::new(move |_| set_listening(&a, false));
    set("onresult", on_result.as_ref());
    set("onend", on_end.as_ref());
    set("onerror", on_end.as_ref());
    on_result.forget();
    on_end.forget();
    if let Ok(start) = js_sys::Reflect::get(&rec, &"start".into()) {
        if let Ok(f) = start.dyn_into::<js_sys::Function>() {
            if f.call0(&rec).is_ok() {
                set_listening(&app, true);
            }
        }
    }
}

fn set_listening(app: &Rc<RefCell<App>>, on: bool) {
    let mut a = app.borrow_mut();
    a.talk.listening = on;
    ui::set_class(&a.ui.mic, "on", on);
    a.ui.mic.set_title(if on { "Listening… press again to stop" } else { "Talk to the globe" });
    if on {
        a.ui.show_answer("Listening…", "", &[]);
    }
}

/// Reads what the server can do for voice and the Ask model.
pub async fn refresh_voice(app: &Rc<RefCell<App>>) {
    let v = match net::get_text("/api/voice/status").await {
        Ok((200, b)) => serde_json::from_str(&b).ok(),
        _ => None,
    };
    let m = match net::get_text("/api/ask/status").await {
        Ok((200, b)) => serde_json::from_str(&b).ok(),
        _ => None,
    };
    let k = match net::get_text("/api/speak/status").await {
        Ok((200, b)) => serde_json::from_str::<serde_json::Value>(&b).ok(),
        _ => None,
    };
    let ready = k.as_ref().and_then(|k| k.get("ready")).and_then(|r| r.as_bool()) == Some(true);
    KOKORO.with(|c| c.set(ready));
    let mut a = app.borrow_mut();
    a.talk.voice = v;
    a.talk.ask_model = m;
    a.talk.speaker = k;
}

/// The Voice and Ask drawer.
pub async fn open_panel(app: Rc<RefCell<App>>) {
    refresh_voice(&app).await;
    let a = app.borrow();
    a.ui.show_voice_panel(a.talk.voice.as_ref(), a.talk.ask_model.as_ref(), a.talk.speaker.as_ref(), a.talk.ask_on);
}

/// Model download, delete and the 3-second mic test, then redraws the panel.
pub async fn model_action(app: Rc<RefCell<App>>, act: String, id: String) {
    let path = match act.as_str() {
        "voice-get" => format!("/api/voice/download?id={}", net::encode(&id)),
        "voice-del" => format!("/api/voice/delete?id={}", net::encode(&id)),
        "voice-use" => format!("/api/voice/use?id={}", net::encode(&id)),
        "ask-get" => "/api/ask/download".to_string(),
        "ask-del" => "/api/ask/delete".to_string(),
        "speak-get" => "/api/speak/download".to_string(),
        "speak-del" => "/api/speak/delete".to_string(),
        "speak-test" => {
            speak("Hello. This is the Kokoro voice, running on this computer.");
            return;
        }
        "voice-test" => {
            app.borrow().ui.show_answer("Mic test: say something for 3 seconds…", "", &[]);
            set_listening(&app, true);
            let r = record(&app, 3000.0).await;
            set_listening(&app, false);
            let msg = match r {
                Ok(s) => {
                    let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                    if peak < 0.01 {
                        "Mic test: I heard almost nothing. Check the microphone in your system settings.".to_string()
                    } else {
                        match transcribe(&s).await {
                            Ok(t) if !t.is_empty() => format!("Mic test heard: \"{}\"", clean(&t, 200)),
                            Ok(_) => "Mic test: sound came through, but no words were recognised.".into(),
                            Err(e) => format!("Mic test: sound came through. The speech model said: {e}"),
                        }
                    }
                }
                Err(e) => format!("Mic test: {e}"),
            };
            app.borrow_mut().answer(&msg, "", false);
            return;
        }
        _ => return,
    };
    if act.ends_with("-del") && !window().confirm_with_message("Delete this model from this computer?").unwrap_or(false) {
        return;
    }
    let r = net::post(&path).await;
    if let Ok((code, body)) = r {
        if code != 200 {
            app.borrow_mut().note(&clean(&body.to_uppercase(), 90));
        }
    }
    // Downloads run on the server; keep the panel fresh while one is going.
    for _ in 0..600 {
        open_panel(app.clone()).await;
        let busy = {
            let a = app.borrow();
            let dl = |v: &Option<serde_json::Value>| v.as_ref().and_then(|v| v.get("downloading")).is_some_and(|d| !d.is_null());
            dl(&a.talk.voice) || dl(&a.talk.ask_model) || dl(&a.talk.speaker)
        };
        if !busy || a_panel_closed(&app) {
            break;
        }
        sleep(1500).await;
    }
}

fn a_panel_closed(app: &Rc<RefCell<App>>) -> bool {
    app.borrow().ui.drawer.class_list().contains("hidden")
}

/// Wires the mic button.
pub fn wire(app: &Rc<RefCell<App>>) {
    let mic = app.borrow().ui.mic.clone();
    let a = app.clone();
    listen::<web_sys::MouseEvent>(mic.as_ref(), "click", move |e| {
        e.stop_propagation();
        wasm_bindgen_futures::spawn_local(listen_once(a.clone()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_to_16k() {
        let x: Vec<f32> = (0..48_000).map(|i| i as f32 / 48_000.0).collect();
        let y = to_16k(&x, 48_000.0);
        assert_eq!(y.len(), 16_000);
        assert!((y[8000] - 0.5).abs() < 0.001);
        assert_eq!(to_16k(&x[..10], 16_000.0).len(), 10);
    }

    fn scene(name: &str) -> Scene {
        Scene { name: name.into(), lat: 0.0, lon: 0.0, zoom: 1.0, hdg: 0.0, tilt: 0.0, mode: 0 }
    }

    #[test]
    fn a_new_scene_never_replaces_or_loses_another() {
        let mut list = vec![scene("Scene 2"), scene("Scene 3")];
        assert_eq!(free_name(&list), "Scene 4", "Scene 1 was deleted; Scene 3 is still in use");
        assert!(keep_scene(&mut list, scene("scene 2")), "the same name saves over it");
        assert_eq!(list.len(), 2);
        let mut full: Vec<Scene> = (0..MAX_SCENES).map(|i| scene(&format!("s{i}"))).collect();
        assert!(!keep_scene(&mut full, scene("one more")), "said, not silently dropped");
        assert!(keep_scene(&mut full, scene("S5")) && full.len() == MAX_SCENES);
    }

    #[test]
    fn a_count_of_none_says_what_the_feed_covers() {
        let gap = none_but(Thing::Planes, Some(900.0), 100.0, false);
        assert!(gap.contains("doesn't cover everywhere") && gap.contains("900 KM"), "{gap}");
        assert_eq!(none_but(Thing::Planes, Some(150.0), 100.0, false), "", "planes just outside: the sky here really is empty");
        assert!(none_but(Thing::Ships, None, 100.0, false).contains("none anywhere"));
        assert!(none_but(Thing::Lightning, None, 100.0, false).contains("Americas"));
        let mut d = globe_core::model::GlobeData::default();
        assert!(has_feed(&d, Thing::Planes), "no status at all is no reason to refuse");
        let mut put = |k: &str, status: &str| {
            d.sources.insert(k.into(), globe_core::model::SourceStatus { status: status.into(), ..Default::default() });
            has_feed(&d, Thing::Planes)
        };
        assert!(!put("planes", "error"));
        assert!(!put("opensky", "off"));
        assert!(put("planes", "ok"));
    }

    #[test]
    fn counts_only_what_is_inside() {
        let plane = |lat, lon| globe_core::model::Plane { lat, lon, ..Default::default() };
        let d = GlobeData { planes: vec![plane(39.74, -104.99), plane(35.0, -105.0)], ..Default::default() };
        let r = Regions::parse(include_str!("../../../web/data/regions.txt"));
        let inside = |q: &str| tally(&d, Thing::Planes, 0.0, &|la, lo| r.find(q).unwrap().holds(la, lo)).0;
        assert_eq!((inside("colorado"), inside("new mexico"), inside("us"), inside("canada")), (1, 1, 2, 0));
        assert_eq!((say(1, ("plane", "planes")), say(1234, ("plane", "planes"))), ("1 plane".into(), "1,234 planes".into()));
        // Places in the country list whose short names the border file has to know too.
        for q in ["Côte d'Ivoire", "Timor-Leste", "Guinea-Bissau", "Czechia", "São Tomé and Principe", "Bosnia and Herzegovina"] {
            assert!(r.find(&search::norm(q)).is_some(), "{q}");
        }
        assert!(in_but(Thing::Ships, true).contains("coast") && in_but(Thing::Quakes, true).is_empty());
    }

    #[test]
    fn quake_spans_in_words() {
        assert_eq!((quake_span(24.0), quake_span(168.0)), ("today".to_string(), "today".to_string()));
        assert_eq!((quake_span(1.0), quake_span(6.0)), ("in the last hour".to_string(), "in the last 6 hours".to_string()));
    }

    #[test]
    fn notes_and_scenes_drop_bars_and_control_characters() {
        assert_eq!(clean("a|b\nc", 10), "abc");
        assert_eq!(clean("  x  ", 10), "x");
    }
}
