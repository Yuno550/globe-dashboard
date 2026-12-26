//! Northern Lights server: fetches free public feeds on a timer and serves the
//! globe page on this computer. One program with the page built in: run it and
//! it opens your browser. Everything it shows comes from the live feeds; with
//! PLAY_FROM it replays a recording of them instead (see recording.rs).

#[cfg(feature = "ask")]
mod ask;
mod assistant;
mod build;
mod cache;
mod citymodels;
mod config;
mod cpu;
mod directions;
mod dossier;
mod embed;
mod flightroute;
mod footprints;
mod footprints_eu;
mod footprints_south;
mod footprints_world;
mod geocode;
mod gibs;
mod hazmap;
mod history;
mod http;
mod idle;
#[cfg(feature = "kokoro")]
mod kokoro;
mod local;
mod mcp;
mod models;
mod opencity;
mod opencity_hk;
mod opentiles;
mod photos;
mod recording;
mod registry;
mod sentinel;
mod settings;
mod sources;
mod state;
mod swiss;
mod tiles;
mod update;
mod util;
#[cfg(feature = "voice")]
mod voice;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use config::Config;
use http::Fetcher;
use sources::{Ctx, ALL};
use state::Store;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

struct App {
    cfg: Config,
    store: Arc<Store>,
    wake: Arc<Notify>,
    started: f64,
    history: Mutex<history::History>,
    tiles: Arc<tiles::Tiles>,
    city: citymodels::CityModels,
    /// Directions, asked for by hand (directions.rs). Off while a recording plays.
    directions: directions::Directions,
    /// The usual route of a clicked airline plane (flightroute.rs). Off while a recording plays.
    routes: flightroute::Routes,
    baselines: Mutex<globe_core::baseline::Baselines>,
    fx: Fetcher,
    /// Camera pictures fetched in the last minute: id -> (when, type, bytes).
    cam_pics: Mutex<std::collections::HashMap<String, (f64, &'static str, Vec<u8>)>>,
    /// Street photo searches of the last few minutes (photos.rs).
    photos: photos::Photos,
    /// Satellite photos asked for in the last hour (sentinel.rs). Off while a recording plays.
    sentinel: sentinel::Sentinel,
    /// A recording of real live data to serve instead of the feeds (PLAY_FROM).
    play: Option<recording::Recording>,
    /// The talk-to-the-app assistant (its keys live in the OS credential store).
    assistant: assistant::Assistant,
    /// A home saved from the page's setup since the program started (settings.rs).
    home_live: std::sync::RwLock<Option<globe_core::model::Home>>,
    /// Typed place and address search online (geocode.rs).
    places: geocode::Places,
}

/// Home as the page should see it now: a home saved from the setup since the
/// start wins, then the one the program started with.
fn live_home(app: &App) -> globe_core::model::Home {
    app.home_live.read().ok().and_then(|h| h.clone()).unwrap_or_else(|| app.cfg.home.clone())
}

const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; \
connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

const COOKIE: &str = "gd_token";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = Config::load(&args);
    if let Err(why) = check_host(&cfg) {
        eprintln!("{why}");
        std::process::exit(1);
    }
    let play = match &cfg.play_from {
        Some(path) => match recording::load(path) {
            Ok(r) => Some(r),
            Err(e) => {
                eprintln!("PLAY_FROM: {e}");
                std::process::exit(1);
            }
        },
        None => None,
    };
    let store = Arc::new(Store::default());
    let wake = Arc::new(Notify::new());
    let hist_path = cfg.data_dir.join("history.json");
    let hist = match &play {
        Some(r) => r.history.clone(),
        None => history::load(&hist_path),
    };
    let fx = Fetcher::new(&cfg.contact);
    let tiles = Arc::new(tiles::Tiles::new(&cfg, fx.clone()));
    let app = Arc::new(App {
        cfg: cfg.clone(),
        store: store.clone(),
        wake: wake.clone(),
        started: util::now_ms(),
        history: Mutex::new(hist),
        tiles: tiles.clone(),
        city: citymodels::CityModels::new(&cfg.data_dir, cfg.city3d && cfg.city_models),
        directions: directions::Directions::new(cfg.directions && play.is_none()),
        routes: flightroute::Routes::new(&cfg.data_dir, cfg.flight_routes && play.is_none()),
        baselines: Mutex::new(if play.is_some() { Default::default() } else { history::load_json(&cfg.data_dir.join("baselines.json")) }),
        fx: fx.clone(),
        cam_pics: Mutex::new(Default::default()),
        photos: Default::default(),
        sentinel: sentinel::Sentinel::new(cfg.sentinel && play.is_none()),
        play,
        home_live: std::sync::RwLock::new(None),
        places: geocode::Places::new(cfg.place_search),
        assistant: assistant::Assistant::new(&cfg.data_dir),
    });

