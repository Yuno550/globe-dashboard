//! What the first-run setup saves: home place and units, in `settings.env`
//! next to the program. Only this program writes it, and only these keys.
//! Real environment variables still win over it, and it wins over `.env`.
//! The page's other choices (layers, look, sound) stay in the browser.
//!
//! GET /api/settings says what is in use; POST /api/settings saves a new home
//! (and units) and the page sees it at once; POST with {"reset": true} removes
//! the file and goes back to what `.env` says. Writes come only from the
//! dashboard's own page (see local.rs and `from_page`).

use crate::config::parse_env_file;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use globe_core::model::Home;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FILE: &str = "settings.env";
/// The only keys the setup may write.
pub const KEYS: &[&str] = &["HOME_NAME", "HOME_LAT", "HOME_LON", "UNITS"];

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// The saved keys, or nothing when there is no file. Unknown keys are ignored.
pub fn read(dir: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(path(dir)).map(|t| parse_text(&t)).unwrap_or_default()
}

pub fn parse_text(t: &str) -> Vec<(String, String)> {
    parse_env_file(t).into_iter().filter(|(k, _)| KEYS.contains(&k.as_str())).collect()
}

/// A place name as plain text: no line breaks, quotes or control characters, at most 80 characters.
pub fn clean_name(n: &str) -> String {
    let s: String = n.chars().map(|c| if c.is_control() || c == '"' || c == '\\' { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}

/// A new home from the page's JSON, checked: a real place and a name.
pub fn from_json(v: &serde_json::Value) -> Result<Home, String> {
    let lat = v.get("lat").and_then(|x| x.as_f64()).ok_or("lat is missing")?;
    let lon = v.get("lon").and_then(|x| x.as_f64()).ok_or("lon is missing")?;
    if !crate::util::valid_lat_lon(lat, lon) {
        return Err("that isn't a place on the map".into());
    }
    let name = clean_name(v.get("name").and_then(|x| x.as_str()).unwrap_or(""));
    let name = if name.is_empty() { globe_core::geo::format_lat_lon(lat, lon) } else { name };
    let miles = !matches!(v.get("units").and_then(|x| x.as_str()), Some("metric" | "celsius"));
    Ok(Home { name, lat, lon, miles })
}

/// The file's text for a home.
pub fn to_text(h: &Home) -> String {
    format!(
        "# Saved by Northern Lights' setup. Real environment variables win over this file,\n# and it wins over .env. Delete it (or use Setup, Forget) to go back to .env.\nHOME_NAME=\"{}\"\nHOME_LAT={:.5}\nHOME_LON={:.5}\nUNITS={}\n",
        clean_name(&h.name),
        h.lat,
        h.lon,
        if h.miles { "fahrenheit" } else { "celsius" }
    )
}

/// Writes the file whole (a temporary file, then renamed over the old one).
pub fn write(dir: &Path, h: &Home) -> std::io::Result<()> {
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, to_text(h))?;
    std::fs::rename(&tmp, path(dir))
}

fn json_of(app: &crate::App) -> serde_json::Value {
    let h = crate::live_home(app);
    serde_json::json!({
        "server": true,
        "home": {"name": h.name, "lat": h.lat, "lon": h.lon},
        "units": if h.miles { "imperial" } else { "metric" },
        "saved": path(&app.cfg.settings_dir()).exists(),
        "file": FILE,
        "locked": app.cfg.locked,
        "recording": app.play.is_some(),
    })
}

pub async fn get_settings(State(app): State<Arc<crate::App>>) -> Response {
    crate::no_store(Json(json_of(&app)).into_response())
}

pub async fn post_settings(State(app): State<Arc<crate::App>>, headers: HeaderMap, body: Bytes) -> Response {
    let fail = |code: StatusCode, why: &str| crate::no_store((code, Json(serde_json::json!({"error": why}))).into_response());
    if !crate::from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    if body.len() > 4096 {
        return fail(StatusCode::PAYLOAD_TOO_LARGE, "too long");
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return fail(StatusCode::BAD_REQUEST, "not JSON");
    };
    let dir = app.cfg.settings_dir();
    if v.get("reset").and_then(|x| x.as_bool()) == Some(true) {
        match std::fs::remove_file(path(&dir)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, &format!("couldn't remove {FILE}: {e}")),
        }
        if let Ok(mut h) = app.home_live.write() {
            // Back to .env: the home the program started with, unless that came from the file.
            *h = if app.play.is_some() || app.cfg.home == app.cfg.base_home { None } else { Some(app.cfg.base_home.clone()) };
        }
        return crate::no_store(Json(json_of(&app)).into_response());
    }
    let home = match from_json(&v) {
        Ok(h) => h,
        Err(e) => return fail(StatusCode::BAD_REQUEST, &e),
    };
    if let Err(e) = write(&dir, &home) {
        return fail(StatusCode::INTERNAL_SERVER_ERROR, &format!("couldn't save {FILE} next to the program: {e}"));
    }
    if let Ok(mut h) = app.home_live.write() {
        *h = Some(home);
    }
    crate::no_store(Json(json_of(&app)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_setup_keys_are_read() {
        let v = parse_text("HOME_NAME=\"Tokyo\"\nHOME_LAT=35.68\nDASH_TOKEN=nope\nHOST=0.0.0.0\nUNITS=celsius\n");
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|(k, _)| KEYS.contains(&k.as_str())));
    }

    #[test]
    fn a_home_is_checked_and_written_back_the_same() {
        let h = from_json(&serde_json::json!({"name": "Tōkyō \"HQ\"\nHOST=0.0.0.0", "lat": 35.6812, "lon": 139.7671, "units": "metric"}))
            .unwrap();
        assert_eq!(h.name, "Tōkyō HQ HOST=0.0.0.0", "one plain line, no quotes");
        assert!(!h.miles);
        let back = parse_text(&to_text(&h));
        assert_eq!(back.len(), 4, "a name can't add a key: {back:?}");
        assert_eq!(back[0], ("HOME_NAME".into(), "Tōkyō HQ HOST=0.0.0.0".into()));
        assert_eq!(back[1].1, "35.68120");
        assert_eq!(back[3].1, "celsius");
        assert!(from_json(&serde_json::json!({"lat": 95.0, "lon": 0.0})).is_err());
        assert!(from_json(&serde_json::json!({"lat": "x", "lon": 0.0})).is_err());
        let unnamed = from_json(&serde_json::json!({"lat": 1.5, "lon": 2.5})).unwrap();
        assert!(!unnamed.name.is_empty() && unnamed.miles);
        assert_eq!(clean_name(&"x".repeat(200)).len(), 80);
    }

    #[test]
    fn writes_and_reads_a_file() {
        let dir = std::env::temp_dir().join(format!("globe-settings-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = Home { name: "Lima".into(), lat: -12.05, lon: -77.04, miles: false };
        write(&dir, &h).unwrap();
        let v = read(&dir);
        assert_eq!(v.iter().find(|(k, _)| k == "HOME_LON").map(|(_, v)| v.as_str()), Some("-77.04000"));
        std::fs::remove_dir_all(&dir).ok();
        assert!(read(&dir).is_empty());
    }
}
