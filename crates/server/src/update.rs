//! Update check. At most once a day the program asks GitHub for the newest
//! published release of this repo, compares its version with its own, and the
//! page shows a small "update available" note with the release notes as plain
//! text. Nothing installs by itself: the person presses Download, the installer
//! is fetched over https and checked against the SHA-256 checksum file published
//! with the release, and only when they press Install does the installer open,
//! with its own windows, as it would from a double-click.
//!
//! Off switches: AUTO_UPDATE=false in .env (wins), or the switch in the page's
//! menu (kept in data/update.json). A recording (PLAY_FROM) never checks.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The one place that names the GitHub repo the updates come from (owner/name).
/// If the repo is renamed, GitHub sends the old address on to the new one, so
/// copies already installed keep finding their updates.
pub const REPO: &str = "Yuno550/globe-dashboard";
/// The start of every release file's name (see tools/release/README.md).
pub const ASSET_PREFIX: &str = "northern-lights";
/// The checksum file published with each release: "<sha256>  <file name>" lines.
pub const SUMS_NAME: &str = "SHA256SUMS.txt";

const DAY_MS: f64 = 86_400_000.0;
/// The largest installer accepted.
const MAX_INSTALLER: u64 = 2 * 1024 * 1024 * 1024;
const MAX_SUMS: usize = 64 * 1024;
const MAX_NOTES: usize = 6000;

/// The address of the newest published release (drafts and pre-releases are skipped by GitHub).
pub fn latest_url() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

/// "full" for the build with local voice and Ask, else "basic".
pub fn flavor() -> &'static str {
    if cfg!(any(feature = "voice", feature = "ask")) {
        "full"
    } else {
        "basic"
    }
}

/// The installer's file name in a release, for this build and a version like "0.3.0".
pub fn installer_name(flavor: &str, version: &str) -> String {
    match flavor {
        "full" => format!("{ASSET_PREFIX}-full-{version}-windows-x64-setup.exe"),
        _ => format!("{ASSET_PREFIX}-{version}-windows-x64-setup.exe"),
    }
}

// ---------------------------------------------------------------- versions

/// A version like 1.2.3 or v1.2.3-beta.1 (build data after + is ignored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    nums: [u64; 3],
    pre: Vec<String>,
}

pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim();
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    let s = s.split('+').next()?;
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut nums = [0u64; 3];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        nums[i] = p.parse().ok()?;
    }
    let pre = match pre {
        Some("") => return None,
        Some(p) => p.split('.').map(str::to_string).collect(),
        None => vec![],
    };
    if pre.iter().any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return None;
    }
    Some(Version { nums, pre })
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        match self.nums.cmp(&o.nums) {
            Equal => {}
            x => return x,
        }
        // A release is newer than its own pre-releases (1.0.0 > 1.0.0-rc.1).
        match (self.pre.is_empty(), o.pre.is_empty()) {
            (true, true) => return Equal,
            (true, false) => return Greater,
            (false, true) => return Less,
            _ => {}
        }
        for (a, b) in self.pre.iter().zip(&o.pre) {
            let x = match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(m), Ok(n)) => m.cmp(&n),
                (Ok(_), Err(_)) => Less,
                (Err(_), Ok(_)) => Greater,
                _ => a.cmp(b),
            };
            if x != Equal {
                return x;
            }
        }
        self.pre.len().cmp(&o.pre.len())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// True when `latest` is a newer version than `current`. Anything unreadable is not newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

// ---------------------------------------------------------------- checksums

/// The SHA-256 for one file from a checksum file. Takes the usual
/// "<hex>  <name>" and "<hex> *<name>" lines and "SHA256 (<name>) = <hex>".
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    let is_hex = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
    for line in sums.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("SHA256 (") {
            if let Some((n, h)) = rest.split_once(") = ") {
                if n == name && is_hex(h.trim()) {
                    return Some(h.trim().to_ascii_lowercase());
                }
            }
            continue;
        }
        let mut it = line.splitn(2, char::is_whitespace);
        let (Some(h), Some(n)) = (it.next(), it.next()) else { continue };
        let n = n.trim_start();
        let n = n.strip_prefix('*').unwrap_or(n).trim_end();
        if n == name && is_hex(h) {
            return Some(h.to_ascii_lowercase());
        }
    }
    None
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The SHA-256 of a file on disk.
pub fn file_sha256(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

// ---------------------------------------------------------------- releases

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// GitHub's own "sha256:<hex>" for the file, when it gives one.
    #[serde(default)]
    pub digest: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub name: String,
    /// The release notes, as plain text.
    pub notes: String,
    /// The release's page on GitHub.
    pub page: String,
    pub published_at: String,
    pub installer: Option<Asset>,
    pub sums: Option<Asset>,
}

