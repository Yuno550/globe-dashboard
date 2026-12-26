//! The command bar: plain words in, one action out. No AI: a fixed set of
//! phrasings, matched in order. The same parser serves typed commands and
//! spoken ones (after speech-to-text).

/// Things that can be counted near a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Planes,
    Ships,
    Quakes,
    Lightning,
    Fires,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Move the camera to a place found by name or "lat, lon".
    FlyTo(String),
    /// Count things within `km` of a place (None means around home).
    CountNear {
        what: Thing,
        place: Option<String>,
        km: f64,
    },
    /// Count things inside a country, a US state or an area the person drew. Any other place
    /// is counted around, as CountNear does.
    CountIn {
        what: Thing,
        place: String,
    },
    /// The strongest earthquake in the last `hours`.
    BiggestQuake {
        hours: f64,
    },
    /// The newest entry in CISA's Known Exploited Vulnerabilities list.
    LatestKev,
    /// Sensor look: 0 normal, 1 night vision, 2 thermal, 3 CRT, 4 tactical, 5 noir, 6 anime.
    Mode(u8),
    /// Show or hide a layer by its key in the layer list.
    Layer {
        key: &'static str,
        on: bool,
    },
    /// Zoom by a factor (2.0 is in, 0.5 is out).
    Zoom(f64),
    Reset,
    Home,
    Spin(bool),
    Quiet(bool),
    /// Follow a plane or ship by call sign, name or id.
    Track(String),
    StopTracking,
    /// "chase" or "cockpit".
    Cam(&'static str),
    /// Ride alongside a space station: "iss" or "tiangong".
    Station(&'static str),
    SaveScene(String),
    PlayScenes,
    StopScenes,
    /// Pin a note at the middle of the screen.
    Note(String),
    ClearNotes,
    /// Something to look up in the Ask box.
    Ask(String),
    Help,
    Unknown(String),
}

/// Words dropped from the start and the end of a phrase, as often as they come
/// ("can you please ...", "... right now, please").
const LEADS: &[&str] =
    &["hey globe", "ok globe", "okay globe", "globe", "please", "can you", "could you", "would you", "i want to", "let's", "lets"];
const TAILS: &[&str] = &[" please", " for me", " right now", " now"];

/// Lower case, spaces squeezed, edge punctuation removed, a few spoken
/// fillers dropped ("please", "can you", "hey globe").
pub fn normalize(s: &str) -> String {
    let mut t: String = s
        .chars()
        // Phones type a curly apostrophe ("where’s"), and some pages a real minus sign.
        .map(|c| match c {
            '’' | '‘' => '\'',
            '−' => '-',
            c => c,
        })
        .map(|c| if c.is_alphanumeric() || " .,-'°/".contains(c) { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    // A minus at the start stays when it belongs to a number: "-33.86, 151.21" is in the south.
    t = t.trim_end_matches(|c: char| ".,'- ".contains(c)).trim_start_matches(|c: char| ".,' ".contains(c)).to_string();
    if !t.strip_prefix('-').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit() || c == '.')) {
        t = t.trim_start_matches(|c: char| ".,'- ".contains(c)).to_string();
    }
    while let Some(r) = LEADS.iter().find_map(|l| t.strip_prefix(l).filter(|r| r.starts_with([' ', ',']))) {
        t = r.trim_start_matches([' ', ',']).to_string();
    }
    while let Some(r) = TAILS.iter().find_map(|x| t.strip_suffix(x)) {
        t = r.trim_end_matches([' ', ',', '.']).to_string();
    }
    t
}

fn after<'a>(t: &'a str, heads: &[&str]) -> Option<&'a str> {
    heads.iter().find_map(|h| t.strip_prefix(h)).map(str::trim).filter(|r| !r.is_empty())
}

