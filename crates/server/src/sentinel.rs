//! A recent Sentinel-2 satellite photo of the area on screen, fetched only when the
//! person presses SAT PHOTO. No key and no account.
//!
//! Earth Search (Element 84) is asked for the newest scenes there with little cloud:
//! "Earth Search is a free-to-use SpatioTemporal Asset Catalog (STAC) API"
//! (https://github.com/Element84/earth-search). The pictures themselves are on the AWS
//! open data bucket `sentinel-cogs`, "No AWS account required"
//! (https://registry.opendata.aws/sentinel-2-l2a-cogs/). The data is Copernicus Sentinel
//! data: free to reproduce, share and adapt, with the notice in `globe_core::satshot::credit`.
//!
//! A scene's true-colour file is over 200 MB, so only the pieces under the area are read: the
//! file's own table (its first bytes), then the few tiles needed at the size that fits. They
//! are turned from the scene's UTM grid into the map's Web Mercator here. One press at a time;
//! the same area asked again within the hour comes from memory. Nothing is written to disk.
//!
//! With a day, the newest clear photo up to that day is looked for instead, at most a year
//! back: one search and one picture a press, the same as without one.

use crate::http::Fetcher;
use crate::util;
use globe_core::satshot::{day_number, from_mercator, mercator, SatShot, HALF_KM};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::Mutex;

const SEARCH: &str = "https://earth-search.aws.element84.com/v1/search";
const UA: &str = "northern-lights/0.3 (personal dashboard)";
/// The only place a picture may come from, whatever the catalogue's answer says.
const FILES: &str = "https://sentinel-cogs.s3.us-west-2.amazonaws.com/";
/// The most cloud in a scene, percent.
const CLOUD_MAX: u32 = 30;
/// Scenes to pick from: the newest ones there.
const LIMIT: usize = 8;
/// Pixels on a side of the picture made here.
const SIZE: usize = 1024;
/// The file's table is in its first 4 KB (seen December 24, 2026); some room is left.
const TABLE: usize = 32 * 1024;
const TILE_MAX: usize = 8 * 1024 * 1024;
const TILES_MAX: usize = 25;
/// The most one press downloads of a picture. The largest seen would be 21 MB.
const PRESS_MAX: usize = 40 * 1024 * 1024;
const AT_ONCE: usize = 4;
const KEEP: usize = 6;
const KEEP_MS: f64 = 3_600_000.0;
const DAY_MS: f64 = 86_400_000.0;
/// How far back from a chosen day a clear photo may lie.
const BACK_DAYS: i64 = 365;
/// The most of the area a scene may miss to be listed as another day.
const WHOLE: f64 = 0.98;

/// What went wrong: the HTTP status for the page, and plain words.
pub type Failure = (u16, String);

fn bad(why: &str) -> Failure {
    (502, format!("No satellite photo right now: {why}."))
}

// ---- The catalogue ----

/// A scene picked for an area.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub id: String,
    pub t: f64,
    pub cloud: f64,
    pub url: String,
    /// The UTM zone as an EPSG code (326xx north, 327xx south).
    pub epsg: u32,
    /// Easting and northing of the picture's top left corner, and metres for one pixel.
    pub origin: (f64, f64),
    pub m_px: f64,
}

/// "2026-12-24", in UTC.
fn day_text(ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// The days searched, as the catalogue wants them: up to the end of the chosen day.
fn span(day: i64) -> String {
    let date = |d: i64| day_text(d as f64 * DAY_MS);
    format!("&datetime={}T00:00:00Z/{}T23:59:59Z", date(day - BACK_DAYS), date(day))
}

pub fn search_url(b: [f64; 4], day: Option<i64>) -> String {
    let when = day.map(span).unwrap_or_default();
    format!(
        "{SEARCH}?collections=sentinel-2-l2a&bbox={:.5},{:.5},{:.5},{:.5}&limit={LIMIT}&sortby=-properties.datetime&query=%7B%22eo%3Acloud_cover%22%3A%7B%22lt%22%3A{CLOUD_MAX}%7D%7D{when}",
        b[0], b[1], b[2], b[3]
    )
}

fn inside(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut hit = false;
    for (i, &(ax, ay)) in ring.iter().enumerate() {
        let (bx, by) = ring[(i + 1) % ring.len()];
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            hit = !hit;
        }
    }
    hit
}

/// How much of the area lies inside the scene's own outline, 0 to 1.
fn overlap(item: &Value, b: [f64; 4]) -> f64 {
    let g = &item["geometry"];
    let polys: Vec<&Value> = match g["type"].as_str() {
        Some("Polygon") => vec![&g["coordinates"][0]],
        Some("MultiPolygon") => util::arr(g, "coordinates").iter().map(|p| &p[0]).collect(),
        _ => vec![],
    };
    let rings: Vec<Vec<(f64, f64)>> = polys
        .into_iter()
        .filter_map(|r| Some(r.as_array()?.iter().filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?))).collect()))
        .collect();
    let mut hits = 0;
    for i in 0..100 {
        let (x, y) = (((i % 10) as f64 + 0.5) / 10.0, ((i / 10) as f64 + 0.5) / 10.0);
        let (lon, lat) = (b[0] + (b[2] - b[0]) * x, b[1] + (b[3] - b[1]) * y);
        hits += rings.iter().any(|r| inside(r, lon, lat)) as u32;
    }
    hits as f64 / 100.0
}

