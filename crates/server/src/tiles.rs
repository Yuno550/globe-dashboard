//! Map tiles for the close-up 3D view, fetched only when the page asks for
//! them (the way any map app does) and kept on disk so a place you've looked
//! at opens instantly next time.
//!
//! - Ground heights: AWS Terrain Tiles (Terrarium PNG), US bucket with the EU copy as backup.
//! - Streets, water, parks and buildings: OpenFreeMap vector tiles (OpenMapTiles layers).
//! - Colour underneath: NASA GIBS Blue Marble (Web Mercator, up to zoom 8).
//! - Aerial photos in the US (zoom 11 to 16): USGS The National Map "USGS
//!   Imagery Only" (NAIP orthoimagery; access and use constraints: none).
//!   The page asks for these only inside US boxes; `US_IMAGERY=false` turns them off.
//!
//! OpenFreeMap has no official backup address, so the backup is this disk
//! cache: every tile that ever loaded is kept (up to a limit, oldest first)
//! and served as-is when a source is down. The area around home is saved at
//! start-up, so the home view always works offline. When a source fails, it
//! is left alone for two minutes so the page doesn't wait on timeouts.

use crate::config::Config;
use crate::http::Fetcher;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

pub const TERRAIN_URLS: &[&str] = &[
    "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png",
    "https://elevation-tiles-prod-eu.s3.eu-central-1.amazonaws.com/terrarium/{z}/{x}/{y}.png",
];
pub const TERRAIN_MAX_Z: u32 = 15;
/// OpenFreeMap's TileJSON; it names the current dated tile folder.
pub const VT_TILEJSON: &str = "https://tiles.openfreemap.org/planet";
pub const VT_MAX_Z: u32 = 14;
pub const GROUND_URL: &str =
    "https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/BlueMarble_NextGeneration/default/GoogleMapsCompatible_Level8/{z}/{y}/{x}.jpeg";
pub const GROUND_MAX_Z: u32 = 8;
/// USGS The National Map orthoimagery, an ArcGIS tile cache: tile/{level}/{row}/{column}.
pub const AERIAL_URL: &str = "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}";
pub const AERIAL_MAX_Z: u32 = 16;
/// The credit USGS asks for, from the service's own copyright text.
pub const AERIAL_CREDIT: &str = "USDA, USGS The National Map: Orthoimagery";
/// Most tiles kept on disk for each kind; the oldest go first.
const KEEP: usize = 6000;

/// Holds a tile's place in the busy set and frees it however the fetch ends.
struct Claim<'a> {
    set: &'a Mutex<HashSet<(u8, u32, u32, u32)>>,
    key: (u8, u32, u32, u32),
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if let Ok(mut b) = self.set.lock() {
            b.remove(&self.key);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Terrain,
    Vector,
    Ground,
    Aerial,
}

/// Every kind, in the order of the per-kind gates.
pub const KINDS: [Kind; 4] = [Kind::Terrain, Kind::Vector, Kind::Ground, Kind::Aerial];

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "terrain" => Some(Kind::Terrain),
            "vt" => Some(Kind::Vector),
            "ground" => Some(Kind::Ground),
            "aerial" => Some(Kind::Aerial),
            _ => None,
        }
    }
    fn dir(self) -> &'static str {
        match self {
            Kind::Terrain => "terrain",
            Kind::Vector => "vt",
            Kind::Ground => "ground",
            Kind::Aerial => "aerial",
        }
    }
    pub fn max_z(self) -> u32 {
        match self {
            Kind::Terrain => TERRAIN_MAX_Z,
            Kind::Vector => VT_MAX_Z,
            Kind::Ground => GROUND_MAX_Z,
            Kind::Aerial => AERIAL_MAX_Z,
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Kind::Terrain => "image/png",
            Kind::Vector => "application/x-protobuf",
            Kind::Ground | Kind::Aerial => "image/jpeg",
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Kind::Terrain => "png",
            Kind::Vector => "pbf",
            Kind::Ground | Kind::Aerial => "jpg",
        }
    }
}

/// Reads "z/x/y" (with or without an ending) and checks it's a real tile.
pub fn parse_zxy(kind: Kind, z: &str, x: &str, y: &str) -> Option<(u32, u32, u32)> {
    let z: u32 = z.parse().ok()?;
    let x: u32 = x.parse().ok()?;
    let y: u32 = y.split('.').next()?.parse().ok()?;
    if z > kind.max_z() {
        return None;
    }
    let n = 1u32 << z;
    (x < n && y < n).then_some((z, x, y))
}