/// Only release files on GitHub itself (it may send the download on to its file servers).
fn release_file_url(u: &str) -> bool {
    u.starts_with("https://github.com/") && u.contains("/releases/download/") && !u.contains("..") && u.is_ascii()
}

/// Plain text for the page: no control characters except new lines and tabs, and not too long.
pub fn plain_notes(s: &str) -> String {
    let t: String = s.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').collect();
    let t = t.trim();
    if t.chars().count() > MAX_NOTES {
        let cut: String = t.chars().take(MAX_NOTES).collect();
        format!("{cut}…\n(The rest is on the release page.)")
    } else {
        t.to_string()
    }
}

/// Reads GitHub's answer for one release and finds this build's installer and the checksum file.
pub fn parse_release(v: &serde_json::Value, flavor: &str) -> Result<Release, String> {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let tag = s("tag_name");
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    if parse_version(&version).is_none() {
        return Err(format!("the newest release's tag ({}) isn't a version number", tag.chars().take(40).collect::<String>()));
    }
    let page = s("html_url");
    let page = if page.starts_with("https://github.com/") && page.contains("/releases/") && page.is_ascii() { page } else { String::new() };
    let want = installer_name(flavor, &version);
    let mut installer = None;
    let mut sums = None;
    for a in v.get("assets").and_then(|a| a.as_array()).into_iter().flatten() {
        let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
        let url = a.get("browser_download_url").and_then(|x| x.as_str()).unwrap_or("");
        if !release_file_url(url) {
            continue;
        }
        let asset = Asset {
            name: name.to_string(),
            url: url.to_string(),
            size: a.get("size").and_then(|x| x.as_u64()).unwrap_or(0),
            digest: a.get("digest").and_then(|x| x.as_str()).unwrap_or("").to_ascii_lowercase(),
        };
        if name == want {
            installer = Some(asset);
        } else if name == SUMS_NAME {
            sums = Some(asset);
        }
    }
    Ok(Release {
        tag: tag.chars().take(60).collect(),
        version,
        name: plain_notes(&s("name")).chars().take(120).collect(),
        notes: plain_notes(&s("body")),
        page,
        published_at: s("published_at").chars().take(40).collect(),
        installer,
        sums,
    })
}

// ---------------------------------------------------------------- state

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Saved {
    /// Turned off from the page's menu.
    #[serde(default)]
    off: bool,
    /// When GitHub was last asked (ms).
    #[serde(default)]
    last_check: f64,
    /// The newest release, from that check. None when there is no release yet.
    #[serde(default)]
    latest: Option<Release>,
    /// Why the last check failed, if it did.
    #[serde(default)]
    error: String,
}

#[derive(Clone, Debug, Default)]
enum Dl {
    #[default]
    Idle,
    Running {
        got: u64,
        total: u64,
    },
    Ready {
        path: PathBuf,
        sha: String,
        version: String,
    },
    Failed(String),
}

pub struct Updater {
    current: String,
    file: PathBuf,
    dir: PathBuf,
    /// AUTO_UPDATE from .env (false turns everything off).
    env_on: bool,
    /// Playing a recording: no checks.
    playing: bool,
    /// Installing is only offered on the computer the program runs on.
    local: bool,
    saved: Mutex<Saved>,
    dl: Mutex<Dl>,
    busy: Mutex<bool>,
    client: reqwest::Client,
}

impl Updater {
    pub fn new(data_dir: &Path, env_on: bool, playing: bool, local: bool) -> Arc<Self> {
        let file = data_dir.join("update.json");
        let saved: Saved = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let current = env!("CARGO_PKG_VERSION").to_string();
        let dir = data_dir.join("updates");
        // Installers from earlier updates are no longer needed once this version runs.
        if !saved.latest.as_ref().is_some_and(|r| is_newer(&r.version, &current)) {
            let _ = std::fs::remove_dir_all(&dir);
        }
        let client = reqwest::Client::builder()
            .user_agent(format!("{ASSET_PREFIX}/{current} (update check)"))
            .connect_timeout(Duration::from_secs(15))
            .https_only(true)
            .build()
            .expect("web client");
        Arc::new(Self {
            current,
            file,
            dir,
            env_on,
            playing,
            local,
            saved: Mutex::new(saved),
            dl: Mutex::new(Dl::Idle),
            busy: Mutex::new(false),
            client,
        })
    }

