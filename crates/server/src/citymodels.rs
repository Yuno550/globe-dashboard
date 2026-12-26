//! Free open 3D city models for the close-up view.
//!
//! Japan's PLATEAU (国土交通省) publishes the buildings of many cities as open
//! data: free for any use, credit required, under the Public Data License 1.0,
//! which is compatible with CC BY 4.0. The files are CityGML, one per 1 km grid
//! square (a JIS "third mesh"). Where a square has a model, this module fetches
//! the file once, turns each building's real shape (LoD2 roofs and walls where
//! the city made them, LoD1 blocks elsewhere) into a small binary mesh, and keeps
//! that on disk. Everywhere else the view keeps the OpenStreetMap buildings.
//!
//! Outside Japan the same squares come from other open models: Geobasis NRW
//! (Germany) and 3DBAG (the Netherlands), read through their own APIs (see
//! opencity.rs), and Berlin and Bavaria, read from their CityGML tiles (see
//! opentiles.rs), and Hong Kong, raised from the Lands Department's footprints
//! and heights (see opencity_hk.rs), and France and Melbourne, raised from
//! footprints with heights (see footprints_world.rs).
//!
//! The page asks /city/<square code>; the answer is a "GCM1" mesh or 204 when no
//! open model covers that square.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::Semaphore;

use crate::footprints;
use crate::opencity::{self, Provider};
use crate::opentiles;
use crate::swiss;

/// The catalog of PLATEAU's published CityGML files.
pub const CATALOG: &str = "https://api.plateauview.mlit.go.jp/datacatalog/citygml";
/// The only host building files may come from.
pub const FILE_HOST: &str = "assets.cms.plateau.reearth.io";
/// PLATEAU's site policy asks for this source line, plus a note when the data was changed,
/// and that changed data is never shown as if MLIT made it.
pub const CREDIT: &str = "出典：国土交通省 PLATEAU (https://www.mlit.go.jp/plateau/). Converted into simple 3D meshes by this app; not made or checked by MLIT. Model copyright: each city.";
pub const LICENSE: &str = "Public Data License 1.0 (PDL1.0, compatible with CC BY 4.0)";
pub const LICENSE_URL: &str = "https://www.mlit.go.jp/plateau/site-policy/";

/// Converted squares kept on disk.
const KEEP: usize = 800;
/// A square with no model is asked about again after this long.
const NONE_FOR: Duration = Duration::from_secs(14 * 24 * 3600);
/// A square with buildings missing (a source cut it short, or one of two sources failed) shows
/// what came, and is asked for again after this long. This many are kept.
const CUT_FOR: Duration = Duration::from_secs(24 * 3600);
const KEEP_CUT: usize = 100;
/// Largest building file accepted, unpacked (central Tokyo is about 80 MB).
const MAX_FILE: usize = 400 * 1024 * 1024;
/// Raw CityGML tiles kept on disk, so the squares that share a tile download it once.
const KEEP_TILES: usize = 4;
const TILE_FOR: Duration = Duration::from_secs(2 * 24 * 3600);
/// Zurich's zipped map sheets (up to 260 MB each) kept on disk, and for how long: older ones
/// are deleted when the app starts, and fetched again if wanted.
const KEEP_SHEETS: usize = 4;
const SHEET_FOR: Duration = Duration::from_secs(14 * 24 * 3600);
/// The largest sheet downloaded, and how many one press of the page's button allows.
const MAX_SHEET: u64 = 300 * 1024 * 1024;
const SHEETS_PER_PRESS: usize = 2;
/// How long one sheet may take (260 MB at about 1.2 Mbit/s).
const SHEET_TIME: Duration = Duration::from_secs(30 * 60);
/// Coverage grid cells per side, for hiding map buildings that the model replaces.
pub const GRID: usize = 256;
const EARTH_M: f64 = 6_371_000.0;

pub struct CityModels {
    dir: PathBuf,
    client: Option<reqwest::Client>,
    gate: Semaphore,
    /// Zurich's squares wait here instead: a sheet can take half an hour, and other cities shouldn't.
    sheet_gate: Semaphore,
    busy: Mutex<HashSet<String>>,
    /// When a square last loaded, and the last problem (for Feed Health).
    last: Mutex<(f64, String)>,
    /// The same for each provider outside Japan, by key.
    last_open: Mutex<HashMap<&'static str, (f64, String)>>,
    /// Zurich's sheets that may still be downloaded: none until the person presses the
    /// page's button, and none again after one fails.
    sheets_left: AtomicUsize,
    pub on: bool,
}

/// The south-west corner and size, in degrees, of a JIS third mesh (8 digits).
pub fn mesh_box(code: &str) -> Option<(f64, f64, f64, f64)> {
    if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let d = |i: usize| (code.as_bytes()[i] - b'0') as f64;
    let (p, u) = (d(0) * 10.0 + d(1), d(2) * 10.0 + d(3));
    let (q, v, r, w) = (d(4), d(5), d(6), d(7));
    if q > 7.0 || v > 7.0 {
        return None;
    }
    let lat = p / 1.5 + q * 5.0 / 60.0 + r * 0.5 / 60.0;
    let lon = 100.0 + u + v * 7.5 / 60.0 + w * 0.75 / 60.0;
    Some((lat, lon, 0.5 / 60.0, 0.75 / 60.0))
}

/// The south-west corner and size of any square this app serves: a JIS third
/// mesh in Japan, an "E" square where another open model provider has buildings.
pub fn square_box(code: &str) -> Option<(f64, f64, f64, f64)> {
    mesh_box(code).or_else(|| opencity::square_box(code))
}

/// The 8-digit mesh code holding a spot.
pub fn mesh_code(lat: f64, lon: f64) -> Option<String> {
    if !(20.0..=46.0).contains(&lat) || !(122.0..=154.0).contains(&lon) {
        return None;
    }
    let a = lat * 1.5;
    let p = a.floor();
    let q = ((a - p) * 8.0).floor();
    let r = (((a - p) * 8.0 - q) * 10.0).floor();
    let b = lon - 100.0;
    let u = b.floor();
    let v = ((b - u) * 8.0).floor();
    let w = (((b - u) * 8.0 - v) * 10.0).floor();
    Some(format!("{:02}{:02}{}{}{}{}", p as u32, u as u32, q as u32, v as u32, r as u32, w as u32))
}

impl CityModels {
    pub fn new(data_dir: &std::path::Path, on: bool) -> CityModels {
        let client = reqwest::Client::builder()
            .user_agent("northern-lights/0.3 (personal dashboard; open city models)")
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .timeout(Duration::from_secs(600))
            .build()
            .ok();
        let dir = data_dir.join("city");
        drop_old_sheets(&dir.join("tiles"), SHEET_FOR);
        CityModels {
            dir,
            client,
            gate: Semaphore::new(2),
            sheet_gate: Semaphore::new(2),
            busy: Mutex::new(HashSet::new()),
            last: Mutex::new((0.0, String::new())),
            last_open: Mutex::new(HashMap::new()),
            sheets_left: AtomicUsize::new(0),
            on,
        }
    }

    /// The person pressed the button that says how big Zurich's download is: the next
    /// sheets may be fetched.
    pub fn allow_sheets(&self) {
        self.sheets_left.store(SHEETS_PER_PRESS, Ordering::Relaxed);
    }

    /// Where a square waits its turn: two at a time, and Zurich's apart from everyone else's.
    fn gate_for(&self, code: &str) -> &Semaphore {
        if opencity::providers_for(code).contains(&Provider::Zurich) {
            &self.sheet_gate
        } else {
            &self.gate
        }
    }

    fn path(&self, code: &str) -> PathBuf {
        // Squares saved before December 24, 2026 are left unread where they were wrong: San
        // Francisco's towers were too low, and Dutch squares may hold only their first pages.
        let redo = opencity::providers_for(code).iter().any(|p| matches!(p, Provider::Sf | Provider::Bag));
        let v = if redo { "-2" } else { "" };
        self.dir.join(format!("{code}{v}.gcm"))
    }
    fn none_path(&self, code: &str) -> PathBuf {
        self.dir.join(format!("{code}.none"))
    }

    /// Where a square with buildings missing waits to be asked for again.
    fn cut_path(&self, code: &str) -> PathBuf {
        self.dir.join(format!("{code}.cut"))
    }

    /// How many seconds the page may keep a square: a week, or an hour when buildings are missing.
    pub fn page_keeps(&self, code: &str) -> u32 {
        if self.path(code).exists() {
            604_800
        } else {
            3600
        }
    }

    /// The converted square, or None when no open model covers it.
    pub async fn get(&self, code: &str) -> Result<Option<Vec<u8>>, String> {
        let r = self.load(code).await;
        if code.starts_with('E') {
            return r;
        }
        if let Ok(mut l) = self.last.lock() {
            match &r {
                Ok(_) => *l = (crate::util::now_ms(), String::new()),
                Err(e) => l.1 = e.clone(),
            }
        }
        r
    }