    if app.play.is_some() {
        // A recording: no feed is fetched. The map tiles under it are still the real map.
        tokio::spawn(tiles::prune_loop(tiles.clone()));
        if cfg.record_to.is_some() {
            eprintln!("RECORD_TO is ignored while PLAY_FROM plays a recording.");
        }
    } else {
        let cx = Ctx { fx: fx.clone(), cfg: cfg.clone(), store: store.clone() };
        for id in ALL {
            if id.enabled(&cfg) {
                tokio::spawn(registry::run(*id, cx.clone(), wake.clone()));
            } else {
                let why = if id.info().optin { "Off by default (opt-in): turn it on in .env" } else { "Turned off in .env" };
                store.set_off(*id, why);
            }
        }
        let (c2, f2) = (cfg.clone(), fx.clone());
        tokio::spawn(async move { gibs::ensure(&c2, &f2).await });
        tokio::spawn(gibs::clouds_loop(cfg.clone(), fx.clone()));
        tokio::spawn(history_loop(app.clone(), hist_path));
        tokio::spawn(tiles::prune_loop(tiles.clone()));
        let (t2, home) = (tiles.clone(), cfg.home.clone());
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            t2.keep_home(home.lat, home.lon).await;
        });
        if let Some(path) = cfg.record_to.clone() {
            tokio::spawn(record_loop(app.clone(), path));
        }
    }

    // Once-a-day update check against GitHub Releases (update.rs); off with AUTO_UPDATE=false.
    let updater = update::Updater::new(&cfg.data_dir, cfg.auto_update, app.play.is_some(), cfg.is_local());
    tokio::spawn(update::run(updater.clone()));
    // Local models (voice, read aloud, Ask) are let go after a while unused (idle.rs).
    tokio::spawn(idle::run(cfg.model_idle_s));

    let router = Router::new()
        .route("/api/globe", get(globe))
        .route("/api/health", get(health))
        .route("/api/raw/{id}", get(raw))
        .route("/api/refresh", post(refresh))
        .route("/api/history", get(history_since))
        .route("/api/export", get(export))
        .route("/api/cameras", get(cameras_list))
        .route("/api/dams", get(dams_list))
        .route("/api/cables", get(cables_list))
        .route("/api/avwx/{what}", get(sources::avwx::get_list))
        .route("/api/flightroute", post(flightroute::post_route))
        .route("/api/hazmap/{key}", get(hazmap::list))
        .route("/api/directions", post(directions_post))
        .route("/api/passes", post(passes_post))
        .route("/api/settings", get(settings::get_settings).post(settings::post_settings))
        .route("/api/places", post(geocode::post_places))
        .route("/cam/{id}", get(camera_picture))
        .route("/api/photos", get(photos_near))
        .route("/photo/{id}", get(photo_picture))
        .route("/api/sentinel", post(sentinel_post))
        .route("/sentinel/{pic}", get(sentinel_picture))
        .route("/tex/{name}", get(texture))
        .route("/tiles/{kind}/{z}/{x}/{y}", get(tile))
        .route("/city/{code}", get(city_model))
        .route("/api/city-sheets", post(city_sheets))
        .route("/api/voice/status", get(voice_status))
        .route("/api/voice/download", post(voice_download))
        .route("/api/voice/delete", post(voice_delete))
        .route("/api/voice/use", post(voice_use))
        .route("/api/voice/stt", post(voice_stt))
        .route("/api/ask/status", get(ask_status))
        .route("/api/ask/download", post(ask_download))
        .route("/api/ask/delete", post(ask_delete))
        .route("/api/ask", post(ask_post))
        .route("/api/speak/status", get(speak_status))
        .route("/api/speak/download", post(speak_download))
        .route("/api/speak/delete", post(speak_delete))
        .route("/api/speak", post(speak_post))
        .route("/mcp", post(mcp::handle))
        .merge(update::router(updater))
        .merge(assistant::routes::router())
        .fallback(page)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(middleware::from_fn_with_state(app.clone(), local_only))
        .layer(middleware::from_fn(security_headers))
        .with_state(app.clone());

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Couldn't open {addr}: {e}. Is Northern Lights already running? Try --port 8790.");
            std::process::exit(1);
        }
    };
    let shown = if cfg.host == "0.0.0.0" { "127.0.0.1" } else { cfg.host.as_str() };
    let url = format!("http://{shown}:{}/", cfg.port);
    match &app.play {
        Some(r) => println!(
            "Northern Lights is running at {url}  (playing a recording of the live feeds made {}; nothing is fetched)",
            recording::when(r.recorded_at)
        ),
        None => println!("Northern Lights is running at {url}"),
    }
    if !cfg.token.is_empty() {
        println!("Access token is on. Open {url}?token=<your DASH_TOKEN> once in each browser.");
    }
    #[cfg(feature = "voice")]
    println!(
        "Local speech: processor {}; Parakeet int8 {}",
        cpu::describe(),
        if cpu::int8_speech_ok() { "on" } else { "off (it hears wrong words without VNNI; Whisper or Moonshine is used)" }
    );
    println!("Press Ctrl+C to stop.");
    if cfg.open_browser {
        open_browser(&url);
    }
    let _ = axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            println!("Stopping.");
        })
        .await;
}

/// Anything other than this computer must have a long token.
fn check_host(cfg: &Config) -> Result<(), String> {
    if cfg.is_local() {
        if !cfg.token.is_empty() && cfg.token.len() < config::MIN_TOKEN {
            return Err(format!("DASH_TOKEN is too short. Use at least {} characters.", config::MIN_TOKEN));
        }
        return Ok(());
    }
    if cfg.token.is_empty() {
        return Err(format!(
            "HOST is {}, which other computers can reach. Set DASH_TOKEN in .env first (at least {} random characters), or use HOST=127.0.0.1.",
            cfg.host,
            config::MIN_TOKEN
        ));
    }
    if cfg.token.len() < config::MIN_TOKEN {
        return Err(format!("DASH_TOKEN is too short for HOST={}. Use at least {} random characters.", cfg.host, config::MIN_TOKEN));
    }
    Ok(())
}