    fn enabled(&self) -> bool {
        self.env_on && !self.playing && !self.saved.lock().map(|s| s.off).unwrap_or(true)
    }

    /// A check is due when it's on and the last one was a day ago or more.
    fn due(&self, now: f64) -> bool {
        let last = self.saved.lock().map(|s| s.last_check).unwrap_or(now);
        self.enabled() && check_due(last, now)
    }

    fn save(&self) {
        let Ok(s) = self.saved.lock().map(|s| s.clone()) else { return };
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(b) = serde_json::to_vec_pretty(&s) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }

    /// Asks GitHub once for the newest release.
    pub async fn check(&self) {
        {
            let Ok(mut b) = self.busy.lock() else { return };
            if *b {
                return;
            }
            *b = true;
        }
        let now = crate::util::now_ms();
        let got = self.fetch_latest().await;
        if let Ok(mut s) = self.saved.lock() {
            s.last_check = now;
            match got {
                Ok(r) => {
                    s.latest = r;
                    s.error.clear();
                }
                Err(e) => s.error = e,
            }
        }
        self.save();
        if let Ok(mut b) = self.busy.lock() {
            *b = false;
        }
    }

    async fn fetch_latest(&self) -> Result<Option<Release>, String> {
        let res = self
            .client
            .get(latest_url())
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| format!("couldn't reach api.github.com: {}", crate::http::why(&e)))?;
        let code = res.status().as_u16();
        // No published release yet: nothing to offer, and not an error.
        if code == 404 {
            return Ok(None);
        }
        if !res.status().is_success() {
            return Err(format!("api.github.com answered {code}"));
        }
        let body = res.bytes().await.map_err(|e| format!("api.github.com broke off: {}", crate::http::why(&e)))?;
        if body.len() > 4 * 1024 * 1024 {
            return Err("api.github.com sent too much data".into());
        }
        let v = crate::http::parse_json(&body, "api.github.com")?;
        parse_release(&v, flavor()).map(Some)
    }

    fn status(&self) -> serde_json::Value {
        let s = self.saved.lock().map(|s| s.clone()).unwrap_or_default();
        let now = crate::util::now_ms();
        let newer = s.latest.as_ref().filter(|r| is_newer(&r.version, &self.current));
        let dl = self.dl.lock().map(|d| d.clone()).unwrap_or_default();
        let (state, pct, error) = match &dl {
            Dl::Idle => ("idle", 0.0, String::new()),
            Dl::Running { got, total } => {
                ("downloading", if *total > 0 { (*got as f64 / *total as f64 * 100.0).floor() } else { -1.0 }, String::new())
            }
            Dl::Ready { version, .. } if newer.is_some_and(|r| &r.version == version) => ("ready", 100.0, String::new()),
            Dl::Ready { .. } => ("idle", 0.0, String::new()),
            Dl::Failed(e) => ("failed", 0.0, e.clone()),
        };
        let windows = cfg!(windows);
        let has_installer = newer.is_some_and(|r| r.installer.is_some() && r.sums.is_some());
        serde_json::json!({
            "current": self.current,
            "flavor": flavor(),
            "repo": REPO,
            "windows": windows,
            // Installed with the installer (its uninstaller sits next to the program), or a portable copy.
            "installed": installed(),
            "env_off": !self.env_on,
            "app_off": s.off,
            "playing": self.playing,
            "enabled": self.enabled(),
            "last_check": s.last_check,
            "checked_ago_s": if s.last_check > 0.0 { ((now - s.last_check) / 1000.0).max(0.0).round() } else { -1.0 },
            "error": s.error,
            "released": s.latest.is_some(),
            "update": newer.is_some(),
            "latest": newer.map(|r| serde_json::json!({
                "version": r.version, "tag": r.tag, "name": r.name, "notes": r.notes, "page": r.page,
                "published_at": r.published_at,
                "installer": r.installer.as_ref().map(|a| a.name.clone()),
                "installer_size": r.installer.as_ref().map(|a| a.size).unwrap_or(0),
            })),
            "can_download": windows && self.local && has_installer,
            "download": { "state": state, "pct": pct, "error": error },
        })
    }

    async fn download(self: Arc<Self>) -> Result<(), String> {
        let rel = self
            .saved
            .lock()
            .ok()
            .and_then(|s| s.latest.clone())
            .filter(|r| is_newer(&r.version, &self.current))
            .ok_or("there is no newer release to download")?;
        let inst = rel.installer.clone().ok_or("the release has no installer for this build")?;
        let sums = rel.sums.clone().ok_or_else(|| format!("the release has no {SUMS_NAME}, so the installer can't be checked"))?;
        if inst.name != installer_name(flavor(), &rel.version) || !release_file_url(&inst.url) || !release_file_url(&sums.url) {
            return Err("the release files don't look right".into());
        }
        if inst.size > MAX_INSTALLER {
            return Err("the installer is larger than expected".into());
        }
        // 1. The checksum file.
        let text = self.small(&sums.url).await?;
        let want = sum_for(&text, &inst.name).ok_or_else(|| format!("{SUMS_NAME} has no line for {}", inst.name))?;
        // GitHub's own fingerprint for the file, when it gives one, must agree.
        if let Some(d) = inst.digest.strip_prefix("sha256:") {
            if d != want {
                return Err(format!("{SUMS_NAME} and GitHub disagree about the installer's checksum"));
            }
        }
        // 2. The installer, hashed while it downloads.
        tokio::fs::create_dir_all(&self.dir).await.map_err(|e| format!("couldn't make {}: {e}", self.dir.display()))?;
        let path = self.dir.join(&inst.name);
        let part = self.dir.join(format!("{}.part", inst.name));
        let mut res = self
            .client
            .get(&inst.url)
            .header("Accept", "application/octet-stream")
            .send()
            .await
            .map_err(|e| format!("couldn't reach github.com: {}", crate::http::why(&e)))?;
        if !res.status().is_success() {
            return Err(format!("github.com answered {}", res.status().as_u16()));
        }
        let total = res.content_length().unwrap_or(inst.size);
        if total > MAX_INSTALLER {
            return Err("the installer is larger than expected".into());
        }
        let mut out = tokio::fs::File::create(&part).await.map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
        let mut hash = Sha256::new();
        let mut got = 0u64;
        loop {
            let next = tokio::time::timeout(Duration::from_secs(90), res.chunk())
                .await
                .map_err(|_| "the download stalled; press Download to try again".to_string())?
                .map_err(|e| format!("the download broke off ({}); press Download to try again", crate::http::why(&e)))?;
            let Some(chunk) = next else { break };
            got += chunk.len() as u64;
            if got > MAX_INSTALLER || (inst.size > 0 && got > inst.size) {
                drop(out);
                let _ = tokio::fs::remove_file(&part).await;
                return Err("the installer is larger than the release says".into());
            }
            hash.update(&chunk);
            tokio::io::AsyncWriteExt::write_all(&mut out, &chunk).await.map_err(|e| format!("couldn't write the installer: {e}"))?;
            if let Ok(mut d) = self.dl.lock() {
                *d = Dl::Running { got, total };
            }
        }
        tokio::io::AsyncWriteExt::flush(&mut out).await.ok();
        drop(out);
        let sum = hex(&hash.finalize());
        if sum != want {
            let _ = tokio::fs::remove_file(&part).await;
            return Err("the installer didn't match the release's SHA-256 checksum, so it was deleted".into());
        }
        tokio::fs::rename(&part, &path).await.map_err(|e| format!("couldn't save the installer: {e}"))?;
        if let Ok(mut d) = self.dl.lock() {
            *d = Dl::Ready { path, sha: want, version: rel.version };
        }
        Ok(())
    }

    /// A small file (the checksum list) as text.
    async fn small(&self, url: &str) -> Result<String, String> {
        let res = self
            .client
            .get(url)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|e| format!("couldn't reach github.com: {}", crate::http::why(&e)))?;
        if !res.status().is_success() {
            return Err(format!("github.com answered {} for {SUMS_NAME}", res.status().as_u16()));
        }
        let b = res.bytes().await.map_err(|e| format!("github.com broke off: {}", crate::http::why(&e)))?;
        if b.len() > MAX_SUMS {
            return Err(format!("{SUMS_NAME} is too large"));
        }
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
}

