//! Settings from the environment, with an optional `.env` file next to the app.
//! Nothing secret lives in the repo: see `.env.example`.

use globe_core::model::Home;
use std::path::{Path, PathBuf};

pub const DEFAULT_NEWS_FEEDS: &[&str] = &[
    "https://feeds.bbci.co.uk/news/world/rss.xml",
    "https://www.theguardian.com/world/rss",
    "https://www.aljazeera.com/xml/rss/all.xml",
    "https://feeds.npr.org/1004/rss.xml",
];
pub const DEFAULT_GOOD_FEEDS: &[&str] = &["https://www.positive.news/feed/", "https://www.goodnewsnetwork.org/feed/"];

/// NASA Visible Earth pictures (public domain): the backup when NASA GIBS doesn't answer.
pub const DEFAULT_DAY_TEXTURE: &str =
    "https://eoimages.gsfc.nasa.gov/images/imagerecords/73000/73909/world.topo.bathy.200412.3x5400x2700.jpg";
pub const DEFAULT_NIGHT_TEXTURE: &str = "https://eoimages.gsfc.nasa.gov/images/imagerecords/144000/144898/BlackMarble_2016_3km.jpg";

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// Save the live data to this file once the feeds have loaded (RECORD_TO).
    pub record_to: Option<PathBuf>,
    /// Seconds to let the feeds load before the first recording (RECORD_AFTER).
    pub record_after_s: u64,
    /// Serve a recording made with RECORD_TO instead of fetching (PLAY_FROM).
    pub play_from: Option<PathBuf>,
    pub home: Home,
    /// Home from .env and the environment only, without the setup's settings.env.
    pub base_home: Home,
    /// Setup keys set as real environment variables, which win over settings.env.
    pub locked: Vec<String>,
    pub contact: String,
    pub celsius: bool,
    pub quake_min: f64,
    pub news_feeds: Vec<String>,
    pub good_feeds: Vec<String>,
    pub day_texture: String,
    pub night_texture: String,
    pub tex_width: u32,
    /// adsb.lol planes (open data, on by default).
    pub planes: bool,
    pub adsb_radius_nm: u32,
    /// Extra circles for adsb.lol besides home.
    pub adsb_points: Vec<(String, f64, f64)>,
    /// OpenSky worldwide planes: non-commercial terms, so off unless turned on.
    pub opensky: bool,
    pub sats: bool,
    /// The Cyber panel feeds (KEV, EPSS, NVD, HIBP, security news).
    pub cyber: bool,
    pub ships: bool,
    pub lightning: bool,
    pub wind: bool,
    pub clouds: bool,
    /// Rain radar picture over the US from NOAA (RADAR).
    pub radar: bool,
    pub osm: bool,
    /// Agency feeds with their own terms: off unless turned on.
    pub subway: bool,
    pub buses: bool,
    pub radio: bool,
    /// Public road cameras with an open license (on by default).
    pub cameras: bool,
    /// Public road cameras whose agencies state no data license (Caltrans, WSDOT, Austin).
    pub cameras_extra: bool,
    /// NYC DOT cameras: only for someone with NYC DOT's data-sharing agreement.
    pub nyc_cameras: bool,
    pub floods: bool,
    /// Weather alerts across Canada (ECCC), typhoons (JTWC), tsunami messages (NOAA), air quality (Open-Meteo, CAMS).
    pub canada_alerts: bool,
    pub typhoons: bool,
    pub tsunami: bool,
    pub air: bool,
    /// Official weather warnings from European weather services under open licenses
    /// (MET Norway, SMHI, FMI, DWD, GeoSphere Austria, AEMET).
    pub europe_alerts: bool,
    /// Ships off Norway from Kystverket's open AIS stream (SHIPS_NORWAY).
    pub ships_norway: bool,
    /// Finland's trains from Digitraffic (TRAINS, on by default).
    pub trains: bool,
    /// Dutch buses and trains from OVapi (NL_TRANSIT, opt-in).
    pub nl_transit: bool,
    /// Aurora forecast and Kp from NOAA SWPC (AURORA).
    pub aurora: bool,
    /// Ocean buoys from NOAA NDBC (BUOYS).
    pub buoys: bool,
    /// Volcano alerts from USGS and GeoNet (VOLCANOES).
    pub volcanoes: bool,
    /// US wildfire outlines from NIFC (FIRE_PERIMETERS, opt-in).
    pub fire_perimeters: bool,
    /// Directions from FOSSGIS's OSRM server, on a press only (DIRECTIONS, opt-in).
    pub directions: bool,
    /// US prohibited and restricted airspace from the FAA (AIRSPACE).
    pub airspace: bool,
    /// Upcoming rocket launches from Launch Library 2 (LAUNCHES).
    pub launches: bool,
    /// Bike share stations from openly licensed GBFS feeds (BIKES).
    pub bikes: bool,
    /// Large US dams from the National Inventory of Dams (DAMS).
    pub dams: bool,
    /// Undersea cables from NOAA (CABLES_US) and EMODnet (CABLES_EU, opt-in).
    pub cables_us: bool,
    pub cables_eu: bool,
    /// Conflict reports coded by GDELT from news articles (CONFLICT_REPORTS).
    pub conflict: bool,
    /// Shipwrecks from Wikidata and EMODnet (SHIPWRECKS).
    pub wrecks: bool,
    /// Today's severe storm outlook for the US from NOAA (STORM_OUTLOOK).
    pub storm_outlook: bool,
    /// US-wide weather alert areas from the National Weather Service (US_ALERTS).
    pub us_alerts: bool,
    /// Openly licensed wildlife sightings from iNaturalist (WILDLIFE).
    pub wildlife: bool,
    /// Airport weather and flight hazard areas from the Aviation Weather Center (AVIATION_WEATHER).
    pub aviation_weather: bool,
    /// The usual route of an airline flight whose plane is clicked (FLIGHT_ROUTES).
    pub flight_routes: bool,
    /// Look up typed places and addresses online with Photon (PLACE_SEARCH).
    pub place_search: bool,
    /// Street-level photos from Panoramax, fetched only when asked for (STREET_PHOTOS).
    pub street_photos: bool,
    /// Recent Sentinel-2 satellite photos, fetched only when asked for (SENTINEL).
    pub sentinel: bool,
    /// Felt quakes in New Zealand from GeoNet (NZ_QUAKES).
    pub nz_quakes: bool,
    /// Rivers in flood: NWS gauges (US) and Environment Agency warnings (England) (RIVERS).
    pub rivers: bool,
    /// South East Queensland vehicles from Translink (TRANSIT_QLD).
    pub transit_qld: bool,
    /// Norway's vehicles from Entur (TRANSIT_NORWAY).
    pub transit_norway: bool,
    /// Helsinki, Adelaide, Calgary and Halifax vehicles (TRANSIT_WORLD).
    pub transit_world: bool,
    /// Dutch buses, trams and metros from the NDOV KV6 stream, CC0, opt-in (TRANSIT_NDOV).
    pub transit_ndov: bool,
    /// Close-up 3D view tiles (terrain, streets, buildings).
    pub city3d: bool,
    /// Real building shapes from open city models (Japan's PLATEAU) in the close-up view.
    pub city_models: bool,
    /// A first close-up of a new spot also fetches the tiles around it (FETCH_AHEAD).
    pub fetch_ahead: bool,
    /// USGS aerial photos under the close-up view inside the US (US_IMAGERY).
    pub us_imagery: bool,
    /// Optional NVD key from nvd.nist.gov; raises its rate limit.
    pub nvd_key: String,
    pub open_browser: bool,
    /// Check GitHub Releases for a newer version once a day (AUTO_UPDATE, on by default).
    pub auto_update: bool,
    /// Serve page files from this folder instead of the copies inside the
    /// program (for working on the page). Empty means the built-in copies.
    pub web_dir: Option<PathBuf>,
    pub data_dir: PathBuf,
    /// Seconds a local model (voice, read aloud, Ask) may sit unused before it is let go (MODEL_IDLE_S; 0 = keep).
    pub model_idle_s: u64,
}