    /// For Feed Health.
    pub fn status(&self) -> globe_core::model::SourceStatus {
        let (at, err) = self.last.lock().map(|l| l.clone()).unwrap_or_default();
        let saved = std::fs::read_dir(&self.dir)
            .map(|rd| rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "gcm")).count())
            .unwrap_or(0);
        let (status, note) = if !self.on {
            ("off".to_string(), "Switched off (CITY_MODELS=false). The map's own buildings are used everywhere.".to_string())
        } else if !err.is_empty() {
            ("stale".to_string(), format!("Last problem: {err}. {saved} squares saved on this computer still show."))
        } else {
            (
                "ok".to_string(),
                format!("Real building shapes where a city publishes them (Japan's PLATEAU cities); map buildings elsewhere. {saved} squares saved on this computer."),
            )
        };
        globe_core::model::SourceStatus {
            label: "3D city models (PLATEAU, Japan)".into(),
            status,
            updated_at: at,
            note,
            group: "Map".into(),
            license: LICENSE.into(),
            license_url: LICENSE_URL.into(),
            url: CATALOG.into(),
            backup: "Squares saved on this computer".into(),
            ..Default::default()
        }
    }

    /// Feed Health for the providers outside Japan.
    pub fn open_statuses(&self) -> Vec<(&'static str, globe_core::model::SourceStatus)> {
        let last = self.last_open.lock().map(|l| l.clone()).unwrap_or_default();
        opencity::PROVIDERS
            .iter()
            .map(|p| {
                let (at, err) = last.get(p.key).cloned().unwrap_or_default();
                let (status, note) = if !self.on {
                    ("off".to_string(), "Switched off (CITY_MODELS=false). The map's own buildings are used everywhere.".to_string())
                } else if !err.is_empty() {
                    ("stale".to_string(), format!("Last problem: {err}. Squares saved on this computer still show."))
                } else if p.provider == Provider::Zurich {
                    (
                        "ok".to_string(),
                        "Real roofs from map sheets of up to 260 MB, downloaded only when you press the button shown in close over Zurich. Squares already made are saved on this computer."
                            .to_string(),
                    )
                } else {
                    (
                        "ok".to_string(),
                        "Real building shapes, fetched one 1 km square at a time when you zoom in close, and saved on this computer."
                            .to_string(),
                    )
                };
                (
                    p.key,
                    globe_core::model::SourceStatus {
                        label: p.label.into(),
                        status,
                        updated_at: at,
                        note,
                        group: "Map".into(),
                        license: p.license.into(),
                        license_url: p.license_url.into(),
                        url: p.url.into(),
                        backup: "Squares saved on this computer".into(),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    fn note_open(&self, key: &'static str, r: &Result<(), String>) {
        if let Ok(mut l) = self.last_open.lock() {
            let e = l.entry(key).or_default();
            match r {
                Ok(()) => *e = (crate::util::now_ms(), String::new()),
                Err(err) => e.1 = err.clone(),
            }
        }
    }

    async fn load(&self, code: &str) -> Result<Option<Vec<u8>>, String> {
        if !self.on {
            return Ok(None);
        }
        if square_box(code).is_none() {
            return Err("not a grid square code".into());
        }
        if let Ok(b) = tokio::fs::read(self.path(code)).await {
            return Ok(Some(b));
        }
        if recent(&self.none_path(code), NONE_FOR) {
            return Ok(None);
        }
        if let Some(b) = self.cut_square(code).await {
            return Ok(Some(b));
        }
        // One fetch per square; anyone else waits for it.
        let mut tries = 0;
        while !self.busy.lock().map(|mut b| b.insert(code.to_string())).unwrap_or(true) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            tries += 1;
            if tries > 2400 {
                return Err("still converting this square; try again".into());
            }
        }
        let _claim = Claim { set: &self.busy, key: code.to_string() };
        if let Ok(b) = tokio::fs::read(self.path(code)).await {
            return Ok(Some(b));
        }
        if recent(&self.none_path(code), NONE_FOR) {
            return Ok(None);
        }
        if let Some(b) = self.cut_square(code).await {
            return Ok(Some(b));
        }
        let _permit = self.gate_for(code).acquire().await.map_err(|_| "busy")?;
        if code.starts_with('E') {
            return match self.load_open(code).await {
                Ok((out, true)) => Ok(self.save(code, out).await),
                Ok((out, false)) => Ok(self.save_cut(code, out).await),
                // What came last time is better than nothing.
                Err(e) => tokio::fs::read(self.cut_path(code)).await.map(Some).map_err(|_| e),
            };
        }
        let files = self.catalog(code).await?;
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        if files.is_empty() {
            let _ = tokio::fs::write(self.none_path(code), b"").await;
            return Ok(None);
        }
        let mut texts = Vec::new();
        for f in &files {
            texts.push((f.clone(), self.download(&f.url).await?));
        }
        let code2 = code.to_string();
        let out = tokio::task::spawn_blocking(move || {
            let mut all = Vec::new();
            for (_, t) in &texts {
                all.extend(parse(t));
            }
            let cities: Vec<CityInfo> = texts.iter().map(|(f, _)| f.city.clone()).collect();
            encode(&code2, &all, &cities)
        })
        .await
        .map_err(|_| "the conversion stopped")?;
        Ok(self.save(code, out).await)
    }

    /// A square with buildings missing, unless it is time to ask for it again.
    async fn cut_square(&self, code: &str) -> Option<Vec<u8>> {
        let path = self.cut_path(code);
        if !recent(&path, CUT_FOR) {
            return None;
        }
        tokio::fs::read(path).await.ok()
    }

    /// Keeps a square with buildings missing for a while, never as a finished one.
    async fn save_cut(&self, code: &str, out: Option<Vec<u8>>) -> Option<Vec<u8>> {
        let out = out?;
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        let tmp = self.dir.join(format!("{code}.part"));
        if tokio::fs::write(&tmp, &out).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, self.cut_path(code)).await;
        }
        prune_dir(&self.dir, "cut", KEEP_CUT);
        Some(out)
    }

    /// Keeps a converted square on disk, or notes that none exists there.
    async fn save(&self, code: &str, out: Option<Vec<u8>>) -> Option<Vec<u8>> {
        let _ = tokio::fs::create_dir_all(&self.dir).await;
        let _ = tokio::fs::remove_file(self.cut_path(code)).await;
        let Some(out) = out else {
            let _ = tokio::fs::write(self.none_path(code), b"").await;
            return None;
        };
        let tmp = self.dir.join(format!("{code}.part"));
        if tokio::fs::write(&tmp, &out).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, self.path(code)).await;
        }
        self.prune();
        Some(out)
    }

    /// An "E" square from every provider that covers it, and whether it is finished. A provider
    /// that fails fails the square (so it is tried again later), unless another one had buildings;
    /// then, and when a provider cut its answer short, the square is not finished.
    async fn load_open(&self, code: &str) -> Result<(Option<Vec<u8>>, bool), String> {
        let (s, w, dh, dw) = square_box(code).ok_or("not a grid square code")?;
        let mut all: HashMap<String, Vec<Building>> = HashMap::new();
        let mut used: Vec<&'static opencity::ProviderInfo> = Vec::new();
        let mut errs = Vec::new();
        // M-V's credit names the year of its data, read from the tiles; France's the day of
        // the newest change among the square's buildings, as Licence Ouverte asks.
        let mut mv_year: Option<u32> = None;
        let mut fr_day: Option<String> = None;
        for p in opencity::providers_for(code) {
            let info = opencity::info(p);
            let cuts = Cuts::default();
            let r = match p {
                Provider::Nrw => self.fetch_nrw(&cuts, s, w, dh, dw).await,
                Provider::Bag => self.fetch_bag(&cuts, s, w, dh, dw).await,
                Provider::Nyc | Provider::Sf => self.fetch_footprints(&cuts, p, s, w, dh, dw).await,
                Provider::Hk => self.fetch_hk(&cuts, s, w, dh, dw).await,
                Provider::France
                | Provider::Melbourne
                | Provider::Boston
                | Provider::Edmonton
                | Provider::Vienna
                | Provider::BeloHorizonte => self.fetch_world(&cuts, p, s, w, dh, dw).await.map(|(b, day)| {
                    fr_day = fr_day.clone().max(day);
                    b
                }),
                Provider::Zurich => self.fetch_zurich(&cuts, s, w, dh, dw).await,
                Provider::Berlin | Provider::Bavaria | Provider::Brandenburg | Provider::Mv => {
                    self.fetch_tiles(p, s, w, dh, dw).await.map(|(b, y)| {
                        if p == Provider::Mv {
                            mv_year = mv_year.max(y);
                        }
                        b
                    })
                }
            };
            let cut = cuts.first();
            // Waiting for the person's press is not a problem with the source.
            if !matches!(&r, Err(e) if e == swiss::ASK) {
                self.note_open(info.key, &r.as_ref().map_err(Clone::clone).and_then(|_| cut.clone().map_or(Ok(()), Err)));
            }
            if let (Ok(_), Some(e)) = (&r, cut) {
                errs.push(format!("{}: {e}", info.source));
            }
            match r {
                Ok(b) => {
                    let mut added = false;
                    for (id, bl) in b {
                        if opencity::centred_in(&bl, s, w, dh, dw) {
                            added |= keep(all.entry(format!("{}:{id}", info.source)).or_default(), bl);
                        }
                    }
                    if added {
                        used.push(info);
                    }
                }
                Err(e) if e == swiss::ASK => errs.push(e),
                Err(e) => errs.push(format!("{}: {e}", info.source)),
            }
        }
        if all.is_empty() && !errs.is_empty() {
            return Err(errs.join("; "));
        }
        if all.is_empty() {
            return Ok((None, true));
        }
        let (mut tags, mut credits) = (Vec::new(), Vec::new());
        for p in &used {
            match (p.provider, mv_year) {
                // France's licence asks for the date of the data's last update ("FR2025-10-12");
                // with no dates in the answer the credit says when it was fetched instead.
                (Provider::France, _) => match &fr_day {
                    Some(day) => {
                        tags.push(format!("{}{day}", p.source));
                        credits.push(p.credit.replace("(update date)", &format!("last updated {day}")));
                    }
                    None => {
                        tags.push(p.source.to_string());
                        credits.push(p.credit.replace("(update date)", &format!("fetched on {}", ymd(crate::util::now_ms()))));
                    }
                },
                // NYC asks for the source, version and changes to be named: the version is the day it was fetched ("NYC2026-12-17").
                (Provider::Nyc, _) => {
                    let day = ymd(crate::util::now_ms());
                    tags.push(format!("{}{day}", p.source));
                    credits.push(p.credit.replace("(fetch date)", &format!("on {day}")));
                }
                (Provider::Mv, Some(y)) => {
                    tags.push(format!("{}{y}", p.source));
                    credits.push(p.credit.replace("(year of the data delivery)", &y.to_string()));
                }
                _ => {
                    tags.push(p.source.to_string());
                    credits.push(p.credit.to_string());
                }
            }
        }
        let meta = serde_json::json!({
            "source": tags.join("+"),
            "credit": credits.join(" "),
            "license": used.iter().map(|p| p.license).collect::<Vec<_>>().join("; "),
            "license_url": used.first().map(|p| p.license_url).unwrap_or(""),
            "cities": [],
        });
        let code2 = code.to_string();
        let list: Vec<Building> = all.into_values().flatten().collect();
        let out = tokio::task::spawn_blocking(move || encode_with(&code2, &list, &meta)).await;
        Ok((out.map_err(|_| String::from("the conversion stopped"))?, errs.is_empty()))
    }

    /// One answer from an open model API, size-capped.
    async fn get_body(&self, url: &str, accept: &str, who: &str) -> Result<Vec<u8>, String> {
        let client = self.client.as_ref().ok_or("no web client")?;
        let mut res = client.get(url).header("Accept", accept).send().await.map_err(|_| format!("couldn't reach {who}"))?;
        if !res.status().is_success() {
            return Err(format!("{who} answered {}", res.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| format!("{who} broke off"))? {
            body.extend_from_slice(&chunk);
            if body.len() > 64 * 1024 * 1024 {
                return Err(format!("{who} sent too much"));
            }
        }
        Ok(body)
    }

    /// One JSON answer from an open model API, size-capped.
    async fn get_json(&self, url: &str, accept: &str, who: &str) -> Result<serde_json::Value, String> {
        let body = self.get_body(url, accept, who).await?;
        match serde_json::from_slice(&body) {
            Ok(v) => Ok(v),
            // Some city servers write a missing number as NaN, which JSON doesn't allow.
            Err(first) => serde_json::from_slice(&nan_to_null(&body))
                .map_err(|_| format!("{who} sent JSON this app couldn't read ({first}, {} bytes)", body.len())),
        }
    }

    /// One NRW page, tried twice: its server sometimes cuts a long answer short.
    async fn nrw_page(&self, url: &str) -> Result<(Vec<(String, Building)>, usize), String> {
        let mut last = String::new();
        for _ in 0..2 {
            match self.get_body(url, "application/gml+xml", "Geobasis NRW").await {
                Ok(b) => {
                    // A web page or an error text isn't a page cut short: asking for smaller pieces won't help.
                    if !opencity::starts_as_citygml(&b) {
                        return Err("Geobasis NRW sent something other than CityGML".into());
                    }
                    let page = tokio::task::spawn_blocking(move || opencity::parse_nrw(&utf8(b)))
                        .await
                        .map_err(|_| String::from("the conversion stopped"))?;
                    match page {
                        Some(p) => return Ok(p),
                        None => last = "Geobasis NRW sent CityGML this app couldn't read".into(),
                    }
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// A run of NRW buildings by position. Some buildings make the server stop
    /// mid-answer every time, so a run that keeps breaking is split in halves
    /// until the one building at fault is found and skipped.
    async fn nrw_range(
        &self,
        s: f64,
        w: f64,
        dh: f64,
        dw: f64,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<(String, Building)>, usize), String> {
        let (mut out, mut tops, mut asks) = (Vec::new(), 0, 0);
        let mut todo = vec![(offset, limit)];
        while let Some((o, l)) = todo.pop() {
            asks += 1;
            if asks > 80 {
                return Err("Geobasis NRW kept breaking off".into());
            }
            match self.nrw_page(&opencity::nrw_url(s, w, s + dh, w + dw, l, o)).await {
                Ok((bl, t)) => {
                    out.extend(bl);
                    tops += t;
                }
                // Cut short (unreadable): split it. Anything else (unreachable, refused) is a real error.
                Err(e) if e.contains("couldn't read") || e.contains("broke off") => {
                    if l > 1 {
                        todo.push((o + l / 2, l - l / 2));
                        todo.push((o, l / 2));
                    } else {
                        tops += 1;
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok((out, tops))
    }

    async fn fetch_nrw(&self, cuts: &Cuts, s: f64, w: f64, dh: f64, dw: f64) -> Result<Vec<(String, Building)>, String> {
        const LIMIT: usize = 250;
        let mut out = Vec::new();
        // Three runs at a time; the last run is the first one that comes back short.
        for batch in 0..16 {
            let o = batch * 3 * LIMIT;
            let (a, b, c) = tokio::join!(
                self.nrw_range(s, w, dh, dw, o, LIMIT),
                self.nrw_range(s, w, dh, dw, o + LIMIT, LIMIT),
                self.nrw_range(s, w, dh, dw, o + 2 * LIMIT, LIMIT)
            );
            let mut counts = Vec::new();
            for r in [a, b, c] {
                let (bl, tops) = r?;
                counts.push(tops);
                out.extend(bl);
            }
            match runs_end(&counts, LIMIT) {
                Runs::Last => return Ok(out),
                Runs::Full => {}
                // Read on to the end all the same: this may be one page, and may be every page.
                Runs::Gap => cuts.note(Err("Geobasis NRW sent fewer buildings than asked for".into())),
            }
        }
        cuts.note(whole("Geobasis NRW", false, 0, None));
        Ok(out)
    }

    /// A square of Hong Kong buildings from the CSDI Portal's WFS, page after page.
    /// The box reaches about 100 m past the square, so a podium that a tower on
    /// the square's edge stands on comes too (see opencity_hk::blocks); the
    /// caller keeps only the buildings centred in the square.
    async fn fetch_hk(&self, cuts: &Cuts, s: f64, w: f64, dh: f64, dw: f64) -> Result<Vec<(String, Building)>, String> {
        let m = crate::opencity_hk::MARGIN;
        let (mut out, mut done) = (Vec::new(), false);
        for page in 0..10 {
            let url = crate::opencity_hk::url(s - m, w - m, s + dh + m, w + dw + m, page * crate::opencity_hk::PAGE);
            let v = self.get_json(&url, "application/geo+json, application/json", "the CSDI Portal").await?;
            let (fp, n) = crate::opencity_hk::parse(&v);
            out.extend(fp);
            if n < crate::opencity_hk::PAGE {
                done = true;
                break;
            }
        }
        cuts.note(whole("the CSDI Portal", done, 0, None));
        // Off the async workers: a busy square holds thousands of footprints.
        tokio::task::spawn_blocking(move || crate::opencity_hk::blocks(out)).await.map_err(|_| String::from("the conversion stopped"))
    }

    /// One piece of a square at 3DBAG, page after page.
    async fn bag_chain(&self, cuts: &Cuts, first: String) -> Result<Vec<(String, Building)>, String> {
        let mut out = Vec::new();
        let mut url = Some(first);
        for _ in 0..80 {
            let Some(u) = url.take() else { break };
            let v = self.get_json(&u, "application/json", "3DBAG").await?;
            let (bl, next) = opencity::parse_bag(&v);
            // Never save a square cut short because its pages moved to an unknown address.
            if next.is_none() && opencity::bag_has_next(&v) {
                return Err("3DBAG's next page is at an address this app doesn't know".into());
            }
            out.extend(bl);
            url = next;
        }
        cuts.note(whole("3DBAG", url.is_none(), 0, None));
        Ok(out)
    }

    async fn fetch_bag(&self, cuts: &Cuts, s: f64, w: f64, dh: f64, dw: f64) -> Result<Vec<(String, Building)>, String> {
        let u = opencity::bag_urls(s, w, dh, dw);
        let (a, b, c, d) = tokio::join!(
            self.bag_chain(cuts, u[0].clone()),
            self.bag_chain(cuts, u[1].clone()),
            self.bag_chain(cuts, u[2].clone()),
            self.bag_chain(cuts, u[3].clone())
        );
        let mut out = Vec::new();
        for r in [a, b, c, d] {
            out.extend(r?);
        }
        Ok(out)
    }

    /// The footprints (New York, San Francisco) in a box a little bigger than the
    /// square, page after page, so a building on the square's edge is whole.
    async fn fetch_footprints(
        &self,
        cuts: &Cuts,
        p: Provider,
        s: f64,
        w: f64,
        dh: f64,
        dw: f64,
    ) -> Result<Vec<(String, Building)>, String> {
        use footprints::PAD;
        let who = if p == Provider::Nyc { "NYC Open Data" } else { "DataSF" };
        let (mut out, mut done) = (Vec::new(), false);
        for page in 0..20 {
            let url = footprints::url(p, s - PAD, w - PAD, s + dh + PAD, w + dw + PAD, page * footprints::PAGE).ok_or("no address")?;
            let v = self.get_json(&url, "application/geo+json, application/json", who).await?;
            let (b, n) =
                tokio::task::spawn_blocking(move || footprints::parse(p, &v)).await.map_err(|_| String::from("the conversion stopped"))?;
            out.extend(b);
            if n < footprints::PAGE {
                done = true;
                break;
            }
        }
        cuts.note(whole(who, done, 0, None));
        Ok(out)
    }

    /// The footprints of round 6 (France, Melbourne, Boston, Edmonton), round 7 (Vienna) and
    /// round 11 (Belo Horizonte) in a box a little bigger than the square, page after page (footprints_world.rs).
    /// Also the newest change day among France's buildings (None elsewhere).
    async fn fetch_world(
        &self,
        cuts: &Cuts,
        p: Provider,
        s: f64,
        w: f64,
        dh: f64,
        dw: f64,
    ) -> Result<(Vec<(String, Building)>, Option<String>), String> {
        use footprints::PAD;
        let who = match p {
            Provider::France => "IGN's Géoplateforme",
            Provider::Boston => "the City of Boston's map service",
            Provider::Edmonton => "City of Edmonton Open Data",
            Provider::Vienna => "the City of Vienna's map service",
            Provider::BeloHorizonte => "the City of Belo Horizonte's map service",
            _ => "City of Melbourne Open Data",
        };
        let mut out = Vec::new();
        // The next page starts after the features already read: a service that sends fewer
        // than asked (its own cap) is neither skipped over nor taken as finished.
        let mut offset = 0;
        let mut newest: Option<String> = None;
        let (mut done, mut matched) = (false, None);
        for _ in 0..20 {
            let Some(url) = crate::footprints_world::url(p, s - PAD, w - PAD, s + dh + PAD, w + dw + PAD, offset) else {
                break;
            };
            let v = self.get_json(&url, "application/geo+json, application/json", who).await?;
            matched = v.get("numberMatched").and_then(serde_json::Value::as_u64);
            let (b, n, more, day) = tokio::task::spawn_blocking(move || {
                let (b, n) = crate::footprints_world::parse(p, &v);
                (b, n, crate::footprints_world::more(p, &v, n, offset), crate::footprints_world::newest_change(p, &v))
            })
            .await
            .map_err(|_| String::from("the conversion stopped"))?;
            out.extend(b);
            newest = newest.max(day);
            offset += n;
            if !more {
                done = true;
                break;
            }
        }
        cuts.note(whole(who, done, offset, matched));
        Ok((out, newest))
    }

    /// The buildings of every tile (Berlin, Bavaria, Brandenburg, M-V) a square
    /// touches, and the newest creation year in them. A tile that doesn't exist
    /// (outside the state, or no buildings) is skipped.
    async fn fetch_tiles(&self, p: Provider, s: f64, w: f64, dh: f64, dw: f64) -> Result<(Vec<(String, Building)>, Option<u32>), String> {
        let (layout, who) = match p {
            Provider::Berlin => (opentiles::BERLIN, "Geoportal Berlin"),
            Provider::Brandenburg => (opentiles::BRANDENBURG, "GeoBasis-DE/LGB"),
            Provider::Mv => (opentiles::MV, "GeoBasis-DE/M-V"),
            _ => (opentiles::BAVARIA, "the Bavarian tile host"),
        };
        let (mut out, mut year) = (Vec::new(), None);
        for (e, n) in opentiles::tiles_for(layout, s, w, dh, dw) {
            let Some(text) = self.tile_text(p, who, e, n).await? else { continue };
            let zone = layout.zone;
            let (found, y) = tokio::task::spawn_blocking(move || (opentiles::parse_utm(zone, &text), opentiles::newest_year(&text)))
                .await
                .map_err(|_| String::from("the conversion stopped"))?;
            year = year.max(y);
            out.extend(found.into_iter().enumerate().map(|(i, b)| (format!("{e}_{n}:{i}"), b)));
        }
        Ok((out, year))
    }

    /// One tile's CityGML, from disk when it was fetched lately, otherwise from the provider.
    async fn tile_text(&self, p: Provider, who: &str, e: u32, n: u32) -> Result<Option<String>, String> {
        let name = format!("{}_{e}_{n}", opencity::info(p).source);
        let dir = self.dir.join("tiles");
        let path = dir.join(format!("{name}.gml"));
        let key = format!("tile:{name}");
        let mut tries = 0;
        while !self.busy.lock().map(|mut b| b.insert(key.clone())).unwrap_or(true) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            tries += 1;
            if tries > 2400 {
                return Err("still fetching a tile; try again".into());
            }
        }
        let _claim = Claim { set: &self.busy, key };
        let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a < TILE_FOR);
        if fresh {
            if let Ok(b) = tokio::fs::read(&path).await {
                return Ok(Some(utf8(b)));
            }
        }
        let urls = match p {
            Provider::Berlin => vec![opentiles::berlin_url(e, n)],
            Provider::Brandenburg => vec![opentiles::brandenburg_url(e, n)],
            Provider::Mv => vec![opentiles::mv_url(e, n)],
            _ => opentiles::bavaria_urls(e, n),
        };
        let client = self.client.as_ref().ok_or("no web client")?;
        let Some(body) = fetch_whole(client, &urls, who, MAX_FILE).await? else { return Ok(None) };
        let text = match p {
            Provider::Berlin | Provider::Brandenburg | Provider::Mv => {
                tokio::task::spawn_blocking(move || opentiles::unzip_gml(&body, MAX_FILE))
                    .await
                    .map_err(|_| String::from("the unzip stopped"))??
            }
            _ => utf8(body),
        };
        if !ends_whole(&text) {
            return Err(format!("{who} broke off"));
        }
        let _ = tokio::fs::create_dir_all(&dir).await;
        let tmp = dir.join(format!("{name}.part"));
        if tokio::fs::write(&tmp, text.as_bytes()).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, &path).await;
        }
        prune_dir(&dir, "gml", KEEP_TILES);
        Ok(Some(text))
    }

    /// Zurich's buildings from every swisstopo map sheet the square reaches into (swiss.rs).
    async fn fetch_zurich(&self, cuts: &Cuts, s: f64, w: f64, dh: f64, dw: f64) -> Result<Vec<(String, Building)>, String> {
        // Nothing saved and nothing allowed: the page has to ask the person first.
        if self.sheets_left.load(Ordering::Relaxed) == 0 && !has_sheet(&self.dir.join("tiles")) {
            return Err(swiss::ASK.into());
        }
        let square = swiss::square95(s, w, dh, dw);
        let list =
            self.get_json(&swiss::list_url(s, w, dh, dw), "application/geo+json, application/json", "swisstopo's download service").await?;
        cuts.note(whole("swisstopo's download service", !swiss::list_cut(&list), 0, None));
        let mut out = Vec::new();
        for sheet in swiss::sheets(&list, square) {
            let file = self.sheet_file(&sheet).await?;
            let found = tokio::task::spawn_blocking(move || swiss::read_zip(file, square))
                .await
                .map_err(|_| String::from("the conversion stopped"))?;
            match found {
                Ok(b) => out.extend(b),
                Err(e) => {
                    // A saved sheet that can't be read would fail for two weeks: let go of it.
                    let _ = std::fs::remove_file(self.dir.join("tiles").join(format!("SWISSTOPO_{}.zip", sheet.name)));
                    self.sheets_left.store(0, Ordering::Relaxed);
                    return Err(e);
                }
            }
        }
        Ok(out)
    }

    /// One zipped sheet, opened: from disk when it was fetched lately, otherwise downloaded first.
    async fn sheet_file(&self, sheet: &swiss::Sheet) -> Result<std::fs::File, String> {
        let dir = self.dir.join("tiles");
        let path = dir.join(format!("SWISSTOPO_{}.zip", sheet.name));
        let key = format!("tile:SWISSTOPO_{}", sheet.name);
        let mut tries = 0;
        while !self.busy.lock().map(|mut b| b.insert(key.clone())).unwrap_or(true) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            tries += 1;
            if tries as u64 > SHEET_TIME.as_secs() * 4 {
                return Err("still fetching a tile; try again".into());
            }
        }
        let _claim = Claim { set: &self.busy, key };
        let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a < SHEET_FOR);
        if fresh {
            if let Ok(f) = std::fs::File::open(&path) {
                return Ok(f);
            }
        }
        if self.sheets_left.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_err() {
            return Err(swiss::ASK.into());
        }
        let got = self.download_sheet(sheet, &dir, &path).await;
        if got.is_err() {
            // No second try of such a download on the app's own: the page asks again.
            self.sheets_left.store(0, Ordering::Relaxed);
        }
        prune_dir(&dir, "zip", KEEP_SHEETS);
        got
    }

    /// One sheet straight to disk, never held whole in memory.
    async fn download_sheet(&self, sheet: &swiss::Sheet, dir: &std::path::Path, path: &std::path::Path) -> Result<std::fs::File, String> {
        const WHO: &str = "swisstopo's download service";
        const DISK: &str = "couldn't save swisstopo's sheet on this computer's disk";
        let client = self.client.as_ref().ok_or("no web client")?;
        let mut res = client.get(&sheet.url).timeout(SHEET_TIME).send().await.map_err(|_| format!("couldn't reach {WHO}"))?;
        if !res.status().is_success() {
            return Err(format!("{WHO} answered {}", res.status().as_u16()));
        }
        if res.content_length().is_some_and(|n| n > MAX_SHEET) {
            return Err("swisstopo's sheet is bigger than this app downloads".into());
        }
        tokio::fs::create_dir_all(dir).await.map_err(|_| DISK)?;
        // Removed again however this ends: an error, or the page going away half way.
        let part = Part(dir.join(format!("SWISSTOPO_{}.part", sheet.name)));
        let mut out = tokio::fs::File::create(&part.0).await.map_err(|_| DISK)?;
        let mut got = 0u64;
        while let Some(chunk) = res.chunk().await.map_err(|_| format!("{WHO} broke off"))? {
            got += chunk.len() as u64;
            if got > MAX_SHEET {
                return Err("swisstopo's sheet is bigger than this app downloads".into());
            }
            tokio::io::AsyncWriteExt::write_all(&mut out, &chunk).await.map_err(|_| DISK)?;
        }
        tokio::io::AsyncWriteExt::flush(&mut out).await.map_err(|_| DISK)?;
        drop(out);
        // A web page or half a file is never kept as a sheet.
        swiss::open_zip(std::fs::File::open(&part.0).map_err(|_| DISK)?)?;
        tokio::fs::rename(&part.0, path).await.map_err(|_| DISK)?;
        std::fs::File::open(path).map_err(|_| "couldn't open swisstopo's saved sheet".into())
    }

    async fn catalog(&self, code: &str) -> Result<Vec<FileRef>, String> {
        let client = self.client.as_ref().ok_or("no web client")?;
        let url = format!("{CATALOG}/m:{code}?types=bldg");
        let res = client.get(&url).header("Accept", "application/json").send().await.map_err(|_| "couldn't reach the PLATEAU catalog")?;
        // The catalog answers 404 for a square no city covers (open sea, mountains).
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        if !res.status().is_success() {
            return Err(format!("the PLATEAU catalog answered {}", res.status().as_u16()));
        }
        let b = res.bytes().await.map_err(|_| "the PLATEAU catalog broke off")?;
        let v = crate::http::parse_json(&b, "the PLATEAU catalog")?;
        Ok(files_in(&v, code))
    }

    async fn download(&self, url: &str) -> Result<String, String> {
        let client = self.client.as_ref().ok_or("no web client")?;
        let mut res = client
            .get(url)
            .header("Accept", "application/xml, text/xml, text/plain")
            .send()
            .await
            .map_err(|_| "couldn't reach PLATEAU's file host")?;
        if !res.status().is_success() {
            return Err(format!("PLATEAU's file host answered {}", res.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| "the building file broke off")? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_FILE {
                return Err("the building file was too big".into());
            }
        }
        if crate::http::looks_like_html(&body) {
            return Err("PLATEAU's file host sent a web page".into());
        }
        let body = utf8(body);
        if !ends_whole(&body) {
            return Err("the building file broke off".into());
        }
        Ok(body)
    }

    fn prune(&self) {
        prune_dir(&self.dir, "gcm", KEEP);
    }
}

/// A whole file, size-capped; None when the provider has no such file. Big
/// files come in four or eight pieces side by side, spread over the listed copies
/// (Bavaria names two hosts for each tile), which is several times faster
/// than one long download from its servers.
pub async fn fetch_whole(client: &reqwest::Client, urls: &[String], who: &str, max: usize) -> Result<Option<Vec<u8>>, String> {
    // The first question goes to each listed copy in turn until one answers, so a
    // host that is down doesn't fail the tile when its mirror has it.
    let mut answer: Option<(&String, reqwest::Response)> = None;
    let mut last_err = format!("couldn't reach {who}");
    for u in urls {
        match client.get(u).header("Range", "bytes=0-0").send().await {
            Ok(r) if r.status().is_success() || matches!(r.status().as_u16(), 404 | 410) => {
                answer = Some((u, r));
                break;
            }
            Ok(r) => last_err = format!("{who} answered {}", r.status().as_u16()),
            Err(_) => last_err = format!("couldn't reach {who}"),
        }
    }
    let (first, mut res) = answer.ok_or(last_err)?;
    let st = res.status().as_u16();
    if st == 404 || st == 410 {
        return Ok(None);
    }
    let total = (st == 206)
        .then(|| {
            res.headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next()?.parse::<usize>().ok())
        })
        .flatten();
    let body = match total {
        Some(t) if t > max => return Err(format!("{who} has a tile that is too big")),
        Some(0) => return Err(format!("{who} has an empty tile")),
        // A piece without the file's size ("bytes 0-0/*"): ask for the whole file.
        None if st == 206 => {
            drop(res);
            read_all(client.get(first).send().await.map_err(|_| format!("couldn't reach {who}"))?, who, max).await?
        }
        Some(t) => {
            drop(res);
            let parts = if t > 64 << 20 {
                8
            } else if t > 16 << 20 {
                4
            } else {
                1
            };
            let mut set = tokio::task::JoinSet::new();
            for i in 0..parts {
                let (a, b) = (t * i / parts, t * (i + 1) / parts);
                let (c, u, v) = (client.clone(), urls[i % urls.len()].clone(), urls[(i + 1) % urls.len()].clone());
                // A piece that fails is asked once more, from the other host.
                set.spawn(async move {
                    let r = match get_range(&c, &u, a, b).await {
                        Ok(p) => Ok(p),
                        Err(_) => get_range(&c, &v, a, b).await,
                    };
                    (i, r)
                });
            }
            let mut pieces: Vec<Option<Vec<u8>>> = vec![None; parts];
            while let Some(r) = set.join_next().await {
                if let Ok((i, Ok(p))) = r {
                    pieces[i] = Some(p);
                }
            }
            if pieces.iter().all(Option::is_some) {
                // Joined into one buffer of the right size, each piece freed as it goes in.
                let mut whole = Vec::with_capacity(t);
                for p in pieces.into_iter().flatten() {
                    whole.extend_from_slice(&p);
                }
                whole
            } else {
                // Pieces refused: one plain download instead.
                read_all(client.get(first).send().await.map_err(|_| format!("couldn't reach {who}"))?, who, max).await?
            }
        }
        // No pieces offered: the answer is the whole file.
        None => {
            let mut body = Vec::new();
            while let Some(chunk) = res.chunk().await.map_err(|_| format!("{who} broke off"))? {
                body.extend_from_slice(&chunk);
                if body.len() > max {
                    return Err(format!("{who} sent a tile that was too big"));
                }
            }
            body
        }
    };
    if crate::http::looks_like_html(&body) {
        return Err(format!("{who} sent a web page"));
    }
    Ok(Some(body))
}

async fn read_all(mut res: reqwest::Response, who: &str, max: usize) -> Result<Vec<u8>, String> {
    if !res.status().is_success() {
        return Err(format!("{who} answered {}", res.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| format!("{who} broke off"))? {
        body.extend_from_slice(&chunk);
        if body.len() > max {
            return Err(format!("{who} sent a tile that was too big"));
        }
    }
    Ok(body)
}

/// Bytes a..b (b not included) of a file.
async fn get_range(client: &reqwest::Client, url: &str, a: usize, b: usize) -> Result<Vec<u8>, String> {
    let res = client.get(url).header("Range", format!("bytes={a}-{}", b - 1)).send().await.map_err(|e| e.to_string())?;
    if res.status().as_u16() != 206 {
        return Err(format!("answered {}", res.status().as_u16()));
    }
    let body = read_all(res, "a tile host", b - a).await?;
    if body.len() != b - a {
        return Err("a piece came back the wrong size".into());
    }
    Ok(body)
}

/// A time in milliseconds since 1970 as a UTC date, "2026-12-17".
pub fn ymd(ms: f64) -> String {
    let z = (ms / 86_400_000.0).floor() as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// What a provider left out of the buildings it sent, if anything (several requests share it).
#[derive(Default)]
struct Cuts(Mutex<Option<String>>);
impl Cuts {
    fn note(&self, r: Result<(), String>) {
        if let (Err(e), Ok(mut c)) = (r, self.0.lock()) {
            c.get_or_insert(e);
        }
    }
    fn first(&self) -> Option<String> {
        self.0.lock().ok().and_then(|c| c.clone())
    }
}

/// What the buildings counted in runs asked for side by side say.
#[derive(Debug, PartialEq)]
enum Runs {
    /// Every run was full: more may follow.
    Full,
    /// A run came back short and nothing follows it: that was all.
    Last,
    /// Buildings follow a short run, so that one may lack some.
    Gap,
}

fn runs_end(counts: &[usize], limit: usize) -> Runs {
    match counts.iter().position(|&n| n < limit) {
        None => Runs::Full,
        Some(i) if counts[i + 1..].iter().all(|&n| n == 0) => Runs::Last,
        Some(_) => Runs::Gap,
    }
}

/// A square cut short is not a finished one: it shows, but saved for good it would never be whole.
/// `done` is false when the pages ran out before the buildings did; `matched` is how many the
/// service says there are and `read` how many it sent.
fn whole(who: &str, done: bool, read: usize, matched: Option<u64>) -> Result<(), String> {
    match matched {
        _ if !done => Err(format!("{who} has more buildings here than this app reads")),
        Some(m) if (read as u64) < m => Err(format!("{who} sent only {read} of {m} buildings")),
        _ => Ok(()),
    }
}

/// True when a CityGML text reaches its closing tag. Anything may follow it: a comment, or
/// another XML file of the same zip.
fn ends_whole(t: &str) -> bool {
    t.rfind("CityModel>").is_some_and(|i| t[..i].rfind('<').is_some_and(|j| t[j..].starts_with("</")))
}

/// Adds a building to the ones with its id, unless it is one of them read again (pages and
/// pieces overlap). A different building with the same id is kept too. True when added.
fn keep(same_id: &mut Vec<Building>, b: Building) -> bool {
    let middle = |b: &Building| {
        let n = b.polys.iter().flatten().flatten().count().max(1) as f64;
        let sum = b.polys.iter().flatten().flatten().fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
        sum.map(|x| x / n)
    };
    let m = middle(&b);
    // Within about a metre each way (degrees, degrees, metres).
    let again = same_id.iter().map(&middle).any(|o| (o[0] - m[0]).abs() < 1e-5 && (o[1] - m[1]).abs() < 1e-5 && (o[2] - m[2]).abs() < 1.0);
    if !again {
        same_id.push(b);
    }
    !again
}

/// Text from bytes without a second copy when they are valid UTF-8 (a Munich tile is 160 MB).
fn utf8(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Keeps only the newest `keep` files with this extension in a folder.
fn prune_dir(dir: &std::path::Path, ext: &str, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == ext))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    let extra = files.len() - keep;
    for (_, p) in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

/// A file being downloaded, deleted when this is dropped (after a rename there is none left).
struct Part(PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Whether any of Zurich's sheets is saved.
fn has_sheet(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| is_sheet(&e.path(), "zip")))
}

fn is_sheet(p: &std::path::Path, ext: &str) -> bool {
    p.extension().is_some_and(|x| x == ext) && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("SWISSTOPO_"))
}

/// Deletes Zurich's sheets older than `keep`, and any left half downloaded: up to 1 GB
/// that nobody may look at again.
fn drop_old_sheets(dir: &std::path::Path, keep: Duration) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a >= keep);
        if is_sheet(&e.path(), "part") || (is_sheet(&e.path(), "zip") && old()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

struct Claim<'a> {
    set: &'a Mutex<HashSet<String>>,
    key: String,
}
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if let Ok(mut b) = self.set.lock() {
            b.remove(&self.key);
        }
    }
}

fn recent(p: &std::path::Path, keep: Duration) -> bool {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < keep)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CityInfo {
    pub code: String,
    pub name: String,
    pub year: i64,
}

#[derive(Clone, Debug)]
pub struct FileRef {
    pub url: String,
    pub city: CityInfo,
}

/// The building files for one square from a catalog answer: one per city (a
/// square on a city line has a file from each), from PLATEAU's own file host only.
pub fn files_in(v: &serde_json::Value, code: &str) -> Vec<FileRef> {
    let mut out: Vec<FileRef> = Vec::new();
    let Some(cities) = v.get("cities").and_then(|c| c.as_array()) else { return out };
    for c in cities {
        let city = CityInfo {
            code: c.get("cityCode").and_then(|x| x.as_str()).unwrap_or("").chars().take(8).collect(),
            name: c.get("cityName").and_then(|x| x.as_str()).unwrap_or("").chars().take(40).collect(),
            year: c.get("year").and_then(|x| x.as_i64()).unwrap_or(0),
        };
        let Some(files) = c.pointer("/files/bldg").and_then(|f| f.as_array()) else { continue };
        for f in files {
            if f.get("code").and_then(|x| x.as_str()) != Some(code) {
                continue;
            }
            let Some(url) = f.get("url").and_then(|x| x.as_str()) else { continue };
            if !url.starts_with(&format!("https://{FILE_HOST}/")) || !url.ends_with(".gml") {
                continue;
            }
            // The newest year wins when a city lists the square more than once.
            if let Some(old) = out.iter_mut().find(|o| o.city.code == city.code) {
                if city.year > old.city.year {
                    *old = FileRef { url: url.to_string(), city: city.clone() };
                }
                continue;
            }
            out.push(FileRef { url: url.to_string(), city: city.clone() });
        }
    }
    out
}

/// One building: flat polygons (outer ring first, then holes), as lat, lon, height.
pub struct Building {
    pub polys: Vec<Vec<Vec<[f64; 3]>>>,
}

/// Every building in a CityGML text. LoD2 surfaces where the building has them,
/// otherwise its LoD1 block. Ground faces are left out (nobody sees them).
pub fn parse(t: &str) -> Vec<Building> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = t[at..].find("<bldg:Building ").map(|i| i + at) {
        let Some(end) = t[i..].find("</bldg:Building>").map(|e| e + i + 16) else { break };
        let blk = &t[i..end];
        at = end;
        let lod2 = blk.contains("<bldg:lod2MultiSurface") || blk.contains("<bldg:lod2Geometry");
        let mut polys = Vec::new();
        if lod2 {
            let mut keep = strip(blk, "<bldg:lod0RoofEdge", "</bldg:lod0RoofEdge>");
            keep = strip(&keep, "<bldg:lod0FootPrint", "</bldg:lod0FootPrint>");
            keep = strip(&keep, "<bldg:lod1Solid", "</bldg:lod1Solid>");
            keep = strip(&keep, "<bldg:GroundSurface", "</bldg:GroundSurface>");
            keep = strip(&keep, "<bldg:lod2TerrainIntersection", "</bldg:lod2TerrainIntersection>");
            polygons(&keep, &mut polys);
        } else if let Some(s) = section(blk, "<bldg:lod1Solid", "</bldg:lod1Solid>") {
            polygons(s, &mut polys);
        }
        if !polys.is_empty() {
            out.push(Building { polys });
        }
    }
    out
}

