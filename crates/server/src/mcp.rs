//! A small, read-only MCP endpoint at POST /mcp, so a local AI app on this
//! computer can ask the globe what it shows. It can only read: no tool here
//! changes anything, fetches anything new or reaches the internet. It sits
//! behind the same access token as the page, and refuses requests from web
//! pages on other sites. No tool says where home is: `away` takes it out first.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use globe_core::geo::distance_km;
use globe_core::model::{Event, GlobeData, Plane, Ship};
use globe_core::regions::Regions;
use globe_core::replay::GlobeFile;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

const VERSION: &str = "2025-06-18";

fn tools() -> Value {
    json!([
        {
            "name": "list_events",
            "description": "Events on the globe right now (earthquakes, storms, fires, headlines, floods), newest first. The weather, air and warnings at the person's home are left out, so nothing says where that is. Read-only.",
            "inputSchema": {"type": "object", "properties": {
                "kind": {"type": "string", "description": "Optional: quake, storm, hazard, news, weather, flood, launch (upcoming rocket launches, listed only when asked for)"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }}
        },
        {
            "name": "count_near",
            "description": "How many planes, ships, quakes or lightning flashes are within a distance of a point. Read-only.",
            "inputSchema": {"type": "object", "required": ["lat", "lon"], "properties": {
                "lat": {"type": "number"}, "lon": {"type": "number"},
                "km": {"type": "number", "minimum": 1, "maximum": 5000},
                "what": {"type": "string", "enum": ["planes", "ships", "quakes", "lightning"]}
            }}
        },
        {
            "name": "count_inside",
            "description": "How many planes, ships, quakes, lightning flashes or wildfires are inside a country or a US state, by Natural Earth's borders (they follow the coast, so ships at sea are outside). The feeds don't cover everywhere. Read-only.",
            "inputSchema": {"type": "object", "required": ["place", "what"], "properties": {
                "place": {"type": "string", "description": "A country or a US state by name: France, Texas, \"Georgia, US\""},
                "what": {"type": "string", "enum": ["planes", "ships", "quakes", "lightning", "fires"]}
            }}
        },
        {
            "name": "nearest",
            "description": "The planes, ships or quakes closest to a point, nearest first, with what the feeds say about each. Read-only.",
            "inputSchema": {"type": "object", "required": ["lat", "lon", "what"], "properties": {
                "lat": {"type": "number"}, "lon": {"type": "number"},
                "what": {"type": "string", "enum": ["planes", "ships", "quakes"]},
                "limit": {"type": "integer", "minimum": 1, "maximum": 25}
            }}
        },
        {
            "name": "find_craft",
            "description": "Where a plane or ship on the globe is, by call sign, transponder code, ship name or MMSI number. Read-only.",
            "inputSchema": {"type": "object", "required": ["name"], "properties": {"name": {"type": "string"}}}
        },
        {
            "name": "satellites_now",
            "description": "The satellites the globe shows and the point on the ground each is over. Read-only.",
            "inputSchema": {"type": "object", "properties": {
                "group": {"type": "string", "description": "Optional: stations, brightest, weather, navigation, science, imaging"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }}
        },
        {
            "name": "source_status",
            "description": "Each data feed's state, last update and license. Read-only.",
            "inputSchema": {"type": "object", "properties": {}}
        }
    ])
}

fn text(v: Value) -> Value {
    json!({"content": [{"type": "text", "text": v.to_string()}]})
}

/// Whether list_events shows an event. Launches lie days ahead, so newest-first they
/// would crowd out what has happened: they are listed only when asked for by kind.
fn listed(asked: &str, kind: &str) -> bool {
    if asked.is_empty() {
        kind != "launch"
    } else {
        asked == kind
    }
}

fn call(app: &crate::App, name: &str, args: &Value) -> Result<Value, String> {
    let d = away(crate::globe_data(app));
    let num = |k: &str| args.get(k).and_then(Value::as_f64);
    match name {
        "count_near" => {
            let (lat, lon) = (num("lat").ok_or("lat is required")?, num("lon").ok_or("lon is required")?);
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                return Err("lat or lon out of range".into());
            }
            let km = num("km").unwrap_or(100.0).clamp(1.0, 5000.0);
            let near = |la: f64, lo: f64| distance_km(lat, lon, la, lo) <= km;
            let what = args.get("what").and_then(Value::as_str).unwrap_or("planes");
            let n = match what {
                "ships" => d.ships.iter().filter(|s| near(s.lat, s.lon)).count(),
                "quakes" => d.events.iter().filter(|e| e.kind == "quake" && near(e.lat, e.lon)).count(),
                "lightning" => d.strikes.iter().filter(|s| near(s[1], s[2])).count(),
                _ => d.planes.iter().filter(|p| near(p.lat, p.lon)).count(),
            };
            Ok(text(json!({"what": what, "km": km, "count": n, "recorded_at": d.recorded_at})))
        }
        "source_status" => {
            let rows: Vec<Value> = d
                .sources
                .iter()
                .map(|(k, s)| json!({"id": k, "label": s.label, "status": s.status, "updated_ms": s.updated_at, "license": s.license, "license_url": s.license_url}))
                .collect();
            Ok(text(json!(rows)))
        }
        _ => more(&d, crate::util::now_ms(), name, args).map(text),
    }
}

/// The globe's data without the home and what is there only because of it, as in a shared file.
fn away(data: GlobeData) -> GlobeData {
    GlobeFile { data, ..Default::default() }.without_home().data
}

fn regions() -> &'static Regions {
    static ALL: OnceLock<Regions> = OnceLock::new();
    ALL.get_or_init(|| Regions::parse(&crate::embed::text("data/regions.txt").unwrap_or_default()))
}