/// The shortest DASH_TOKEN accepted.
pub const MIN_TOKEN: usize = 16;

/// "Name:lat:lon; Name:lat:lon", or "none".
pub fn parse_points(t: &str) -> Option<Vec<(String, f64, f64)>> {
    let t = t.trim();
    if t.is_empty() {
        return None;
    }
    if t.eq_ignore_ascii_case("none") {
        return Some(vec![]);
    }
    Some(
        t.split(';')
            .filter_map(|p| {
                let mut it = p.split(':').map(str::trim);
                let name = it.next()?.to_string();
                let lat: f64 = it.next()?.parse().ok()?;
                let lon: f64 = it.next()?.parse().ok()?;
                ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) && !name.is_empty()).then_some((name, lat, lon))
            })
            .take(12)
            .collect(),
    )
}

/// Reads KEY=VALUE lines. Values may be quoted. Real environment variables win.
/// Notepad on Windows may start the file with a byte-order mark, and people
/// write notes after a value ("PORT=9000  # my port"); both are handled.
pub fn parse_env_file(text: &str) -> Vec<(String, String)> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, v) = l.split_once('=')?;
            let v = v.trim();
            let v = match unquote(v, '"').or_else(|| unquote(v, '\'')) {
                Some(inner) => inner,
                // An unquoted value ends where " #" starts a note.
                None => v.split(" #").next().unwrap_or(v).split("\t#").next().unwrap_or(v).trim(),
            };
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