fn no_store(mut res: Response) -> Response {
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// What the page gets: the live feeds as they are now (empty when none has
/// loaded, with each feed's error in its status), or the recording being played.
fn globe_data(app: &App) -> globe_core::model::GlobeData {
    let now = util::now_ms();
    let tex = gibs::ready(&app.cfg);
    let saved_home = app.home_live.read().ok().and_then(|h| h.clone());
    if let Some(r) = &app.play {
        let mut d = r.data();
        // A home saved from the setup while a recording plays shows at once.
        if let Some(h) = saved_home {
            d.home = h;
        }
        // Earth pictures and clouds as saved on this computer.
        d.textures = tex;
        d.clouds = gibs::cloud_ready(&app.cfg);
        // The radar picture itself isn't in a recording: shown only when that very one is still on disk.
        d.radar = sources::radar::saved(&app.cfg.data_dir, d.radar);
        d.city3d = app.tiles.on;
        d.directions = app.directions.on;
        return d;
    }
    let mut data = build::build(&app.store, saved_home.as_ref().unwrap_or(&app.cfg.home), now, tex);
    data.sources.insert("imagery".into(), gibs::status(&app.cfg));
    data.sources.insert("clouds".into(), gibs::cloud_status(&app.cfg));
    data.clouds = gibs::cloud_ready(&app.cfg);
    data.radar = sources::radar::current(&app.cfg.data_dir, data.radar, now);
    data.city3d = app.tiles.on;
    data.directions = app.directions.on;
    // Which speech model hears the mic, and why when it isn't the one chosen (cpu.rs).
    #[cfg(feature = "voice")]
    data.sources.insert("speech".into(), models::speech_status(&app.cfg.data_dir));
    if app.tiles.on {
        data.sources.insert("city3d".into(), app.tiles.status());
        data.sources.insert("citymodels".into(), app.city.status());
        for (k, st) in app.city.open_statuses() {
            data.sources.insert(k.into(), st);
        }
    }
    if let Ok(b) = app.baselines.lock() {
        data.side.extend(b.unusual().iter().map(|u| u.to_side(now)));
    }
    data
}

/// Every feed's status row, as in the globe data, without building the rest of
/// it (pins, planes, satellite tracks, dossiers): Feed Health and the start-up
/// check ask for this, and the whole build costs far more than they need.
fn feed_statuses(app: &App) -> (std::collections::BTreeMap<String, globe_core::model::SourceStatus>, f64) {
    if let Some(r) = &app.play {
        return (r.data.sources.clone(), r.recorded_at);
    }
    let now = util::now_ms();
    let mut out: std::collections::BTreeMap<String, globe_core::model::SourceStatus> = app
        .store
        .read(|slots| {
            let empty = state::Slot::default();
            ALL.iter().map(|id| (id.key().to_string(), build::status(*id, slots.get(id).unwrap_or(&empty), now))).collect()
        })
        .unwrap_or_default();
    out.insert("imagery".into(), gibs::status(&app.cfg));
    out.insert("clouds".into(), gibs::cloud_status(&app.cfg));
    #[cfg(feature = "voice")]
    out.insert("speech".into(), models::speech_status(&app.cfg.data_dir));
    if app.tiles.on {
        out.insert("city3d".into(), app.tiles.status());
        out.insert("citymodels".into(), app.city.status());
        for (k, st) in app.city.open_statuses() {
            out.insert(k.into(), st);
        }
    }
    (out, 0.0)
}

/// RECORD_TO: saves the live data once the feeds have loaded, then every 10 minutes.
async fn record_loop(app: Arc<App>, path: std::path::PathBuf) {
    // Feeds that load only while someone is looking (ships, lightning) load for a recording too.
    util::seen_viewer();
    tokio::time::sleep(std::time::Duration::from_secs(app.cfg.record_after_s)).await;
    // Feeds still loading get up to five more minutes.
    for _ in 0..60 {
        util::seen_viewer();
        if !feed_statuses(&app).0.values().any(|s| s.status == "loading") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
    loop {
        util::seen_viewer();
        let r = make_recording(&app);
        let ok = r.data.sources.values().filter(|s| s.status == "ok").count();
        match recording::save(&path, &r).await {
            Ok(()) => println!(
                "Recorded the live data to {}: {} pins, {} planes, {} ships, {} feeds ok",
                path.display(),
                r.data.events.len(),
                r.data.planes.len(),
                r.data.ships.len(),
                ok
            ),
            Err(e) => eprintln!("RECORD_TO: {e}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(600)).await;
    }
}

/// The live data as one recording: the globe data, cameras, raw payloads and history.
fn make_recording(app: &App) -> recording::Recording {
    let data = globe_data(app);
    let raw = recording::raw_ids(&data).into_iter().filter_map(|id| raw_text(app, &id).map(|t| (id, t))).collect();
    recording::Recording {
        format: recording::FORMAT.into(),
        version: 1,
        recorded_at: util::now_ms(),
        history: app.history.lock().map(|h| h.clone()).unwrap_or_default(),
        cameras: cameras_json(app),
        raw,
        data,
    }
}

async fn globe(State(app): State<Arc<App>>) -> Response {
    util::seen_viewer();
    no_store(Json(globe_data(&app)).into_response())
}

/// Notes new items and a few counts every 5 minutes, and saves them for a week.
async fn history_loop(app: Arc<App>, path: std::path::PathBuf) {
    // Let the feeds load first.
    tokio::time::sleep(std::time::Duration::from_secs(90)).await;
    loop {
        let d = globe_data(&app);
        let copy = app.history.lock().ok().map(|mut h| {
            h.record(&d, util::now_ms());
            h.clone()
        });
        if let Some(h) = copy {
            history::save(&path, &h).await;
        }
        let base = app.baselines.lock().ok().map(|mut b| {
            b.add(&d.events, util::now_ms());
            b.clone()
        });
        if let Some(b) = base {
            history::save(&path.with_file_name("baselines.json"), &b).await;
        }
        // Not held through the wait; and the freed pages of this pass and the
        // feeds' last fetches go back to the system (util::trim_memory).
        drop(d);
        util::trim_memory();
        tokio::time::sleep(std::time::Duration::from_millis(history::EVERY_MS)).await;
    }
}

fn query_num(uri: &Uri, key: &str) -> Option<f64> {
    uri.query()?.split('&').find_map(|kv| kv.strip_prefix(&format!("{key}="))?.parse().ok())
}

/// What showed up since a time (ms): new items and the counts over time.
async fn history_since(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let since = query_num(&uri, "since").unwrap_or(0.0);
    let h = app.history.lock().map(|h| h.since(since)).unwrap_or_default();
    no_store(Json(h).into_response())
}

/// One .globe file with the current data and the last week, for offline replay. It is made to
/// be shared, so the home and everything that points at it stay out.
async fn export(State(app): State<Arc<App>>) -> Response {
    let now = util::now_ms();
    let f = history::GlobeFile {
        format: history::FORMAT.into(),
        version: 1,
        exported_at: now,
        data: globe_data(&app),
        history: app.history.lock().map(|h| h.clone()).unwrap_or_default(),
    }
    .without_home();
    let Ok(body) = serde_json::to_vec(&f) else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    let name = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now as i64)
        .map(|d| d.format("northern-lights-%Y%m%d-%H%M.globe").to_string())
        .unwrap_or_else(|| "northern-lights.globe".into());
    let mut res = Response::new(Body::from(body));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    no_store(res)
}

/// Every feed's health: status, age, latency, address in use, license, breaker.
async fn health(State(app): State<Arc<App>>) -> Response {
    let (sources, recorded_at) = feed_statuses(&app);
    let now = util::now_ms();
    let feeds: Vec<serde_json::Value> = sources
        .iter()
        .map(|(k, s)| {
            serde_json::json!({
                "id": k, "label": s.label, "group": s.group, "status": s.status, "note": s.note,
                "age_s": if s.updated_at > 0.0 { ((now - s.updated_at) / 1000.0).round() } else { -1.0 },
                "latency_ms": s.latency_ms, "url": s.url, "backup": s.backup, "license": s.license, "license_url": s.license_url,
                "fails": s.fails, "breaker": s.breaker, "next_in_s": if s.next_at > 0.0 { ((s.next_at - now) / 1000.0).max(0.0).round() } else { -1.0 },
                "ttl_s": s.ttl_s, "from_disk": s.cached, "opt_in": s.optin,
            })
        })
        .collect();
    let ok = sources.values().filter(|s| s.status == "ok").count();
    let body = serde_json::json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        // When the data being played back was recorded; 0 when it is live.
        "recorded_at": recorded_at,
        "page_built_in": embed::has_page() && app.cfg.web_dir.is_none(),
        "uptime_s": ((now - app.started) / 1000.0).round(),
        "feeds_ok": ok,
        "feeds": feeds,
    });
    no_store(Json(body).into_response())
}

/// One item as its source sent it, with who sent it and when, from the live feeds.
fn raw_text(app: &App, id: &str) -> Option<String> {
    app.store.raw(id).map(|(src, r)| {
        let when = app.store.with(src, |s| s.updated_at).unwrap_or(0.0);
        let at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(when as i64)
            .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
            .unwrap_or_default();
        format!("Source: {}\nFetched: {at}\n\n{r}", src.label())
    })
}

/// The item as its source sent it, as plain text.
async fn raw(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let id: String = id.chars().take(120).collect();
    let text = match &app.play {
        Some(r) => r.raw.get(&id).cloned(),
        None => raw_text(&app, &id),
    };
    match text {
        Some(t) => {
            let mut res = Response::new(Body::from(t));
            res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
            no_store(res)
        }
        None => (StatusCode::NOT_FOUND, "No raw copy for that item (it may have been replaced by a newer fetch).").into_response(),
    }
}

/// Fetches feeds again now. KEV, EPSS, NVD and satellites never refetch this way.
async fn refresh(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if headers.get("x-requested-with").map(|v| v.as_bytes()) != Some(b"globe") {
        return (StatusCode::FORBIDDEN, "missing header").into_response();
    }
    app.wake.notify_waiters();
    no_store(Json(serde_json::json!({"ok": true})).into_response())
}

fn from_page(headers: &HeaderMap) -> bool {
    headers.get("x-requested-with").map(|v| v.as_bytes()) == Some(b"globe")
}

fn query_str(uri: &Uri, key: &str) -> String {
    uri.query()
        .unwrap_or("")
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.' || *c == '_')
        .take(40)
        .collect()
}

/// Memory in GB, for suggesting a model that fits. 0 when unknown.
fn ram_gb() -> f64 {
    #[cfg(any(feature = "voice", feature = "ask"))]
    {
        let mut s = sysinfo::System::new();
        s.refresh_memory();
        s.total_memory() as f64 / 1_073_741_824.0
    }
    #[cfg(not(any(feature = "voice", feature = "ask")))]
    {
        0.0
    }
}

const VOICE_BUILT: bool = cfg!(feature = "voice");
const ASK_BUILT: bool = cfg!(feature = "ask");
const SPEAK_BUILT: bool = cfg!(feature = "kokoro");

async fn voice_status(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let lang = query_str(&uri, "lang");
    no_store(Json(models::status_json(&app.cfg.data_dir, models::Kind::Speech, VOICE_BUILT, ram_gb(), &lang)).into_response())
}

async fn ask_status(State(app): State<Arc<App>>) -> Response {
    no_store(Json(models::status_json(&app.cfg.data_dir, models::Kind::Ask, ASK_BUILT, ram_gb(), "")).into_response())
}

fn model_for(uri: &Uri, kind: models::Kind) -> Option<&'static models::Model> {
    match kind {
        models::Kind::Speech => models::find(&query_str(uri, "id")).filter(|m| m.kind == kind),
        models::Kind::Ask | models::Kind::ReadAloud => models::CATALOG.iter().find(|m| m.kind == kind),
    }
}

