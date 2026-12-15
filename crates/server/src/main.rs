//! Globe dashboard server: fetches free public feeds on a timer and serves the
//! globe page on this computer. Run with `--demo` to see sample data only.

mod build;
mod config;
mod http;
mod sample;
mod sources;
mod state;
mod textures;
mod util;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use config::Config;
use http::Fetcher;
use sources::{Id, ALL};
use state::Store;
use std::sync::Arc;
use std::time::Duration;
use tower_http::services::ServeDir;

struct App {
    cfg: Config,
    store: Store,
}

const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data:; \
connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = Config::load(&args);
    if !cfg.is_local() && cfg.token.is_empty() {
        eprintln!("HOST is {}, which other computers can reach. Set DASH_TOKEN in .env first, or use HOST=127.0.0.1.", cfg.host);
        std::process::exit(1);
    }
    let app = Arc::new(App { cfg: cfg.clone(), store: Store::default() });
    let fx = Fetcher::new(&cfg.contact);

    if !cfg.demo {
        for id in ALL {
            if id.enabled(&cfg) {
                tokio::spawn(run_source(*id, app.clone(), fx.clone()));
            } else {
                app.store.set_off(*id, "Turned off in settings");
            }
        }
        let (c2, f2) = (cfg.clone(), fx.clone());
        tokio::spawn(async move { textures::ensure(&c2, &f2).await });
    }

    let router = Router::new()
        .route("/api/globe", get(globe))
        .route("/api/health", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        // Earth pictures are public NASA images, so they need no token (an <img> can't send one).
        .route("/tex/{name}", get(texture))
        .fallback_service(ServeDir::new(&cfg.web_dir))
        .layer(middleware::from_fn(security_headers))
        .with_state(app.clone());

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Couldn't open {addr}: {e}. Is the dashboard already running? Try --port 8790.");
            std::process::exit(1);
        }
    };
    let shown = if cfg.host == "0.0.0.0" { "127.0.0.1" } else { cfg.host.as_str() };
    let url = format!("http://{shown}:{}/", cfg.port);
    println!("Globe dashboard is running at {url}{}", if cfg.demo { "  (demo: sample data only)" } else { "" });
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

/// Fetches one source forever: waits its fresh time after a good fetch, and
/// backs off (1, 2, 4... minutes, never past the fresh time) after a bad one.
async fn run_source(id: Id, app: Arc<App>, fx: Fetcher) {
    let ttl = Duration::from_secs(id.ttl_minutes() * 60);
    let mut fails: u32 = 0;
    loop {
        match id.fetch(&fx, &app.cfg).await {
            Ok(out) => {
                app.store.set_ok(id, out, util::now_ms());
                fails = 0;
                tokio::time::sleep(ttl).await;
            }
            Err(e) => {
                eprintln!("{}: {e}", id.label());
                app.store.set_err(id, e);
                let wait = Duration::from_secs(60u64 << fails.min(6)).min(ttl);
                fails += 1;
                tokio::time::sleep(wait).await;
            }
        }
    }
}

async fn globe(State(app): State<Arc<App>>) -> Response {
    let now = util::now_ms();
    let tex = textures::ready(&app.cfg);
    let data = if app.cfg.demo {
        sample::build(&app.cfg.home, now, tex)
    } else {
        let live = build::build(&app.store, &app.cfg.home, now, tex.clone());
        let all_failed = live.sources.values().filter(|s| s.status != "off").all(|s| s.status == "error");
        if all_failed {
            // Nothing reachable: show the sample, clearly marked, with the real source status.
            let mut d = sample::build(&app.cfg.home, now, tex);
            d.sources.extend(live.sources);
            d
        } else {
            live
        }
    };
    let mut res = Json(data).into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

async fn texture(State(app): State<Arc<App>>, Path(name): Path<String>) -> Response {
    let name = name.trim_end_matches(".jpg");
    let Some(p) = textures::path(&app.cfg, name) else { return StatusCode::NOT_FOUND.into_response() };
    match tokio::fs::read(&p).await {
        Ok(b) => {
            let mut res = Response::new(Body::from(b));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("max-age=86400"));
            res
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// With DASH_TOKEN set, every /api call needs it in x-dash-token.
async fn guard(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let want = app.cfg.token.as_bytes();
    if !want.is_empty() {
        let got = req.headers().get("x-dash-token").map(|v| v.as_bytes()).unwrap_or(b"");
        if !same(got, want) {
            return (StatusCode::UNAUTHORIZED, "token needed").into_response();
        }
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
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), geolocation=(), microphone=(self)"));
    res
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

#[cfg(test)]
mod tests {
    #[test]
    fn token_compare() {
        assert!(super::same(b"abc", b"abc"));
        assert!(!super::same(b"abd", b"abc"));
        assert!(!super::same(b"ab", b"abc"));
    }
}