fn section<'a>(t: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let i = t.find(open)?;
    let j = t[i..].find(close)? + i;
    Some(&t[i..j])
}

/// The text without any open..close sections.
fn strip(t: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find(open) {
        out.push_str(&rest[..i]);
        match rest[i..].find(close) {
            Some(j) => rest = &rest[i + j + close.len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn polygons(t: &str, out: &mut Vec<Vec<Vec<[f64; 3]>>>) {
    let mut at = 0;
    while let Some(i) = t[at..].find("<gml:Polygon").map(|i| i + at) {
        let Some(end) = t[i..].find("</gml:Polygon>").map(|e| e + i) else { break };
        let p = &t[i..end];
        at = end;
        let mut rings = Vec::new();
        if let Some(ext) = section(p, "<gml:exterior", "</gml:exterior>") {
            if let Some(r) = ring(ext) {
                rings.push(r);
            }
        }
        if rings.is_empty() {
            continue;
        }
        let mut k = 0;
        while let Some(j) = p[k..].find("<gml:interior").map(|j| j + k) {
            let Some(e) = p[j..].find("</gml:interior>").map(|e| e + j) else { break };
            if let Some(r) = ring(&p[j..e]) {
                rings.push(r);
            }
            k = e;
        }
        out.push(rings);
    }
}

fn ring(t: &str) -> Option<Vec<[f64; 3]>> {
    let i = t.find("<gml:posList")?;
    let s = t[i..].find('>')? + i + 1;
    let e = t[s..].find('<')? + s;
    let nums: Vec<f64> = t[s..e].split_ascii_whitespace().filter_map(|x| x.parse().ok()).collect();
    if nums.len() < 9 || nums.len() % 3 != 0 {
        return None;
    }
    let mut pts: Vec<[f64; 3]> = nums.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    (pts.len() >= 3).then_some(pts)
}

/// Spot on the page's round Earth, in metres east, north and up from a frame at (lat0, lon0).
fn local(lat0: f64, lon0: f64, lat: f64, lon: f64) -> [f64; 2] {
    let (la0, lo0, la, lo) = (lat0.to_radians(), lon0.to_radians(), lat.to_radians(), lon.to_radians());
    let p = [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()];
    let o = [la0.cos() * lo0.cos(), la0.cos() * lo0.sin(), la0.sin()];
    let e = [-lo0.sin(), lo0.cos(), 0.0];
    let n = [-la0.sin() * lo0.cos(), -la0.sin() * lo0.sin(), la0.cos()];
    let r = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    let d = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    [d(r, e) * EARTH_M, d(r, n) * EARTH_M]
}

type V3 = [f64; 3];

fn newell(r: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// The bare words NaN, Infinity and -Infinity outside strings, turned into null.
fn nan_to_null(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let (mut i, mut in_str, mut esc) = (0, false, false);
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            in_str = true;
        }
        let word = [&b"-Infinity"[..], b"Infinity", b"NaN"].into_iter().find(|w| b[i..].starts_with(w));
        if let Some(w) = word {
            out.extend_from_slice(b"null");
            i += w.len();
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

fn area2(p: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        a += u[0] * v[1] - v[0] * u[1];
    }
    a
}

fn cross2(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn inside_tri(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    cross2(a, b, p) >= 0.0 && cross2(b, c, p) >= 0.0 && cross2(c, a, p) >= 0.0
}

fn segs_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let (d1, d2, d3, d4) = (cross2(c, d, a), cross2(c, d, b), cross2(a, b, c), cross2(a, b, d));
    ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0)) && d1 != 0.0 && d2 != 0.0 && d3 != 0.0 && d4 != 0.0
}

/// Triangles (index triples into `pts`) for one flat polygon given in 2D: the
/// outer ring (counter-clockwise) and holes (clockwise), as index lists.
/// Holes are joined to the outer ring by a two-way cut, then ears are clipped.
pub fn triangulate(pts: &[[f64; 2]], outer: Vec<usize>, holes: Vec<Vec<usize>>) -> Vec<[usize; 3]> {
    let mut ring = outer;
    let mut holes = holes;
    holes.sort_by(|a, b| {
        let mx = |h: &Vec<usize>| h.iter().map(|&i| pts[i][0]).fold(f64::MIN, f64::max);
        mx(b).partial_cmp(&mx(a)).unwrap_or(std::cmp::Ordering::Equal)
    });
    for h in holes {
        if h.len() < 3 {
            continue;
        }
        let hi = (0..h.len()).max_by(|&a, &b| pts[h[a]][0].partial_cmp(&pts[h[b]][0]).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
        let hp = pts[h[hi]];
        // The nearest ring corner that the cut can reach without crossing an edge.
        let mut best: Option<(f64, usize)> = None;
        for (k, &ri) in ring.iter().enumerate() {
            let rp = pts[ri];
            let d = (rp[0] - hp[0]).powi(2) + (rp[1] - hp[1]).powi(2);
            if best.is_some_and(|(bd, _)| d >= bd) {
                continue;
            }
            let blocked = ring.iter().enumerate().any(|(m, &a)| {
                let b = ring[(m + 1) % ring.len()];
                a != ri && b != ri && segs_cross(hp, rp, pts[a], pts[b])
            }) || (0..h.len()).any(|m| {
                let (a, b) = (h[m], h[(m + 1) % h.len()]);
                a != h[hi] && b != h[hi] && segs_cross(hp, rp, pts[a], pts[b])
            });
            if !blocked {
                best = Some((d, k));
            }
        }
        let Some((_, k)) = best else { continue };
        let mut joined = Vec::with_capacity(ring.len() + h.len() + 2);
        joined.extend_from_slice(&ring[..=k]);
        for m in 0..=h.len() {
            joined.push(h[(hi + m) % h.len()]);
        }
        joined.push(ring[k]);
        joined.extend_from_slice(&ring[k + 1..]);
        ring = joined;
    }
    let mut out = Vec::new();
    let mut guard = 0;
    while ring.len() > 3 && guard < 10_000 {
        guard += 1;
        let n = ring.len();
        let mut cut = None;
        for i in 0..n {
            let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let (pa, pb, pc) = (pts[a], pts[b], pts[c]);
            if cross2(pa, pb, pc) <= 1e-12 {
                continue;
            }
            let blocked = ring
                .iter()
                .any(|&q| q != a && q != b && q != c && pts[q] != pa && pts[q] != pb && pts[q] != pc && inside_tri(pts[q], pa, pb, pc));
            if !blocked {
                cut = Some(i);
                break;
            }
        }
        match cut {
            Some(i) => {
                let n = ring.len();
                out.push([ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]]);
                ring.remove(i);
            }
            None => {
                // Bad or touching rings: finish with a fan so nothing goes missing.
                for i in 1..ring.len() - 1 {
                    out.push([ring[0], ring[i], ring[i + 1]]);
                }
                return out;
            }
        }
    }
    if ring.len() == 3 {
        out.push([ring[0], ring[1], ring[2]]);
    }
    out
}

/// One building as a mesh in the square's frame: points (east, north, height
/// above the building's lowest point) and triangles facing out.
pub struct Shape {
    pub base: f64,
    pub centre: [f64; 2],
    pub pts: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
}

pub fn shape(b: &Building, lat0: f64, lon0: f64) -> Option<Shape> {
    let base = b.polys.iter().flatten().flatten().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    if !base.is_finite() {
        return None;
    }
    let mut pts: Vec<[f32; 3]> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut all: Vec<V3> = Vec::new();
    let mut faces: Vec<(usize, usize, V3)> = Vec::new();
    for poly in &b.polys {
        let rings: Vec<Vec<V3>> = poly
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| {
                        let l = local(lat0, lon0, p[0], p[1]);
                        [l[0], l[1], p[2] - base]
                    })
                    .collect()
            })
            .collect();
        let n = newell(&rings[0]);
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // Newell's vector is twice the face's area: slivers under 0.05 m² aren't worth drawing.
        if len < 0.1 {
            continue;
        }
        let n = [n[0] / len, n[1] / len, n[2] / len];
        // Ground faces (facing straight down) are never seen.
        if n[2] < -0.95 {
            continue;
        }
        // Flatten onto the plane the face mostly lies in.
        let ax = if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
            0
        } else if n[1].abs() >= n[2].abs() {
            1
        } else {
            2
        };
        let (i, j) = match ax {
            0 => (1, 2),
            1 => (2, 0),
            _ => (0, 1),
        };
        let start = pts.len();
        let mut flat: Vec<[f64; 2]> = Vec::new();
        let mut idx: Vec<Vec<usize>> = Vec::new();
        for r in &rings {
            let mut ri = Vec::new();
            for p in r {
                ri.push(flat.len());
                flat.push([p[i], p[j]]);
                pts.push([p[0] as f32, p[1] as f32, p[2] as f32]);
                all.push(*p);
            }
            idx.push(ri);
        }
        // Outer ring counter-clockwise, holes clockwise, in the flattened plane.
        let mut outer = idx[0].clone();
        let ring_pts = |r: &Vec<usize>| r.iter().map(|&k| flat[k]).collect::<Vec<_>>();
        let flip = area2(&ring_pts(&outer)) < 0.0;
        if flip {
            outer.reverse();
        }
        let holes: Vec<Vec<usize>> = idx[1..]
            .iter()
            .map(|h| {
                let mut h = h.clone();
                if area2(&ring_pts(&h)) > 0.0 {
                    h.reverse();
                }
                h
            })
            .collect();
        let before = tris.len();
        for t in triangulate(&flat, outer, holes) {
            tris.push([(start + t[0]) as u32, (start + t[1]) as u32, (start + t[2]) as u32]);
        }
        faces.push((before, tris.len(), n));
    }
    if tris.is_empty() {
        return None;
    }
    let k = all.len().max(1) as f64;
    let c = [all.iter().map(|p| p[0]).sum::<f64>() / k, all.iter().map(|p| p[1]).sum::<f64>() / k];
    // Faces out: walls away from the middle, roofs up.
    for (a, b, _) in faces {
        for t in &mut tris[a..b] {
            let (p, q, r) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let u = [(q[0] - p[0]) as f64, (q[1] - p[1]) as f64, (q[2] - p[2]) as f64];
            let v = [(r[0] - p[0]) as f64, (r[1] - p[1]) as f64, (r[2] - p[2]) as f64];
            let nn = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let mid = [(p[0] + q[0] + r[0]) as f64 / 3.0 - c[0], (p[1] + q[1] + r[1]) as f64 / 3.0 - c[1]];
            let h = (nn[0] * nn[0] + nn[1] * nn[1]).sqrt();
            let flip = if nn[2].abs() > h { nn[2] < 0.0 } else { nn[0] * mid[0] + nn[1] * mid[1] < 0.0 };
            if flip {
                t.swap(1, 2);
            }
        }
    }
    let (pts, tris) = weld(&pts, &tris);
    if tris.is_empty() {
        return None;
    }
    Some(Shape { base, centre: c, pts, tris })
}

