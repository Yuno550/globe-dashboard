//! Real building shapes from open city models (Japan's PLATEAU, Geobasis NRW,
//! Berlin, Bavaria, Brandenburg and Mecklenburg-Vorpommern in Germany, 3DBAG in the Netherlands,
//! footprints with heights in New York City and San Francisco, the Lands Department in Hong
//! Kong, IGN's BD TOPO in France, the City of Melbourne, the City of Vienna, the City of Belo
//! Horizonte and swisstopo in Zurich), served by our own server one 1 km grid square at a time as "GCM1" meshes. Plain maths, so it is tested without a browser.

use crate::cam3::Frame;
use crate::mesh::BUILDING_STRIDE;

/// Where open models outside Japan have buildings (south, west, north, east):
/// North Rhine-Westphalia (Geobasis NRW), the Netherlands (3DBAG), Berlin,
/// Bavaria (four boxes), Brandenburg (two) and Mecklenburg-Vorpommern (two),
/// New York City (two, from NYC Open Data footprints), San Francisco (DataSF)
/// Hong Kong (Lands Department), France (IGN BD TOPO: seven boxes for the mainland,
/// Corsica and five overseas regions), Melbourne, Boston, Edmonton, Vienna,
/// Belo Horizonte and Zurich (swisstopo). The server keeps the same list (opencity.rs).
const OPEN_AREAS: [[f64; 4]; 35] = [
    [50.32, 5.86, 52.54, 9.47],
    [50.75, 3.35, 51.5, 6.23],
    [51.5, 3.35, 53.56, 7.23],
    [52.33, 13.08, 52.68, 13.77],
    [47.27, 9.53, 48.0, 13.1],
    [48.0, 9.95, 49.0, 13.84],
    [49.0, 8.97, 49.8, 13.0],
    [49.8, 8.97, 50.57, 12.3],
    [52.6, 11.26, 53.56, 14.5],
    [51.35, 12.2, 52.6, 14.77],
    [53.1, 10.58, 53.8, 11.0],
    [53.1, 11.0, 54.7, 14.43],
    [40.54, -74.03, 40.92, -73.69],
    [40.49, -74.26, 40.65, -74.03],
    [37.70, -122.52, 37.84, -122.35],
    [22.13, 113.82, 22.57, 114.45],
    [42.3, -1.8, 51.1, 2.6],
    [47.2, -5.2, 49.75, -1.8],
    [46.1, -2.6, 47.2, -1.8],
    [42.3, 2.6, 49.0, 7.75],
    [49.0, 2.6, 50.2, 8.25],
    [47.4, 7.75, 49.0, 8.25],
    [50.2, 2.6, 51.1, 4.25],
    [41.33, 8.5, 43.05, 9.6],
    [14.38, -61.25, 14.9, -60.8],
    [15.83, -61.82, 16.52, -60.98],
    [3.7, -54.6, 5.8, -51.6],
    [-21.4, 55.2, -20.85, 55.85],
    [-13.0, 45.0, -12.63, 45.32],
    [-37.86, 144.89, -37.77, 145.0],
    [42.22, -71.2, 42.4, -70.98],
    [53.39, -113.72, 53.72, -113.27],
    [48.11, 16.18, 48.33, 16.58],
    [-20.06, -44.07, -19.77, -43.85],
    [47.32, 8.448, 47.435, 8.626],
];

/// Zurich, whose squares come from map sheets of up to 260 MB (the last box of OPEN_AREAS).
const BIG_DOWNLOADS: [f64; 4] = [47.32, 8.448, 47.435, 8.626];

/// True for a square that may wait many minutes for a big download.
pub fn big_download(code: &str) -> bool {
    let a = BIG_DOWNLOADS;
    code.starts_with('E') && mesh_box(code).is_some_and(|(s, w, dh, dw)| s <= a[2] && s + dh >= a[0] && w <= a[3] && w + dw >= a[1])
}

/// Whether a square may start loading beside the ones that are: two at a time, and the big
/// downloads apart, so they never hold up another city.
pub fn may_load(loading: &std::collections::HashSet<String>, code: &str) -> bool {
    loading.iter().filter(|c| big_download(c) == big_download(code)).count() < 2
}