/// Due when a day has passed since the last check (or the clock went back a long way).
pub fn check_due(last: f64, now: f64) -> bool {
    last <= 0.0 || now - last >= DAY_MS || last - now > DAY_MS
}

/// True when this copy was put in place by the installer (its uninstaller sits next to it).
fn installed() -> bool {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("unins000.exe").exists())).unwrap_or(false)
}

/// Checks a minute after start, then once an hour looks whether a day has passed.
pub async fn run(u: Arc<Updater>) {
    if u.playing || !u.env_on {
        return;
    }
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        if u.due(crate::util::now_ms()) {
            u.check().await;
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}

// ---------------------------------------------------------------- web

fn from_page(h: &HeaderMap) -> bool {
    h.get("x-requested-with").map(|v| v.as_bytes()) == Some(b"globe")
}

fn no_store(mut res: Response) -> Response {
    res.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    res
}

fn refuse(code: StatusCode, why: &str) -> Response {
    no_store((code, Json(serde_json::json!({ "ok": false, "error": why }))).into_response())
}

/// The update routes, ready to merge into the main router (any state type).
pub fn router<S: Clone + Send + Sync + 'static>(u: Arc<Updater>) -> Router<S> {
    Router::new()
        .route("/api/update/status", get(status))
        .route("/api/update/setting", post(setting))
        .route("/api/update/download", post(download))
        .route("/api/update/install", post(install))
        .with_state(u)
}

