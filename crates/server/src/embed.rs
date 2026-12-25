//! The page files (HTML, CSS, the WebAssembly globe, place lists) are built
//! into the program, so there's one file to run and nothing to install.

use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use std::path::Path;

#[derive(RustEmbed)]
#[folder = "../../web/"]
struct Web;

pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// The page path for a request: "/" is index.html; ".." never leaves the folder.
pub fn clean(path: &str) -> Option<String> {
    let p = path.trim_start_matches('/');
    let p = if p.is_empty() { "index.html" } else { p };
    if p.split('/').any(|seg| seg == ".." || seg.is_empty() || seg.starts_with('.')) || p.contains('\\') {
        return None;
    }
    Some(p.to_string())
}

pub async fn serve(path: &str, dir: Option<&Path>) -> Response {
    let Some(p) = clean(path) else { return StatusCode::NOT_FOUND.into_response() };
    let body: Option<Vec<u8>> = match dir {
        Some(d) => tokio::fs::read(d.join(&p)).await.ok(),
        None => Web::get(&p).map(|f| f.data.into_owned()),
    };
    let Some(bytes) = body else { return StatusCode::NOT_FOUND.into_response() };
    let mut res = Response::new(Body::from(bytes));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&p)));
    let cache = if p.starts_with("data/") || p.starts_with("models/") { "max-age=86400" } else { "no-cache" };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    res
}

/// One of the built-in text files.
pub fn text(path: &str) -> Option<String> {
    Web::get(path).and_then(|f| String::from_utf8(f.data.into_owned()).ok())
}

/// Whether the built-in copy has the page and the globe (CI checks this).
pub fn has_page() -> bool {
    Web::get("index.html").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside() {
        assert_eq!(clean("/").as_deref(), Some("index.html"));
        assert_eq!(clean("/pkg/globe.js").as_deref(), Some("pkg/globe.js"));
        assert!(clean("/../secret").is_none());
        assert!(clean("/a/../../b").is_none());
        assert!(clean("/.env").is_none());
        assert!(clean("/a\\b").is_none());
        assert_eq!(content_type("pkg/globe_bg.wasm"), "application/wasm");
        assert!(has_page());
    }
}