fn fail(code: StatusCode, msg: &str) -> Response {
    let mut r = (code, msg.to_string()).into_response();
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    r
}

async fn model_download(app: &App, headers: &HeaderMap, uri: &Uri, kind: models::Kind, built: bool) -> Response {
    if !from_page(headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    if !built {
        return fail(StatusCode::NOT_IMPLEMENTED, "This copy was built without that feature.");
    }
    let Some(m) = model_for(uri, kind) else { return fail(StatusCode::NOT_FOUND, "unknown model") };
    match models::start_download(app.cfg.data_dir.clone(), m) {
        Ok(()) => no_store(Json(serde_json::json!({"ok": true})).into_response()),
        Err(e) => fail(StatusCode::CONFLICT, &e),
    }
}

async fn model_delete(app: &App, headers: &HeaderMap, uri: &Uri, kind: models::Kind) -> Response {
    if !from_page(headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let Some(m) = model_for(uri, kind) else { return fail(StatusCode::NOT_FOUND, "unknown model") };
    #[cfg(feature = "voice")]
    voice::unload();
    #[cfg(feature = "ask")]
    ask::unload();
    #[cfg(feature = "kokoro")]
    kokoro::unload();
    util::trim_memory();
    match models::delete(&app.cfg.data_dir, m) {
        Ok(()) => no_store(Json(serde_json::json!({"ok": true})).into_response()),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

async fn voice_download(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    model_download(&app, &headers, &uri, models::Kind::Speech, VOICE_BUILT).await
}

async fn voice_delete(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    model_delete(&app, &headers, &uri, models::Kind::Speech).await
}

async fn ask_download(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    model_download(&app, &headers, &uri, models::Kind::Ask, ASK_BUILT).await
}

async fn ask_delete(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    model_delete(&app, &headers, &uri, models::Kind::Ask).await
}

async fn voice_use(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    match models::set_active(&app.cfg.data_dir, &query_str(&uri, "id")) {
        Ok(()) => no_store(Json(serde_json::json!({"ok": true})).into_response()),
        Err(e) => fail(StatusCode::BAD_REQUEST, &e),
    }
}

/// Speech arrives as 16 kHz mono f32 samples: whole samples, a tenth of a
/// second to 30 seconds. An empty clip (a tap on the mic) gets a plain answer
/// instead of reaching the speech model.
fn audio_ok(len: usize) -> Result<(), &'static str> {
    if len % 4 != 0 || len > 30 * 16_000 * 4 {
        return Err("audio must be up to 30 seconds of 16 kHz samples");
    }
    if len < 1_600 * 4 {
        return Err("I didn't hear anything. Try again and speak a little longer.");
    }
    Ok(())
}

/// 16 kHz mono f32 (little-endian) in, text out. At most 30 seconds.
async fn voice_stt(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri, body: axum::body::Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    if let Err(why) = audio_ok(body.len()) {
        return fail(StatusCode::BAD_REQUEST, why);
    }
    #[cfg(feature = "voice")]
    {
        let samples: Vec<f32> = body
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 })
            .collect();
        let lang = query_str(&uri, "lang");
        let data = app.cfg.data_dir.clone();
        match tokio::task::spawn_blocking(move || voice::transcribe(&data, &samples, &lang)).await {
            Ok(Ok(text)) => no_store(Json(serde_json::json!({"text": text})).into_response()),
            Ok(Err(e)) => {
                eprintln!("speech to text: {e}");
                fail(StatusCode::SERVICE_UNAVAILABLE, &e)
            }
            Err(_) => fail(StatusCode::INTERNAL_SERVER_ERROR, "the speech model stopped"),
        }
    }
    #[cfg(not(feature = "voice"))]
    {
        let _ = (app, uri);
        fail(StatusCode::NOT_IMPLEMENTED, "This copy was built without local voice.")
    }
}

async fn speak_status(State(app): State<Arc<App>>) -> Response {
    no_store(Json(models::status_json(&app.cfg.data_dir, models::Kind::ReadAloud, SPEAK_BUILT, ram_gb(), "")).into_response())
}

async fn speak_download(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    model_download(&app, &headers, &uri, models::Kind::ReadAloud, SPEAK_BUILT).await
}

async fn speak_delete(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    model_delete(&app, &headers, &uri, models::Kind::ReadAloud).await
}

/// Kokoro reads a short text aloud: plain text in, a WAV file out (24 kHz mono).
async fn speak_post(State(app): State<Arc<App>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let text = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("text").and_then(|q| q.as_str()).map(String::from))
        .unwrap_or_default();
    if text.trim().is_empty() || text.len() > 1500 {
        return fail(StatusCode::BAD_REQUEST, "text must be 1 to 1500 characters");
    }
    #[cfg(feature = "kokoro")]
    {
        let data = app.cfg.data_dir.clone();
        match tokio::task::spawn_blocking(move || kokoro::speak(&data, &text)).await {
            Ok(Ok(wav)) => {
                let mut res = Response::new(Body::from(wav));
                res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/wav"));
                no_store(res)
            }
            Ok(Err(e)) => fail(StatusCode::SERVICE_UNAVAILABLE, &e),
            Err(_) => fail(StatusCode::INTERNAL_SERVER_ERROR, "the voice model stopped"),
        }
    }
    #[cfg(not(feature = "kokoro"))]
    {
        let _ = (app, text);
        fail(StatusCode::NOT_IMPLEMENTED, "This copy was built without the Kokoro voice.")
    }
}

