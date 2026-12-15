//! Fetching from our own server only (the page's CSP allows nothing else).

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, RequestInit, Response};

fn err(e: JsValue) -> String {
    e.as_string().unwrap_or_else(|| "network error".into())
}

/// GET a same-site path. Returns the status and the body text.
pub async fn get_text(path: &str, token: &str) -> Result<(u16, String), String> {
    let init = RequestInit::new();
    init.set_method("GET");
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    if !token.is_empty() {
        req.headers().set("x-dash-token", token).map_err(err)?;
    }
    let win = web_sys::window().ok_or("no window")?;
    let resp: Response = JsFuture::from(win.fetch_with_request(&req)).await.map_err(err)?.dyn_into().map_err(err)?;
    let status = resp.status();
    let body = JsFuture::from(resp.text().map_err(err)?).await.map_err(err)?;
    Ok((status, body.as_string().unwrap_or_default()))
}
