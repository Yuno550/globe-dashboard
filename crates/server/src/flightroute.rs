//! The usual route of an airline flight, looked up when its plane is clicked.
//!
//! The list is Virtual Radar Server's standing data, routes its users sent in
//! (https://github.com/vradarserver/standing-data, CC0 1.0). It is one small file per airline
//! and one per group of airports, so a click reads the airline's file and those of the airports
//! on the route, and each is kept on disk for a week. GitHub learns which airline was looked at,
//! never which flight.
//!
//! Only airline callsigns are looked up (globe_core::flightroute): never a private or military
//! plane. The route is the one the flight number usually has, not a flight plan.

use crate::http::Fetcher;
use crate::sources::transit::split_csv;
use crate::util::valid_lat_lon;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use globe_core::flightroute::{airline, Stop, UsualRoute};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const BASE: &str = "https://raw.githubusercontent.com/vradarserver/standing-data/main";
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);
/// The largest seen is about 130 KB.
const MAX_FILE: usize = 4 * 1024 * 1024;
const MAX_STOPS: usize = 8;

pub struct Routes {
    on: bool,
    dir: PathBuf,
    /// One lookup at a time.
    gate: tokio::sync::Mutex<()>,
}

fn is_code(c: &str) -> bool {
    (3..=4).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The airports of a callsign: "DAL1,DAL,1,DAL,KJFK-EGLL".
fn find(csv: &str, cs: &str) -> Vec<String> {
    let row = csv.lines().map(split_csv).find(|r| r.first().is_some_and(|c| c == cs));
    let codes = row.and_then(|r| r.get(4).cloned()).unwrap_or_default();
    let stops: Vec<String> = codes.split('-').map(|c| c.trim().to_string()).collect();
    if (2..=MAX_STOPS).contains(&stops.len()) && stops.iter().all(|c| is_code(c)) {
        stops
    } else {
        vec![]
    }
}

/// An airport by its code: "KJAC,Jackson Hole Airport,KJAC,JAC,Jackson,US,43.607300,-110.737999,6451".
fn airport(csv: &str, code: &str) -> Option<Stop> {
    let r = csv.lines().map(split_csv).find(|r| r.first().is_some_and(|c| c == code))?;
    let at = |i: usize| r.get(i).map(|x| globe_core::text::clip(x.trim(), 60)).unwrap_or_default();
    let place = at(6).parse::<f64>().ok().zip(at(7).parse::<f64>().ok()).filter(|p| valid_lat_lon(p.0, p.1));
    Some(Stop { code: code.into(), iata: at(3), name: at(1), place: at(4), at: place.map(|p| [p.0, p.1]) })
}

impl Routes {
    pub fn new(data_dir: &std::path::Path, on: bool) -> Self {
        Self { on, dir: data_dir.join("flightroutes"), gate: Default::default() }
    }

    /// A file of the list: this week's copy, or a new one. When GitHub can't be reached an older
    /// copy still does. A file the list doesn't have is remembered as an empty one.
    async fn file(&self, fx: &Fetcher, path: &str) -> Result<String, String> {
        let kept = self.dir.join(path.rsplit('/').next().unwrap_or(path));
        let age = tokio::fs::metadata(&kept).await.ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a < KEEP) {
            if let Ok(t) = tokio::fs::read_to_string(&kept).await {
                return Ok(t);
            }
        }
        let body = match fx.bytes(&format!("{BASE}/{path}"), "text/plain, text/csv", MAX_FILE).await {
            Ok(b) if crate::http::looks_like_html(&b) => return Err("the route list sent a web page instead of data".into()),
            Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string(),
            Err(e) if e.ends_with("answered 404") => String::new(),
            Err(e) => return tokio::fs::read_to_string(&kept).await.map_err(|_| e),
        };
        // Written whole or not at all; a full disk only means asking again next time.
        let part = kept.with_extension("part");
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        if tokio::fs::write(&part, &body).await.is_ok() {
            let _ = tokio::fs::rename(&part, &kept).await;
        }
        Ok(body)
    }

    async fn get(&self, fx: &Fetcher, cs: &str, code: &str) -> Result<UsualRoute, String> {
        let _one = self.gate.lock().await;
        let list = self.file(fx, &format!("routes/schema-01/{}/{code}-all.csv", &code[..1])).await?;
        let mut route = UsualRoute { cs: cs.into(), stops: vec![] };
        for c in find(&list, cs) {
            // An airport that can't be looked up now still has its code.
            let near = self.file(fx, &format!("airports/schema-01/{}/{}.csv", &c[..1], &c[..2])).await.unwrap_or_default();
            route.stops.push(airport(&near, &c).unwrap_or(Stop { code: c, ..Default::default() }));
        }
        Ok(route)
    }
}

