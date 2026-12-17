//! The assistant's web routes. Every write needs the page's own header
//! (`x-requested-with: globe`), like the rest of the server; no route ever
//! answers with a key.

use super::keys::redact;
use super::providers::Provider;
use super::AskReq;
use crate::{fail, from_page, globe_data, no_store, util, App};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn router() -> Router<Arc<App>> {
    Router::new()
        .route("/api/assistant/status", get(status))
        .route("/api/assistant/key", post(key_set))
        .route("/api/assistant/key/delete", post(key_delete))
        .route("/api/assistant/use", post(use_post))
        .route("/api/assistant/ask", post(ask))
        .route("/api/assistant/chatgpt/start", post(plan_start))
        .route("/api/assistant/chatgpt/signout", post(plan_signout))
        .route("/api/assistant/chatgpt/notice", post(plan_notice))
        .route("/auth/callback", get(callback))
}

fn local_ready(app: &App) -> bool {
    cfg!(feature = "ask")
        && crate::models::CATALOG
            .iter()
            .find(|m| m.kind == crate::models::Kind::Ask)
            .is_some_and(|m| crate::models::installed(&app.cfg.data_dir, m))
}

fn body(b: &Bytes) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

fn field(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn provider(v: &Value) -> Option<Provider> {
    Provider::parse(&field(v, "provider"))
}

fn ok(v: Value) -> Response {
    no_store(Json(v).into_response())
}

async fn status(State(app): State<Arc<App>>) -> Response {
    ok(app.assistant.status(cfg!(feature = "ask"), local_ready(&app), app.cfg.is_local()))
}

async fn key_set(State(app): State<Arc<App>>, headers: HeaderMap, b: Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let v = body(&b);
    let Some(p) = provider(&v) else { return fail(StatusCode::BAD_REQUEST, "unknown provider") };
    let key = field(&v, "key");
    match app.assistant.set_key(p, &key).await {
        Ok(last4) => ok(json!({"ok": true, "key_last4": last4})),
        Err(e) => fail(StatusCode::BAD_REQUEST, &redact(&e, &[key.as_str()])),
    }
}

async fn key_delete(State(app): State<Arc<App>>, headers: HeaderMap, b: Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let Some(p) = provider(&body(&b)) else { return fail(StatusCode::BAD_REQUEST, "unknown provider") };
    match app.assistant.delete_key(p).await {
        Ok(()) => ok(json!({"ok": true})),
        Err(e) => fail(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn use_post(State(app): State<Arc<App>>, headers: HeaderMap, b: Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let v = body(&b);
    let Some(p) = provider(&v) else { return fail(StatusCode::BAD_REQUEST, "unknown provider") };
    match app.assistant.use_provider(p, &field(&v, "model"), &field(&v, "openai_auth")) {
        Ok(()) => ok(json!({"ok": true})),
        Err(e) => fail(StatusCode::BAD_REQUEST, &e),
    }
}

async fn ask(State(app): State<Arc<App>>, headers: HeaderMap, b: Bytes) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    let Ok(req) = serde_json::from_slice::<AskReq>(&b) else { return fail(StatusCode::BAD_REQUEST, "bad request") };
    let data = globe_data(&app);
    let dir = app.cfg.data_dir.clone();
    let local = move |system: String, user: String| -> Result<String, String> {
        #[cfg(feature = "ask")]
        {
            crate::ask::assistant(&dir, &system, &user)
        }
        #[cfg(not(feature = "ask"))]
        {
            let _ = (dir, system, user);
            Err("This copy was built without the local model. Pick a cloud model with your own key in the assistant's settings.".into())
        }
    };
    match app.assistant.ask(req, &data, util::now_ms(), local).await {
        Ok(a) => ok(serde_json::to_value(a).unwrap_or(Value::Null)),
        Err(e) => fail(StatusCode::SERVICE_UNAVAILABLE, &redact(&e, &[])),
    }
}

async fn plan_start(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    if !app.cfg.is_local() {
        return fail(StatusCode::FORBIDDEN, "ChatGPT sign-in works only when Northern Lights runs on this computer (HOST=127.0.0.1).");
    }
    match app.assistant.plan_start(app.cfg.port, util::now_ms()).await {
        Ok(url) => ok(json!({"url": url})),
        Err(e) => fail(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn plan_signout(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    match app.assistant.plan_sign_out().await {
        Ok(confirmed) => ok(json!({"ok": true, "revoked": confirmed})),
        Err(e) => fail(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

async fn plan_notice(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    if !from_page(&headers) {
        return fail(StatusCode::FORBIDDEN, "missing header");
    }
    app.assistant.plan_notice_seen();
    ok(json!({"ok": true}))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Where OpenAI's sign-in sends the browser back. A tiny page, then back to
/// the dashboard (a page link, so the dashboard's own cookie goes along).
async fn callback(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let q: Vec<(String, String)> =
        reqwest::Url::parse(&format!("http://127.0.0.1{uri}")).map(|u| u.query_pairs().into_owned().collect()).unwrap_or_default();
    let msg = match app.assistant.plan_callback(&q, util::now_ms()).await {
        Ok(()) => {
            "Signed in with ChatGPT. Eligible usage in this app uses your ChatGPT plan. Manage usage in your ChatGPT settings.".to_string()
        }
        Err(e) => redact(&e, &[]),
    };
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"4;url=/\">\
<title>Northern Lights</title></head><body><p>{}</p><p><a href=\"/\">Back to Northern Lights</a></p></body></html>",
        escape(&msg)
    );
    let mut r = html.into_response();
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    no_store(r)
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_the_callback_message() {
        assert_eq!(super::escape("<a href='x'>&\"</a>"), "&lt;a href=&#39;x&#39;&gt;&amp;&quot;&lt;/a&gt;");
    }
}