/// One copy of each corner (to the millimetre), shared by every face that uses it,
/// and no triangles left with two corners in the same place.
fn weld(pts: &[[f32; 3]], tris: &[[u32; 3]]) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let mut seen: HashMap<[i32; 3], u32> = HashMap::new();
    let mut out: Vec<[f32; 3]> = Vec::new();
    let map: Vec<u32> = pts
        .iter()
        .map(|p| {
            let key = [(p[0] * 1000.0).round() as i32, (p[1] * 1000.0).round() as i32, (p[2] * 1000.0).round() as i32];
            *seen.entry(key).or_insert_with(|| {
                out.push(*p);
                out.len() as u32 - 1
            })
        })
        .collect();
    let tris = tris
        .iter()
        .map(|t| [map[t[0] as usize], map[t[1] as usize], map[t[2] as usize]])
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    (out, tris)
}

/// The square as a "GCM1" mesh, little-endian:
/// magic, f64 south, west, height and width in degrees, f64 frame lat and lon,
/// u32 JSON length and JSON (cities), u16 grid size and the coverage bits
/// (row by row from the south-west), u32 building count, then per building:
/// f32 centre east, north, f32 base height, u32 points, u32 triangles,
/// points as f32 triples and triangles as u32 triples.
pub fn encode(code: &str, buildings: &[Building], cities: &[CityInfo]) -> Option<Vec<u8>> {
    let json = serde_json::json!({
        "source": "PLATEAU",
        "credit": CREDIT,
        "license": LICENSE,
        "license_url": LICENSE_URL,
        "cities": cities.iter().map(|c| serde_json::json!({"code": c.code, "name": c.name, "year": c.year})).collect::<Vec<_>>(),
    });
    encode_with(code, buildings, &json)
}

