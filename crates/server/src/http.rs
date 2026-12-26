//! One shared web client with a timeout, a size cap and an honest User-Agent.
//! Every answer is checked before it's used: an HTML error page or broken JSON
//! counts as a failure, so the feed tries its backup or keeps its last good data.

use std::time::Duration;

const MAX_BYTES: usize = 24 * 1024 * 1024;

#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
}

/// True when a body is a web page (an error or login page) and not data.
pub fn looks_like_html(body: &[u8]) -> bool {
    let start: String =
        String::from_utf8_lossy(&body[..body.len().min(512)]).trim_start_matches('\u{feff}').trim_start().to_ascii_lowercase();
    start.starts_with("<!doctype html") || start.starts_with("<html") || start.starts_with("<head") || start.starts_with("<body")
}

/// Parses JSON, refusing web pages and empty bodies with a plain reason.
pub fn parse_json(body: &[u8], from: &str) -> Result<serde_json::Value, String> {
    // Some services start their JSON with a byte-order mark, which isn't JSON.
    let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body);
    if body.iter().all(u8::is_ascii_whitespace) {
        return Err(format!("{from} sent an empty answer"));
    }
    if looks_like_html(body) {
        return Err(format!("{from} sent a web page instead of data"));
    }
    serde_json::from_slice(body).map_err(|_| format!("{from} sent something that isn't JSON"))
}

/// An answer's body, given up on as soon as it is over `max`: a server need not say the
/// length ahead, and a compressed body only shows its size as it is unpacked.
async fn read_up_to(mut res: reqwest::Response, url: &str, max: usize) -> Result<Vec<u8>, String> {
    let too_much = || format!("{} sent too much data", host(url));
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_much());
    }
    let mut body = Vec::new();
    while let Some(part) = res.chunk().await.map_err(|e| format!("{} broke off: {}", host(url), why(&e)))? {
        if body.len() + part.len() > max {
            return Err(too_much());
        }
        body.extend_from_slice(&part);
    }
    Ok(body)
}

impl Fetcher {
    pub fn new(contact: &str) -> Self {
        let ua = if contact.is_empty() {
            "northern-lights/0.3 (personal dashboard)".to_string()
        } else {
            format!("northern-lights/0.3 (personal dashboard; {contact})")
        };
        let client = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .https_only(true)
            .build()
            .expect("web client");
        Self { client }
    }