async fn status(State(u): State<Arc<Updater>>) -> Response {
    no_store(Json(u.status()).into_response())
}

/// Turns the daily check on or off from the page (`?on=true` or `?on=false`).
async fn setting(State(u): State<Arc<Updater>>, headers: HeaderMap, uri: Uri) -> Response {
    if !from_page(&headers) {
        return refuse(StatusCode::FORBIDDEN, "missing header");
    }
    let on = match uri.query().unwrap_or("").split('&').find_map(|kv| kv.strip_prefix("on=")) {
        Some("true" | "1") => true,
        Some("false" | "0") => false,
        _ => return refuse(StatusCode::BAD_REQUEST, "on=true or on=false"),
    };
    if let Ok(mut s) = u.saved.lock() {
        s.off = !on;
    }
    u.save();
    // Turned back on after a day or more: check now, once.
    if u.due(crate::util::now_ms()) {
        let u2 = u.clone();
        tokio::spawn(async move { u2.check().await });
    }
    no_store(Json(u.status()).into_response())
}

async fn download(State(u): State<Arc<Updater>>, headers: HeaderMap) -> Response {
    if !from_page(&headers) {
        return refuse(StatusCode::FORBIDDEN, "missing header");
    }
    if !cfg!(windows) {
        return refuse(StatusCode::NOT_IMPLEMENTED, "The installer is for Windows. Get the new version from the release page.");
    }
    if !u.local {
        return refuse(StatusCode::FORBIDDEN, "Updates are installed on the computer Northern Lights runs on.");
    }
    {
        let Ok(mut d) = u.dl.lock() else { return refuse(StatusCode::INTERNAL_SERVER_ERROR, "busy") };
        if matches!(*d, Dl::Running { .. }) {
            drop(d);
            return no_store(Json(u.status()).into_response());
        }
        *d = Dl::Running { got: 0, total: 0 };
    }
    let u2 = u.clone();
    tokio::spawn(async move {
        if let Err(e) = u2.clone().download().await {
            if let Ok(mut d) = u2.dl.lock() {
                *d = Dl::Failed(e);
            }
        }
    });
    no_store(Json(u.status()).into_response())
}