/// The Ask box's local model. Plain text out; the page adds "may be wrong".
async fn ask_post(State(app): State<Arc<App>>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let q = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v.get("q").and_then(|q| q.as_str()).map(String::from))
        .unwrap_or_default();
    if q.trim().is_empty() || q.len() > 2000 {
        return fail(StatusCode::BAD_REQUEST, "empty question");
    }
    #[cfg(feature = "ask")]
    {
        let data = app.cfg.data_dir.clone();
        match tokio::task::spawn_blocking(move || ask::answer(&data, &q)).await {
            Ok(Ok(text)) => {
                no_store(Json(serde_json::json!({"text": text, "source": "Qwen3 1.7B, running on this computer"})).into_response())
            }
            Ok(Err(e)) => fail(StatusCode::SERVICE_UNAVAILABLE, &e),
            Err(_) => fail(StatusCode::INTERNAL_SERVER_ERROR, "the model stopped"),
        }
    }
    #[cfg(not(feature = "ask"))]
    {
        let _ = (app, q);
        fail(StatusCode::NOT_IMPLEMENTED, "This copy was built without the Ask model.")
    }
}

/// A route between two places: ?mode=car|bike|foot and flat, flon, tlat, tlon. One press, one request.
async fn directions_post(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let at = |k: &str| query_num(&uri, k).unwrap_or(f64::NAN);
    match app.directions.get(&query_str(&uri, "mode"), (at("flat"), at("flon")), (at("tlat"), at("tlon"))).await {
        Ok(r) => no_store(Json(r).into_response()),
        Err((code, why)) => fail(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), &why),
    }
}

/// Satellite passes over a place in the next day: ?lat and lon. Worked out here; asks no outside server.
async fn passes_post(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    if app.play.is_some() {
        return fail(StatusCode::CONFLICT, "A recording holds no orbit data, so only what is up now can be shown.");
    }
    let at = |k: &str| query_num(&uri, k).unwrap_or(f64::NAN);
    match sources::sats::passes_over(&app.store, at("lat"), at("lon")).await {
        Ok(p) => no_store(Json(p).into_response()),
        Err((code, why)) => fail(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), &why),
    }
}