const MODES: &[(&str, u8)] = &[
    ("normal", 0),
    ("regular", 0),
    ("day", 0),
    ("night vision", 1),
    ("nvg", 1),
    ("night", 1),
    ("thermal", 2),
    ("heat", 2),
    ("infrared", 2),
    ("crt", 3),
    ("retro", 3),
    ("tactical", 4),
    ("black and white", 4),
    // Two more looks from God's Eye View.
    ("flir", 2),
    ("noir", 5),
    ("film noir", 5),
    ("anime", 6),
    ("cartoon", 6),
];

/// Spoken layer names to layer keys.
const LAYERS: &[(&str, &str)] = &[
    ("headlines", "news"),
    ("news", "news"),
    ("earthquakes", "quake"),
    ("quakes", "quake"),
    ("fires", "hazard"),
    ("wildfires", "hazard"),
    ("fires and volcanoes", "hazard"),
    ("hurricanes", "storm"),
    ("storms", "storm"),
    ("typhoons", "storm"),
    ("cyclones", "storm"),
    ("tsunamis", "tsunami"),
    ("tsunami", "tsunami"),
    ("tsunami messages", "tsunami"),
    ("weather alerts", "wxalert"),
    ("weather warnings", "wxalert"),
    ("canada alerts", "wxalert"),
    ("europe alerts", "wxalert"),
    ("air quality", "air"),
    ("pollution", "air"),
    ("river floods", "river"),
    ("rivers", "river"),
    ("flood warnings", "river"),
    // "Volcanoes" means the volcano alert layer (USGS, GeoNet); fires are the EONET layer.
    ("volcanoes", "volcano"),
    ("volcano alerts", "volcano"),
    ("volcanos", "volcano"),
    ("volcano", "volcano"),
    ("aurora", "aurora"),
    ("northern lights", "aurora"),
    ("southern lights", "aurora"),
    ("buoys", "buoy"),
    ("ocean buoys", "buoy"),
    ("launches", "launch"),
    ("rocket launches", "launch"),
    ("rockets", "launch"),
    ("airspace", "airspace"),
    ("restricted airspace", "airspace"),
    ("airport weather", "metar"),
    ("metar", "metar"),
    ("metars", "metar"),
    ("flight hazards", "avhaz"),
    ("flight hazard areas", "avhaz"),
    ("sigmets", "avhaz"),
    ("turbulence", "avhaz"),
    ("floods", "flood"),
    ("flood maps", "flood"),
    ("weather", "weather"),
    ("alerts", "alert"),
    ("satellites", "sats"),
    ("sats", "sats"),
    ("planes", "planes"),
    ("flights", "planes"),
    ("plane emergencies", "squawk"),
    ("gps interference", "gnss"),
    ("gps jamming", "gnss"),
    ("gnss interference", "gnss"),
    // A filter on the planes layer, not a layer of its own.
    ("military flights only", MIL_ONLY),
    ("military planes only", MIL_ONLY),
    ("only military flights", MIL_ONLY),
    ("military filter", MIL_ONLY),
    ("emergencies", "squawk"),
    ("squawks", "squawk"),
    ("aircraft", "planes"),
    ("ships", "ships"),
    ("boats", "ships"),
    ("lightning", "lightning"),
    ("clouds", "clouds"),
    ("radar", "radar"),
    ("rain radar", "radar"),
    ("rain", "radar"),
    ("wind", "wind"),
    ("storm cones", "cones"),
    ("cones", "cones"),
    ("trains", "transit"),
    ("buses", "transit"),
    ("transit", "transit"),
    ("places", "places"),
    ("bikes", "bikes"),
    ("bike share", "bikes"),
    ("bike stations", "bikes"),
    ("undersea cables", "cables"),
    ("submarine cables", "cables"),
    ("cables", "cables"),
    ("data centers", "datacenters"),
    ("data centres", "datacenters"),
    ("dams", "dams"),
    ("conflict reports", "conflict"),
    ("conflicts", "conflict"),
    ("conflict", "conflict"),
    ("shipwrecks", "wrecks"),
    ("wrecks", "wrecks"),
    ("storm outlook", "outlook"),
    ("alert areas", "usalerts"),
    ("weather alert areas", "usalerts"),
    ("plate boundaries", "plates"),
    ("tectonic plates", "plates"),
    ("plates", "plates"),
    ("wildlife", "wildlife"),
    ("wildlife sightings", "wildlife"),
    ("animals", "wildlife"),
    ("animal sightings", "wildlife"),
    ("radio", "radio"),
    ("radios", "radio"),
    ("cameras", "cams"),
    ("camera", "cams"),
    ("traffic cameras", "cams"),
    ("road cameras", "cams"),
    ("boxes", "boxes"),
    ("detection boxes", "boxes"),
    ("borders", "borders"),
    ("labels", "labels"),
    ("names", "labels"),
    ("place names", "labels"),
    ("grid", "grid"),
];

