//! Builds the 3D shapes for one map tile: the ground (with hills from the
//! terrain heights) and the buildings (walls and roofs) from the vector tile.
//! Plain maths, so it is tested without a browser.

use crate::cam3::{ecef, tile_metres, tile_point, Frame};
use crate::mvt::{self, Layer};

/// Ground grid points per side (one more than the cells).
pub const GRID: usize = 33;
/// Floats per ground vertex: position 3, picture spot 2, normal 3.
pub const GROUND_STRIDE: usize = 8;
/// Floats per building vertex: position 3, normal 3, along-wall metres, height metres (roofs -1).
pub const BUILDING_STRIDE: usize = 8;

/// Terrarium PNG pixels (RGBA) to heights in metres: (R * 256 + G + B / 256) - 32768.
pub fn decode_terrarium(rgba: &[u8]) -> Vec<f32> {
    rgba.chunks_exact(4).map(|p| (p[0] as f32 * 256.0 + p[1] as f32 + p[2] as f32 / 256.0) - 32768.0).collect()
}

/// Height at a spot inside the tile (fx, fy from 0 to 1), from a square height grid.
pub fn height_at(h: &[f32], fx: f64, fy: f64) -> f64 {
    let n = (h.len() as f64).sqrt() as usize;
    if n < 2 {
        return 0.0;
    }
    let x = (fx.clamp(0.0, 1.0) * (n - 1) as f64).round() as usize;
    let y = (fy.clamp(0.0, 1.0) * (n - 1) as f64).round() as usize;
    let v = h[y * n + x] as f64;
    // Sea and bad pixels read as sea level, so coasts don't dip into holes.
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

/// The frame a tile's shapes are built in: its centre at sea level.
pub fn tile_frame(z: u32, x: u32, y: u32) -> Frame {
    let (lat, lon) = tile_point(z, x, y, 0.5, 0.5);
    Frame::at(lat, lon)
}

fn local(f: &Frame, z: u32, x: u32, y: u32, fx: f64, fy: f64, h: f64) -> [f64; 3] {
    let (lat, lon) = tile_point(z, x, y, fx, fy);
    f.local(ecef(lat, lon, h))
}

/// The ground for one tile: vertices and triangle indices, with a skirt round the
/// edge that hangs down so no gaps show between tiles of different detail.
pub fn ground(z: u32, x: u32, y: u32, heights: Option<&[f32]>) -> (Frame, Vec<f32>, Vec<u32>) {
    let f = tile_frame(z, x, y);
    let n = GRID;
    let mut pts = vec![[0.0f64; 3]; n * n];
    for j in 0..n {
        for i in 0..n {
            let (fx, fy) = (i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64);
            let h = heights.map(|hs| height_at(hs, fx, fy)).unwrap_or(0.0);
            pts[j * n + i] = local(&f, z, x, y, fx, fy, h);
        }
    }
    let mut v = Vec::with_capacity((n * n + 4 * n) * GROUND_STRIDE);
    let push = |v: &mut Vec<f32>, p: [f64; 3], u: f64, w: f64, nr: [f64; 3]| {
        v.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, u as f32, w as f32, nr[0] as f32, nr[1] as f32, nr[2] as f32]);
    };
    let normal = |i: usize, j: usize| {
        let a = pts[j * n + i.saturating_sub(1)];
        let b = pts[j * n + (i + 1).min(n - 1)];
        let c = pts[j.saturating_sub(1) * n + i];
        let d = pts[(j + 1).min(n - 1) * n + i];
        // East minus west, crossed with north minus south (rows run southward).
        let ex = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ny = [c[0] - d[0], c[1] - d[1], c[2] - d[2]];
        crate::cam3::norm(crate::cam3::cross(ex, ny))
    };
    for j in 0..n {
        for i in 0..n {
            push(&mut v, pts[j * n + i], i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64, normal(i, j));
        }
    }
    let mut idx = Vec::with_capacity((n - 1) * (n - 1) * 6 + 4 * (n - 1) * 6);
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (j * n + i) as u32;
            let (b, c, d) = (a + 1, a + n as u32, a + n as u32 + 1);
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    // Skirts: each edge copied downward by a share of the tile's size.
    let drop = (tile_metres(z, 0.0) * 0.03).clamp(20.0, 30_000.0);
    let edges: [Vec<usize>; 4] = [
        (0..n).collect(),
        (0..n).map(|i| (n - 1) * n + i).collect(),
        (0..n).map(|j| j * n).collect(),
        (0..n).map(|j| j * n + n - 1).collect(),
    ];
    for e in edges.iter() {
        let start = (v.len() / GROUND_STRIDE) as u32;
        for &k in e {
            let p = pts[k];
            let up = crate::cam3::norm([p[0], p[1], p[2] + crate::cam3::EARTH_M]);
            let q = [p[0] - up[0] * drop, p[1] - up[1] * drop, p[2] - up[2] * drop];
            let (u, w) = ((k % n) as f64 / (n - 1) as f64, (k / n) as f64 / (n - 1) as f64);
            push(&mut v, q, u, w, [0.0, 0.0, 1.0]);
        }
        for s in 0..n - 1 {
            let (a, b) = (e[s] as u32, e[s + 1] as u32);
            let (c, d) = (start + s as u32, start + s as u32 + 1);
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (f, v, idx)
}

/// Wall and roof triangles for the buildings in a tile's "building" layer.
/// Heights come from OpenMapTiles' render_height and render_min_height.
#[cfg(test)]
pub fn buildings(layers: &[Layer], z: u32, x: u32, y: u32, f: &Frame, heights: Option<&[f32]>) -> Vec<f32> {
    buildings_with_spans(layers, z, x, y, f, heights).0
}

/// Where one map building sits (its middle) and which floats of the vertex list are its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub lat: f64,
    pub lon: f64,
    pub start: usize,
    pub end: usize,
}