/// A recent Sentinel-2 photo of a square: ?lat, lon and km (half its width), and day ("2026-06-30")
/// for the newest one up to that day. One press of SAT PHOTO.
async fn sentinel_post(State(app): State<Arc<App>>, headers: HeaderMap, uri: Uri) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let at = |k: &str| query_num(&uri, k).unwrap_or(f64::NAN);
    let day = query_str(&uri, "day");
    match app.sentinel.get(&app.fx, at("lat"), at("lon"), at("km"), Some(&day)).await {
        Ok(s) => no_store(Json(s).into_response()),
        Err((code, why)) => fail(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), &why),
    }
}

/// The picture of a photo made in the last hour. Asks no outside server.
async fn sentinel_picture(State(app): State<Arc<App>>, Path(pic): Path<String>) -> Response {
    let Some(b) = app.sentinel.picture(&pic) else { return StatusCode::NOT_FOUND.into_response() };
    let mut res = Response::new(Body::from(b));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    res
}

async fn texture(State(app): State<Arc<App>>, Path(name): Path<String>) -> Response {
    let name = name.trim_end_matches(".jpg").trim_end_matches(".png");
    let (p, kind) = if name.starts_with("clouds-") {
        (gibs::cloud_by_name(&app.cfg, name), "image/png")
    } else if name.starts_with("radar-") {
        (sources::radar::by_name(&app.cfg.data_dir, name), "image/png")
    } else {
        (gibs::path(&app.cfg, name), "image/jpeg")
    };
    let Some(p) = p else { return StatusCode::NOT_FOUND.into_response() };
    match tokio::fs::read(&p).await {
        Ok(b) => {
            let mut res = Response::new(Body::from(b));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
            res
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// One map tile for the close-up 3D view.
async fn tile(State(app): State<Arc<App>>, Path((kind, z, x, y)): Path<(String, String, String, String)>) -> Response {
    let Some(k) = tiles::Kind::parse(&kind) else { return StatusCode::NOT_FOUND.into_response() };
    let Some((z, x, y)) = tiles::parse_zxy(k, &z, &x, &y) else { return StatusCode::NOT_FOUND.into_response() };
    if !app.tiles.has(k, z, x, y) {
        app.tiles.warm(k, z, x, y);
    }
    match app.tiles.get(k, z, x, y).await {
        Ok(b) => {
            let mut res = Response::new(Body::from(b));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static(k.mime()));
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=604800"));
            res
        }
        Err(e) => (StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

/// Real building shapes for one 1 km grid square (a JIS third mesh code in Japan,
/// an "E" square elsewhere), from an open city model; 204 when none covers it.
async fn city_model(State(app): State<Arc<App>>, Path(code): Path<String>) -> Response {
    let code = code.trim_end_matches(".gcm").to_string();
    if citymodels::square_box(&code).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match app.city.get(&code).await {
        Ok(Some(b)) => {
            let mut res = Response::new(Body::from(b));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
            // Not for long while buildings are missing from it.
            let keeps = if app.city.page_keeps(&code) > 3600 { "private, max-age=604800" } else { "private, max-age=3600" };
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static(keeps));
            res
        }
        Ok(None) => {
            let mut res = StatusCode::NO_CONTENT.into_response();
            res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
            res
        }
        // The page shows its download button on this one.
        Err(e) if e == swiss::ASK => no_store((StatusCode::PRECONDITION_REQUIRED, e).into_response()),
        Err(e) => (StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

/// The person pressed the button for Zurich's big map sheets (up to 260 MB each).
async fn city_sheets(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if !from_page(&headers) {
        return (StatusCode::FORBIDDEN, "missing header").into_response();
    }
    app.city.allow_sheets();
    no_store(Json(serde_json::json!({"ok": true})).into_response())
}

/// Every public road camera that loaded, without picture addresses: the page
/// asks /cam/<id> for a picture. An empty list until a camera feed loads.
async fn cameras_list(State(app): State<Arc<App>>) -> Response {
    let body = match &app.play {
        Some(r) if r.cameras.is_object() => r.cameras.clone(),
        Some(_) => serde_json::json!({"feeds": {}, "cams": []}),
        None => cameras_json(&app),
    };
    no_store(Json(body).into_response())
}

/// Large US dams, asked for by the page only once that layer is switched on. A recording has none.
async fn dams_list(State(app): State<Arc<App>>) -> Response {
    let list = match &app.play {
        Some(_) => None,
        None => app.store.with(sources::Id::Dams, |slot| globe_core::infra::DamList { at: slot.updated_at, dams: slot.out.dams.clone() }),
    };
    no_store(Json(list.unwrap_or_default()).into_response())
}

/// Undersea cables beside the shipped copy, asked for once that layer is on. A recording has none.
async fn cables_list(State(app): State<Arc<App>>) -> Response {
    let mut list = globe_core::cables::CableList::default();
    if app.play.is_none() {
        let mut read = |id: sources::Id| {
            let got = app.store.with(id, |slot| {
                list.rows.extend(slot.out.cables.iter().cloned());
                slot.updated_at
            });
            let at = got.unwrap_or(0.0);
            list.waiting |= at == 0.0 && id.enabled(&app.cfg);
            at
        };
        let (us, eu) = (read(sources::Id::CablesUs), read(sources::Id::CablesEu));
        (list.at_us, list.at_eu) = (us, eu);
    }
    no_store(Json(list).into_response())
}

fn cameras_json(app: &App) -> serde_json::Value {
    use sources::cameras;
    // Read in place: copying each camera feed's whole slot (with every raw
    // payload) for each request was the slow part of this answer.
    let mut list: Vec<serde_json::Value> = Vec::new();
    for f in cameras::FEEDS {
        app.store.with(f.id, |slot| list.extend(slot.out.cameras.iter().map(|c| serde_json::json!([c.id, c.name, c.lat, c.lon]))));
    }
    let feeds: serde_json::Map<String, serde_json::Value> = cameras::FEEDS
        .iter()
        .map(|f| {
            (
                f.key.to_string(),
                serde_json::json!({"label": f.label, "credit": f.credit, "license": f.license, "license_url": f.license_url, "page": f.page}),
            )
        })
        .collect();
    serde_json::json!({"feeds": feeds, "cams": list})
}

/// One camera's latest still picture, fetched from that agency's own image host
/// only, checked to be a picture, and kept for 45 seconds.
async fn camera_picture(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    use sources::cameras;
    const KEEP_MS: f64 = 45_000.0;
    let now = util::now_ms();
    let send = |kind: &'static str, b: Vec<u8>| {
        let mut res = Response::new(Body::from(b));
        let h = res.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=30"));
        res
    };
    if app.play.is_some() {
        return (StatusCode::NOT_FOUND, "camera pictures come live only; this is a recording").into_response();
    }
    if let Some((_, kind, b)) = app.cam_pics.lock().ok().and_then(|m| m.get(&id).filter(|e| now - e.0 < KEEP_MS).cloned()) {
        return send(kind, b);
    }
    let Some(feed) = cameras::feed_of(&id) else { return StatusCode::NOT_FOUND.into_response() };
    let stored = app.store.with(feed.id, |slot| slot.out.cameras.iter().find(|c| c.id == id).map(|c| c.img.clone())).flatten();
    // Lists whose picture address changes every minute are read again here.
    let img = match stored {
        Some(old) => Some(cameras::fresh_img(feed, &id, &app.fx).await.unwrap_or(old)),
        None => None,
    };
    let Some(img) = img.filter(|u| cameras::allowed(feed, u)) else {
        return (StatusCode::NOT_FOUND, "no picture for this camera").into_response();
    };
    const PIC_ACCEPT: &str = "image/jpeg, image/png, image/gif, image/webp";
    let mut b = match app.fx.bytes(&img, PIC_ACCEPT, 4 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
    };
    // Some agencies (Geneva, for one) rewrite their pictures in place every
    // minute, so a read can land mid-write and come back empty: ask once more.
    if b.is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        if let Ok(again) = app.fx.bytes(&img, PIC_ACCEPT, 4 * 1024 * 1024).await {
            b = again;
        }
    }
    let Some(kind) = cameras::image_type(&b) else {
        let start: String = b.iter().take(24).map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '.' }).collect();
        return (
            StatusCode::BAD_GATEWAY,
            format!("the camera sent something that isn't a picture ({} bytes, starting \"{start}\")", b.len()),
        )
            .into_response();
    };
    if let Ok(mut m) = app.cam_pics.lock() {
        m.retain(|_, e| now - e.0 < KEEP_MS);
        if m.len() < 64 {
            m.insert(id, (now, kind, b.clone()));
        }
    }
    send(kind, b)
}

/// Street-level photos around a place, only when the page asks (a press of STREET PHOTOS).
async fn photos_near(State(app): State<Arc<App>>, uri: Uri) -> Response {
    if app.play.is_some() {
        return (StatusCode::NOT_FOUND, "Street photos come live only; this is a recording.").into_response();
    }
    if !app.cfg.street_photos {
        return (StatusCode::NOT_FOUND, "Street photos are turned off (STREET_PHOTOS=false in .env).").into_response();
    }
    let (Some(lat), Some(lon)) = (query_num(&uri, "lat"), query_num(&uri, "lon")) else {
        return (StatusCode::BAD_REQUEST, "needs lat and lon").into_response();
    };
    if !util::valid_lat_lon(lat, lon) {
        return (StatusCode::BAD_REQUEST, "that isn't a place on Earth").into_response();
    }
    match app.photos.near(&app.fx, lat, lon).await {
        Ok(list) => no_store(Json(list).into_response()),
        Err(e) => (StatusCode::BAD_GATEWAY, format!("No street photos right now: {e}.")).into_response(),
    }
}

/// One street photo's small picture, only for a photo a recent search found, and
/// only from its own server's address. Never written to disk.
async fn photo_picture(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(url) = app.photos.thumb(&id) else { return StatusCode::NOT_FOUND.into_response() };
    let b = match app.fx.bytes(&url, "image/jpeg, image/webp", 4 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => return (StatusCode::BAD_GATEWAY, e).into_response(),
    };
    let Some(kind) = sources::cameras::image_type(&b) else {
        return (StatusCode::BAD_GATEWAY, "Panoramax sent something that isn't a picture").into_response();
    };
    let mut res = Response::new(Body::from(b));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=600"));
    res
}

async fn page(State(app): State<Arc<App>>, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    embed::serve(uri.path(), app.cfg.web_dir.as_deref()).await
}

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    // A browser may send several Cookie headers; any of them can hold ours.
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|raw| raw.split(';'))
        .map(str::trim)
        .find_map(|kv| kv.strip_prefix(&format!("{COOKIE}=")))
        .map(String::from)
}

fn query_token(uri: &Uri) -> Option<String> {
    uri.query()?.split('&').find_map(|kv| kv.strip_prefix("token=")).map(String::from)
}

/// A token from an address or a cookie matches as written or with its %XX
/// escapes read: a browser sends a token with symbols ("/", "=", ";") escaped.
fn token_matches(got: &str, want: &[u8]) -> bool {
    same(got.as_bytes(), want) || (got.contains('%') && same(pct_decode(got).as_bytes(), want))
}

/// %XX back to text. A plus stays a plus: people type tokens into the
/// address bar, where "+" is just "+".
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex_digit(b[i + 1]), hex_digit(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_digit(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}

/// A token as a cookie value: letters, digits and - . _ ~ as they are, the
/// rest as %XX, so a token with ";" or spaces can't break the cookie.
fn cookie_value(t: &str) -> String {
    t.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Where to send the browser once the token is in a cookie: the same page,
/// with the rest of its address but not the token. Never "//host", which a
/// browser reads as another site.
fn after_token(uri: &Uri) -> String {
    let path = uri.path();
    let path = if path.starts_with("//") || !path.starts_with('/') { "/" } else { path };
    let rest: Vec<&str> = uri.query().unwrap_or("").split('&').filter(|kv| !kv.is_empty() && !kv.starts_with("token=")).collect();
    if rest.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", rest.join("&"))
    }
}

/// With DASH_TOKEN set, every request needs it: the page, its files, the Earth
/// pictures and the API. Open the page once with ?token=… and the browser
/// keeps it in a cookie that scripts can't read.
async fn guard(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let want = app.cfg.token.as_bytes();
    // OpenAI's sign-in comes back here from another site, so the dashboard's
    // SameSite cookie isn't sent; the one-time state in the address is the check.
    if want.is_empty() || req.uri().path() == "/auth/callback" {
        return next.run(req).await;
    }
    let h = req.headers();
    let header_ok = h.get("x-dash-token").is_some_and(|v| same(v.as_bytes(), want));
    let cookie_ok = cookie_token(h).is_some_and(|c| token_matches(&c, want));
    if header_ok || cookie_ok {
        return next.run(req).await;
    }
    if let Some(q) = query_token(req.uri()) {
        if token_matches(&q, want) && req.method() == Method::GET {
            // Swap the token in the address for a cookie, and drop it from the address.
            let mut res = Response::new(Body::empty());
            *res.status_mut() = StatusCode::SEE_OTHER;
            let to = after_token(req.uri());
            if let Ok(v) = HeaderValue::from_str(&to) {
                res.headers_mut().insert(header::LOCATION, v);
            }
            let c = format!("{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000", cookie_value(&app.cfg.token));
            if let Ok(v) = HeaderValue::from_str(&c) {
                res.headers_mut().insert(header::SET_COOKIE, v);
            }
            return no_store(res);
        }
    }
    let mut res = (
        StatusCode::UNAUTHORIZED,
        "Northern Lights needs its access token here. Open the address once with ?token=YOUR_TOKEN at the end (DASH_TOKEN in .env).",
    )
        .into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    no_store(res)
}

/// Turns away other web sites: a site name pointed at this computer, and a
/// page elsewhere that tries to download, delete or refresh (see local.rs).
async fn local_only(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok());
    let refuse = |why: &'static str| {
        let mut res = (StatusCode::FORBIDDEN, why).into_response();
        res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
        no_store(res)
    };
    if !local::host_ok(app.cfg.is_local(), get("host")) {
        return refuse("This dashboard answers only at http://127.0.0.1 or http://localhost on this computer.");
    }
    let reads = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !reads && !local::write_ok(get("origin"), get("sec-fetch-site"), get("host")) {
        return refuse("Other web sites can't change Northern Lights. Use its own page.");
    }
    next.run(req).await
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("content-security-policy", HeaderValue::from_static(CSP));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), geolocation=(), microphone=(self)"));
    res
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_size_checks() {
        assert!(audio_ok(16_000 * 4).is_ok());
        assert!(audio_ok(0).unwrap_err().contains("didn't hear"));
        assert!(audio_ok(7).is_err());
        assert!(audio_ok(31 * 16_000 * 4).is_err());
    }

    #[test]
    fn token_compare() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abd", b"abc"));
        assert!(!same(b"ab", b"abc"));
    }

    #[test]
    fn reads_token_from_cookie_and_query() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("a=1; gd_token=secret-secret-123; b=2"));
        assert_eq!(cookie_token(&h).as_deref(), Some("secret-secret-123"));
        let u: Uri = "/?x=1&token=abc".parse().unwrap();
        assert_eq!(query_token(&u).as_deref(), Some("abc"));
    }

    #[test]
    fn tokens_with_symbols_survive_the_address_and_the_cookie() {
        let token = "a+b/c=d;e f%-0123456789";
        let want = token.as_bytes();
        let u: Uri = "/?token=a%2Bb%2Fc%3Dd%3Be%20f%25-0123456789".parse().unwrap();
        assert!(token_matches(&query_token(&u).unwrap(), want));
        let typed: Uri = "/?token=a+b-0123456789".parse().unwrap();
        assert!(token_matches(&query_token(&typed).unwrap(), b"a+b-0123456789"), "a typed plus stays a plus");
        assert!(token_matches("ab%41", b"ab%41"), "a token that itself holds % still matches as written");
        assert!(!token_matches("wrong", want));
        let c = cookie_value(token);
        assert!(!c.contains(';') && !c.contains(' '), "{c}");
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_str(&format!("gd_token={c}")).unwrap());
        assert!(token_matches(&cookie_token(&h).unwrap(), want));
        // A plain token reads the same as before, so cookies already set keep working.
        assert_eq!(cookie_value("ci-token-0123456789abcdef"), "ci-token-0123456789abcdef");
        assert_eq!(pct_decode("100%"), "100%");
        assert_eq!(pct_decode("%zz"), "%zz");
        assert_eq!(pct_decode("%a€x"), "%a€x", "no panic on a broken escape before a wide letter");
        let mut two = HeaderMap::new();
        two.append(header::COOKIE, HeaderValue::from_static("a=1"));
        two.append(header::COOKIE, HeaderValue::from_static("gd_token=x-y"));
        assert_eq!(cookie_token(&two).as_deref(), Some("x-y"));
    }

    #[test]
    fn token_redirect_keeps_the_page_and_stays_here() {
        let u: Uri = "/?token=abc".parse().unwrap();
        assert_eq!(after_token(&u), "/");
        let u: Uri = "/?near=250&token=abc&v=1".parse().unwrap();
        assert_eq!(after_token(&u), "/?near=250&v=1");
        let u = Uri::builder().path_and_query("//evil.example/?token=abc").build().unwrap();
        assert_eq!(after_token(&u), "/", "never a link to another site");
    }

    #[test]
    fn host_rules() {
        let mut c = Config::load(&[]);
        c.host = "0.0.0.0".into();
        c.token = String::new();
        assert!(check_host(&c).is_err());
        c.token = "short".into();
        assert!(check_host(&c).is_err());
        c.token = "a-long-enough-token-1234".into();
        assert!(check_host(&c).is_ok());
        c.host = "127.0.0.1".into();
        c.token = String::new();
        assert!(check_host(&c).is_ok());
    }
}