/// The key of the "Military flights only" switch.
pub const MIL_ONLY: &str = "mil-only";

/// Every layer key that has a spoken name (each layer in the list needs one).
pub fn layer_keys() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = LAYERS.iter().map(|(_, k)| *k).collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn layer_key(s: &str) -> Option<&'static str> {
    let s = s.trim().trim_start_matches("the ").trim_end_matches(" layer").trim();
    LAYERS.iter().find(|(n, _)| *n == s).map(|(_, k)| *k)
}

fn thing(s: &str) -> Option<Thing> {
    let s = s.trim();
    Some(match s {
        "planes" | "flights" | "aircraft" | "airplanes" | "jets" | "plane" | "flight" => Thing::Planes,
        "ships" | "boats" | "vessels" | "ship" => Thing::Ships,
        "quakes" | "earthquakes" | "quake" | "earthquake" => Thing::Quakes,
        "lightning" | "lightning strikes" | "strikes" => Thing::Lightning,
        "fires" | "wildfires" | "fire" => Thing::Fires,
        _ => return None,
    })
}

/// Reads "within 50 km", "in 30 miles" and similar at the end of a phrase.
fn radius(s: &str) -> (String, Option<f64>) {
    let words: Vec<&str> = s.split_whitespace().collect();
    for i in 0..words.len() {
        if matches!(words[i], "within" | "in" | "inside") && i + 2 <= words.len() {
            let num = words.get(i + 1).copied().unwrap_or("");
            let num = num.replace(',', "");
            let num = num.as_str();
            let (n, unit) = match num.find(|c: char| c.is_alphabetic()) {
                Some(p) if p > 0 => (&num[..p], Some(&num[p..])),
                _ => (num, words.get(i + 2).copied()),
            };
            if let Ok(v) = n.parse::<f64>() {
                let km = match unit {
                    Some("mi" | "mile" | "miles") => v * 1.609_344,
                    Some("nm" | "nmi" | "nautical") => v * 1.852,
                    Some("m" | "meter" | "meters" | "metre" | "metres") => v / 1000.0,
                    _ => v,
                };
                if km > 0.0 && km <= 5000.0 {
                    return (words[..i].join(" "), Some(km));
                }
            }
        }
    }
    (s.to_string(), None)
}

/// The time a phrase asks about, in hours: "last 48 hours", "past 3 days", "this week". A day
/// when it names none, and None for longer than live feeds go back ("ever", "this year").
fn span_hours(words: &[&str]) -> Option<f64> {
    if words.iter().any(|w| matches!(*w, "ever" | "history" | "recorded" | "year" | "years" | "decade" | "century")) {
        return None;
    }
    for (i, w) in words.iter().enumerate() {
        let unit = match *w {
            "hour" | "hours" => 1.0,
            "day" | "days" => 24.0,
            "week" | "weeks" => 24.0 * 7.0,
            "month" | "months" => 24.0 * 30.0,
            _ => continue,
        };
        let n = i.checked_sub(1).and_then(|j| words[j].parse::<f64>().ok()).filter(|n| *n > 0.0 && *n <= 1000.0);
        return Some(unit * n.unwrap_or(1.0));
    }
    Some(24.0)
}