fn scene(item: &Value) -> Option<Scene> {
    let (p, a) = (&item["properties"], &item["assets"]["visual"]);
    let url = a["href"].as_str().filter(|u| u.starts_with(FILES) && u.ends_with(".tif"))?;
    let epsg = p["proj:epsg"].as_u64().or_else(|| p["proj:code"].as_str()?.strip_prefix("EPSG:")?.parse().ok())? as u32;
    let m: Vec<f64> = a["proj:transform"].as_array()?.iter().filter_map(Value::as_f64).collect();
    // North-up with square pixels, in a UTM zone: the only layout Sentinel-2 comes in.
    if m.len() < 6 || m[0] <= 0.0 || m[0] != -m[4] || m[1] != 0.0 || m[3] != 0.0 || !matches!(epsg, 32601..=32660 | 32701..=32760) {
        return None;
    }
    // Sentinel-2 pixels are 10 m or more, and UTM places lie within these.
    if !(1.0..=1000.0).contains(&m[0]) || m[2].abs() > 2e7 || m[5].abs() > 2e7 {
        return None;
    }
    Some(Scene {
        id: item["id"].as_str()?.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect(),
        t: util::parse_time(p["datetime"].as_str()?)?,
        cloud: p["eo:cloud_cover"].as_f64()?,
        url: url.into(),
        epsg,
        origin: (m[2], m[5]),
        m_px: m[0],
    })
}

/// The newest scene that covers the whole area; when none does, the one covering most of it.
/// With it, the other days a scene in the same answer covers all of the area.
pub fn pick(v: &Value, b: [f64; 4], day: Option<i64>) -> Result<(Scene, Vec<String>), Failure> {
    let list = v["features"].as_array().ok_or_else(|| bad("the catalogue sent no list of scenes"))?;
    let mut all: Vec<(f64, Scene)> = list.iter().filter_map(|i| Some((overlap(i, b), scene(i)?))).filter(|s| s.0 > 0.0).collect();
    // The catalogue was asked for no later day; this holds even if it answers with one.
    all.retain(|s| day.is_none_or(|d| s.1.t < (d + 1) as f64 * DAY_MS));
    all.sort_by(|a, b| b.1.t.total_cmp(&a.1.t));
    let best = all.iter().map(|s| s.0).fold(0.0, f64::max);
    let Some(at) = all.iter().position(|s| s.0 >= best) else {
        let when = day.map_or("No recent".into(), |d| format!("In the year up to {} there is no", day_text(d as f64 * DAY_MS)));
        let sea = "The satellites skip most of the open sea.";
        return Err((404, format!("{when} Sentinel-2 photo with less than {CLOUD_MAX}% cloud here. {sea}")));
    };
    let sc = all[at].1.clone();
    let taken = day_text(sc.t);
    let mut days: Vec<String> = all.iter().filter(|s| s.0 >= WHOLE).map(|s| day_text(s.1.t)).filter(|d| *d != taken).collect();
    days.dedup();
    Ok((sc, days))
}

// ---- The area and its map grids ----

/// The square asked for in Web Mercator: left, top and side, from 0 to 1.
fn square(lat: f64, lon: f64, half_km: f64) -> (f64, f64, f64) {
    let half = half_km / (40_075.017 * lat.to_radians().cos());
    let (x, y) = mercator(lat, lon);
    (x - half, y - half, half * 2.0)
}

fn bounds(sq: (f64, f64, f64)) -> [f64; 4] {
    let ((n, w), (s, e)) = (from_mercator(sq.0, sq.1), from_mercator(sq.0 + sq.2, sq.1 + sq.2));
    [w, s, e, n]
}

/// Easting and northing in a UTM zone (WGS 84), by Krüger's series: good to a millimetre or so.
pub fn utm(epsg: u32, lat: f64, lon: f64) -> (f64, f64) {
    let (zone, south) = (epsg % 100, epsg >= 32_700);
    let f: f64 = 1.0 / 298.257_223_563;
    let n = f / (2.0 - f);
    let a = 6_378_137.0 / (1.0 + n) * (1.0 + n * n / 4.0 + n.powi(4) / 64.0);
    let alpha =
        [n / 2.0 - 2.0 / 3.0 * n * n + 5.0 / 16.0 * n.powi(3), 13.0 / 48.0 * n * n - 3.0 / 5.0 * n.powi(3), 61.0 / 240.0 * n.powi(3)];
    let k = 2.0 * n.sqrt() / (1.0 + n);
    let sin = lat.to_radians().sin();
    let dl = (lon - (zone as f64 * 6.0 - 183.0)).to_radians();
    let t = (sin.atanh() - k * (k * sin).atanh()).sinh();
    let (xi, eta) = (t.atan2(dl.cos()), (dl.sin() / (1.0 + t * t).sqrt()).atanh());
    let (mut e, mut north) = (eta, xi);
    for (j, al) in alpha.iter().enumerate() {
        let q = 2.0 * (j + 1) as f64;
        e += al * (q * xi).cos() * (q * eta).sinh();
        north += al * (q * xi).sin() * (q * eta).cosh();
    }
    (500_000.0 + 0.9996 * a * e, 0.9996 * a * north + if south { 10_000_000.0 } else { 0.0 })
}

// ---- The picture file ----

/// One size of the picture inside the file, cut into tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub w: usize,
    pub h: usize,
    pub tw: usize,
    pub th: usize,
    /// Where each tile starts and how long it is, row by row. Length 0: nothing there.
    pub tiles: Vec<(u64, usize)>,
    predictor: u64,
}

