//! A small, read-only MCP endpoint at POST /mcp, so a local AI app on this
//! computer can ask the globe what it shows. It can only read: no tool here
//! changes anything, fetches anything new or reaches the internet. It sits
//! behind the same access token as the page, and refuses requests from web
//! pages on other sites.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use globe_core::geo::distance_km;
use serde_json::{json, Value};
use std::sync::Arc;

const VERSION: &str = "2025-06-18";

fn tools() -> Value {
    json!([
        {
            "name": "list_events",
            "description": "Events on the globe right now (earthquakes, storms, fires, headlines, alerts), newest first. Read-only.",
            "inputSchema": {"type": "object", "properties": {
                "kind": {"type": "string", "description": "Optional: quake, storm, hazard, news, weather, alert, flood, launch (upcoming rocket launches, listed only when asked for)"},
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
    let d = crate::globe_data(app);
    let num = |k: &str| args.get(k).and_then(Value::as_f64);
    match name {
        "list_events" => {
            let kind = args.get("kind").and_then(Value::as_str).unwrap_or("");
            let limit = num("limit").unwrap_or(20.0).clamp(1.0, 100.0) as usize;
            let mut ev: Vec<&globe_core::model::Event> = d.events.iter().filter(|e| listed(kind, &e.kind)).collect();
            ev.sort_by(|a, b| b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal));
            let rows: Vec<Value> = ev
                .iter()
                .take(limit)
                .map(|e| json!({"kind": e.kind, "title": e.title, "place": e.place, "lat": e.lat, "lon": e.lon, "time_ms": e.t, "source": e.source}))
                .collect();
            Ok(text(json!({"recorded_at": d.recorded_at, "events": rows})))
        }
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
        _ => Err(format!("unknown tool {name}")),
    }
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
    fn lists_three_read_only_tools() {
        assert_eq!(tools().as_array().unwrap().len(), 3);
    }
}