fn is_question(t: &str) -> bool {
    ["what ", "what's ", "whats ", "who ", "how ", "which ", "where ", "when ", "why ", "is ", "are ", "tell me "]
        .iter()
        .any(|p| t.starts_with(p))
        || t.ends_with('?')
}

pub fn parse(input: &str) -> Command {
    let t = normalize(input);
    if t.is_empty() {
        return Command::Unknown(String::new());
    }
    let t = t.trim_end_matches('?').trim().to_string();
    let t = t.as_str();

    if matches!(t, "help" | "commands" | "what can you do" | "what can i say") {
        return Command::Help;
    }
    if matches!(t, "reset" | "reset view" | "reset the view" | "whole world" | "show the whole world" | "zoom all the way out") {
        return Command::Reset;
    }
    if matches!(t, "go home" | "home" | "take me home" | "fly home") {
        return Command::Home;
    }
    if matches!(t, "zoom in" | "closer" | "get closer") {
        return Command::Zoom(2.0);
    }
    if matches!(t, "zoom out" | "further" | "farther" | "back up") {
        return Command::Zoom(0.5);
    }
    if matches!(t, "spin" | "start spinning" | "spin the globe" | "rotate") {
        return Command::Spin(true);
    }
    if matches!(t, "stop spinning" | "stop the spin" | "stop rotating") {
        return Command::Spin(false);
    }
    if matches!(t, "quiet" | "quiet mode" | "be quiet" | "mute alerts" | "hush") {
        return Command::Quiet(true);
    }
    if matches!(t, "unmute alerts" | "alerts on" | "quiet off" | "stop quiet mode") {
        return Command::Quiet(false);
    }
    if matches!(t, "stop tracking" | "stop following" | "let go" | "untrack" | "exit camera" | "leave cockpit") {
        return Command::StopTracking;
    }
    // The person's own words come before anything looked for inside a phrase: "note ISS pass
    // at 9" is a note, not a trip to the ISS.
    if let Some(r) =
        after(t, &["save scene as ", "save scene ", "save this scene as ", "save this view as ", "save view as ", "save view "])
    {
        return Command::SaveScene(r.to_string());
    }
    if matches!(t, "save scene" | "save this scene" | "save this view" | "save view") {
        return Command::SaveScene(String::new());
    }
    if matches!(t, "clear notes" | "clear the notes" | "erase notes" | "clear whiteboard" | "clear the board" | "wipe the board") {
        return Command::ClearNotes;
    }
    if let Some(r) = after(t, &["note ", "add note ", "add a note ", "write ", "mark here ", "mark "]) {
        return Command::Note(r.to_string());
    }
    if t.contains("cockpit") {
        return Command::Cam("cockpit");
    }
    if t.contains("chase cam") || t.contains("chase view") || t.contains("chase camera") || t == "chase" {
        return Command::Cam("chase");
    }
    if t.contains("tiangong") || t.contains("chinese space station") || t.contains("tianhe") {
        return Command::Station("tiangong");
    }
    let words: Vec<&str> = t.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    if words.contains(&"iss") || t.contains("international space station") || t == "station view" || t == "space station" {
        return Command::Station("iss");
    }
    if matches!(t, "play scenes" | "director mode" | "director" | "play director" | "play the tour" | "tour") {
        return Command::PlayScenes;
    }
    if matches!(t, "stop scenes" | "stop director" | "stop the tour" | "stop tour") {
        return Command::StopScenes;
    }
    // Looks.
    for (name, m) in MODES {
        let named = [
            format!("switch to {name}"),
            format!("{name} mode"),
            format!("go {name}"),
            format!("{name} view"),
            format!("change to {name}"),
            format!("turn on {name}"),
        ];
        if t == *name || named.iter().any(|n| t == n || t == format!("{n} mode")) {
            return Command::Mode(*m);
        }
    }

    // Layers.
    for (heads, on) in [
        (&["show me ", "show ", "turn on ", "enable ", "display "][..], true),
        (&["hide ", "turn off ", "disable ", "remove ", "no more "][..], false),
    ] {
        if let Some(r) = after(t, heads) {
            if let Some(k) = layer_key(r) {
                return Command::Layer { key: k, on };
            }
        }
    }
    for suffix in [" on", " off"] {
        if let Some(r) = t.strip_suffix(suffix) {
            if let Some(k) = layer_key(r) {
                return Command::Layer { key: k, on: suffix == " on" };
            }
        }
    }

    // "turn off thermal", "night vision off": back to the plain picture.
    if let Some(r) = after(t, &["turn off ", "switch off ", "disable ", "exit ", "leave ", "stop "]).or_else(|| t.strip_suffix(" off")) {
        let look = r.trim_start_matches("the ").trim_end_matches(" mode").trim_end_matches(" view").trim_end_matches(" look");
        if MODES.iter().any(|(n, m)| *m > 0 && *n == look) {
            return Command::Mode(0);
        }
    }

    // "how many flights near NYC", "count ships near Helsinki within 50 km".
    // The longer "count the " goes first: "count " alone leaves "the planes", which is no thing.
    if let Some(r) = after(t, &["how many ", "count the ", "count ", "number of "]) {
        let r = r.trim_end_matches(" are there").trim_end_matches(" are flying");
        for sep in [" near ", " around ", " over ", " close to ", " by ", " inside ", " in "] {
            if let Some((a, b)) = r.split_once(sep) {
                let a = a.trim_end_matches(" there").trim_end_matches(" flying").trim_end_matches(" are").trim_end_matches(" is").trim();
                if let Some(w) = thing(a) {
                    let (place, km) = radius(b.trim_end_matches(" are there").trim());
                    let place = place.trim();
                    let place = if matches!(place, "me" | "here" | "home" | "my home" | "my house" | "us" | "the air" | "the sky") {
                        None
                    } else {
                        Some(place.to_string())
                    };
                    if let (" over " | " inside " | " in ", Some(p), None) = (sep, &place, km) {
                        return Command::CountIn { what: w, place: p.clone() };
                    }
                    return Command::CountNear { what: w, place, km: km.unwrap_or(100.0) };
                }
            }
        }
        if let Some(w) = thing(r.trim_end_matches(" near me").trim_end_matches(" nearby").trim_end_matches(" around me").trim()) {
            return Command::CountNear { what: w, place: None, km: 100.0 };
        }
    }

    // Biggest quake.
    if (t.contains("biggest") || t.contains("largest") || t.contains("strongest") || t.contains("worst")) && t.contains("quake") {
        // The live feeds don't hold history: that's a question, not a pin.
        let Some(hours) = span_hours(&words) else { return Command::Ask(t.to_string()) };
        return Command::BiggestQuake { hours };
    }
    if words.contains(&"kev")
        || words.contains(&"kevs")
        || ((t.contains("latest") || t.contains("newest") || t.contains("last")) && t.contains("exploited"))
    {
        return Command::LatestKev;
    }

    if let Some(r) = after(t, &["track ", "follow ", "chase "]) {
        return Command::Track(r.to_string());
    }
    if let Some(r) = after(
        t,
        &[
            "fly to ",
            "go to ",
            "take me to ",
            "zoom to ",
            "zoom in on ",
            "show me ",
            "find ",
            "where is ",
            "where's ",
            "wheres ",
            "center on ",
            "look at ",
        ],
    ) {
        if !is_question(t) || t.starts_with("where") {
            return Command::FlyTo(r.to_string());
        }
    }
    if is_question(t) {
        return Command::Ask(t.to_string());
    }
    Command::Unknown(t.to_string())
}