pub fn fill(t: &str, z: u32, x: u32, y: u32) -> String {
    t.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string())
}

pub struct Tiles {
    fx: Fetcher,
    dir: PathBuf,
    /// One gate per kind, so slow terrain never holds up the street map.
    gates: [Semaphore; 4],
    /// Tiles being fetched right now, so two asks for one tile fetch it once.
    busy: Mutex<HashSet<(u8, u32, u32, u32)>>,
    /// Middles of areas already fetched ahead, newest last.
    warmed: Mutex<Vec<(u8, u32, u32, u32)>>,
    vt_template: Mutex<Option<String>>,
    pub on: bool,
    /// USGS aerial photos in the US (US_IMAGERY, on by default).
    pub aerial: bool,
    ahead: bool,
    /// Per kind: when the source was last set to rest, why, and failures in a row since.
    down: Mutex<[(f64, String, u32); 4]>,
}

const RESTING_MS: f64 = 60_000.0;
/// Fetches at once for each kind of tile.
const GATE: usize = 10;
/// From this zoom, a first look at a new spot also fetches the 5x5 block around it.
const WARM_FROM_Z: u32 = 11;
/// Areas remembered so the same block isn't fetched ahead twice.
const WARM_MEMORY: usize = 64;

/// Whether a tile asked for at (z, x, y) starts a new area, given the middles of
/// areas already fetched ahead: true unless it's within two tiles of one.
pub fn new_area(warmed: &[(u8, u32, u32, u32)], k: u8, z: u32, x: u32, y: u32) -> bool {
    !warmed.iter().any(|&(wk, wz, wx, wy)| wk == k && wz == z && wx.abs_diff(x) <= 2 && wy.abs_diff(y) <= 2)
}

/// The 5x5 block around a tile, nearest first, without the tile itself.
pub fn around(z: u32, x: u32, y: u32) -> Vec<(u32, u32)> {
    let n = 1i64 << z;
    let mut out: Vec<(i64, i64)> = (-2..=2i64).flat_map(|dy| (-2..=2i64).map(move |dx| (dx, dy))).filter(|d| *d != (0, 0)).collect();
    out.sort_by_key(|(dx, dy)| dx * dx + dy * dy);
    out.into_iter()
        .filter_map(|(dx, dy)| {
            let ty = y as i64 + dy;
            (0..n).contains(&ty).then(|| ((x as i64 + dx).rem_euclid(n) as u32, ty as u32))
        })
        .collect()
}
/// Failures in a row before a source is left alone for a while. One slow or
/// missing tile used to stop every tile of that kind for two minutes.
const FAILS_TO_REST: u32 = 3;

/// A missing tile (a 4xx answer other than 429) says nothing about the source being down.
pub fn means_down(e: &str) -> bool {
    !(e.contains(" answered 4") && !e.contains(" answered 429"))
}

/// Web Mercator tile holding a point.
pub fn tile_of(lat: f64, lon: f64, z: u32) -> (u32, u32) {
    let n = (1u64 << z) as f64;
    let r = lat.clamp(-85.05, 85.05).to_radians();
    let x = ((lon + 180.0) / 360.0 * n).floor().clamp(0.0, n - 1.0);
    let y = ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n).floor().clamp(0.0, n - 1.0);
    (x as u32, y as u32)
}

/// The tiles saved ahead for the home view: a 3x3 block at the closest zoom,
/// and the tiles holding home at the zooms above it.
pub fn home_tiles(kind: Kind, lat: f64, lon: f64) -> Vec<(u32, u32, u32)> {
    let top = kind.max_z().min(14);
    let mut out = vec![];
    for z in top.saturating_sub(3)..=top {
        let (x, y) = tile_of(lat, lon, z);
        let r: i64 = if z == top { 1 } else { 0 };
        let n = 1i64 << z;
        for dx in -r..=r {
            for dy in -r..=r {
                let (tx, ty) = ((x as i64 + dx).rem_euclid(n), y as i64 + dy);
                if (0..n).contains(&ty) {
                    out.push((z, tx as u32, ty as u32));
                }
            }
        }
    }
    out
}

/// Pulls the {z}/{x}/{y} address out of OpenFreeMap's TileJSON, https only.
pub fn template_from_tilejson(v: &serde_json::Value) -> Option<String> {
    let t = v.get("tiles")?.as_array()?.first()?.as_str()?;
    (t.starts_with("https://") && t.contains("{z}") && t.contains("{x}") && t.contains("{y}")).then(|| t.to_string())
}