/// The south-west corner and size, in degrees, of a square: a JIS third mesh
/// (8 digits) in Japan, or an "E" square (E plus 10 digits, the same size) elsewhere.
pub fn mesh_box(code: &str) -> Option<(f64, f64, f64, f64)> {
    if let Some(d) = code.strip_prefix('E') {
        if d.len() != 10 || !d.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (la, lo): (u32, u32) = (d[..5].parse().ok()?, d[5..].parse().ok()?);
        if la >= 180 * 120 || lo >= 360 * 80 {
            return None;
        }
        return Some((la as f64 / 120.0 - 90.0, lo as f64 / 80.0 - 180.0, 1.0 / 120.0, 1.0 / 80.0));
    }
    if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let d = |i: usize| (code.as_bytes()[i] - b'0') as f64;
    let (p, u) = (d(0) * 10.0 + d(1), d(2) * 10.0 + d(3));
    let (q, v, r, w) = (d(4), d(5), d(6), d(7));
    if q > 7.0 || v > 7.0 {
        return None;
    }
    Some((p / 1.5 + q * 5.0 / 60.0 + r * 0.5 / 60.0, 100.0 + u + v * 7.5 / 60.0 + w * 0.75 / 60.0, 0.5 / 60.0, 0.75 / 60.0))
}

/// The grid square holding a spot; only where an open city model exists.
pub fn mesh_code(lat: f64, lon: f64) -> Option<String> {
    if OPEN_AREAS.iter().any(|a| lat >= a[0] && lat <= a[2] && lon >= a[1] && lon <= a[3]) {
        let la = ((lat + 90.0) * 120.0).floor() as u32;
        let lo = ((lon + 180.0) * 80.0).floor() as u32;
        return Some(format!("E{la:05}{lo:05}"));
    }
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

/// A spot as fractional Web Mercator tile numbers at zoom z.
pub fn tile_frac(lat: f64, lon: f64, z: u32) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let la = lat.clamp(-85.05, 85.05).to_radians();
    ((lon + 180.0) / 360.0 * n, (1.0 - (la.tan() + 1.0 / la.cos()).ln() / std::f64::consts::PI) / 2.0 * n)
}

/// The grid squares within `radius` metres of a spot, nearest first.
pub fn squares_near(lat: f64, lon: f64, radius: f64) -> Vec<String> {
    let dlat = radius / 111_195.0;
    let dlon = radius / (111_195.0 * (lat.to_radians().cos()).max(0.2));
    let mut out: Vec<(f64, String)> = Vec::new();
    let steps = 6;
    for j in -steps..=steps {
        for i in -steps..=steps {
            let (la, lo) = (lat + dlat * j as f64 / steps as f64, lon + dlon * i as f64 / steps as f64);
            let Some(c) = mesh_code(la, lo) else { continue };
            if out.iter().any(|(_, o)| *o == c) {
                continue;
            }
            let Some((s, w, dh, dw)) = mesh_box(&c) else { continue };
            // Distance from the spot to the square's nearest edge.
            let (cy, cx) = (lat.clamp(s, s + dh), lon.clamp(w, w + dw));
            let d = (((cy - lat) * 111_195.0).powi(2) + ((cx - lon) * 111_195.0 * lat.to_radians().cos()).powi(2)).sqrt();
            if d <= radius {
                out.push((d, c));
            }
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|(_, c)| c).collect()
}

pub struct Bld {
    pub centre: [f32; 2],
    pub base: f32,
    pub pts: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
}

/// One decoded square.
pub struct Square {
    pub south: f64,
    pub west: f64,
    pub dlat: f64,
    pub dlon: f64,
    pub lat0: f64,
    pub lon0: f64,
    /// Which cities the models came from ("渋谷区 2025"); the full credit is in Credits.
    #[allow(dead_code)]
    pub cities: Vec<String>,
    /// Who made the models: "PLATEAU", "NRW", "3DBAG", "BERLIN", "BAYERN", "BRANDENBURG",
    /// "MV" plus the data's year ("MV2025"), "NYC" plus the day it was fetched, "SF",
    /// "HK", or several joined by "+".
    pub source: String,
    grid: usize,
    bits: Vec<u8>,
    pub blds: Vec<Bld>,
    /// How many buildings the square holds (kept after `blds` goes to the GPU).
    pub count: usize,
}

struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl Rd<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
}

