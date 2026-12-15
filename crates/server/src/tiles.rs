//! Map tiles for the close-up 3D view, fetched only when the page asks for
//! them (the way any map app does) and kept on disk so a place you've looked
//! at opens instantly next time.
//!
//! - Ground heights: AWS Terrain Tiles (Terrarium PNG), US bucket with the EU copy as backup.
//! - Streets, water, parks and buildings: OpenFreeMap vector tiles (OpenMapTiles layers).
//! - Colour underneath: NASA GIBS Blue Marble (Web Mercator, up to zoom 8).

use crate::config::Config;
use crate::http::Fetcher;
use std::path::PathBuf;
use std::sync::Mutex;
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
/// Most tiles kept on disk for each kind; the oldest go first.
const KEEP: usize = 6000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Terrain,
    Vector,
    Ground,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "terrain" => Some(Kind::Terrain),
            "vt" => Some(Kind::Vector),
            "ground" => Some(Kind::Ground),
            _ => None,
        }
    }
    fn dir(self) -> &'static str {
        match self {
            Kind::Terrain => "terrain",
            Kind::Vector => "vt",
            Kind::Ground => "ground",
        }
    }
    pub fn max_z(self) -> u32 {
        match self {
            Kind::Terrain => TERRAIN_MAX_Z,
            Kind::Vector => VT_MAX_Z,
            Kind::Ground => GROUND_MAX_Z,
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Kind::Terrain => "image/png",
            Kind::Vector => "application/x-protobuf",
            Kind::Ground => "image/jpeg",
        }
    }
    fn ext(self) -> &'static str {
        match self {
            Kind::Terrain => "png",
            Kind::Vector => "pbf",
            Kind::Ground => "jpg",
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
    gate: Semaphore,
    vt_template: Mutex<Option<String>>,
    pub on: bool,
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
        Tiles { fx, dir: cfg.data_dir.join("tiles"), gate: Semaphore::new(6), vt_template: Mutex::new(None), on: cfg.city3d && !cfg.demo }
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
        let _permit = self.gate.acquire().await.map_err(|_| "busy")?;
        let body = match kind {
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
        };
        if let Some(d) = p.parent() {
            let _ = tokio::fs::create_dir_all(d).await;
        }
        let tmp = p.with_extension("part");
        if tokio::fs::write(&tmp, &body).await.is_ok() {
            let _ = tokio::fs::rename(&tmp, &p).await;
        }
        Ok(body)
    }

    /// Keeps the disk cache from growing without end.
    pub fn prune(&self) {
        for kind in [Kind::Terrain, Kind::Vector, Kind::Ground] {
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
    fn tile_addresses_are_checked() {
        assert_eq!(parse_zxy(Kind::Terrain, "3", "7", "7.png"), Some((3, 7, 7)));
        assert_eq!(parse_zxy(Kind::Terrain, "3", "8", "0"), None);
        assert_eq!(parse_zxy(Kind::Ground, "9", "0", "0"), None);
        assert_eq!(parse_zxy(Kind::Vector, "14", "4823", "6160.pbf"), Some((14, 4823, 6160)));
        assert_eq!(parse_zxy(Kind::Vector, "x", "0", "0"), None);
        assert_eq!(parse_zxy(Kind::Vector, "2", "..", "0"), None);
        assert_eq!(fill(TERRAIN_URLS[0], 1, 2, 3), "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/1/2/3.png");
        assert!(fill(GROUND_URL, 4, 5, 6).ends_with("/4/6/5.jpeg"));
    }

    #[test]
    fn tilejson_gives_an_https_template() {
        let v = serde_json::json!({"tiles": ["https://tiles.openfreemap.org/planet/20251217_001001_pt/{z}/{x}/{y}.pbf"]});
        assert!(template_from_tilejson(&v).unwrap().ends_with("{z}/{x}/{y}.pbf"));
        assert!(template_from_tilejson(&serde_json::json!({"tiles": ["http://x/{z}/{x}/{y}"]})).is_none());
        assert!(template_from_tilejson(&serde_json::json!({})).is_none());
    }
}