pub fn is_png(b: &[u8]) -> bool {
    b.starts_with(&[0x89, b'P', b'N', b'G'])
}
pub fn is_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8])
}

impl Tiles {
    pub fn new(cfg: &Config, fx: Fetcher) -> Tiles {
        Tiles {
            fx,
            dir: cfg.data_dir.join("tiles"),
            gates: [Semaphore::new(GATE), Semaphore::new(GATE), Semaphore::new(GATE), Semaphore::new(GATE / 2)],
            busy: Mutex::new(HashSet::new()),
            warmed: Mutex::new(Vec::new()),
            vt_template: Mutex::new(None),
            // A recording played back (PLAY_FROM) still gets the real map under it.
            on: cfg.city3d,
            aerial: cfg.us_imagery,
            ahead: cfg.fetch_ahead,
            down: Mutex::new(Default::default()),
        }
    }

    fn path(&self, kind: Kind, z: u32, x: u32, y: u32) -> PathBuf {
        self.dir.join(kind.dir()).join(z.to_string()).join(x.to_string()).join(format!("{y}.{}", kind.ext()))
    }

    async fn vt_template(&self) -> Result<String, String> {
        if let Some(t) = self.vt_template.lock().ok().and_then(|g| g.clone()) {
            return Ok(t);
        }
        let v = self.fx.json(VT_TILEJSON).await?;
        let t = template_from_tilejson(&v).ok_or("OpenFreeMap's tile list had no usable address")?;
        if let Ok(mut g) = self.vt_template.lock() {
            *g = Some(t.clone());
        }
        Ok(t)
    }