/// POST /api/flightroute?cs=DAL1, from the page only: a plane's card was opened.
pub async fn post_route(State(app): State<Arc<crate::App>>, headers: HeaderMap, uri: Uri) -> Response {
    if !crate::from_page(&headers) {
        return crate::fail(StatusCode::FORBIDDEN, "missing header");
    }
    let cs = crate::query_str(&uri, "cs");
    let Some(code) = airline(&cs) else {
        return crate::fail(StatusCode::BAD_REQUEST, "not an airline callsign");
    };
    if !app.routes.on {
        return crate::fail(StatusCode::NOT_FOUND, "usual routes are off (FLIGHT_ROUTES), or a recording is playing");
    }
    match app.routes.get(&app.fx, &cs, code).await {
        Ok(r) => crate::no_store(Json(r).into_response()),
        Err(e) => crate::fail(StatusCode::BAD_GATEWAY, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Lines of the list as it was on December 26, 2026.
    const DAL: &str = "Callsign,Code,Number,AirlineCode,AirportCodes\nDAL1,DAL,1,DAL,KJFK-EGLL\nDAL10,DAL,10,DAL,KMSP-EGLL\nDAL1002,DAL,1002,DAL,KATL-KELP-KATL\nDAL9,DAL,9,DAL,KJFK\n";
    const KJ: &str = "Code,Name,ICAO,IATA,Location,CountryISO2,Latitude,Longitude,AltitudeFeet\nKJAC,Jackson Hole Airport,KJAC,JAC,Jackson,US,43.607300,-110.737999,6451\nKJAS,Jasper County-Bell Field,KJAS,,Jasper,US,30.885700,-94.034897,213\n";

    #[test]
    fn a_flight_and_its_airports() {
        assert_eq!(find(DAL, "DAL1"), ["KJFK", "EGLL"]);
        assert_eq!(find(DAL, "DAL1002"), ["KATL", "KELP", "KATL"]);
        assert!(find(DAL, "DAL2").is_empty() && find(DAL, "DAL9").is_empty() && find("", "DAL1").is_empty());
        assert!(find("DAL3,DAL,3,DAL,../..-KJFK\n", "DAL3").is_empty(), "codes go into a path, so only codes");
        let a = airport(KJ, "KJAC").unwrap();
        assert_eq!((a.words().as_str(), a.at), ("Jackson (JAC)", Some([43.6073, -110.737999])));
        assert_eq!(airport(KJ, "KJAS").unwrap().short(), "KJAS");
        assert!(airport(KJ, "KJFK").is_none());
    }

    #[tokio::test]
    async fn a_kept_file_is_not_asked_for_again() {
        let dir = std::env::temp_dir().join(format!("nl-routes-{}", std::process::id()));
        let r = Routes::new(&dir, true);
        std::fs::create_dir_all(&r.dir).unwrap();
        for (name, text) in [("DAL-all.csv", DAL), ("KJ.csv", ""), ("EG.csv", "")] {
            std::fs::write(r.dir.join(name), text).unwrap();
        }
        let got = r.get(&Fetcher::new(""), "DAL1", "DAL").await.unwrap();
        assert_eq!(got.words(), "KJFK → EGLL", "codes alone when the airports are not listed");
        assert!(r.get(&Fetcher::new(""), "DAL77", "DAL").await.unwrap().stops.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