/// Reads a "GCM1" square. Anything malformed gives None.
pub fn decode(b: &[u8]) -> Option<Square> {
    let mut r = Rd { b, at: 0 };
    if r.take(4)? != b"GCM1" {
        return None;
    }
    let (south, west, dlat, dlon, lat0, lon0) = (r.f64()?, r.f64()?, r.f64()?, r.f64()?, r.f64()?, r.f64()?);
    let jl = r.u32()? as usize;
    let json: serde_json::Value = serde_json::from_slice(r.take(jl)?).ok()?;
    let cities = json
        .get("cities")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .map(|c| {
                    let name: String = c.get("name").and_then(|n| n.as_str()).unwrap_or("").chars().take(40).collect();
                    let year = c.get("year").and_then(|y| y.as_i64()).unwrap_or(0);
                    if year > 0 {
                        format!("{name} {year}")
                    } else {
                        name
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let source: String = json.get("source").and_then(|x| x.as_str()).unwrap_or("PLATEAU").chars().take(40).collect();
    let grid = r.u16()? as usize;
    let bits = r.take((grid * grid).div_ceil(8))?.to_vec();
    let n = r.u32()? as usize;
    let mut blds = Vec::with_capacity(n.min(100_000));
    for _ in 0..n {
        let (cx, cy, base) = (r.f32()?, r.f32()?, r.f32()?);
        let (np, nt) = (r.u32()? as usize, r.u32()? as usize);
        if np > 1_000_000 || nt > 2_000_000 {
            return None;
        }
        let mut pts = Vec::with_capacity(np);
        for _ in 0..np {
            pts.push([r.f32()?, r.f32()?, r.f32()?]);
        }
        let mut tris = Vec::with_capacity(nt);
        for _ in 0..nt {
            let t = [r.u32()?, r.u32()?, r.u32()?];
            if t.iter().any(|&i| i as usize >= np) {
                return None;
            }
            tris.push(t);
        }
        blds.push(Bld { centre: [cx, cy], base, pts, tris });
    }
    let count = blds.len();
    Some(Square { south, west, dlat, dlon, lat0, lon0, cities, source, grid, bits, blds, count })
}

impl Square {
    pub fn frame(&self) -> Frame {
        Frame::at(self.lat0, self.lon0)
    }

    /// True when a model building covers this spot (so the map's own building there goes).
    pub fn covers(&self, lat: f64, lon: f64) -> bool {
        if self.grid == 0 {
            return false;
        }
        let fy = (lat - self.south) / self.dlat;
        let fx = (lon - self.west) / self.dlon;
        if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
            return false;
        }
        let (gx, gy) = ((fx * self.grid as f64) as usize, (fy * self.grid as f64) as usize);
        let k = gy * self.grid + gx;
        self.bits.get(k / 8).is_some_and(|b| b & (1 << (k % 8)) != 0)
    }

    /// Spot of a frame point (metres east and north of the square's middle).
    pub fn lat_lon(&self, east: f64, north: f64) -> (f64, f64) {
        let lat = self.lat0 + north / 111_195.0;
        let lon = self.lon0 + east / (111_195.0 * self.lat0.to_radians().cos());
        (lat, lon)
    }

    /// Vertices in the building format (flat shaded): each building stands on
    /// the ground height that `ground(lat, lon, its own base height)` gives at its middle.
    pub fn vertices(&self, mut ground: impl FnMut(f64, f64, f32) -> f64) -> Vec<f32> {
        let tri_count: usize = self.blds.iter().map(|b| b.tris.len()).sum();
        let mut out = Vec::with_capacity(tri_count * 3 * BUILDING_STRIDE);
        for b in &self.blds {
            let (lat, lon) = self.lat_lon(b.centre[0] as f64, b.centre[1] as f64);
            let g = ground(lat, lon, b.base) as f32;
            let kind = roof_kind(b.centre);
            for t in &b.tris {
                let p = t.map(|i| b.pts[i as usize]);
                let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
                let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if len < 1e-6 {
                    continue;
                }
                let n = [n[0] / len, n[1] / len, n[2] / len];
                // Walls carry metres along and up, for the window pattern; roofs carry -1
                // and their pitch and colour (see `roof_code`); the map's own roofs carry 0.
                let wall = n[2].abs() < 0.6;
                let along = [-n[1], n[0]];
                let hl = (along[0] * along[0] + along[1] * along[1]).sqrt().max(1e-6);
                let roof = roof_code(n[2], kind);
                for q in p {
                    let (a, h) = if wall { ((q[0] * along[0] + q[1] * along[1]) / hl, q[2]) } else { (roof, -1.0) };
                    out.extend_from_slice(&[q[0], q[1], q[2] + g, n[0], n[1], n[2], a, h]);
                }
            }
        }
        out
    }
}

/// One of three roof colours for a building, picked from where it stands, so
/// neighbours differ but a building keeps its colour.
fn roof_kind(centre: [f32; 2]) -> u32 {
    let (x, y) = ((centre[0] as f64 / 7.0).floor() as i64, (centre[1] as f64 / 7.0).floor() as i64);
    (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)).rem_euclid(3) as u32
}

/// A model roof's code for the shader: 1 + its pitch (1 minus the up part of its
/// normal, at most 0.49) + 2 × its colour (0, 1 or 2). The shader reads pitched
/// roofs as tiles or slate and flat ones as gravel; 0 is a map roof.
pub fn roof_code(up: f32, kind: u32) -> f32 {
    1.0 + (1.0 - up.abs()).clamp(0.0, 0.49) + 2.0 * kind.min(2) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_fractions_match_the_tile_maths() {
        let (fx, fy) = tile_frac(35.6580, 139.7016, 14);
        assert_eq!(crate::cam3::tile_of(35.6580, 139.7016, 14), (fx.floor() as u32, fy.floor() as u32));
    }

    #[test]
    fn mesh_codes_match_the_catalog() {
        assert_eq!(mesh_code(35.6580, 139.7016).as_deref(), Some("53393586"));
        assert_eq!(mesh_code(34.7025, 135.4959).as_deref(), Some("52350349"));
        assert!(mesh_code(51.5, -0.12).is_none());
        // Cologne, Amsterdam, Berlin, Munich and Nuremberg get "E" squares, which hold the spot.
        // Potsdam, Cottbus, Rostock and Schwerin too.
        for (la, lo) in [
            (50.9413, 6.9583),
            (52.3731, 4.8922),
            (52.5163, 13.3777),
            (48.1374, 11.5755),
            (49.4521, 11.0767),
            (52.3906, 13.0645),
            (51.7563, 14.3329),
            (54.0887, 12.1405),
            (53.6355, 11.4012),
            (40.7484, -73.9857),
            (40.6437, -74.0736),
            (37.7952, -122.4028),
            (22.2814, 114.1592),
            (48.8566, 2.3522),
            (43.2965, 5.3698),
            (-37.8136, 144.9631),
            (42.3601, -71.0589),
            (53.5444, -113.4909),
        ] {
            let c = mesh_code(la, lo).unwrap();
            assert!(c.starts_with('E') && c.len() == 11, "{c}");
            let (s, w, dh, dw) = mesh_box(&c).unwrap();
            assert!(s <= la && la < s + dh && w <= lo && lo < w + dw, "{c}");
        }
        assert!(mesh_code(51.5074, -0.1278).is_none(), "London has no open model");
        assert!(mesh_box("E123").is_none() && mesh_box("E1234567890x").is_none());
        let near = squares_near(35.6580, 139.7016, 600.0);
        assert_eq!(near[0], "53393586", "the square under the spot comes first");
        assert!(near.len() >= 2 && near.len() <= 9, "{near:?}");
        assert!(near.contains(&"53393596".to_string()), "the square to the north is within 600 m: {near:?}");
    }

    #[test]
    fn big_downloads_leave_room_for_other_cities() {
        assert!(OPEN_AREAS.contains(&BIG_DOWNLOADS));
        let set = |c: &[&str]| c.iter().map(|c| c.to_string()).collect::<std::collections::HashSet<String>>();
        let zurich = mesh_code(47.3701, 8.5440).unwrap();
        assert!(big_download(&zurich) && !big_download("E1710115470") && !big_download("53393586") && !big_download("x"));
        let both = set(&["E1648415083", "E1648515083"]);
        assert!(may_load(&both, "E1710115470") && may_load(&both, "53393586"), "Berlin and Tokyo still load");
        assert!(!may_load(&both, "E1648415084"), "Zurich's third square waits");
        assert!(may_load(&set(&["E1710115470", "E1710115471"]), &zurich));
        assert!(!may_load(&set(&["E1710115470", "E1710115471"]), "E1710115472"));
    }

    fn fixture() -> Vec<u8> {
        let (s, w, dh, dw) = mesh_box("53393586").unwrap();
        let mut b = Vec::new();
        b.extend_from_slice(b"GCM1");
        for f in [s, w, dh, dw, s + dh / 2.0, w + dw / 2.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        let json = r#"{"cities":[{"code":"13113","name":"渋谷区","year":2025}]}"#;
        b.extend_from_slice(&(json.len() as u32).to_le_bytes());
        b.extend_from_slice(json.as_bytes());
        let g = 4u16;
        b.extend_from_slice(&g.to_le_bytes());
        // Only the south-west cell is covered.
        b.extend_from_slice(&[1, 0]);
        b.extend_from_slice(&1u32.to_le_bytes());
        for f in [0f32, 0.0, 20.0] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        // A 10 m wall facing south, from 0 to 30 m up.
        for p in [[0f32, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 30.0], [0.0, 0.0, 30.0]] {
            for f in p {
                b.extend_from_slice(&f.to_le_bytes());
            }
        }
        for t in [[0u32, 1, 2], [0, 2, 3]] {
            for i in t {
                b.extend_from_slice(&i.to_le_bytes());
            }
        }
        b
    }

    #[test]
    fn roof_codes_carry_pitch_and_colour() {
        // Undone the way the shader does: k = floor(r / 2), pitch = r - 2k, r = code - 1.
        for kind in 0..3 {
            for up in [1.0f32, 0.9, 0.7, 0.6] {
                let r = roof_code(up, kind) - 1.0;
                let k = (r * 0.5).floor();
                assert_eq!(k as u32, kind);
                assert!((r - 2.0 * k - (1.0 - up)).abs() < 1e-5, "{up} {kind}");
            }
        }
        assert!(roof_code(1.0, 0) >= 1.0, "model roofs never look like map roofs (0)");
        let kinds: std::collections::HashSet<u32> = (0..40).map(|i| roof_kind([i as f32 * 9.0, (i * 3) as f32])).collect();
        assert_eq!(kinds.len(), 3, "neighbours get different colours");
    }

    #[test]
    fn squares_decode_cover_and_stand_on_the_ground() {
        let b = fixture();
        let sq = decode(&b).unwrap();
        assert_eq!(sq.cities, vec!["渋谷区 2025".to_string()]);
        assert!(sq.covers(sq.south + 0.0001, sq.west + 0.0001));
        assert!(!sq.covers(sq.south + sq.dlat * 0.9, sq.west + sq.dlon * 0.9));
        assert!(!sq.covers(sq.south - 0.001, sq.west));
        let v = sq.vertices(|_, _, _| 12.0);
        assert_eq!(v.len(), 2 * 3 * BUILDING_STRIDE);
        // Standing on 12 m of ground; the wall faces south and counts metres up.
        assert_eq!(v[2], 12.0);
        assert!(v[4] < -0.99, "{:?}", &v[..8]);
        assert_eq!(v[7], 0.0);
        assert_eq!(v[2 * BUILDING_STRIDE + 7], 30.0);
        assert!(v.iter().all(|f| f.is_finite()));
        // Cut short or broken files give nothing.
        assert!(decode(&b[..b.len() - 3]).is_none());
        let mut bad = b.clone();
        let n = bad.len();
        bad[n - 4] = 9;
        assert!(decode(&bad).is_none(), "a triangle pointing past the points is refused");
        assert!(decode(b"GCM0").is_none());
    }
}