    /// The tile's bytes: from disk if we have it, otherwise fetched and kept.
    pub async fn get(&self, kind: Kind, z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
        let p = self.path(kind, z, x, y);
        if let Ok(b) = tokio::fs::read(&p).await {
            return Ok(b);
        }
        if !self.on {
            return Err("3D city tiles are off".into());
        }
        if kind == Kind::Aerial && !self.aerial {
            return Err("US aerial photos are off (US_IMAGERY=false)".into());
        }
        let i = kind as usize;
        if let Some(why) = self.down.lock().ok().and_then(|d| (crate::util::now_ms() - d[i].0 < RESTING_MS).then(|| d[i].1.clone())) {
            return Err(format!("source resting after a failure, saved tiles only: {why}"));
        }
        let key = (kind as u8, z, x, y);
        // Claim the tile in one step, so a visible request and the fetch-ahead never
        // both fetch it. Whoever finds it claimed waits for that copy on disk.
        let mut tries = 0;
        while !self.busy.lock().map(|mut b| b.insert(key)).unwrap_or(true) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if let Ok(b) = tokio::fs::read(&p).await {
                return Ok(b);
            }
            tries += 1;
            if tries >= 120 {
                return Err("still waiting for this tile; try again".into());
            }
        }
        let _claim = Claim { set: &self.busy, key };
        let body = {
            let _permit = self.gates[i].acquire().await.map_err(|_| "busy")?;
            self.fetch(kind, z, x, y).await
        };
        if let Ok(mut d) = self.down.lock() {
            match &body {
                Err(e) if means_down(e) => {
                    d[i].2 += 1;
                    if d[i].2 >= FAILS_TO_REST {
                        d[i] = (crate::util::now_ms(), e.chars().take(160).collect(), 0);
                    }
                }
                _ => d[i].2 = 0,
            }
        }
        let body = body?;
        if let Some(d) = p.parent() {
            let _ = tokio::fs::create_dir_all(d).await;
        }
        let tmp = p.with_extension("part");
        if tokio::fs::write(&tmp, &body).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, &p).await;
        }
        Ok(body)
    }

    /// A first look at a new spot close up: fetch the block around it now, on
    /// the server, instead of waiting for the page to ask for each tile in turn
    /// (a browser asks this program for only a few tiles at a time).
    pub fn warm(self: &Arc<Self>, kind: Kind, z: u32, x: u32, y: u32) {
        if !self.on || !self.ahead || kind == Kind::Ground || kind == Kind::Aerial || z < WARM_FROM_Z {
            return;
        }
        let k = kind as u8;
        {
            let Ok(mut w) = self.warmed.lock() else { return };
            if !new_area(&w, k, z, x, y) {
                return;
            }
            w.push((k, z, x, y));
            if w.len() > WARM_MEMORY {
                w.remove(0);
            }
        }
        let me = self.clone();
        tokio::spawn(async move {
            for (tx, ty) in around(z, x, y) {
                if me.path(kind, z, tx, ty).is_file() {
                    continue;
                }
                let me = me.clone();
                tokio::spawn(async move {
                    let _ = me.get(kind, z, tx, ty).await;
                });
            }
        });
    }

    pub fn has(&self, kind: Kind, z: u32, x: u32, y: u32) -> bool {
        self.path(kind, z, x, y).is_file()
    }

    /// Saves the area around home ahead of time, and marks saved tiles as
    /// fresh so the cache limit never drops them.
    pub async fn keep_home(&self, lat: f64, lon: f64) {
        if !self.on {
            return;
        }
        for kind in [Kind::Vector, Kind::Terrain, Kind::Ground] {
            for (z, x, y) in home_tiles(kind, lat, lon) {
                let p = self.path(kind, z, x, y);
                if let Ok(f) = std::fs::File::options().write(true).open(&p) {
                    let _ = f.set_modified(std::time::SystemTime::now());
                } else if self.get(kind, z, x, y).await.is_err() {
                    break;
                }
                // Gentle on the free tile servers.
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    }

    /// For Feed Health.
    pub fn status(&self) -> globe_core::model::SourceStatus {
        let now = crate::util::now_ms();
        let down = self.down.lock().map(|d| d.clone()).unwrap_or_default();
        let resting: Vec<String> = KINDS.iter().filter(|k| now - down[**k as usize].0 < RESTING_MS).map(|k| k.dir().to_string()).collect();
        let mut saved = Vec::new();
        collect(&self.dir, &mut saved, 0);
        let (status, note) = if !self.on {
            ("off".to_string(), "Switched off (CITY_3D=false).".to_string())
        } else if resting.is_empty() {
            ("ok".into(), format!("{} tiles saved on this computer; they are used whenever a source is down.", saved.len()))
        } else {
            ("stale".into(), format!("Down right now: {}. Showing the {} tiles saved on this computer.", resting.join(", "), saved.len()))
        };
        globe_core::model::SourceStatus {
            label: "3D city tiles (OpenFreeMap, AWS terrain, NASA, USGS aerial photos)".into(),
            status,
            updated_at: now,
            note,
            group: "Map".into(),
            license: "ODbL 1.0 (OpenStreetMap)".into(),
            license_url: "https://www.openstreetmap.org/copyright".into(),
            url: VT_TILEJSON.into(),
            backup: "Tiles saved on this computer".into(),
            ..Default::default()
        }
    }

    async fn fetch(&self, kind: Kind, z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
        Ok(match kind {
            Kind::Terrain => {
                let mut last = String::new();
                let mut got = None;
                for t in TERRAIN_URLS {
                    match self.fx.bytes(&fill(t, z, x, y), "image/png", 2 << 20).await {
                        Ok(b) if is_png(&b) => {
                            got = Some(b);
                            break;
                        }
                        Ok(_) => last = "terrain tile wasn't a picture".into(),
                        Err(e) => last = e,
                    }
                }
                got.ok_or(last)?
            }
            Kind::Vector => {
                let t = self.vt_template().await?;
                let b = self.fx.bytes(&fill(&t, z, x, y), "application/x-protobuf", 8 << 20).await;
                if b.is_err() {
                    // The dated folder may have moved on; look it up again next time.
                    if let Ok(mut g) = self.vt_template.lock() {
                        *g = None;
                    }
                }
                let b = b?;
                if crate::http::looks_like_html(&b) {
                    return Err("OpenFreeMap sent a web page instead of a tile".into());
                }
                b
            }
            Kind::Ground => {
                let b = self.fx.bytes(&fill(GROUND_URL, z, x, y), "image/jpeg", 2 << 20).await?;
                if !is_jpeg(&b) {
                    return Err("NASA GIBS sent something that isn't a picture".into());
                }
                b
            }
            Kind::Aerial => {
                // The cache is "mixed": JPEG inside, PNG at the edges of the imagery.
                let b = self.fx.bytes(&fill(AERIAL_URL, z, x, y), "image/jpeg,image/png", 2 << 20).await?;
                if !is_jpeg(&b) && !is_png(&b) {
                    return Err("USGS sent something that isn't a picture".into());
                }
                b
            }
        })
    }

    /// Keeps the disk cache from growing without end.
    pub fn prune(&self) {
        for kind in KINDS {
            let mut files = Vec::new();
            collect(&self.dir.join(kind.dir()), &mut files, 0);
            if files.len() <= KEEP {
                continue;
            }
            files.sort_by_key(|(t, _)| *t);
            let extra = files.len() - KEEP;
            for (_, p) in files.into_iter().take(extra) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

fn collect(dir: &std::path::Path, out: &mut Vec<(std::time::SystemTime, PathBuf)>, depth: u32) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out, depth + 1);
        } else if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
            out.push((m, p));
        }
    }
}