    /// A client for a server that limits how often it is asked: an answer that points somewhere
    /// else is a failure, not followed, since following it would be one more request at once.
    pub fn no_redirects() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("web client");
        Self { client }
    }

    pub async fn bytes(&self, url: &str, accept: &str, max: usize) -> Result<Vec<u8>, String> {
        self.bytes_with(url, accept, max, None, None).await
    }

    /// Bytes from a server that takes its time to draw a picture.
    pub async fn bytes_slow(&self, url: &str, accept: &str, max: usize, wait: Duration) -> Result<Vec<u8>, String> {
        self.bytes_with(url, accept, max, None, Some(wait)).await
    }

    /// Bytes with one extra request header (Entur's ET-Client-Name, for one).
    pub async fn bytes_with_header(&self, url: &str, accept: &str, max: usize, name: &str, value: &str) -> Result<Vec<u8>, String> {
        self.bytes_with(url, accept, max, Some((name, value)), None).await
    }

    async fn bytes_with(
        &self,
        url: &str,
        accept: &str,
        max: usize,
        extra: Option<(&str, &str)>,
        wait: Option<Duration>,
    ) -> Result<Vec<u8>, String> {
        if !url.starts_with("https://") {
            return Err(format!("{} isn't an https link", host(url)));
        }
        let mut req = self.client.get(url).header("Accept", accept);
        if let Some((k, v)) = extra {
            req = req.header(k, v);
        }
        if let Some(w) = wait {
            req = req.timeout(w);
        }
        let res = req.send().await.map_err(|e| format!("couldn't reach {}: {}", host(url), why(&e)))?;
        let status = res.status();
        if !status.is_success() {
            return Err(format!("{} answered {}", host(url), status.as_u16()));
        }
        read_up_to(res, url, max).await
    }

    /// The status and content type a link answers with, asked with HEAD so
    /// nothing is downloaded (used to check that camera pictures still exist).
    pub async fn head(&self, url: &str, accept: &str) -> Result<(u16, String), String> {
        if !url.starts_with("https://") {
            return Err(format!("{} isn't an https link", host(url)));
        }
        let res = self
            .client
            .head(url)
            .header("Accept", accept)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("couldn't reach {}: {}", host(url), why(&e)))?;
        let kind = res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        Ok((res.status().as_u16(), kind))
    }

    pub async fn text(&self, url: &str, accept: &str) -> Result<String, String> {
        let b = self.bytes(url, accept, MAX_BYTES).await?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    /// RSS or Atom text. Web pages are refused.
    pub async fn feed_text(&self, url: &str) -> Result<String, String> {
        let b = self.bytes(url, "application/rss+xml, application/atom+xml, application/xml, text/xml", MAX_BYTES).await?;
        if looks_like_html(&b) {
            return Err(format!("{} sent a web page instead of a feed", host(url)));
        }
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    pub async fn json(&self, url: &str) -> Result<serde_json::Value, String> {
        let b = self.bytes(url, "application/json, application/geo+json", MAX_BYTES).await?;
        parse_json(&b, &host(url))
    }

    /// JSON with one extra request header, such as an API key from .env.
    pub async fn json_with_header(&self, url: &str, name: &str, value: &str) -> Result<serde_json::Value, String> {
        let b = self.bytes_with(url, "application/json", MAX_BYTES, Some((name, value)), None).await?;
        parse_json(&b, &host(url))
    }

    /// JSON from a service that may take longer than the usual 30 seconds to
    /// answer (Overpass runs the query before it sends anything).
    pub async fn json_slow(&self, url: &str, wait: Duration) -> Result<serde_json::Value, String> {
        let b = self.bytes_with(url, "application/json", MAX_BYTES, None, Some(wait)).await?;
        parse_json(&b, &host(url))
    }

    /// JSON for a search the person asked for, with this app named in the User-Agent. When
    /// the service says to slow down (429), the error carries how many seconds to wait.
    pub async fn json_or_wait(&self, url: &str, user_agent: &str) -> Result<serde_json::Value, (String, Option<u64>)> {
        let res = self
            .client
            .get(url)
            .header("Accept", "application/geo+json, application/json")
            .header(reqwest::header::USER_AGENT, user_agent)
            .send()
            .await
            .map_err(|e| (format!("couldn't reach {}: {}", host(url), why(&e)), None))?;
        let status = res.status().as_u16();
        if status == 429 {
            return Err((format!("{} asked for a pause", host(url)), Some(wait_secs(res.headers().get("retry-after")))));
        }
        if !res.status().is_success() {
            return Err((format!("{} answered {status}", host(url)), None));
        }
        let body = read_up_to(res, url, MAX_BYTES).await.map_err(|e| (e, None))?;
        parse_json(&body, &host(url)).map_err(|e| (e, None))
    }

    /// Tries each address in turn (main, then backup) and returns the first
    /// answer that passes `check`, with the address it came from.
    pub async fn json_from<F>(&self, urls: &[&str], check: F) -> Result<(serde_json::Value, String), String>
    where
        F: Fn(&serde_json::Value) -> Result<(), String>,
    {
        let mut errs = Vec::new();
        for u in urls.iter().filter(|u| !u.is_empty()) {
            match self.json(u).await.and_then(|v| check(&v).map(|_| v)) {
                Ok(v) => return Ok((v, u.to_string())),
                Err(e) => errs.push(e),
            }
        }
        Err(if errs.is_empty() { "no address to fetch".into() } else { errs.join("; then ") })
    }
}

/// How long a Retry-After header asks us to wait: its seconds, at most an hour, or five
/// minutes when it gives a date or nothing.
fn wait_secs(h: Option<&reqwest::header::HeaderValue>) -> u64 {
    h.and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).map_or(300, |s| s.clamp(1, 3600))
}

