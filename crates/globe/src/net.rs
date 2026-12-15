//! Fetching from our own server only (the page's CSP allows nothing else).
//! When the server has an access token, the browser carries it in a cookie
//! that this code never sees.

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, RequestInit, Response};

fn err(e: JsValue) -> String {
    e.as_string().unwrap_or_else(|| "network error".into())
}

async fn send(path: &str, method: &str) -> Result<(u16, String), String> {
    let init = RequestInit::new();
    init.set_method(method);
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    if method == "POST" {
        req.headers().set("x-requested-with", "globe").map_err(err)?;
    }
    let win = web_sys::window().ok_or("no window")?;
    let resp: Response = JsFuture::from(win.fetch_with_request(&req)).await.map_err(err)?.dyn_into().map_err(err)?;
    let status = resp.status();
    let body = JsFuture::from(resp.text().map_err(err)?).await.map_err(err)?;
    Ok((status, body.as_string().unwrap_or_default()))
}

/// GET a same-site path. Returns the status and the body text.
pub async fn get_text(path: &str) -> Result<(u16, String), String> {
    send(path, "GET").await
}

/// POST to a same-site path with no body.
pub async fn post(path: &str) -> Result<(u16, String), String> {
    send(path, "POST").await
}

/// Keeps an item id safe inside a path.
pub fn encode(s: &str) -> String {
    js_sys::encode_uri_component(s).as_string().unwrap_or_default()
}