/// The sizes a cloud-optimized GeoTIFF holds, largest first, from its first bytes.
/// Only what these files are: little-endian, 8-bit RGB, deflate, tiled.
pub fn levels(b: &[u8]) -> Option<Vec<Level>> {
    let u16at = |at: usize| Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as u64);
    let u32at = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as u64);
    if b.get(..4)? != b"II*\0" {
        return None;
    }
    let mut out = Vec::new();
    let mut at = u32at(4)? as usize;
    while at != 0 && out.len() < 10 {
        let count = u16at(at)? as usize;
        // These files have 19 entries at most; thousands would only cost time.
        if count > 200 {
            return None;
        }
        let mut tags: HashMap<u64, Vec<u64>> = HashMap::new();
        for i in 0..count {
            let e = at + 2 + 12 * i;
            let (tag, kind, n) = (u16at(e)?, u16at(e + 2)?, u32at(e + 4)? as usize);
            // Only the tags read below, which are all 16 or 32 bit numbers.
            let size = match kind {
                3 => 2,
                4 => 4,
                _ => continue,
            };
            if !matches!(tag, 256..=259 | 277 | 284 | 317 | 322..=325) || n > 20_000 {
                continue;
            }
            let from = if n * size <= 4 { e + 8 } else { u32at(e + 8)? as usize };
            tags.insert(tag, (0..n).map(|k| if size == 2 { u16at(from + 2 * k) } else { u32at(from + 4 * k) }).collect::<Option<_>>()?);
        }
        let one = |t: u64| tags.get(&t).and_then(|v| v.first()).copied();
        let (w, h, tw, th) = (one(256)? as usize, one(257)? as usize, one(322)? as usize, one(323)? as usize);
        let plain = tags.get(&258)?.iter().all(|x| *x == 8) && one(259)? == 8 && one(277)? == 3 && one(284).unwrap_or(1) == 1;
        let predictor = one(317).unwrap_or(1);
        if !plain || !matches!(predictor, 1 | 2) || w == 0 || h == 0 || !(16..=2048).contains(&tw) || !(16..=2048).contains(&th) {
            return None;
        }
        let (starts, sizes) = (tags.get(&324)?, tags.get(&325)?);
        if starts.len() != w.div_ceil(tw) * h.div_ceil(th) || sizes.len() != starts.len() {
            return None;
        }
        out.push(Level { w, h, tw, th, tiles: starts.iter().zip(sizes).map(|(s, n)| (*s, *n as usize)).collect(), predictor });
        at = u32at(at + 2 + 12 * count)? as usize;
    }
    (!out.is_empty()).then_some(out)
}

/// One tile's pixels, 3 bytes each.
fn unpack(l: &Level, raw: &[u8]) -> Option<Vec<u8>> {
    let mut px = vec![0u8; l.tw * l.th * 3];
    flate2::read::ZlibDecoder::new(raw).read_exact(&mut px).ok()?;
    if l.predictor == 2 {
        for row in px.chunks_exact_mut(l.tw * 3) {
            for i in 3..row.len() {
                row[i] = row[i].wrapping_add(row[i - 3]);
            }
        }
    }
    Some(px)
}

/// The smallest size that is still about as sharp as `want` metres a pixel, and its own metres a pixel.
fn level_for(all: &[Level], m_px: f64, want: f64) -> (usize, f64) {
    let res = |l: &Level| m_px * all[0].w as f64 / l.w as f64;
    let i = (0..all.len()).rev().find(|i| res(&all[*i]) <= want * 1.25).unwrap_or(0);
    (i, res(&all[i]))
}

/// The picture being made: which pixel of the file each of its pixels shows.
struct Grid {
    sq: (f64, f64, f64),
    epsg: u32,
    origin: (f64, f64),
    res: f64,
}

impl Grid {
    /// Column and row in the file (pixel centres at .5) for a point of the square, 0 to 1.
    fn at(&self, fx: f64, fy: f64) -> (f64, f64) {
        let (lat, lon) = from_mercator(self.sq.0 + self.sq.2 * fx, self.sq.1 + self.sq.2 * fy);
        let (e, n) = utm(self.epsg, lat, lon);
        ((e - self.origin.0) / self.res, (self.origin.1 - n) / self.res)
    }

    /// The tiles under the square. The edge of the square is what reaches furthest.
    fn tiles(&self, l: &Level) -> Vec<usize> {
        let mut r = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for i in 0..=32 {
            let k = i as f64 / 32.0;
            for (fx, fy) in [(k, 0.0), (k, 1.0), (0.0, k), (1.0, k)] {
                let (x, y) = self.at(fx, fy);
                r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
            }
        }
        // One pixel more on each side: colours are mixed from neighbouring pixels.
        let span = |lo: f64, hi: f64, side: usize, tile: usize| {
            let (lo, hi) = ((lo - 1.0).max(0.0), (hi + 1.0).min(side as f64 - 1.0));
            if hi < lo {
                0..0
            } else {
                lo as usize / tile..hi as usize / tile + 1
            }
        };
        let (cols, rows) = (span(r[0], r[2], l.w, l.tw), span(r[1], r[3], l.h, l.th));
        let across = l.w.div_ceil(l.tw);
        rows.flat_map(|y| cols.clone().map(move |x| y * across + x)).collect()
    }