/// Lines for the help card.
pub const HELP: &[&str] = &[
    "fly to Tokyo",
    "fly to 350 5th Ave, New York (addresses are looked up online)",
    "how many flights near NYC",
    "how many ships near Helsinki within 50 km",
    "how many planes in Texas / in France / in Area 1 (an area you drew)",
    "biggest quake today",
    "latest CISA KEV",
    "switch to thermal",
    "show lightning / hide clouds",
    "zoom in / zoom out / go home / reset",
    "track UAL123 / chase cam / cockpit / stop tracking",
    "show the ISS / Tiangong (station view)",
    "save scene Harbor / play scenes / stop scenes",
    "note check this storm / clear notes",
    "what is the population of Japan (Ask box)",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spec_examples_parse() {
        assert_eq!(parse("Fly to Tokyo"), Command::FlyTo("tokyo".into()));
        assert_eq!(parse("how many flights near NYC"), Command::CountNear { what: Thing::Planes, place: Some("nyc".into()), km: 100.0 });
        assert_eq!(parse("Biggest quake today?"), Command::BiggestQuake { hours: 24.0 });
        assert_eq!(parse("latest CISA KEV"), Command::LatestKev);
        assert_eq!(parse("switch to thermal"), Command::Mode(2));
        assert_eq!(parse("switch to noir"), Command::Mode(5));
        assert_eq!(parse("anime mode"), Command::Mode(6));
        assert_eq!(parse("flir"), Command::Mode(2));
    }

    #[test]
    fn spoken_variations_work() {
        assert_eq!(parse("Hey globe, please take me to Paris."), Command::FlyTo("paris".into()));
        assert_eq!(
            parse("how many ships are near helsinki within 30 miles"),
            Command::CountNear { what: Thing::Ships, place: Some("helsinki".into()), km: 30.0 * 1.609_344 }
        );
        assert_eq!(parse("how many planes near me"), Command::CountNear { what: Thing::Planes, place: None, km: 100.0 });
        assert_eq!(
            parse("count lightning near Miami within 200km"),
            Command::CountNear { what: Thing::Lightning, place: Some("miami".into()), km: 200.0 }
        );
        assert_eq!(parse("night vision mode"), Command::Mode(1));
        assert_eq!(parse("hide the clouds"), Command::Layer { key: "clouds", on: false });
        assert_eq!(parse("show lightning"), Command::Layer { key: "lightning", on: true });
        assert_eq!(parse("show gps interference"), Command::Layer { key: "gnss", on: true });
        assert_eq!(parse("show military flights only"), Command::Layer { key: MIL_ONLY, on: true });
        assert_eq!(parse("turn off the military filter"), Command::Layer { key: MIL_ONLY, on: false });
        assert_eq!(parse("show undersea cables"), Command::Layer { key: "cables", on: true });
        assert_eq!(parse("hide the submarine cables"), Command::Layer { key: "cables", on: false });
        assert_eq!(parse("turn on data centers"), Command::Layer { key: "datacenters", on: true });
        assert_eq!(parse("data centres off"), Command::Layer { key: "datacenters", on: false });
        assert_eq!(parse("show the dams"), Command::Layer { key: "dams", on: true });
        assert_eq!(parse("show airport weather"), Command::Layer { key: "metar", on: true });
        assert_eq!(parse("show flight hazards"), Command::Layer { key: "avhaz", on: true });
        assert_eq!(parse("show the shipwrecks"), Command::Layer { key: "wrecks", on: true });
        assert_eq!(parse("show tectonic plates"), Command::Layer { key: "plates", on: true });
        assert_eq!(parse("hide the storm outlook"), Command::Layer { key: "outlook", on: false });
        assert_eq!(parse("show wildlife sightings"), Command::Layer { key: "wildlife", on: true });
        assert_eq!(parse("show me radio"), Command::Layer { key: "radio", on: true });
        assert_eq!(parse("satellites off"), Command::Layer { key: "sats", on: false });
        // Volcanoes are the volcano alert layer, fires the EONET fires layer.
        assert_eq!(parse("show volcanoes"), Command::Layer { key: "volcano", on: true });
        assert_eq!(parse("hide the fires"), Command::Layer { key: "hazard", on: false });
        assert_eq!(parse("strongest earthquake this week"), Command::BiggestQuake { hours: 168.0 });
        assert_eq!(parse("what's the newest exploited bug"), Command::LatestKev);
        assert_eq!(parse("save scene as Harbor"), Command::SaveScene("harbor".into()));
        assert_eq!(parse("note check this storm"), Command::Note("check this storm".into()));
        assert_eq!(parse("cockpit view"), Command::Cam("cockpit"));
        assert_eq!(parse("show me the ISS"), Command::Station("iss"));
        assert_eq!(parse("Tiangong up close"), Command::Station("tiangong"));
        assert_eq!(parse("fly to Mississippi"), Command::FlyTo("mississippi".into()));
        // An address with "kev" in it isn't the KEV list.
        assert_eq!(parse("fly to 5 Kevin Street, Dublin"), Command::FlyTo("5 kevin street, dublin".into()));
        assert_eq!(parse("where is Lagos"), Command::FlyTo("lagos".into()));
    }

    #[test]
    fn show_me_the_works_for_every_layer() {
        for (name, key) in LAYERS {
            // "aurora", "tsunami" and the rest: the same words with and without "me the".
            assert_eq!(parse(&format!("show me the {name}")), parse(&format!("show {name}")), "{name}");
            if !MODES.iter().any(|(m, _)| m == name) {
                assert_eq!(parse(&format!("show me the {name}")), Command::Layer { key, on: true }, "{name}");
            }
        }
        // Places are still flown to.
        assert_eq!(parse("show me Paris"), Command::FlyTo("paris".into()));
        assert_eq!(parse("show me the Grand Canyon"), Command::FlyTo("the grand canyon".into()));
    }

    #[test]
    fn count_the_works_like_count() {
        assert_eq!(parse("count the planes near me"), Command::CountNear { what: Thing::Planes, place: None, km: 100.0 });
        assert_eq!(
            parse("count the ships near Helsinki within 50 km"),
            Command::CountNear { what: Thing::Ships, place: Some("helsinki".into()), km: 50.0 }
        );
        for name in ["planes", "ships", "earthquakes", "lightning strikes", "fires"] {
            for tail in ["", " near me", " nearby", " near Miami"] {
                let want = parse(&format!("count {name}{tail}"));
                assert!(matches!(want, Command::CountNear { .. }), "{name}{tail}");
                assert_eq!(parse(&format!("count the {name}{tail}")), want, "{name}{tail}");
            }
        }
    }

    #[test]
    fn counting_in_a_place_is_not_counting_near_it() {
        for (q, what, place) in [
            ("how many planes in Texas", Thing::Planes, "texas"),
            ("how many planes are there in the UK right now", Thing::Planes, "the uk"),
            ("how many flights are over France", Thing::Planes, "france"),
            ("count the earthquakes inside Area 1", Thing::Quakes, "area 1"),
            ("how many fires in Georgia, US", Thing::Fires, "georgia, us"),
        ] {
            assert_eq!(parse(q), Command::CountIn { what, place: place.into() }, "{q}");
        }
        // With a distance it is a circle, and "in the air" is around home as before.
        assert!(matches!(parse("how many planes in Texas within 50 km"), Command::CountNear { .. }));
        assert!(matches!(parse("how many planes near Texas"), Command::CountNear { .. }));
    }

    #[test]
    fn fillers_come_off_however_many_there_are() {
        for q in [
            "can you please fly to Tokyo",
            "Hey globe, could you please fly to Tokyo right now please",
            "please can you fly to Tokyo for me now",
        ] {
            assert_eq!(parse(q), Command::FlyTo("tokyo".into()), "{q}");
        }
        for q in ["how many planes near me right now", "how many planes are flying near me right now", "how many planes are in the air"] {
            assert_eq!(parse(q), Command::CountNear { what: Thing::Planes, place: None, km: 100.0 }, "{q}");
        }
        assert_eq!(parse("please"), Command::Unknown("please".into()));
    }

    #[test]
    fn a_phones_curly_apostrophe_reads_like_a_straight_one() {
        assert_eq!(parse("Where’s Lagos?"), Command::FlyTo("lagos".into()));
        assert_eq!(parse("Let’s go to Oslo"), Command::FlyTo("oslo".into()));
    }

    #[test]
    fn southern_coordinates_keep_their_minus() {
        assert_eq!(parse("-33.86, 151.21"), Command::Unknown("-33.86, 151.21".into()));
        assert_eq!(parse("−33.86, 151.21"), Command::Unknown("-33.86, 151.21".into()));
        assert_eq!(parse("fly to -33.86, 151.21"), Command::FlyTo("-33.86, 151.21".into()));
        assert_eq!(parse("- fly to Oslo -"), Command::FlyTo("oslo".into()));
    }

    #[test]
    fn notes_and_scene_names_are_kept_whatever_they_say() {
        assert_eq!(parse("note ISS pass at 9"), Command::Note("iss pass at 9".into()));
        assert_eq!(parse("note cockpit photo here"), Command::Note("cockpit photo here".into()));
        assert_eq!(parse("save scene as Tiangong"), Command::SaveScene("tiangong".into()));
    }

    #[test]
    fn quake_spans_are_read_as_said() {
        for (q, hours) in [
            ("biggest quake in the last 48 hours", 48.0),
            ("biggest quake in the last 24 hours", 24.0),
            ("biggest quake in the past hour", 1.0),
            ("largest earthquake in the last 3 days", 72.0),
            ("worst quake this month", 720.0),
            ("biggest quake today", 24.0),
            ("biggest quake", 24.0),
        ] {
            assert_eq!(parse(q), Command::BiggestQuake { hours }, "{q}");
        }
        assert!(matches!(parse("what was the biggest earthquake ever"), Command::Ask(_)));
    }

    #[test]
    fn distances_in_other_units() {
        let km = |q: &str| match parse(q) {
            Command::CountNear { km, place: Some(p), .. } if p == "oslo" => km,
            other => panic!("{q}: {other:?}"),
        };
        assert_eq!(km("count ships near Oslo within 500 meters"), 0.5);
        assert_eq!(km("count ships near Oslo within 50 nautical miles"), 50.0 * 1.852);
        assert_eq!(km("count ships near Oslo within 20nm"), 20.0 * 1.852);
        assert_eq!(km("count planes near Oslo within 1,000 km"), 1000.0);
        assert_eq!(km("count planes near Oslo within 30 miles"), 30.0 * 1.609_344);
    }

    #[test]
    fn a_look_can_be_switched_off() {
        for q in ["turn off thermal", "night vision off", "turn off night vision mode", "exit noir"] {
            assert_eq!(parse(q), Command::Mode(0), "{q}");
        }
        assert_eq!(parse("turn off the clouds"), Command::Layer { key: "clouds", on: false });
    }

    #[test]
    fn questions_go_to_the_ask_box() {
        assert_eq!(parse("How many people are in the U.S.?"), Command::Ask("how many people are in the u.s".into()));
        assert_eq!(parse("what is the capital of France"), Command::Ask("what is the capital of france".into()));
        assert!(matches!(parse("blorp"), Command::Unknown(_)));
    }
}