pub async fn prune_loop(t: std::sync::Arc<Tiles>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(600)).await;
        let t2 = t.clone();
        let _ = tokio::task::spawn_blocking(move || t2.prune()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_ahead_once_per_area() {
        let a = around(14, 4824, 6160);
        assert_eq!(a.len(), 24);
        assert!(a[..8].iter().all(|(x, y)| x.abs_diff(4824) <= 1 && y.abs_diff(6160) <= 1), "nearest first");
        assert_eq!(around(2, 0, 0).len(), 14, "rows off the map are skipped, columns wrap");
        let w = vec![(1u8, 14, 4824, 6160)];
        assert!(!new_area(&w, 1, 14, 4826, 6158), "inside the block already fetched");
        assert!(new_area(&w, 1, 14, 4827, 6160), "a step further is a new area");
        assert!(new_area(&w, 0, 14, 4824, 6160), "terrain is its own list");
        assert!(new_area(&w, 1, 13, 2412, 3080), "another zoom is its own list");
    }

    #[test]
    fn tile_addresses_are_checked() {
        assert_eq!(parse_zxy(Kind::Terrain, "3", "7", "7.png"), Some((3, 7, 7)));
        assert_eq!(parse_zxy(Kind::Terrain, "3", "8", "0"), None);
        assert_eq!(parse_zxy(Kind::Ground, "9", "0", "0"), None);
        assert_eq!(parse_zxy(Kind::Vector, "14", "4823", "6160.pbf"), Some((14, 4823, 6160)));
        assert_eq!(parse_zxy(Kind::Vector, "x", "0", "0"), None);
        assert_eq!(parse_zxy(Kind::Vector, "2", "..", "0"), None);
        assert_eq!(fill(TERRAIN_URLS[0], 1, 2, 3), "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/1/2/3.png");
        // ArcGIS caches put the row (y) before the column (x).
        assert_eq!(
            fill(AERIAL_URL, 15, 9649, 12321),
            "https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/15/12321/9649"
        );
        assert_eq!(parse_zxy(Kind::Aerial, "16", "1", "2.jpg"), Some((16, 1, 2)));
        assert_eq!(parse_zxy(Kind::Aerial, "17", "1", "2"), None);
        assert_eq!(Kind::parse("aerial"), Some(Kind::Aerial));
        assert!(KINDS.iter().enumerate().all(|(i, k)| *k as usize == i));
        assert!(fill(GROUND_URL, 4, 5, 6).ends_with("/4/6/5.jpeg"));
    }

    #[test]
    fn only_real_outages_rest_a_source() {
        assert!(!means_down("tiles.openfreemap.org answered 404"));
        assert!(means_down("tiles.openfreemap.org answered 429"));
        assert!(means_down("s3.amazonaws.com answered 503"));
        assert!(means_down("operation timed out"));
    }

    #[test]
    fn tilejson_gives_an_https_template() {
        let v = serde_json::json!({"tiles": ["https://tiles.openfreemap.org/planet/20251217_001001_pt/{z}/{x}/{y}.pbf"]});
        assert!(template_from_tilejson(&v).unwrap().ends_with("{z}/{x}/{y}.pbf"));
        assert!(template_from_tilejson(&serde_json::json!({"tiles": ["http://x/{z}/{x}/{y}"]})).is_none());
        assert!(template_from_tilejson(&serde_json::json!({})).is_none());
    }

    #[test]
    fn home_tiles_cover_home_and_stay_in_range() {
        let t = home_tiles(Kind::Vector, 40.7128, -74.006);
        assert_eq!(t.len(), 9 + 3);
        assert!(t.contains(&(14, 4824, 6159)) || t.contains(&(14, 4824, 6160)));
        // Near the date line and the poles nothing goes out of range.
        for (z, x, y) in home_tiles(Kind::Terrain, 85.0, 179.99).into_iter().chain(home_tiles(Kind::Ground, -85.0, -180.0)) {
            assert!(x < (1 << z) && y < (1 << z), "{z}/{x}/{y}");
        }
        assert!(home_tiles(Kind::Ground, 0.0, 0.0).iter().all(|(z, _, _)| *z <= 8));
    }
}
