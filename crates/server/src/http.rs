//! One shared web client with a timeout, a size cap and an honest User-Agent.

use std::time::Duration;

const MAX_BYTES: usize = 24 * 1024 * 1024;

#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
}

impl Fetcher {
    pub fn new(contact: &str) -> Self {
        let ua = if contact.is_empty() {
            "globe-dashboard/0.2 (personal dashboard)".to_string()
        } else {
            format!("globe-dashboard/0.2 (personal dashboard; {contact})")
        };
        let client = reqwest::Client::builder()
            .user_agent(ua)
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("web client");
        Self { client }
    }

    pub async fn bytes(&self, url: &str, accept: &str, max: usize) -> Result<Vec<u8>, String> {
        let res = self
            .client
            .get(url)
            .header("Accept", accept)
            .send()
            .await
            .map_err(|e| format!("couldn't reach {}: {}", host(url), short(&e.to_string())))?;
        let status = res.status();
        if !status.is_success() {
            return Err(format!("{} answered {}", host(url), status.as_u16()));
        }
        if res.content_length().is_some_and(|n| n as usize > max) {
            return Err(format!("{} sent too much data", host(url)));
        }
        let body = res.bytes().await.map_err(|e| format!("{} broke off: {}", host(url), short(&e.to_string())))?;
        if body.len() > max {
            return Err(format!("{} sent too much data", host(url)));
        }
        Ok(body.to_vec())
    }

    pub async fn text(&self, url: &str, accept: &str) -> Result<String, String> {
        let b = self.bytes(url, accept, MAX_BYTES).await?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    pub async fn json(&self, url: &str) -> Result<serde_json::Value, String> {
        let t = self.text(url, "application/json, application/geo+json").await?;
        serde_json::from_str(&t).map_err(|_| format!("{} sent something that isn't JSON", host(url)))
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
    s.chars().take(120).collect()
}