fn plane(p: &Plane) -> Value {
    json!({"kind": "plane", "id": p.id, "call_sign": p.cs, "type": p.typ, "military": p.mil, "lat": p.lat, "lon": p.lon,
        "altitude_m": p.alt_m, "speed_ms": p.speed_ms, "heading": p.hdg, "squawk": p.sqk})
}

fn ship(s: &Ship) -> Value {
    json!({"kind": "ship", "id": s.id, "name": s.name, "type": s.kind, "lat": s.lat, "lon": s.lon,
        "speed_kn": s.sog, "course": s.cog, "destination": s.dest, "time_ms": s.t, "source": s.source})
}

fn quake(e: &Event) -> Value {
    json!({"kind": "quake", "title": e.title, "place": e.place, "magnitude": e.value, "lat": e.lat, "lon": e.lon, "time_ms": e.t, "source": e.source})
}

/// The tools that need nothing but the globe's data, as it is at `now`.
fn more(d: &GlobeData, now: f64, name: &str, args: &Value) -> Result<Value, String> {
    let num = |k: &str| args.get(k).and_then(Value::as_f64);
    let word = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").trim();
    match name {
        "list_events" => {
            let kind = word("kind");
            let limit = num("limit").unwrap_or(20.0).clamp(1.0, 100.0) as usize;
            let mut ev: Vec<&Event> = d.events.iter().filter(|e| listed(kind, &e.kind)).collect();
            ev.sort_by(|a, b| b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal));
            let rows: Vec<Value> = ev
                .iter()
                .take(limit)
                .map(|e| json!({"kind": e.kind, "title": e.title, "place": e.place, "lat": e.lat, "lon": e.lon, "time_ms": e.t, "source": e.source}))
                .collect();
            Ok(json!({"recorded_at": d.recorded_at, "events": rows}))
        }
        "count_inside" => {
            let r = regions().find(word("place")).ok_or("no country or US state by that name")?;
            let what = word("what");
            let n = match what {
                "planes" => d.planes.iter().filter(|p| r.holds(p.lat, p.lon)).count(),
                "ships" => d.ships.iter().filter(|s| r.holds(s.lat, s.lon)).count(),
                "quakes" => d.events.iter().filter(|e| e.kind == "quake" && r.holds(e.lat, e.lon)).count(),
                "lightning" => d.strikes.iter().filter(|s| r.holds(s[1], s[2])).count(),
                "fires" => d
                    .events
                    .iter()
                    .filter(|e| e.kind == "hazard" && e.title.to_lowercase().contains("fire") && r.holds(e.lat, e.lon))
                    .count(),
                _ => return Err("what is one of planes, ships, quakes, lightning, fires".into()),
            };
            let note = "Borders from Natural Earth, along the coast. The feeds don't cover everywhere, so there may be more.";
            Ok(json!({"place": r.title(), "what": what, "count": n, "note": note, "recorded_at": d.recorded_at}))
        }
        "nearest" => {
            let (lat, lon) = (num("lat").ok_or("lat is required")?, num("lon").ok_or("lon is required")?);
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                return Err("lat or lon out of range".into());
            }
            let limit = num("limit").unwrap_or(5.0).clamp(1.0, 25.0) as usize;
            let km = |la: f64, lo: f64| distance_km(lat, lon, la, lo);
            let mut all: Vec<(f64, Value)> = match word("what") {
                "planes" => closest(d.planes.iter().map(|p| (km(p.lat, p.lon), p)), limit, plane),
                "ships" => closest(d.ships.iter().map(|s| (km(s.lat, s.lon), s)), limit, ship),
                "quakes" => closest(d.events.iter().filter(|e| e.kind == "quake").map(|e| (km(e.lat, e.lon), e)), limit, quake),
                _ => return Err("what is one of planes, ships, quakes".into()),
            };
            let rows: Vec<Value> = all
                .iter_mut()
                .map(|(km, v)| {
                    v["km"] = json!((*km * 10.0).round() / 10.0);
                    v.take()
                })
                .collect();
            Ok(json!({"nearest": rows, "recorded_at": d.recorded_at}))
        }
        "find_craft" => {
            let bare = |s: &str| s.to_lowercase().split_whitespace().collect::<String>();
            let q = bare(word("name"));
            if q.is_empty() {
                return Err("name is required".into());
            }
            let planes = d.planes.iter().filter(|p| bare(&p.cs) == q || bare(&p.id) == q).map(plane);
            let ships = d.ships.iter().filter(|s| bare(&s.name) == q || s.id == q).map(ship);
            let rows: Vec<Value> = planes.chain(ships).take(10).collect();
            Ok(json!({"found": rows, "recorded_at": d.recorded_at}))
        }
        "satellites_now" => {
            let (group, limit) = (word("group"), num("limit").unwrap_or(20.0).clamp(1.0, 100.0) as usize);
            // A recording shows them where they were when it was made.
            let at = if d.recorded_at > 0.0 { d.recorded_at } else { now };
            let rows: Vec<Value> = d
                .sats
                .iter()
                .filter(|s| group.is_empty() || s.group == group)
                .filter_map(|s| {
                    let p = s.track.iter().min_by(|a, b| (a[0] - at).abs().total_cmp(&(b[0] - at).abs()))?;
                    Some(json!({"name": s.name, "group": s.group, "altitude_km": s.alt_km, "lat": p[1], "lon": p[2], "time_ms": p[0], "source": s.source}))
                })
                .take(limit)
                .collect();
            Ok(json!({"satellites": rows, "recorded_at": d.recorded_at}))
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

/// The few nearest things, nearest first.
fn closest<'a, T: 'a>(all: impl Iterator<Item = (f64, &'a T)>, limit: usize, row: fn(&T) -> Value) -> Vec<(f64, Value)> {
    let mut all: Vec<(f64, &T)> = all.collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().take(limit).map(|(km, x)| (km, row(x))).collect()
}

/// Browsers send Origin; only this dashboard's own pages may call the endpoint.
fn origin_ok(headers: &HeaderMap) -> bool {
    match headers.get("origin").and_then(|o| o.to_str().ok()) {
        None => true,
        Some(o) => crate::local::origin_authority(o).is_some_and(|a| crate::local::is_loopback(&crate::local::host_of(a))),
    }
}

pub async fn handle(State(app): State<Arc<crate::App>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if !origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "other sites can't use this endpoint").into_response();
    }
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return Json(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}})).into_response();
    };
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    // Notifications get no answer.
    let Some(id) = id else { return StatusCode::ACCEPTED.into_response() };
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": VERSION,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "northern-lights", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Read-only view of Northern Lights, the live globe on this computer. Data comes from public feeds; check each item's source."
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let p = req.get("params").cloned().unwrap_or_default();
            let name = p.get("name").and_then(Value::as_str).unwrap_or("");
            let args = p.get("arguments").cloned().unwrap_or(json!({}));
            match call(&app, name, &args) {
                Ok(v) => Ok(v),
                Err(e) => Ok(json!({"content": [{"type": "text", "text": e}], "isError": true})),
            }
        }
        _ => Err(json!({"code": -32601, "message": "method not found"})),
    };
    let body = match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    };
    Json(body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn only_local_pages_may_call() {
        let mut h = HeaderMap::new();
        assert!(origin_ok(&h));
        h.insert("origin", HeaderValue::from_static("http://127.0.0.1:8787"));
        assert!(origin_ok(&h));
        h.insert("origin", HeaderValue::from_static("https://evil.example"));
        assert!(!origin_ok(&h));
        h.insert("origin", HeaderValue::from_static("http://localhost.evil.example"));
        assert!(!origin_ok(&h));
        // The IPv6 address of this computer is this computer too.
        h.insert("origin", HeaderValue::from_static("http://[::1]:8788"));
        assert!(origin_ok(&h));
        h.insert("origin", HeaderValue::from_static("null"));
        assert!(!origin_ok(&h));
    }

    #[test]
    fn launches_are_listed_only_when_asked_for() {
        assert!(listed("", "quake") && listed("quake", "quake") && listed("launch", "launch"));
        assert!(!listed("", "launch") && !listed("quake", "launch"));
    }

    #[test]
    fn lists_seven_read_only_tools() {
        let t = tools();
        assert_eq!(t.as_array().unwrap().len(), 7);
        assert!(t.as_array().unwrap().iter().all(|t| t["description"].as_str().unwrap().ends_with("Read-only.")));
    }

    #[test]
    fn answers_from_the_globes_own_data() {
        let d = GlobeData {
            home: globe_core::model::Home { name: "Secret place".into(), lat: 12.345, lon: 67.891, miles: false },
            planes: vec![
                Plane { id: "a1b2c3".into(), cs: "UAL 12".into(), lat: 39.74, lon: -104.99, ..Default::default() },
                Plane { id: "d4e5f6".into(), lat: 48.86, lon: 2.35, ..Default::default() },
            ],
            ships: vec![Ship { id: "230000000".into(), name: "TEST SHIP".into(), lat: 60.0, lon: 24.0, ..Default::default() }],
            sats: vec![globe_core::model::Sat {
                name: "ISS".into(),
                group: "stations".into(),
                track: vec![[0.0, 1.0, 1.0], [60_000.0, 2.0, 2.0], [120_000.0, 3.0, 3.0]],
                ..Default::default()
            }],
            events: vec![
                Event {
                    id: "wx-home".into(),
                    kind: "weather".into(),
                    place: "Secret place".into(),
                    lat: 12.345,
                    lon: 67.891,
                    home: true,
                    ..Default::default()
                },
                Event {
                    id: "nws-1".into(),
                    kind: "alert".into(),
                    place: "Secret place".into(),
                    lat: 12.345,
                    lon: 67.891,
                    ..Default::default()
                },
                Event { id: "squawk-1".into(), kind: "squawk".into(), place: "Within 250 nm of Secret place".into(), ..Default::default() },
                Event { id: "q".into(), kind: "quake".into(), place: "Elsewhere".into(), lat: 1.0, lon: 2.0, ..Default::default() },
            ],
            ..Default::default()
        };
        let d = away(d);
        let ask = |name: &str, args: Value| more(&d, 70_000.0, name, &args);
        let n = |place: &str| ask("count_inside", json!({"place": place, "what": "planes"})).unwrap()["count"].clone();
        assert_eq!((n("Colorado"), n("us"), n("The UK"), n("France")), (json!(1), json!(1), json!(0), json!(1)));
        assert!(ask("count_inside", json!({"place": "Atlantis", "what": "planes"})).is_err());
        assert!(ask("count_inside", json!({"place": "France", "what": "people"})).is_err());
        let near = ask("nearest", json!({"lat": 49.0, "lon": 2.0, "what": "planes", "limit": 1})).unwrap();
        assert_eq!((near["nearest"].as_array().unwrap().len(), &near["nearest"][0]["id"]), (1, &json!("d4e5f6")));
        assert!(near["nearest"][0]["km"].as_f64().unwrap() < 40.0);
        assert!(ask("nearest", json!({"lat": 99.0, "lon": 2.0, "what": "planes"})).is_err());
        assert_eq!(ask("find_craft", json!({"name": "ual12"})).unwrap()["found"][0]["id"], "a1b2c3");
        assert_eq!(ask("find_craft", json!({"name": "test ship"})).unwrap()["found"][0]["kind"], "ship");
        assert!(ask("find_craft", json!({"name": " "})).is_err() && ask("nope", json!({})).is_err());
        let sats = ask("satellites_now", json!({"group": "stations"})).unwrap();
        assert_eq!(sats["satellites"][0]["lat"], 2.0, "the point nearest to now");
        assert_eq!(ask("satellites_now", json!({"group": "weather"})).unwrap()["satellites"], json!([]));
        // Home is in the globe's data and in none of the answers.
        let events = ask("list_events", json!({})).unwrap();
        assert_eq!(events["events"].as_array().unwrap().len(), 2, "the quake and the plane in trouble: {events}");
        assert_eq!(ask("list_events", json!({"kind": "alert"})).unwrap()["events"], json!([]));
        for v in [near, sats, events, ask("find_craft", json!({"name": "secret place"})).unwrap()] {
            assert!(!v.to_string().contains("Secret") && !v.to_string().contains("12.345"), "{v}");
        }
    }
}