/// The text between a leading quote and its partner, if the value is quoted.
fn unquote(v: &str, q: char) -> Option<&str> {
    let x = v.strip_prefix(q)?;
    x.find(q).map(|end| &x[..end])
}

/// A home position from .env, or the default when it is missing or off the map.
pub fn home_pos(lat: f64, lon: f64) -> (f64, f64) {
    if crate::util::valid_lat_lon(lat, lon) {
        (lat, lon)
    } else {
        eprintln!("HOME_LAT and HOME_LON must be a real place (latitude -90 to 90, longitude -180 to 180); using New York.");
        (40.7128, -74.0060)
    }
}

/// A port from .env or --port: 1 to 65535, else the default.
pub fn port_or_default(p: f64) -> u16 {
    if p.fract() == 0.0 && (1.0..=65535.0).contains(&p) {
        p as u16
    } else {
        eprintln!("PORT must be a whole number from 1 to 65535; using 8788.");
        8788
    }
}

pub(crate) fn app_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

impl Config {
    pub fn load(args: &[String]) -> Self {
        let mut file_vars = Vec::new();
        for dir in [app_dir(), PathBuf::from(".")] {
            if let Ok(text) = std::fs::read_to_string(dir.join(".env")) {
                file_vars = parse_env_file(&text);
                break;
            }
        }
        // What the first-run setup saved (settings.env next to the program,
        // written only by this program) comes after real environment variables
        // and before .env.
        let saved = crate::settings::read(&app_dir());
        let pick = |k: &str, with_saved: bool| -> Option<String> {
            std::env::var(k)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| if with_saved { saved.iter().find(|(fk, _)| fk == k).map(|(_, v)| v.clone()) } else { None })
                .or_else(|| file_vars.iter().find(|(fk, _)| fk == k).map(|(_, v)| v.clone()))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let get = |k: &str, d: &str| -> String { pick(k, true).unwrap_or_else(|| d.to_string()) };
        let base = |k: &str, d: &str| -> String { pick(k, false).unwrap_or_else(|| d.to_string()) };
        let num = |k: &str, d: f64| get(k, "").parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(d);
        let list = |k: &str, d: &[&str]| {
            let v: Vec<String> = get(k, "").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if v.is_empty() {
                d.iter().map(|s| s.to_string()).collect()
            } else {
                v
            }
        };
        let flag = |k: &str, d: bool| match get(k, "").to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => d,
        };
        let mut port = port_or_default(num("PORT", 8788.0));
        let mut no_browser = false;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--demo" => eprintln!(
                    "--demo was removed: Northern Lights only shows real data. See PLAY_FROM in .env.example to replay a recording."
                ),
                "--no-browser" => no_browser = true,
                "--port" => match it.next().and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0) {
                    Some(p) => port = p,
                    None => eprintln!("--port needs a number from 1 to 65535; using {port}."),
                },
                _ => {}
            }
        }
        let (home_lat, home_lon) = home_pos(num("HOME_LAT", 40.7128), num("HOME_LON", -74.0060));
        let celsius = get("UNITS", "fahrenheit").eq_ignore_ascii_case("celsius");
        // Home as .env and the environment give it, without the setup's choice:
        // what "forget my setup" goes back to.
        let bnum = |k: &str, d: f64| base(k, "").parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(d);
        let (blat, blon) = home_pos(bnum("HOME_LAT", 40.7128), bnum("HOME_LON", -74.0060));
        let base_home = Home {
            name: base("HOME_NAME", "New York, NY"),
            lat: blat,
            lon: blon,
            miles: !base("UNITS", "fahrenheit").eq_ignore_ascii_case("celsius"),
        };
        let locked: Vec<String> = crate::settings::KEYS
            .iter()
            .filter(|k| std::env::var(k).ok().is_some_and(|v| !v.trim().is_empty()))
            .map(|k| k.to_string())
            .collect();
        Config {
            host: get("HOST", "127.0.0.1"),
            port,
            token: get("DASH_TOKEN", ""),
            record_to: Some(get("RECORD_TO", "")).filter(|f| !f.is_empty()).map(PathBuf::from),
            record_after_s: (num("RECORD_AFTER", 120.0) as u64).clamp(5, 3600),
            play_from: Some(get("PLAY_FROM", "")).filter(|f| !f.is_empty()).map(PathBuf::from),
            home: Home { name: get("HOME_NAME", "New York, NY"), lat: home_lat, lon: home_lon, miles: !celsius },
            base_home,
            locked,
            contact: get("CONTACT", ""),
            celsius,
            quake_min: num("QUAKE_MIN_MAG", 4.5),
            news_feeds: list("NEWS_FEEDS", DEFAULT_NEWS_FEEDS),
            good_feeds: list("GOOD_FEEDS", DEFAULT_GOOD_FEEDS),
            day_texture: get("DAY_TEXTURE_URL", DEFAULT_DAY_TEXTURE),
            night_texture: get("NIGHT_TEXTURE_URL", DEFAULT_NIGHT_TEXTURE),
            tex_width: (num("TEXTURE_WIDTH", 4096.0) as u32).clamp(1024, 8192),
            planes: flag("PLANES", true),
            adsb_radius_nm: (num("ADSB_RADIUS_NM", 250.0) as u32).clamp(10, 250),
            adsb_points: parse_points(&get("ADSB_POINTS", ""))
                .unwrap_or_else(|| crate::sources::adsb::HUBS.iter().map(|(n, a, b)| (n.to_string(), *a, *b)).collect()),
            opensky: flag("OPENSKY", false),
            sats: flag("SATELLITES", true),
            cyber: flag("CYBER", true),
            nvd_key: get("NVD_API_KEY", ""),
            ships: flag("SHIPS", true),
            lightning: flag("LIGHTNING", true),
            wind: flag("WIND", true),
            clouds: flag("CLOUDS", true),
            radar: flag("RADAR", true),
            floods: flag("FLOODS", true),
            canada_alerts: flag("CANADA_ALERTS", true),
            typhoons: flag("TYPHOONS", true),
            tsunami: flag("TSUNAMI", true),
            air: flag("AIR_QUALITY", true),
            europe_alerts: flag("EUROPE_ALERTS", true),
            ships_norway: flag("SHIPS_NORWAY", false),
            trains: flag("TRAINS", true),
            nl_transit: flag("NL_TRANSIT", false),
            aurora: flag("AURORA", true),
            buoys: flag("BUOYS", true),
            volcanoes: flag("VOLCANOES", true),
            fire_perimeters: flag("FIRE_PERIMETERS", false),
            directions: flag("DIRECTIONS", false),
            airspace: flag("AIRSPACE", true),
            launches: flag("LAUNCHES", true),
            bikes: flag("BIKES", true),
            dams: flag("DAMS", true),
            cables_us: flag("CABLES_US", true),
            cables_eu: flag("CABLES_EU", false),
            conflict: flag("CONFLICT_REPORTS", true),
            wrecks: flag("SHIPWRECKS", true),
            storm_outlook: flag("STORM_OUTLOOK", true),
            us_alerts: flag("US_ALERTS", true),
            wildlife: flag("WILDLIFE", true),
            aviation_weather: flag("AVIATION_WEATHER", true),
            flight_routes: flag("FLIGHT_ROUTES", true),
            place_search: flag("PLACE_SEARCH", true),
            street_photos: flag("STREET_PHOTOS", true),
            sentinel: flag("SENTINEL", true),
            nz_quakes: flag("NZ_QUAKES", true),
            rivers: flag("RIVERS", true),
            transit_qld: flag("TRANSIT_QLD", true),
            transit_norway: flag("TRANSIT_NORWAY", true),
            transit_world: flag("TRANSIT_WORLD", true),
            transit_ndov: flag("TRANSIT_NDOV", false),
            city3d: flag("CITY_3D", true),
            city_models: flag("CITY_MODELS", true),
            fetch_ahead: flag("FETCH_AHEAD", true),
            us_imagery: flag("US_IMAGERY", true),
            osm: flag("OSM_PLACES", true),
            subway: flag("NYC_SUBWAY", false),
            buses: flag("BOSTON_BUSES", false),
            radio: flag("RADIO", false),
            cameras: flag("CAMERAS", true),
            cameras_extra: flag("CAMERAS_EXTRA", false),
            nyc_cameras: flag("NYC_DOT_CAMERAS", false),
            open_browser: flag("OPEN_BROWSER", true) && !no_browser,
            auto_update: flag("AUTO_UPDATE", true),
            web_dir: Some(get("WEB_DIR", "")).filter(|d| !d.is_empty()).map(PathBuf::from),
            data_dir: app_dir().join("data"),
            model_idle_s: num("MODEL_IDLE_S", 600.0).max(0.0) as u64,
        }
    }

    /// Where settings.env lives: next to the program.
    pub fn settings_dir(&self) -> PathBuf {
        app_dir()
    }

    pub fn is_local(&self) -> bool {
        matches!(self.host.as_str(), "127.0.0.1" | "localhost" | "::1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_file() {
        let v = parse_env_file("# c\nPORT=9000\nexport HOME_NAME=\"Queens, NY\"\n\nBAD LINE\nUNITS='celsius'\n");
        assert_eq!(v, vec![("PORT".into(), "9000".into()), ("HOME_NAME".into(), "Queens, NY".into()), ("UNITS".into(), "celsius".into())]);
    }

    #[test]
    fn env_file_from_notepad_with_notes() {
        let v = parse_env_file(
            "\u{feff}HOST=127.0.0.1\r\nPORT=9000   # my port\r\nHOME_NAME=\"Room #4\"  # quoted keeps its #\r\nCONTACT=me@x.org\r\n",
        );
        assert_eq!(v[0], ("HOST".into(), "127.0.0.1".into()), "the byte-order mark is not part of the first name");
        assert_eq!(v[1], ("PORT".into(), "9000".into()));
        assert_eq!(v[2], ("HOME_NAME".into(), "Room #4".into()));
        assert_eq!(v[3], ("CONTACT".into(), "me@x.org".into()));
        assert_eq!(parse_env_file("NEWS_FEEDS=https://a.org/feed#x")[0].1, "https://a.org/feed#x", "a # inside a value stays");
    }

    #[test]
    fn bad_home_and_port_fall_back() {
        assert_eq!(home_pos(51.5, -0.12), (51.5, -0.12));
        assert_eq!(home_pos(400.0, 10.0), (40.7128, -74.0060));
        assert_eq!(home_pos(40.0, -200.0), (40.7128, -74.0060));
        assert_eq!(port_or_default(9000.0), 9000);
        assert_eq!(port_or_default(0.0), 8788);
        assert_eq!(port_or_default(99_999.0), 8788);
        assert_eq!(port_or_default(-5.0), 8788);
    }

    #[test]
    fn points() {
        assert_eq!(parse_points(""), None);
        assert_eq!(parse_points("none"), Some(vec![]));
        assert_eq!(parse_points("Lima:-12.0:-77.1; bad; Far:95:0"), Some(vec![("Lima".into(), -12.0, -77.1)]));
    }
}