/// The building vertices and, for each building, its place in them, so buildings
/// that an open city model replaces can be taken out later.
pub fn buildings_with_spans(layers: &[Layer], z: u32, x: u32, y: u32, f: &Frame, heights: Option<&[f32]>) -> (Vec<f32>, Vec<Span>) {
    let mut out = Vec::new();
    let mut spans = Vec::new();
    let Some(layer) = layers.iter().find(|l| l.name == "building") else { return (out, spans) };
    let ext = layer.extent.max(1.0);
    for ft in &layer.features {
        if ft.kind != 3 || ft.props.get("hide_3d") == Some(&mvt::Val::B(true)) {
            continue;
        }
        let top_h = ft.get_num("render_height").unwrap_or(8.0).clamp(2.0, 900.0);
        let min_h = ft.get_num("render_min_height").unwrap_or(0.0).clamp(0.0, top_h - 1.0);
        for poly in mvt::polygons(&ft.parts) {
            let outer = &poly[0];
            // The middle of the corners, not counting a closing corner that repeats the first.
            let ring = match (outer.first(), outer.last()) {
                (Some(a), Some(b)) if outer.len() > 1 && a == b => &outer[..outer.len() - 1],
                _ => &outer[..],
            };
            let (mut cx, mut cy) = (0.0, 0.0);
            for p in ring {
                cx += p.0;
                cy += p.1;
            }
            let k = ring.len().max(1) as f64;
            let ground = heights.map(|h| height_at(h, cx / k / ext, cy / k / ext)).unwrap_or(0.0);
            let start = out.len();
            let (mlat, mlon) = tile_point(z, x, y, cx / k / ext, cy / k / ext);
            let (b, t) = (ground + min_h, ground + top_h);
            let to = |p: &(f64, f64), h: f64| local(f, z, x, y, p.0 / ext, p.1 / ext, h);
            for (ri, ring) in poly.iter().enumerate() {
                // In tile space (y down) an outer ring has a positive area; its walls face outward.
                let outward_sign = if ri == 0 { 1.0 } else { -1.0 } * mvt::area2(ring).signum();
                let mut along = 0.0;
                for w in ring.windows(2) {
                    let (p, q) = (&w[0], &w[1]);
                    let (pb, pt, qb, qt) = (to(p, b), to(p, t), to(q, b), to(q, t));
                    let e = crate::cam3::sub(qb, pb);
                    let len = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
                    if len < 0.05 {
                        continue;
                    }
                    let up = [0.0, 0.0, 1.0];
                    // A positive-area ring in tile space runs clockwise on the ground, so
                    // the outside is to the left of each edge (up x edge).
                    let nr = crate::cam3::scale(crate::cam3::norm(crate::cam3::cross(up, e)), outward_sign);
                    let a2 = along + len;
                    for (pp, ua, ha) in
                        [(pb, along, 0.0), (qb, a2, 0.0), (pt, along, t - b), (pt, along, t - b), (qb, a2, 0.0), (qt, a2, t - b)]
                    {
                        out.extend_from_slice(&[
                            pp[0] as f32,
                            pp[1] as f32,
                            pp[2] as f32,
                            nr[0] as f32,
                            nr[1] as f32,
                            nr[2] as f32,
                            ua as f32,
                            ha as f32,
                        ]);
                    }
                    along = a2;
                }
            }
            for tri in mvt::triangulate(outer) {
                for &i in &tri {
                    let p = to(&outer[i], t);
                    out.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32, 0.0, 0.0, 1.0, 0.0, -1.0]);
                }
            }
            if out.len() > start {
                spans.push(Span { lat: mlat, lon: mlon, start, end: out.len() });
            }
        }
    }
    (out, spans)
}