    /// The finished picture as RGBA, see-through where the scene has nothing, and how much it covers.
    fn draw(&self, l: &Level, tiles: &HashMap<usize, Vec<u8>>, size: usize) -> (Vec<u8>, f64) {
        let across = l.w.div_ceil(l.tw);
        let get = |x: i64, y: i64| -> Option<[f64; 3]> {
            if x < 0 || y < 0 || x >= l.w as i64 || y >= l.h as i64 {
                return None;
            }
            let (x, y) = (x as usize, y as usize);
            let t = tiles.get(&(y / l.th * across + x / l.tw))?;
            let i = (y % l.th * l.tw + x % l.tw) * 3;
            // Black on all three is how the file marks "no data".
            (t[i] > 0 || t[i + 1] > 0 || t[i + 2] > 0).then(|| [t[i] as f64, t[i + 1] as f64, t[i + 2] as f64])
        };
        let mut out = vec![0u8; size * size * 4];
        let mut full = 0usize;
        for (i, px) in out.chunks_exact_mut(4).enumerate() {
            let (x, y) = self.at(((i % size) as f64 + 0.5) / size as f64, ((i / size) as f64 + 0.5) / size as f64);
            let (x0, y0) = ((x - 0.5).floor(), (y - 0.5).floor());
            let (tx, ty) = (x - 0.5 - x0, y - 0.5 - y0);
            let (mut sum, mut weight) = ([0.0; 3], 0.0);
            for (dx, dy, w) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
                if let Some(c) = get(x0 as i64 + dx, y0 as i64 + dy) {
                    weight += w;
                    sum.iter_mut().zip(c).for_each(|(s, v)| *s += v * w);
                }
            }
            if weight >= 0.5 {
                px.iter_mut().zip(sum).for_each(|(p, s)| *p = (s / weight).round() as u8);
                px[3] = 255;
                full += 1;
            }
        }
        (out, full as f64 / (size * size) as f64)
    }
}

/// A plain RGBA PNG.
pub fn png(px: &[u8], size: usize) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut line = vec![0u8; size * 4 + 1];
    for row in px.chunks_exact(size * 4) {
        // Filter 1: each pixel as the step from the one before it.
        line[0] = 1;
        for i in 0..row.len() {
            line[i + 1] = row[i].wrapping_sub(if i >= 4 { row[i - 4] } else { 0 });
        }
        // Writing into memory doesn't fail.
        let _ = z.write_all(&line);
    }
    let mut head = Vec::new();
    head.extend_from_slice(&(size as u32).to_be_bytes());
    head.extend_from_slice(&(size as u32).to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, body) in [(b"IHDR", head), (b"IDAT", z.finish().unwrap_or_default()), (b"IEND", Vec::new())] {
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(&body);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }
    out
}

// ---- One press ----

/// Place to about 100 m, half width in km, and the day chosen (0: the newest there is).
type Key = [i64; 4];

struct Made {
    key: Key,
    at: f64,
    shot: SatShot,
    png: Vec<u8>,
}

pub struct Sentinel {
    pub on: bool,
    /// Held through a press, so there is never a second one beside it. Holds the time until
    /// which the catalogue asked to be left alone.
    gate: tokio::sync::Mutex<f64>,
    made: Mutex<VecDeque<Made>>,
}

/// How much the tiles needed weigh together.
fn press_bytes(l: &Level, need: &[usize]) -> usize {
    need.iter().map(|t| l.tiles[*t].1).sum()
}

/// Part of a file, by its first byte and length.
async fn part(fx: &Fetcher, url: &str, from: u64, len: usize) -> Result<Vec<u8>, String> {
    let range = format!("bytes={from}-{}", from + len as u64 - 1);
    // A server that ignored the range would send the whole file: too large, so refused.
    fx.bytes_with_header(url, "image/tiff", len.max(TABLE), "Range", &range).await
}

impl Sentinel {
    pub fn new(on: bool) -> Self {
        Self { on, gate: Default::default(), made: Default::default() }
    }

    fn kept(&self, key: Key, now: f64) -> Option<SatShot> {
        self.made.lock().ok()?.iter().find(|m| m.key == key && now - m.at < KEEP_MS).map(|m| m.shot.clone())
    }

    /// The picture's bytes, while it is kept.
    pub fn picture(&self, pic: &str) -> Option<Vec<u8>> {
        self.made.lock().ok()?.iter().find(|m| m.shot.pic == pic).map(|m| m.png.clone())
    }