/// The same, with the square's source and credit given as JSON.
pub fn encode_with(code: &str, buildings: &[Building], meta: &serde_json::Value) -> Option<Vec<u8>> {
    let (s, w, dh, dw) = square_box(code)?;
    let (lat0, lon0) = (s + dh / 2.0, w + dw / 2.0);
    // Next to a city line both cities' files can carry the same building: keep it once.
    // Only when it reaches as far each way too: two different ones can share a middle and a height.
    let mut placed: HashSet<[i64; 8]> = HashSet::new();
    let shapes: Vec<Shape> = buildings
        .iter()
        .filter_map(|b| shape(b, lat0, lon0))
        .filter(|sh| {
            // The top is part of the key too: footprint parts stacked on one ground (a tower
            // centred on its podium) share a centre and a base but not a top.
            let top = sh.pts.iter().map(|p| p[2]).fold(0.0f32, f32::max) as f64;
            let far = |k: usize, f: fn(f32, f32) -> f32| {
                let edge = sh.pts.iter().map(|p| p[k]).reduce(f).unwrap_or(0.0);
                (edge as f64 * 2.0).round() as i64
            };
            placed.insert([
                (sh.centre[0] * 2.0).round() as i64,
                (sh.centre[1] * 2.0).round() as i64,
                (sh.base * 2.0).round() as i64,
                (top * 2.0).round() as i64,
                far(0, f32::min),
                far(0, f32::max),
                far(1, f32::min),
                far(1, f32::max),
            ])
        })
        .collect();
    if shapes.is_empty() {
        return None;
    }
    // Which grid cells a model building covers, so the page can hide the map's own there.
    let sw = local(lat0, lon0, s, w);
    let ne = local(lat0, lon0, s + dh, w + dw);
    let (cw, ch) = ((ne[0] - sw[0]) / GRID as f64, (ne[1] - sw[1]) / GRID as f64);
    let mut bits = vec![0u8; (GRID * GRID).div_ceil(8)];
    for sh in &shapes {
        for t in &sh.tris {
            let p: Vec<[f64; 2]> = t.iter().map(|&i| [sh.pts[i as usize][0] as f64, sh.pts[i as usize][1] as f64]).collect();
            let a = area2(&p);
            if a.abs() < 0.5 {
                continue;
            }
            let p = if a < 0.0 { vec![p[0], p[2], p[1]] } else { p };
            let x0 = ((p.iter().map(|q| q[0]).fold(f64::MAX, f64::min) - sw[0]) / cw).floor().max(0.0) as usize;
            let x1 = ((p.iter().map(|q| q[0]).fold(f64::MIN, f64::max) - sw[0]) / cw).ceil().min(GRID as f64) as usize;
            let y0 = ((p.iter().map(|q| q[1]).fold(f64::MAX, f64::min) - sw[1]) / ch).floor().max(0.0) as usize;
            let y1 = ((p.iter().map(|q| q[1]).fold(f64::MIN, f64::max) - sw[1]) / ch).ceil().min(GRID as f64) as usize;
            for gy in y0..y1 {
                for gx in x0..x1 {
                    let c = [sw[0] + (gx as f64 + 0.5) * cw, sw[1] + (gy as f64 + 0.5) * ch];
                    if inside_tri(c, p[0], p[1], p[2]) {
                        let k = gy * GRID + gx;
                        bits[k / 8] |= 1 << (k % 8);
                    }
                }
            }
        }
    }
    let json = meta.to_string();
    let mut out = Vec::new();
    out.extend_from_slice(b"GCM1");
    for f in [s, w, dh, dw, lat0, lon0] {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out.extend_from_slice(&(GRID as u16).to_le_bytes());
    out.extend_from_slice(&bits);
    out.extend_from_slice(&(shapes.len() as u32).to_le_bytes());
    for sh in &shapes {
        for f in [sh.centre[0] as f32, sh.centre[1] as f32, sh.base as f32] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&(sh.pts.len() as u32).to_le_bytes());
        out.extend_from_slice(&(sh.tris.len() as u32).to_le_bytes());
        for p in &sh.pts {
            for f in p {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
        for t in &sh.tris {
            for i in t {
                out.extend_from_slice(&i.to_le_bytes());
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn zurichs_big_sheets_wait_for_a_press() {
        let data = std::env::temp_dir().join(format!("gd-zurich-{}", std::process::id()));
        let tiles = data.join("city").join("tiles");
        std::fs::create_dir_all(&tiles).unwrap();
        // Half a download from last time goes at the start; other cities' tiles and a fresh sheet stay.
        for f in ["SWISSTOPO_2025_1091-41.part", "SWISSTOPO_2025_1091-41.zip", "BAYERN_1_2.gml"] {
            std::fs::write(tiles.join(f), b"x").unwrap();
        }
        let c = CityModels::new(&data, true);
        assert!(!tiles.join("SWISSTOPO_2025_1091-41.part").exists() && has_sheet(&tiles));
        drop_old_sheets(&tiles, Duration::ZERO);
        assert!(!has_sheet(&tiles) && tiles.join("BAYERN_1_2.gml").exists());
        // Zooming in asks for the square: with no press nothing is fetched, and it says so.
        assert_eq!(c.get("E1648415083").await, Err(swiss::ASK.to_string()));
        // Not a broken source, and not "no buildings here" for two weeks.
        let (_, st) = c.open_statuses().into_iter().find(|(k, _)| *k == "citymodels-zurich").unwrap();
        assert_eq!(st.status, "ok");
        assert!(!c.none_path("E1648415083").exists());
        // A press allows two sheets; a sheet past them asks again before any request.
        c.allow_sheets();
        assert_eq!(c.sheets_left.load(Ordering::Relaxed), SHEETS_PER_PRESS);
        c.sheets_left.store(0, Ordering::Relaxed);
        let sheet = swiss::Sheet { name: "2025_1091-41".into(), url: "https://127.0.0.1:9/x.zip".into() };
        assert_eq!(c.sheet_file(&sheet).await.err().as_deref(), Some(swiss::ASK));
        // One that fails takes the rest of the press with it and leaves no file.
        c.allow_sheets();
        assert!(c.sheet_file(&sheet).await.err().is_some_and(|e| e.contains("couldn't reach")));
        assert_eq!(c.sheets_left.load(Ordering::Relaxed), 0);
        assert!(!has_sheet(&tiles) && !tiles.join("SWISSTOPO_2025_1091-41.part").exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[tokio::test]
    async fn a_zurich_sheet_leaves_the_other_cities_their_turn() {
        let data = std::env::temp_dir().join(format!("gd-gates-{}", std::process::id()));
        let c = CityModels::new(&data, true);
        let (zurich, next, berlin, tokyo) = ("E1648415083", "E1648515083", "E1710115470", "53393586");
        // Two Zurich squares wait for a download that takes minutes.
        let _a = c.gate_for(zurich).try_acquire().unwrap();
        let _b = c.gate_for(next).try_acquire().unwrap();
        assert!(c.gate_for(zurich).try_acquire().is_err(), "still two at a time");
        let _c = c.gate_for(berlin).try_acquire().expect("Berlin loads");
        let _d = c.gate_for(tokyo).try_acquire().expect("so does Tokyo");
        assert!(c.gate_for(berlin).try_acquire().is_err());
    }

    #[test]
    fn a_square_cut_short_is_not_finished() {
        // The Belo Horizonte square's own count: two pages, 2,000 and 1,494.
        assert!(whole("x", true, 3494, Some(3494)).is_ok() && whole("x", true, 10, None).is_ok());
        assert_eq!(whole("The city", true, 2000, Some(3494)).unwrap_err(), "The city sent only 2000 of 3494 buildings");
        assert!(whole("x", false, 100_000, None).is_err() && whole("x", false, 3494, Some(3494)).is_err());
        // A real CityGML file and the same one cut short.
        let t = include_str!("testdata/swissbuildings_zurich.gml");
        assert!(ends_whole(t) && ends_whole(&format!("{t}\n<!-- made by a tool -->\n")));
        assert!(ends_whole(&format!("{t}<?xml version=\"1.0\"?><metadata>{}</metadata>", "x".repeat(2000))), "a second file in the zip");
        assert!(!ends_whole(&t[..t.len() - 40]) && !ends_whole("") && !ends_whole("<CityModel><cityObjectMember>"));
        // The first thing left out is the one told.
        let cuts = Cuts::default();
        cuts.note(Ok(()));
        assert_eq!(cuts.first(), None);
        cuts.note(Err("a".into()));
        cuts.note(Err("b".into()));
        assert_eq!(cuts.first().as_deref(), Some("a"));
    }

    #[test]
    fn runs_side_by_side_know_their_end() {
        assert_eq!(runs_end(&[250, 250, 250], 250), Runs::Full);
        assert_eq!(runs_end(&[250, 250, 249], 250), Runs::Last);
        assert_eq!(runs_end(&[17, 0, 0], 250), Runs::Last);
        assert_eq!(runs_end(&[0, 0, 0], 250), Runs::Last);
        assert_eq!(runs_end(&[249, 250, 100], 250), Runs::Gap);
        assert_eq!(runs_end(&[250, 100, 100], 250), Runs::Gap);
    }

    #[tokio::test]
    async fn a_square_with_buildings_missing_shows_but_never_as_finished() {
        let data = std::env::temp_dir().join(format!("gd-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let c = CityModels::new(&data, true);
        let code = "E1710115470";
        assert_eq!(c.save_cut(code, Some(vec![1, 2])).await, Some(vec![1, 2]));
        // Read back with no request, kept an hour by the page, and not among the finished ones.
        assert_eq!(c.get(code).await, Ok(Some(vec![1, 2])));
        assert!(!c.path(code).exists() && c.page_keeps(code) == 3600);
        // A day later it is asked for again.
        let old = std::time::SystemTime::now() - CUT_FOR - Duration::from_secs(60);
        std::fs::File::options().write(true).open(c.cut_path(code)).unwrap().set_modified(old).unwrap();
        assert_eq!(c.cut_square(code).await, None);
        // The whole one takes its place.
        c.save(code, Some(vec![1, 2, 3])).await;
        assert!(!c.cut_path(code).exists() && c.page_keeps(code) == 604_800);
        assert_eq!(c.get(code).await, Ok(Some(vec![1, 2, 3])));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn two_buildings_with_one_id_both_stay() {
        let at = |lon: f64| Building { polys: vec![vec![vec![[52.5, lon, 30.0], [52.5, lon + 1e-4, 30.0], [52.5001, lon, 40.0]]]] };
        let mut same = Vec::new();
        assert!(keep(&mut same, at(13.38)));
        assert!(!keep(&mut same, at(13.38 + 1e-9)), "read again on the next page");
        assert!(keep(&mut same, at(13.381)), "another building");
        assert_eq!(same.len(), 2);
    }

    #[test]
    fn dates_from_milliseconds() {
        assert_eq!(ymd(0.0), "1970-01-01");
        assert_eq!(ymd(951_782_400_000.0), "2000-02-29");
        assert_eq!(ymd(1_797_532_053_000.0), "2026-12-17");
    }

    #[test]
    fn nan_becomes_null_outside_strings() {
        let b = br#"{"a":NaN,"b":[1,-Infinity],"c":"NaN \" Infinity"}"#;
        let v: serde_json::Value = serde_json::from_slice(&nan_to_null(b)).unwrap();
        assert!(v["a"].is_null() && v["b"][1].is_null());
        assert_eq!(v["c"], "NaN \" Infinity");
    }

    #[test]
    fn mesh_codes_round_trip() {
        // Shibuya Station sits in square 53393586 (PLATEAU's catalog says so).
        assert_eq!(mesh_code(35.6580, 139.7016).as_deref(), Some("53393586"));
        let (s, w, dh, dw) = mesh_box("53393586").unwrap();
        assert!((s - 35.65).abs() < 1e-9 && (w - 139.7).abs() < 1e-9, "{s} {w}");
        assert!((dh - 30.0 / 3600.0).abs() < 1e-12 && (dw - 45.0 / 3600.0).abs() < 1e-12);
        assert_eq!(mesh_code(s + dh / 2.0, w + dw / 2.0).as_deref(), Some("53393586"));
        assert!(mesh_box("5339358").is_none() && mesh_box("53398586").is_none() && mesh_box("5339358a").is_none());
        assert!(mesh_code(40.7, -74.0).is_none(), "New York has no Japanese grid square");
    }

    #[test]
    fn catalog_answers_keep_plateau_files_only() {
        let v = serde_json::json!({"cities": [
            {"cityCode": "13113", "cityName": "渋谷区", "year": 2025, "files": {"bldg": [
                {"code": "53393586", "url": "https://assets.cms.plateau.reearth.io/a/53393586_bldg_6697_op.gml"},
                {"code": "53393587", "url": "https://assets.cms.plateau.reearth.io/a/53393587_bldg_6697_op.gml"}]}},
            {"cityCode": "13110", "cityName": "目黒区", "year": 2025, "files": {"bldg": [
                {"code": "53393586", "url": "https://evil.example.com/53393586_bldg_6697_op.gml"}]}},
            {"cityCode": "13113", "cityName": "渋谷区", "year": 2023, "files": {"bldg": [
                {"code": "53393586", "url": "https://assets.cms.plateau.reearth.io/old/53393586_bldg_6697_op.gml"}]}}
        ]});
        let f = files_in(&v, "53393586");
        assert_eq!(f.len(), 1);
        assert!(f[0].url.contains("/a/53393586"), "the newest year wins: {}", f[0].url);
        assert_eq!(f[0].city.name, "渋谷区");
    }

    const BOX: &str = r#"<core:cityObjectMember>
<bldg:Building gml:id="b1">
<bldg:measuredHeight uom="m">10</bldg:measuredHeight>
<bldg:lod0RoofEdge><gml:MultiSurface><gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing>
<gml:posList>35.6501 139.7001 0 35.6501 139.7002 0 35.6502 139.7002 0 35.6501 139.7001 0</gml:posList>
</gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod0RoofEdge>
<bldg:lod1Solid><gml:Solid><gml:exterior><gml:CompositeSurface>
<gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>35.6501 139.7001 20 35.6502 139.7001 20 35.6502 139.7002 20 35.6501 139.7002 20 35.6501 139.7001 20</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember>
<gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>35.6501 139.7001 20 35.6501 139.7002 20 35.6501 139.7002 30 35.6501 139.7001 30 35.6501 139.7001 20</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember>
<gml:surfaceMember><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>35.6501 139.7001 30 35.6501 139.7002 30 35.6502 139.7002 30 35.6502 139.7001 30 35.6501 139.7001 30</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember>
</gml:CompositeSurface></gml:exterior></gml:Solid></bldg:lod1Solid>
</bldg:Building>
</core:cityObjectMember>"#;

    #[test]
    fn lod1_blocks_lose_their_floor_and_face_out() {
        let b = parse(BOX);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].polys.len(), 3, "the roof edge outline is not part of the block");
        let s = shape(&b[0], 35.65, 139.70).unwrap();
        assert!((s.base - 20.0).abs() < 1e-9);
        // Floor dropped: one wall (2 triangles) and the roof (2 triangles).
        assert_eq!(s.tris.len(), 4, "{:?}", s.tris);
        for t in &s.tris {
            let (p, q, r) = (s.pts[t[0] as usize], s.pts[t[1] as usize], s.pts[t[2] as usize]);
            let u = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let v = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
            let nz = u[0] * v[1] - u[1] * v[0];
            let ny = u[2] * v[0] - u[0] * v[2];
            if p[2] == q[2] && q[2] == r[2] {
                assert!(nz > 0.0, "the roof faces up");
                assert!((p[2] - 10.0).abs() < 1e-4);
            } else {
                assert!(ny < 0.0, "the south wall faces south");
            }
        }
    }

    #[test]
    fn lod2_surfaces_win_and_ground_faces_go() {
        let t = r#"<bldg:Building gml:id="b2">
<bldg:lod1Solid><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>1 2 3 1 2 4 1 3 4</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></bldg:lod1Solid>
<bldg:boundedBy><bldg:GroundSurface><bldg:lod2MultiSurface><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>9 9 9 9 9 9 9 9 9</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></bldg:lod2MultiSurface></bldg:GroundSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:RoofSurface><bldg:lod2MultiSurface><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>35.6501 139.7001 30 35.6501 139.7002 30 35.6502 139.7002 30 35.6501 139.7001 30</gml:posList></gml:LinearRing></gml:exterior>
<gml:interior><gml:LinearRing><gml:posList>1 1 1 2 2 2 3 3 3</gml:posList></gml:LinearRing></gml:interior></gml:Polygon></bldg:lod2MultiSurface></bldg:RoofSurface></bldg:boundedBy>
</bldg:Building>"#;
        let b = parse(t);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].polys.len(), 1);
        assert_eq!(b[0].polys[0].len(), 2, "the hole is kept");
        assert_eq!(b[0].polys[0][0][0], [35.6501, 139.7001, 30.0]);
    }

    #[test]
    fn holes_and_concave_rings_triangulate() {
        // An L shape: 6 corners, 4 triangles, area 3.
        let pts = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        let t = triangulate(&pts, (0..6).collect(), vec![]);
        assert_eq!(t.len(), 4);
        let area: f64 = t.iter().map(|t| area2(&[pts[t[0]], pts[t[1]], pts[t[2]]]) / 2.0).sum();
        assert!((area - 3.0).abs() < 1e-9, "{area}");
        // A square with a square hole: area 16 - 4.
        let pts = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [1.0, 1.0], [1.0, 3.0], [3.0, 3.0], [3.0, 1.0]];
        let t = triangulate(&pts, vec![0, 1, 2, 3], vec![vec![4, 5, 6, 7]]);
        let area: f64 = t.iter().map(|t| area2(&[pts[t[0]], pts[t[1]], pts[t[2]]]) / 2.0).sum();
        assert!((area - 12.0).abs() < 1e-9, "{area} from {t:?}");
        assert!(t.iter().all(|t| area2(&[pts[t[0]], pts[t[1]], pts[t[2]]]) > 0.0), "every triangle faces the same way");
    }

    #[test]
    fn encoded_squares_cover_their_buildings() {
        let mut big = String::new();
        // A 30 m block near the square's middle.
        let (s, w, dh, dw) = mesh_box("53393586").unwrap();
        let (la, lo) = (s + dh / 2.0, w + dw / 2.0);
        let (a, b) = (la + 0.00027, lo + 0.00033);
        big.push_str(&format!(
            r#"<bldg:Building gml:id="x"><bldg:lod1Solid><gml:Polygon><gml:exterior><gml:LinearRing><gml:posList>{la} {lo} 40 {la} {b} 40 {a} {b} 40 {a} {lo} 40</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></bldg:lod1Solid></bldg:Building>"#
        ));
        let blds = parse(&big);
        let out = encode("53393586", &blds, &[CityInfo { code: "13113".into(), name: "渋谷区".into(), year: 2025 }]).unwrap();
        assert_eq!(&out[..4], b"GCM1");
        let jl = u32::from_le_bytes(out[52..56].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&out[56..56 + jl]).unwrap();
        assert_eq!(json["cities"][0]["name"], "渋谷区");
        let g = u16::from_le_bytes(out[56 + jl..58 + jl].try_into().unwrap()) as usize;
        let bits = &out[58 + jl..58 + jl + (g * g).div_ceil(8)];
        let set: usize = bits.iter().map(|b| b.count_ones() as usize).sum();
        // About 30 m x 30 m of a ~1130 m x 925 m square on a 256 grid: some dozens of cells.
        assert!(set > 20 && set < 200, "{set} cells covered");
        let k = (g / 2) * g + g / 2 + 2;
        assert!(bits[k / 8] & (1 << (k % 8)) != 0, "the cell just north-east of the middle is covered");
        assert!(encode("53393586", &[], &[]).is_none());
        // The same building in two cities' files is kept once.
        let twice = parse(&format!("{big}{big}"));
        assert_eq!(twice.len(), 2);
        let out2 = encode("53393586", &twice, &[]).unwrap();
        let jl2 = u32::from_le_bytes(out2[52..56].try_into().unwrap()) as usize;
        let at = 58 + jl2 + (g * g).div_ceil(8);
        assert_eq!(u32::from_le_bytes(out2[at..at + 4].try_into().unwrap()), 1);
        // One twice as wide and half as deep around the same middle is another building.
        let around = |dy: f64, dx: f64| Building {
            polys: vec![vec![vec![[la - dy, lo - dx, 40.0], [la - dy, lo + dx, 40.0], [la + dy, lo + dx, 40.0], [la + dy, lo - dx, 40.0]]]],
        };
        let out3 = encode("53393586", &[around(1e-4, 1e-4), around(5e-5, 2e-4), around(1e-4, 1e-4)], &[]).unwrap();
        assert_eq!(u32::from_le_bytes(out3[at..at + 4].try_into().unwrap()), 2);
    }

    #[test]
    fn corners_are_shared_and_flat_triangles_go() {
        let pts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [0.0, 0.0, 0.0004], [1.0, 0.0, 0.0]];
        let (p, t) = weld(&pts, &[[0, 1, 2], [3, 4, 5], [0, 1, 4]]);
        assert_eq!(p.len(), 3);
        assert_eq!(t, vec![[0, 1, 2], [2, 0, 1]]);
    }
}