/// The vertex list without the buildings that `gone` picks.
pub fn without(v: &[f32], spans: &[Span], gone: impl Fn(&Span) -> bool) -> (Vec<f32>, Vec<Span>) {
    let mut out = Vec::with_capacity(v.len());
    let mut kept = Vec::new();
    for s in spans {
        if gone(s) || s.end > v.len() {
            continue;
        }
        let start = out.len();
        out.extend_from_slice(&v[s.start..s.end]);
        kept.push(Span { start, end: out.len(), ..*s });
    }
    (out, kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvt::{Feature, Val};

    #[test]
    fn terrarium_decodes() {
        // 0 m is (128, 0, 0); 100 m is (128, 100, 0).
        let h = decode_terrarium(&[128, 0, 0, 255, 128, 100, 0, 255, 127, 255, 0, 255, 128, 0, 128, 255]);
        assert_eq!(h[0], 0.0);
        assert_eq!(h[1], 100.0);
        assert_eq!(h[2], -1.0);
        assert_eq!(h[3], 0.5);
        assert_eq!(height_at(&h, 1.0, 0.0), 100.0);
        assert_eq!(height_at(&h, 0.0, 1.0), 0.0, "below sea level reads as sea level");
    }

    #[test]
    fn ground_mesh_has_skirts_and_faces_up() {
        let (f, v, idx) = ground(12, 1205, 1539, None);
        let n = GRID;
        assert_eq!(v.len(), (n * n + 4 * n) * GROUND_STRIDE);
        assert_eq!(idx.len(), (n - 1) * (n - 1) * 6 + 4 * (n - 1) * 6);
        assert!(idx.iter().all(|&i| (i as usize) < v.len() / GROUND_STRIDE));
        // The middle vertex sits at the frame's origin and its normal points up.
        let mid = (n / 2) * n + n / 2;
        let p = &v[mid * GROUND_STRIDE..mid * GROUND_STRIDE + 8];
        assert!(p[0].abs() < 1.0 && p[1].abs() < 1.0 && p[2].abs() < 1.0, "{p:?}");
        assert!(p[7] > 0.99, "{p:?}");
        assert!((p[3] - 0.5).abs() < 1e-6 && (p[4] - 0.5).abs() < 1e-6);
        // First triangle winds counter-clockwise seen from above.
        let at = |i: u32| [v[i as usize * 8] as f64, v[i as usize * 8 + 1] as f64];
        let (a, b, c) = (at(idx[0]), at(idx[1]), at(idx[2]));
        let cr = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(cr > 0.0, "{cr}");
        let _ = f;
    }

    #[test]
    fn a_square_building_gets_four_walls_and_a_roof() {
        let mut ft = Feature { kind: 3, ..Default::default() };
        ft.props.insert("render_height".into(), Val::N(30.0));
        ft.parts = vec![vec![(1000.0, 1000.0), (1100.0, 1000.0), (1100.0, 1100.0), (1000.0, 1100.0), (1000.0, 1000.0)]];
        let layer = Layer { name: "building".into(), extent: 4096.0, features: vec![ft] };
        let (z, x, y) = (14, 4823, 6160);
        let f = tile_frame(z, x, y);
        let v = buildings(&[layer], z, x, y, &f, None);
        assert_eq!(v.len() / BUILDING_STRIDE, 4 * 6 + 2 * 3);
        // Walls face away from the building's middle.
        let centre = local(&f, z, x, y, 1050.0 / 4096.0, 1050.0 / 4096.0, 0.0);
        for w in 0..4 {
            let o = w * 6 * BUILDING_STRIDE;
            let p = [v[o] as f64, v[o + 1] as f64];
            let nr = [v[o + 3] as f64, v[o + 4] as f64];
            let mid = [v[o] as f64 + v[o + BUILDING_STRIDE] as f64, v[o + 1] as f64 + v[o + BUILDING_STRIDE + 1] as f64];
            let out = [mid[0] / 2.0 - centre[0], mid[1] / 2.0 - centre[1]];
            assert!(out[0] * nr[0] + out[1] * nr[1] > 0.0, "wall {w} faces in: {p:?} {nr:?}");
        }
        // The roof is 30 m up.
        let r = 4 * 6 * BUILDING_STRIDE;
        assert!((v[r + 2] - 30.0).abs() < 1.0 && v[r + 7] == -1.0, "{}", v[r + 2]);
        // A building marked hidden in 3D is skipped.
        let mut hid = Feature { kind: 3, ..Default::default() };
        hid.props.insert("hide_3d".into(), Val::B(true));
        hid.parts = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 0.0)]];
        assert!(buildings(&[Layer { name: "building".into(), extent: 4096.0, features: vec![hid] }], z, x, y, &f, None).is_empty());
    }

    #[test]
    fn each_building_knows_its_place_and_can_be_taken_out() {
        let square = |x0: f64| {
            let mut ft = Feature { kind: 3, ..Default::default() };
            ft.props.insert("render_height".into(), Val::N(12.0));
            ft.parts = vec![vec![(x0, 1000.0), (x0 + 100.0, 1000.0), (x0 + 100.0, 1100.0), (x0, 1100.0), (x0, 1000.0)]];
            ft
        };
        let layer = Layer { name: "building".into(), extent: 4096.0, features: vec![square(1000.0), square(3000.0)] };
        let (z, x, y) = (14, 4823, 6160);
        let f = tile_frame(z, x, y);
        let (v, spans) = buildings_with_spans(&[layer], z, x, y, &f, None);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].start, 0);
        assert_eq!(spans[1].end, v.len());
        assert!(spans[1].lon > spans[0].lon, "the second building is further east");
        let (lat, lon) = tile_point(z, x, y, 1050.0 / 4096.0, 1050.0 / 4096.0);
        assert!((spans[0].lat - lat).abs() < 1e-9 && (spans[0].lon - lon).abs() < 1e-9);
        let east = spans[1].lon;
        let (left, kept) = without(&v, &spans, |s| s.lon >= east);
        assert_eq!(kept.len(), 1);
        assert_eq!(left.len(), spans[0].end);
        assert_eq!(&left[..], &v[..spans[0].end]);
    }
}