/// Opens the downloaded installer, after checking its SHA-256 once more, then
/// closes this program so the installer can replace it.
async fn install(State(u): State<Arc<Updater>>, headers: HeaderMap) -> Response {
    if !from_page(&headers) {
        return refuse(StatusCode::FORBIDDEN, "missing header");
    }
    if !cfg!(windows) || !u.local {
        return refuse(StatusCode::FORBIDDEN, "Updates are installed on the computer Northern Lights runs on, on Windows.");
    }
    let ready = u.dl.lock().ok().and_then(|d| match &*d {
        Dl::Ready { path, sha, version } => Some((path.clone(), sha.clone(), version.clone())),
        _ => None,
    });
    let Some((path, sha, _version)) = ready else { return refuse(StatusCode::CONFLICT, "Download the update first.") };
    let p2 = path.clone();
    let now = tokio::task::spawn_blocking(move || file_sha256(&p2)).await.ok().and_then(Result::ok);
    if now.as_deref() != Some(sha.as_str()) {
        let _ = std::fs::remove_file(&path);
        if let Ok(mut d) = u.dl.lock() {
            *d = Dl::Failed("the downloaded installer changed on disk, so it was deleted; download it again".into());
        }
        return refuse(StatusCode::CONFLICT, "The installer on disk no longer matches its checksum. Download it again.");
    }
    if let Err(e) = std::process::Command::new(&path).spawn() {
        return refuse(StatusCode::INTERNAL_SERVER_ERROR, &format!("Couldn't open the installer: {e}"));
    }
    println!("Opened the installer {}. Closing so it can update the program.", path.display());
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        std::process::exit(0);
    });
    no_store(Json(serde_json::json!({ "ok": true, "closing": true })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(is_newer("0.2.1", "0.2.0"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0"), "numbers, not letters");
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(is_newer("1.0.0", "1.0.0-rc.1"), "a release beats its pre-release");
        assert!(!is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(is_newer("1.0.0-rc.10", "1.0.0-rc.2"));
        assert!(is_newer("1.0.0-beta", "1.0.0-alpha"));
        assert!(is_newer("1.0.0-alpha.1", "1.0.0-alpha"));
        assert!(!is_newer("1.0.0+build.5", "1.0.0"), "build data doesn't count");
        assert!(!is_newer("latest", "0.2.0"), "not a version");
        assert!(!is_newer("1.2.3.4", "0.2.0"));
        assert!(!is_newer("", "0.2.0"));
        assert!(!is_newer("v1..0", "0.2.0"));
        assert!(parse_version(env!("CARGO_PKG_VERSION")).is_some(), "this program's own version reads");
    }

    #[test]
    fn checksum_lines() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!(
            "\u{feff}{a}  northern-lights-0.3.0-windows-x64-setup.exe\n{b} *northern-lights-full-0.3.0-windows-x64-setup.exe\r\nnot a line\nSHA256 (x.zip) = {a}\n"
        );
        assert_eq!(sum_for(&sums, "northern-lights-0.3.0-windows-x64-setup.exe"), Some(a.clone()));
        assert_eq!(sum_for(&sums, "northern-lights-full-0.3.0-windows-x64-setup.exe"), Some(b.to_ascii_lowercase()));
        assert_eq!(sum_for(&sums, "x.zip"), Some(a.clone()));
        assert_eq!(sum_for(&sums, "missing.exe"), None);
        assert_eq!(sum_for(&format!("{}  short.exe", "ab"), "short.exe"), None, "a short hash isn't a SHA-256");
        assert_eq!(sum_for(&format!("{}  bad.exe", "z".repeat(64)), "bad.exe"), None);
        assert_eq!(
            sum_for(&format!("{a}  northern-lights-0.3.0-windows-x64-setup.exe.part"), "northern-lights-0.3.0-windows-x64-setup.exe"),
            None
        );
    }

    #[test]
    fn file_hash_matches() {
        let dir = std::env::temp_dir().join(format!("upd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.bin");
        std::fs::write(&f, b"abc").unwrap();
        // The SHA-256 of "abc" from FIPS 180-2.
        assert_eq!(file_sha256(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let sums = format!("{}  x.bin\n", file_sha256(&f).unwrap());
        assert_eq!(sum_for(&sums, "x.bin").as_deref(), Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        std::fs::write(&f, b"abd").unwrap();
        assert_ne!(Some(file_sha256(&f).unwrap()), sum_for(&sums, "x.bin"), "a changed file fails the check");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A trimmed copy of what GitHub's "latest release" answer looks like (field names from the REST API).
    fn sample(tag: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "name": "Northern Lights 0.3.0",
            "html_url": format!("https://github.com/{REPO}/releases/tag/{tag}"),
            "published_at": "2026-12-20T10:00:00Z",
            "body": "## What's new\r\n- <b>Updates</b> in the app\u{7}\n",
            "assets": [
                {"name": "northern-lights-0.3.0-windows-x64-setup.exe", "size": 1234, "digest": "sha256:ABC",
                 "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/northern-lights-0.3.0-windows-x64-setup.exe")},
                {"name": "northern-lights-full-0.3.0-windows-x64-setup.exe", "size": 5678,
                 "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/northern-lights-full-0.3.0-windows-x64-setup.exe")},
                {"name": "SHA256SUMS.txt", "size": 300,
                 "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/SHA256SUMS.txt")},
                {"name": "northern-lights-0.3.0-windows-x64.zip", "size": 999,
                 "browser_download_url": "http://example.com/plain-http.zip"}
            ]
        })
    }

    #[test]
    fn release_answer() {
        let r = parse_release(&sample("v0.3.0"), "basic").unwrap();
        assert_eq!(r.version, "0.3.0");
        assert_eq!(r.installer.as_ref().unwrap().name, "northern-lights-0.3.0-windows-x64-setup.exe");
        assert_eq!(r.installer.as_ref().unwrap().digest, "sha256:abc");
        assert_eq!(r.sums.as_ref().unwrap().name, SUMS_NAME);
        assert!(r.page.starts_with("https://github.com/"));
        assert_eq!(r.notes, "## What's new\n- <b>Updates</b> in the app", "plain text, control characters dropped, markup left as text");
        let f = parse_release(&sample("v0.3.0"), "full").unwrap();
        assert_eq!(f.installer.unwrap().name, "northern-lights-full-0.3.0-windows-x64-setup.exe");
        // A release without this build's installer: still a note, no download.
        let none = parse_release(&sample("v0.4.0"), "basic").unwrap();
        assert!(none.installer.is_none(), "the names carry the version, so 0.3.0 files don't count for 0.4.0");
        assert!(parse_release(&sample("nightly"), "basic").is_err(), "a tag that isn't a version");
        // Only https files on github.com.
        assert!(!release_file_url("http://github.com/a/b/releases/download/v1/x.exe"));
        assert!(!release_file_url("https://evil.example/a/b/releases/download/v1/x.exe"));
        assert!(!release_file_url("https://github.com/a/b/releases/download/../x.exe"));
        assert!(release_file_url("https://github.com/a/b/releases/download/v1/x.exe"));
    }

    #[test]
    fn no_release_yet_and_daily_checks() {
        let dir = std::env::temp_dir().join(format!("upd-none-{}", std::process::id()));
        let u = Updater::new(&dir, true, false, true);
        let s = u.status();
        assert_eq!(s["released"], false, "a new install has seen no release");
        assert_eq!(s["update"], false);
        assert!(s["latest"].is_null());
        assert_eq!(s["can_download"], false);
        assert_eq!(s["download"]["state"], "idle");
        assert!(u.due(1.0e12), "the first check is due");
        // A check that found no release (GitHub answers 404) is saved like this.
        if let Ok(mut x) = u.saved.lock() {
            x.last_check = 1.0e12;
            x.latest = None;
        }
        u.save();
        assert!(!u.due(1.0e12 + 3_600_000.0), "not again within the day");
        assert!(u.due(1.0e12 + DAY_MS), "again after a day");
        let again = Updater::new(&dir, true, false, true);
        assert_eq!(again.saved.lock().unwrap().last_check, 1.0e12, "kept between runs");
        assert!(check_due(1.0e12 + 2.0 * DAY_MS, 1.0e12), "a clock that went back doesn't stop checks for good");
        // Off switches.
        assert!(!Updater::new(&dir, false, false, true).due(2.0e12), "AUTO_UPDATE=false");
        assert!(!Updater::new(&dir, true, true, true).due(2.0e12), "never while playing a recording");
        if let Ok(mut x) = again.saved.lock() {
            x.off = true;
        }
        assert!(!again.due(2.0e12), "the switch in the page");
        // An older or equal release is not an update.
        if let Ok(mut x) = again.saved.lock() {
            x.off = false;
            x.latest = Some(parse_release(&sample("v0.0.1"), flavor()).unwrap());
        }
        assert_eq!(again.status()["update"], false);
        if let Ok(mut x) = again.saved.lock() {
            x.latest = Some(parse_release(&sample("v999.0.0"), flavor()).unwrap());
        }
        let st = again.status();
        assert_eq!(st["update"], true);
        assert_eq!(st["latest"]["version"], "999.0.0");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