    /// The newest clear photo of a square, up to a day ("2026-06-30") if one was chosen. Asked
    /// for by the person at the page.
    pub async fn get(&self, fx: &Fetcher, lat: f64, lon: f64, half_km: f64, day: Option<&str>) -> Result<SatShot, Failure> {
        if !self.on {
            return Err((404, "Satellite photos are off here (SENTINEL=false in .env, or this is a recording).".into()));
        }
        if !util::valid_lat_lon(lat, lon) || !half_km.is_finite() {
            return Err((400, "That isn't a place on Earth.".into()));
        }
        let day = match day.filter(|d| !d.is_empty()) {
            Some(d) => Some(day_number(d).ok_or((400, "Pick a day from June 27, 2015 on, when the pictures start.".to_string()))?),
            None => None,
        };
        let half_km = half_km.clamp(HALF_KM.0, HALF_KM.1).round();
        let sq = square(lat, lon, half_km);
        if lat.abs() > 83.0 || sq.0 < 0.0 || sq.0 + sq.2 > 1.0 {
            return Err((404, "No satellite photos this close to a pole or across the date line.".into()));
        }
        let key: Key = [(lat * 1000.0).round() as i64, (lon * 1000.0).round() as i64, half_km as i64, day.unwrap_or(0)];
        let Ok(mut hold) = self.gate.try_lock() else {
            return Err((429, "Still working on the last satellite photo.".into()));
        };
        let now = util::now_ms();
        if let Some(s) = self.kept(key, now) {
            return Ok(s);
        }
        if now < *hold {
            return Err((429, "The satellite catalogue asked this app to wait a little. Try again in a few minutes.".into()));
        }
        let b = bounds(sq);
        let list = match fx.json_or_wait(&search_url(b, day), UA).await {
            Ok(v) => v,
            Err((why, wait_s)) => {
                if let Some(w) = wait_s {
                    *hold = util::now_ms() + w as f64 * 1000.0;
                }
                return Err(bad(&why));
            }
        };
        let (sc, days) = pick(&list, b, day)?;
        let table = part(fx, &sc.url, 0, TABLE).await.map_err(|e| bad(&e))?;
        let all = levels(&table).ok_or_else(|| bad("the picture file isn't laid out the way this app can read"))?;
        let want = half_km * 2000.0 / SIZE as f64;
        let (i, res) = level_for(&all, sc.m_px, want);
        let level = all[i].clone();
        let grid = Grid { sq, epsg: sc.epsg, origin: sc.origin, res };
        // An empty tile has no bytes to ask for.
        let need: Vec<usize> = grid.tiles(&level).into_iter().filter(|t| level.tiles[*t].1 > 0).collect();
        if need.len() > TILES_MAX || need.iter().any(|t| level.tiles[*t].1 > TILE_MAX) || press_bytes(&level, &need) > PRESS_MAX {
            return Err(bad("the picture is larger than expected"));
        }
        let mut raw: HashMap<usize, Vec<u8>> = HashMap::new();
        for some in need.chunks(AT_ONCE) {
            let mut jobs = tokio::task::JoinSet::new();
            for &t in some {
                let (fx, url, (from, len)) = (fx.clone(), sc.url.clone(), level.tiles[t]);
                jobs.spawn(async move { (t, part(&fx, &url, from, len).await) });
            }
            while let Some(done) = jobs.join_next().await {
                let (t, got) = done.map_err(|_| bad("a piece of the picture was lost"))?;
                raw.insert(t, got.map_err(|e| bad(&e))?);
            }
        }
        let (png, covered) = tokio::task::spawn_blocking(move || {
            let tiles: Option<HashMap<usize, Vec<u8>>> = raw.iter().map(|(t, r)| Some((*t, unpack(&level, r)?))).collect();
            let (px, covered) = grid.draw(&level, &tiles?, SIZE);
            Some((png(&px, SIZE), covered))
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| bad("a piece of the picture was broken"))?;
        if covered == 0.0 {
            return Err((404, "The newest clear Sentinel-2 scene here has no picture of this very spot.".into()));
        }
        let shot = SatShot {
            pic: format!("{}-{}", sc.id, now as i64),
            scene: sc.id,
            t: sc.t,
            cloud: sc.cloud,
            bounds: b,
            m_px: res.max(want),
            covered,
            days,
        };
        if let Ok(mut m) = self.made.lock() {
            m.retain(|x| x.key != key && now - x.at < KEEP_MS);
            if m.len() >= KEEP {
                m.pop_front();
            }
            m.push_back(Made { key, at: now, shot: shot.clone(), png });
        }
        Ok(shot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One scene as Earth Search sent it for Lisbon on December 24, 2026 (tools/ci/probe-sentinel.sh),
    /// with the assets this app doesn't read left out.
    fn sample() -> Value {
        serde_json::from_str(include_str!("testdata/sentinel-search.json")).unwrap()
    }

    const LISBON: [f64; 4] = [-9.20, 38.67, -9.08, 38.77];

    #[test]
    fn reads_a_real_scene() {
        let (s, days) = pick(&sample(), LISBON, None).unwrap();
        assert!(days.is_empty(), "one scene, so no other day");
        assert_eq!(s.id, "S2C_29SMC_20261224_0_L2A");
        assert_eq!((s.epsg, s.origin, s.m_px, s.cloud), (32629, (399_960.0, 4_300_020.0), 10.0, 1.552502));
        assert_eq!(s.t, 1_798_111_848_441.0);
        assert!(s.url.ends_with("/S2C_29SMC_20261224_0_L2A/TCI.tif"));
        assert_eq!(pick(&sample(), [2.2, 48.8, 2.4, 48.9], None).unwrap_err().0, 404, "Paris is not in it");
        assert_eq!(pick(&serde_json::json!({"features": []}), LISBON, None).unwrap_err().0, 404);
        assert_eq!(pick(&serde_json::json!({"message": "x"}), LISBON, None).unwrap_err().0, 502);
    }

    #[test]
    fn the_newest_scene_that_covers_the_area_wins() {
        let mut v = sample();
        let mut old = v["features"][0].clone();
        old["id"] = "OLD".into();
        old["properties"]["datetime"] = "2026-12-14T11:30:46.953Z".into();
        v["features"].as_array_mut().unwrap().insert(0, old);
        assert_eq!(pick(&v, LISBON, None).unwrap().0.id, "S2C_29SMC_20261224_0_L2A");
        assert_eq!(pick(&v, LISBON, None).unwrap().1, vec!["2026-12-14"], "the other clear day is offered");
        // A chosen day: nothing later, whatever the catalogue sends.
        let day = |d: &str| day_number(d);
        assert_eq!(pick(&v, LISBON, day("2026-12-23")).unwrap().0.id, "OLD");
        assert_eq!(pick(&v, LISBON, day("2026-12-24")).unwrap().0.id, "S2C_29SMC_20261224_0_L2A");
        assert!(pick(&v, LISBON, day("2026-12-13")).unwrap_err().1.starts_with("In the year up to 2026-12-13 there is no Sentinel-2"));
        // The newer one only touches the area: the older whole one is better.
        v["features"][1]["geometry"]["coordinates"] =
            serde_json::json!([[[-9.2, 38.6], [-9.15, 38.6], [-9.15, 38.8], [-9.2, 38.8], [-9.2, 38.6]]]);
        assert_eq!(pick(&v, LISBON, None).unwrap().0.id, "OLD");
        // A picture from anywhere else is never fetched.
        v["features"][0]["assets"]["visual"]["href"] = "https://example.org/TCI.tif".into();
        v["features"][1]["assets"]["visual"]["href"] = "https://sentinel-cogs.s3.us-west-2.amazonaws.com.example.org/TCI.tif".into();
        assert_eq!(pick(&v, LISBON, None).unwrap_err().0, 404);
    }

    #[test]
    fn utm_agrees_with_the_scene_itself() {
        // The catalogue gives the scene's north-east corner in degrees: 10980 pixels of 10 m from its
        // origin, less one metre each way.
        let (e, n) = utm(32629, 38.84893533228092, -8.887537500009614);
        assert!((e - 509_759.0).abs() < 0.01 && (n - 4_300_019.0).abs() < 0.01, "{e} {n}");
        // The middle of a zone on the equator, north and south.
        assert_eq!(utm(32631, 0.0, 3.0), (500_000.0, 0.0));
        assert_eq!(utm(32731, 0.0, 3.0), (500_000.0, 10_000_000.0));
        assert!(utm(32756, -33.86, 151.21).1 < 10_000_000.0);
    }

    #[test]
    fn asks_for_the_area() {
        let sq = square(38.72, -9.14, 5.0);
        let b = bounds(sq);
        assert!((globe_core::geo::distance_km(38.72, b[0], 38.72, b[2]) - 10.0).abs() < 0.05, "{b:?}");
        assert!((globe_core::geo::distance_km(b[1], -9.14, b[3], -9.14) - 10.0).abs() < 0.05, "{b:?}");
        let u = search_url(LISBON, None);
        assert!(u.starts_with(
            "https://earth-search.aws.element84.com/v1/search?collections=sentinel-2-l2a&bbox=-9.20000,38.67000,-9.08000,38.77000&"
        ));
        assert!(u.contains("sortby=-properties.datetime") && u.ends_with("query=%7B%22eo%3Acloud_cover%22%3A%7B%22lt%22%3A30%7D%7D"));
    }

    #[test]
    fn a_chosen_day_bounds_the_search() {
        let u = search_url(LISBON, day_number("2026-06-30"));
        assert!(u.ends_with("%7D%7D&datetime=2025-06-30T00:00:00Z/2026-06-30T23:59:59Z"), "{u}");
        assert!(u.contains(&format!("limit={LIMIT}&")), "no more is asked for than without a day");
    }

    /// A small file laid out like the real ones: 40x40 pixels in 16x16 tiles and a half-size copy,
    /// deflate with predictor 2. Red is the column, green the row (both plus 1), blue the level.
    fn tiny() -> Vec<u8> {
        let mut data: Vec<Vec<u8>> = Vec::new();
        let mut sizes = Vec::new();
        for (level, side) in [40usize, 20].into_iter().enumerate() {
            let n = side.div_ceil(16);
            sizes.push((side, n * n));
            for t in 0..n * n {
                let mut px = vec![0u8; 16 * 16 * 3];
                for i in 0..256 {
                    let (x, y) = (t % n * 16 + i % 16, t / n * 16 + i / 16);
                    if x < side && y < side {
                        px[i * 3..i * 3 + 3].copy_from_slice(&[x as u8 + 1, y as u8 + 1, level as u8]);
                    }
                }
                for row in px.chunks_exact_mut(48) {
                    for i in (3..48).rev() {
                        row[i] = row[i].wrapping_sub(row[i - 3]);
                    }
                }
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                z.write_all(&px).unwrap();
                data.push(z.finish().unwrap());
            }
        }
        let dir = 2 + 11 * 12 + 4;
        let extra: Vec<usize> = sizes.iter().map(|s| 6 + 8 * s.1).collect();
        let mut at = 8 + sizes.len() * dir + extra.iter().sum::<usize>();
        let mut starts: Vec<u32> = Vec::new();
        for d in &data {
            starts.push(at as u32);
            at += d.len();
        }
        let mut b = b"II*\0\x08\0\0\0".to_vec();
        let (mut more, mut first, mut from) = (Vec::new(), 0, 8 + sizes.len() * dir);
        for (i, (side, n)) in sizes.iter().enumerate() {
            b.extend_from_slice(&11u16.to_le_bytes());
            let mut tag = |t: u16, kind: u16, n: usize, v: usize| {
                b.extend_from_slice(&t.to_le_bytes());
                b.extend_from_slice(&kind.to_le_bytes());
                b.extend_from_slice(&(n as u32).to_le_bytes());
                b.extend_from_slice(&(v as u32).to_le_bytes());
            };
            tag(256, 3, 1, *side);
            tag(257, 3, 1, *side);
            tag(258, 3, 3, from);
            tag(259, 3, 1, 8);
            tag(277, 3, 1, 3);
            tag(284, 3, 1, 1);
            tag(317, 3, 1, 2);
            tag(322, 3, 1, 16);
            tag(323, 3, 1, 16);
            tag(324, 4, *n, from + 6);
            tag(325, 4, *n, from + 6 + 4 * n);
            b.extend_from_slice(&(if i == 0 { 8 + dir as u32 } else { 0 }).to_le_bytes());
            for _ in 0..3 {
                more.extend_from_slice(&8u16.to_le_bytes());
            }
            starts[first..first + n].iter().for_each(|s| more.extend_from_slice(&s.to_le_bytes()));
            data[first..first + n].iter().for_each(|d| more.extend_from_slice(&(d.len() as u32).to_le_bytes()));
            first += n;
            from += extra[i];
        }
        b.extend(more);
        data.iter().for_each(|d| b.extend_from_slice(d));
        b
    }

    #[test]
    fn reads_the_table_of_a_real_file() {
        // The first 3,622 bytes of that scene's TCI.tif, as the bucket sent them on December 24, 2026.
        // Contains Copernicus Sentinel data 2026.
        let b = include_bytes!("testdata/sentinel-tci-head.tif");
        assert!(b.len() < TABLE / 4, "with room to spare in the first request");
        let all = levels(b).unwrap();
        assert_eq!(all.iter().map(|l| (l.w, l.tw, l.tiles.len())).collect::<Vec<_>>(), SIZES);
        assert!(all.iter().all(|l| l.predictor == 2 && l.tiles.iter().all(|t| t.0 as usize >= b.len() && t.1 <= TILE_MAX)));
        // However wide the area, a press asks for few enough tiles, all of them in the file.
        let sc = pick(&sample(), LISBON, None).unwrap().0;
        for half in [5.0, 6.0, 8.0, 10.0, 13.0, 16.0, 20.0, 26.0, 33.0, 40.0] {
            let (i, res) = level_for(&all, sc.m_px, half * 2000.0 / SIZE as f64);
            let need = Grid { sq: square(38.4, -9.5, half), epsg: sc.epsg, origin: sc.origin, res }.tiles(&all[i]);
            assert!((1..=TILES_MAX).contains(&need.len()), "{half} km: {}", need.len());
            assert!(need.iter().all(|t| *t < all[i].tiles.len()));
        }
        // Nor does it download more than CREDITS says, wherever in the scene it is.
        for (half, at) in (5..=40).flat_map(|h| (0..100).map(move |k| (h as f64, k))) {
            let (lat, lon) = (38.0 + 0.08 * (at / 10) as f64, -9.9 + 0.09 * (at % 10) as f64);
            let (i, res) = level_for(&all, sc.m_px, half * 2000.0 / SIZE as f64);
            let need = Grid { sq: square(lat, lon, half), epsg: sc.epsg, origin: sc.origin, res }.tiles(&all[i]);
            assert!(need.len() <= TILES_MAX && press_bytes(&all[i], &need) < 25_000_000, "{half} km at {lat} {lon}");
        }
    }

    const SIZES: [(usize, usize, usize); 5] = [(10_980, 1024, 121), (5490, 512, 121), (2745, 512, 36), (1373, 512, 9), (687, 512, 4)];

    #[test]
    fn cuts_the_right_ground_out_of_a_file() {
        let b = tiny();
        let all = levels(&b).unwrap();
        assert_eq!((all.len(), all[0].w, all[0].tiles.len(), all[1].w, all[1].tiles.len()), (2, 40, 9, 20, 4));
        // 250 m pixels: 10 km across, its top left corner 5 km north-west of the middle of zone 29.
        let (e, n) = utm(32629, 38.72, -9.0);
        let sq = square(38.72, -9.0, 2.0);
        assert_eq!(level_for(&all, 250.0, 260.0), (0, 250.0));
        assert_eq!(level_for(&all, 250.0, 450.0), (1, 500.0));
        assert_eq!(level_for(&all, 250.0, 100.0), (0, 250.0), "never sharper than the file");
        for (i, res) in [(0, 250.0), (1, 500.0)] {
            let l = &all[i];
            let g = Grid { sq, epsg: 32629, origin: (e - 5000.0, n + 5000.0), res };
            let need = g.tiles(l);
            assert_eq!(need.len(), [4, 1][i], "{need:?}");
            let tiles = need.iter().map(|t| (*t, unpack(l, &b[l.tiles[*t].0 as usize..][..l.tiles[*t].1]).unwrap())).collect();
            let (px, covered) = g.draw(l, &tiles, 64);
            assert_eq!(covered, 1.0);
            // The square runs from 3 km to 7 km into the file each way; red grows eastward, green southward.
            let red = |x: usize, y: usize| px[(y * 64 + x) * 4] as f64;
            let green = |x: usize, y: usize| px[(y * 64 + x) * 4 + 1] as f64;
            let (lo, hi) = (3000.0 / res + 0.5, 7000.0 / res + 0.5);
            assert!((red(0, 32) - lo).abs() < 1.1 && (red(63, 32) - hi).abs() < 1.1, "{} {}", red(0, 32), red(63, 32));
            assert!((green(32, 0) - lo).abs() < 1.1 && (green(32, 63) - hi).abs() < 1.1);
            assert_eq!(px[32 * 64 * 4 + 2], i as u8, "from the right size");
        }
        // Past the file's edge there is nothing, and it is see-through.
        let g = Grid { sq, epsg: 32629, origin: (e, n + 5000.0), res: 250.0 };
        let l = &all[0];
        let tiles = g.tiles(l).iter().map(|t| (*t, unpack(l, &b[l.tiles[*t].0 as usize..][..l.tiles[*t].1]).unwrap())).collect();
        let (px, covered) = g.draw(l, &tiles, 64);
        assert!((covered - 0.5).abs() < 0.05, "{covered}");
        assert_eq!((px[32 * 64 * 4 + 3], px[(32 * 64 + 60) * 4 + 3]), (0, 255));
    }

    #[test]
    fn refuses_other_files() {
        let b = tiny();
        assert_eq!(levels(b"<?xml version"), None);
        assert_eq!(levels(&b[..60]), None, "cut short");
        let mut jpeg = b.clone();
        // The compression tag's value in the first table (the fourth entry).
        jpeg[8 + 2 + 3 * 12 + 8] = 7;
        assert_eq!(levels(&jpeg), None);
        let l = &levels(&b).unwrap()[0];
        assert_eq!(unpack(l, b"not deflate"), None);
    }

    #[test]
    fn a_damaged_table_never_panics() {
        let good = tiny();
        let first = levels(&good).unwrap()[0].tiles[0].0 as usize;
        for at in 0..first {
            for v in [0, 1, 0x7f, 0xff] {
                let mut b = good.clone();
                b[at] = v;
                let Some(all) = levels(&b) else { continue };
                let (i, res) = level_for(&all, 250.0, 450.0);
                let (e, n) = utm(32629, 38.72, -9.0);
                let g = Grid { sq: square(38.72, -9.0, 2.0), epsg: 32629, origin: (e - 5000.0, n + 5000.0), res };
                for t in g.tiles(&all[i]).into_iter().take(2) {
                    let (from, len) = all[i].tiles[t];
                    if let Some(raw) = b.get(from as usize..(from as usize).saturating_add(len)) {
                        unpack(&all[i], raw);
                    }
                }
            }
        }
        // A table that claims more entries than any real one.
        let mut many = b"II*\0\x08\0\0\0".to_vec();
        many.extend_from_slice(&[0xff; 32 * 1024]);
        assert_eq!(levels(&many), None);
    }

    #[test]
    fn a_scene_with_impossible_numbers_is_left_out() {
        for (i, v) in [(0usize, 1e-300), (0, 1e300), (2, 1e300), (5, -1e300)] {
            let mut s = sample();
            let m = &mut s["features"][0]["assets"]["visual"]["proj:transform"];
            m[i] = v.into();
            if i == 0 {
                m[4] = (-v).into();
            }
            assert_eq!(pick(&s, LISBON, None).unwrap_err().0, 404, "{i} {v}");
        }
    }

    #[test]
    fn makes_a_png_that_reads_back() {
        let px: Vec<u8> = (0..4 * 4 * 4).map(|i| (i * 7) as u8).collect();
        let p = png(&px, 4);
        assert!(p.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x04\0\0\0\x04\x08\x06") && p.ends_with(b"IEND\xae\x42\x60\x82"));
        let at = p.windows(4).position(|w| w == b"IDAT").unwrap();
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(&p[at + 4..]).read_to_end(&mut raw).unwrap();
        for (y, row) in raw.chunks_exact_mut(17).enumerate() {
            assert_eq!(row[0], 1);
            for i in 5..17 {
                row[i] = row[i].wrapping_add(row[i - 4]);
            }
            assert_eq!(row[1..], px[y * 16..(y + 1) * 16]);
        }
    }

    // None of these reach the network: each is answered before a request would be made.
    #[tokio::test]
    async fn off_busy_waiting_and_repeated_presses_ask_nothing() {
        let fx = Fetcher::new("");
        assert_eq!(Sentinel::new(false).get(&fx, 38.72, -9.14, 5.0, None).await.unwrap_err().0, 404);
        let s = Sentinel::new(true);
        assert_eq!(s.get(&fx, f64::NAN, -9.14, 5.0, None).await.unwrap_err().0, 400);
        assert_eq!(s.get(&fx, 38.72, 179.99, 5.0, None).await.unwrap_err().0, 404);
        assert_eq!(s.get(&fx, 88.0, 10.0, 5.0, None).await.unwrap_err().0, 404);
        for day in ["2014-01-01", "yesterday", "2026-02-30"] {
            assert_eq!(s.get(&fx, 38.72, -9.14, 5.0, Some(day)).await.unwrap_err().0, 400, "{day}");
        }
        {
            let _busy = s.gate.lock().await;
            assert_eq!(s.get(&fx, 38.72, -9.14, 5.0, None).await.unwrap_err().0, 429);
        }
        *s.gate.lock().await = util::now_ms() + 60_000.0;
        assert_eq!(s.get(&fx, 38.72, -9.14, 5.0, None).await.unwrap_err().0, 429, "told to wait");
        let shot = SatShot { pic: "a-1".into(), ..Default::default() };
        s.made.lock().unwrap().push_back(Made { key: [38_720, -9_140, 5, 0], at: util::now_ms(), shot: shot.clone(), png: vec![1] });
        assert_eq!(s.get(&fx, 38.7201, -9.1401, 2.0, None).await.unwrap(), shot, "the same area comes from memory");
        assert_eq!((s.picture("a-1"), s.picture("b")), (Some(vec![1]), None));
    }
}