/// Schema check: the answer must have `key` holding a list.
pub fn has_list(key: &'static str) -> impl Fn(&serde_json::Value) -> Result<(), String> {
    move |v| {
        if v.get(key).is_some_and(serde_json::Value::is_array) {
            Ok(())
        } else {
            Err(format!("the answer had no \"{key}\" list"))
        }
    }
}

pub fn host(url: &str) -> String {
    let h = globe_core::text::host_name(url);
    if h.is_empty() {
        "a source".into()
    } else {
        h
    }
}

fn short(s: &str) -> String {
    s.chars().take(160).collect()
}

/// Why a request failed, in words: the deepest cause (timed out, refused,
/// certificate, DNS) rather than reqwest's "error sending request for url
/// (...)", which hides the cause behind a long address.
pub fn why(e: &reqwest::Error) -> String {
    let mut words: Vec<String> = Vec::new();
    if e.is_timeout() {
        words.push("timed out".into());
    }
    let mut cause: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(e);
    let mut last = String::new();
    while let Some(c) = cause {
        last = c.to_string();
        cause = c.source();
    }
    if !last.is_empty() && !words.iter().any(|w| last.contains(w.as_str())) {
        words.push(last);
    }
    if words.is_empty() {
        words.push(drop_url(&e.to_string()));
    }
    short(&words.join(": "))
}

/// "error sending request for url (https://…)" -> "error sending request".
fn drop_url(s: &str) -> String {
    match s.find(" for url (") {
        Some(i) => s[..i].to_string(),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_as_long_as_asked() {
        let h = |s: &str| reqwest::header::HeaderValue::from_str(s).unwrap();
        assert_eq!(wait_secs(Some(&h("120"))), 120);
        assert_eq!(wait_secs(Some(&h("999999"))), 3600);
        assert_eq!(wait_secs(Some(&h("Wed, 21 Oct 2026 07:28:00 GMT"))), 300);
        assert_eq!(wait_secs(None), 300);
    }

    #[test]
    fn refuses_web_pages_and_bad_json() {
        assert!(looks_like_html(b"  <!DOCTYPE html><html>"));
        assert!(looks_like_html(b"\xef\xbb\xbf<HTML>"));
        assert!(!looks_like_html(b"<?xml version=\"1.0\"?><rss>"));
        assert!(parse_json(b"<html>502</html>", "x").unwrap_err().contains("web page"));
        assert!(parse_json(b"{oops", "x").unwrap_err().contains("isn't JSON"));
        assert_eq!(parse_json(b"\xEF\xBB\xBF{\"a\":1}", "x").unwrap()["a"], 1, "a byte-order mark is skipped");
        assert!(parse_json(b"  ", "x").unwrap_err().contains("empty"));
        assert_eq!(parse_json(b"{\"a\":[1]}", "x").unwrap()["a"][0], 1);
        assert_eq!(drop_url("error sending request for url (https://a.org/x?q=1)"), "error sending request");
        assert_eq!(drop_url("plain"), "plain");
        let check = has_list("features");
        assert!(check(&serde_json::json!({"features": []})).is_ok());
        assert!(check(&serde_json::json!({"features": {}})).is_err());
    }

    #[tokio::test]
    async fn failure_says_why_without_the_address() {
        // Nothing listens on port 1 here, so the connection is refused at once.
        let fx = Fetcher::new("");
        let e = fx.bytes("https://127.0.0.1:1/some/long/path?data=secret-query", "*/*", 10).await.unwrap_err();
        assert!(e.starts_with("couldn't reach 127.0.0.1: "), "{e}");
        assert!(!e.contains("secret-query") && !e.contains("for url"), "the cause, not the address: {e}");
        assert!(e.len() > "couldn't reach 127.0.0.1: ".len() + 3, "{e}");
    }
}
