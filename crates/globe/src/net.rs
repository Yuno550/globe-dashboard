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

/// GET a same-site path as raw bytes (map tiles). Anything but 200 is an error.
pub async fn get_bytes(path: &str) -> Result<Vec<u8>, String> {
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    let win = web_sys::window().ok_or("no window")?;
    let resp: Response = JsFuture::from(win.fetch_with_request(&req)).await.map_err(err)?.dyn_into().map_err(err)?;
    if resp.status() != 200 {
        return Err(format!("{} answered {}", path, resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(err)?).await.map_err(err)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// GET a same-site path as raw bytes, with its status (for answers like 204).
pub async fn get_bytes_status(path: &str) -> Result<(u16, Vec<u8>), String> {
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    let win = web_sys::window().ok_or("no window")?;
    let resp: Response = JsFuture::from(win.fetch_with_request(&req)).await.map_err(err)?.dyn_into().map_err(err)?;
    let status = resp.status();
    if status != 200 {
        return Ok((status, Vec::new()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(err)?).await.map_err(err)?;
    Ok((status, js_sys::Uint8Array::new(&buf).to_vec()))
}

/// Starts a same-site GET right away, so several can run at once; await the
/// result with `bytes_of`.
pub fn start_get(path: &str) -> Result<JsFuture, String> {
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    let win = web_sys::window().ok_or("no window")?;
    Ok(JsFuture::from(win.fetch_with_request(&req)))
}

/// The body of a GET started with `start_get`. Anything but 200 is an error.
pub async fn bytes_of(started: JsFuture, path: &str) -> Result<Vec<u8>, String> {
    let resp: Response = started.await.map_err(err)?.dyn_into().map_err(err)?;
    if resp.status() != 200 {
        return Err(format!("{} answered {}", path, resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(err)?).await.map_err(err)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// Starts loading a same-site picture right away; await it with `image_of`.
pub fn start_image(path: &str) -> Result<(web_sys::HtmlImageElement, JsFuture), String> {
    let img = web_sys::HtmlImageElement::new().map_err(err)?;
    let img2 = img.clone();
    let p = js_sys::Promise::new(&mut |ok, bad| {
        img2.set_onload(Some(&ok));
        img2.set_onerror(Some(&bad));
    });
    img.set_src(path);
    Ok((img, JsFuture::from(p)))
}

/// The picture started with `start_image`, once it has loaded.
pub async fn image_of(started: (web_sys::HtmlImageElement, JsFuture), path: &str) -> Result<web_sys::HtmlImageElement, String> {
    started.1.await.map_err(|_| format!("{path} didn't load"))?;
    Ok(started.0)
}

/// Loads a same-site picture and waits until it's ready.
pub async fn load_image(path: &str) -> Result<web_sys::HtmlImageElement, String> {
    let img = web_sys::HtmlImageElement::new().map_err(err)?;
    let img2 = img.clone();
    let p = js_sys::Promise::new(&mut |ok, bad| {
        img2.set_onload(Some(&ok));
        img2.set_onerror(Some(&bad));
    });
    img.set_src(path);
    JsFuture::from(p).await.map_err(|_| format!("{path} didn't load"))?;
    Ok(img)
}

/// POST a body (JSON text or raw audio) to a same-site path.
pub async fn post_body(path: &str, content_type: &str, body: &[u8]) -> Result<(u16, String), String> {
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let arr = js_sys::Uint8Array::from(body);
    init.set_body(&arr);
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    req.headers().set("x-requested-with", "globe").map_err(err)?;
    req.headers().set("content-type", content_type).map_err(err)?;
    let win = web_sys::window().ok_or("no window")?;
    let resp: Response = JsFuture::from(win.fetch_with_request(&req)).await.map_err(err)?.dyn_into().map_err(err)?;
    let status = resp.status();
    let body = JsFuture::from(resp.text().map_err(err)?).await.map_err(err)?;
    Ok((status, body.as_string().unwrap_or_default()))
}

/// POST a JSON body and get raw bytes back (Kokoro's spoken WAV). Anything but 200 is an error.
pub async fn post_for_bytes(path: &str, json: &str) -> Result<Vec<u8>, String> {
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let arr = js_sys::Uint8Array::from(json.as_bytes());
    init.set_body(&arr);
    let req = Request::new_with_str_and_init(path, &init).map_err(err)?;
    req.headers().set("x-requested-with", "globe").map_err(err)?;
    req.headers().set("content-type", "application/json").map_err(err)?;
    let win = web_sys::window().ok_or("no window")?;
    let resp: Response = JsFuture::from(win.fetch_with_request(&req)).await.map_err(err)?.dyn_into().map_err(err)?;
    if resp.status() != 200 {
        return Err(format!("{} answered {}", path, resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(err)?).await.map_err(err)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}
