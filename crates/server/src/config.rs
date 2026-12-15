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

/// NASA Visible Earth pictures (public domain). Downloaded once on first run.
pub const DEFAULT_DAY_TEXTURE: &str =
    "https://eoimages.gsfc.nasa.gov/images/imagerecords/73000/73909/world.topo.bathy.200412.3x5400x2700.jpg";
pub const DEFAULT_NIGHT_TEXTURE: &str = "https://eoimages.gsfc.nasa.gov/images/imagerecords/144000/144898/BlackMarble_2016_3km.jpg";

#[derive(Clone, Debug)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub token: String,
    pub demo: bool,
    pub home: Home,
    pub contact: String,
    pub celsius: bool,
    pub quake_min: f64,
    pub news_feeds: Vec<String>,
    pub good_feeds: Vec<String>,
    pub day_texture: String,
    pub night_texture: String,
    pub planes: bool,
    pub sats: bool,
    pub open_browser: bool,
    pub web_dir: PathBuf,
    pub data_dir: PathBuf,
}

/// Reads KEY=VALUE lines. Values may be quoted. Real environment variables win.
pub fn parse_env_file(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let l = l.strip_prefix("export ").unwrap_or(l);
            let (k, v) = l.split_once('=')?;
            let v = v.trim();
            let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(v);
            let v = v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')).unwrap_or(v);
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

fn app_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

/// Looks for `name` next to the program, then in the working folder.
fn find_dir(name: &str) -> PathBuf {
    let beside = app_dir().join(name);
    if beside.is_dir() {
        return beside;
    }
    PathBuf::from(name)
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
        let get = |k: &str, d: &str| -> String {
            std::env::var(k)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| file_vars.iter().find(|(fk, _)| fk == k).map(|(_, v)| v.clone()))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| d.to_string())
        };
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
        let mut port = num("PORT", 8788.0) as u16;
        let mut demo = flag("DEMO", false);
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--demo" => demo = true,
                "--port" => {
                    if let Some(p) = it.next().and_then(|p| p.parse().ok()) {
                        port = p;
                    }
                }
                _ => {}
            }
        }
        Config {
            host: get("HOST", "127.0.0.1"),
            port,
            token: get("DASH_TOKEN", ""),
            demo,
            home: Home { name: get("HOME_NAME", "New York, NY"), lat: num("HOME_LAT", 40.7128), lon: num("HOME_LON", -74.0060) },
            contact: get("CONTACT", ""),
            celsius: get("UNITS", "fahrenheit") == "celsius",
            quake_min: num("QUAKE_MIN_MAG", 4.5),
            news_feeds: list("NEWS_FEEDS", DEFAULT_NEWS_FEEDS),
            good_feeds: list("GOOD_FEEDS", DEFAULT_GOOD_FEEDS),
            day_texture: get("DAY_TEXTURE_URL", DEFAULT_DAY_TEXTURE),
            night_texture: get("NIGHT_TEXTURE_URL", DEFAULT_NIGHT_TEXTURE),
            planes: flag("PLANES", true),
            sats: flag("SATELLITES", true),
            open_browser: flag("OPEN_BROWSER", cfg!(windows)),
            web_dir: find_dir("web"),
            data_dir: app_dir().join("data"),
        }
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
}
