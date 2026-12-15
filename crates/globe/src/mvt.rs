//! Reads Mapbox Vector Tiles (the OpenMapTiles layers that OpenFreeMap serves)
//! and cuts building roofs into triangles. Plain Rust, no outside crates.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    S(String),
    N(f64),
    B(bool),
}

impl Val {
    pub fn num(&self) -> Option<f64> {
        match self {
            Val::N(n) => Some(*n),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Val::S(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Feature {
    /// 1 point, 2 line, 3 polygon.
    pub kind: u32,
    pub props: HashMap<String, Val>,
    /// Rings or lines in tile units (0..extent, y down).
    pub parts: Vec<Vec<(f64, f64)>>,
}

impl Feature {
    pub fn get_str(&self, k: &str) -> &str {
        self.props.get(k).and_then(|v| v.str()).unwrap_or("")
    }
    pub fn get_num(&self, k: &str) -> Option<f64> {
        self.props.get(k).and_then(|v| v.num())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layer {
    pub name: String,
    pub extent: f64,
    pub features: Vec<Feature>,
}

struct Rd<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Rd<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for s in 0..10 {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            v |= ((c & 0x7f) as u64) << (7 * s);
            if c < 0x80 {
                return Some(v);
            }
        }
        None
    }
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.varint()? as usize;
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(s)
    }
    fn skip(&mut self, wire: u64) -> Option<()> {
        match wire {
            0 => {
                self.varint()?;
            }
            1 => self.i += 8,
            2 => {
                self.bytes()?;
            }
            5 => self.i += 4,
            _ => return None,
        }
        (self.i <= self.b.len()).then_some(())
    }
    fn done(&self) -> bool {
        self.i >= self.b.len()
    }
}

fn packed(b: &[u8]) -> Vec<u32> {
    let mut r = Rd { b, i: 0 };
    let mut out = Vec::new();
    while !r.done() {
        match r.varint() {
            Some(v) => out.push(v as u32),
            None => break,
        }
    }
    out
}

fn zz(v: u32) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

fn value(b: &[u8]) -> Option<Val> {
    let mut r = Rd { b, i: 0 };
    let mut out = None;
    while !r.done() {
        let key = r.varint()?;
        let (f, w) = (key >> 3, key & 7);
        match (f, w) {
            (1, 2) => out = Some(Val::S(String::from_utf8_lossy(r.bytes()?).into_owned())),
            (2, 5) => {
                let s = r.b.get(r.i..r.i + 4)?;
                r.i += 4;
                out = Some(Val::N(f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64));
            }
            (3, 1) => {
                let s = r.b.get(r.i..r.i + 8)?;
                r.i += 8;
                let mut a = [0u8; 8];
                a.copy_from_slice(s);
                out = Some(Val::N(f64::from_le_bytes(a)));
            }
            (4, 0) | (5, 0) => out = Some(Val::N(r.varint()? as i64 as f64)),
            (6, 0) => out = Some(Val::N(zz(r.varint()? as u32) as f64)),
            (7, 0) => out = Some(Val::B(r.varint()? != 0)),
            _ => r.skip(w)?,
        }
    }
    out
}

fn geometry(cmds: &[u32]) -> Vec<Vec<(f64, f64)>> {
    let mut parts: Vec<Vec<(f64, f64)>> = Vec::new();
    let (mut x, mut y) = (0i64, 0i64);
    let mut i = 0;
    while i < cmds.len() {
        let c = cmds[i];
        i += 1;
        let (id, n) = (c & 7, (c >> 3) as usize);
        match id {
            1 | 2 => {
                for _ in 0..n {
                    let (Some(&dx), Some(&dy)) = (cmds.get(i), cmds.get(i + 1)) else { return parts };
                    i += 2;
                    x += zz(dx);
                    y += zz(dy);
                    if id == 1 {
                        parts.push(vec![(x as f64, y as f64)]);
                    } else if let Some(p) = parts.last_mut() {
                        p.push((x as f64, y as f64));
                    }
                }
            }
            7 => {
                if let Some(p) = parts.last_mut() {
                    if let Some(&f) = p.first() {
                        if p.last() != Some(&f) {
                            p.push(f);
                        }
                    }
                }
            }
            _ => return parts,
        }
    }
    parts
}

fn layer(b: &[u8]) -> Option<Layer> {
    let mut r = Rd { b, i: 0 };
    let mut name = String::new();
    let mut extent = 4096.0;
    let mut keys = Vec::new();
    let mut vals = Vec::new();
    let mut raw = Vec::new();
    while !r.done() {
        let key = r.varint()?;
        let (f, w) = (key >> 3, key & 7);
        match (f, w) {
            (1, 2) => name = String::from_utf8_lossy(r.bytes()?).into_owned(),
            (2, 2) => raw.push(r.bytes()?),
            (3, 2) => keys.push(String::from_utf8_lossy(r.bytes()?).into_owned()),
            (4, 2) => vals.push(value(r.bytes()?).unwrap_or(Val::S(String::new()))),
            (5, 0) => extent = r.varint()? as f64,
            _ => r.skip(w)?,
        }
    }
    let mut features = Vec::new();
    for fb in raw {
        let mut fr = Rd { b: fb, i: 0 };
        let mut ft = Feature::default();
        let mut tags = Vec::new();
        let mut geom = Vec::new();
        while !fr.done() {
            let key = fr.varint()?;
            let (f, w) = (key >> 3, key & 7);
            match (f, w) {
                (2, 2) => tags = packed(fr.bytes()?),
                (3, 0) => ft.kind = fr.varint()? as u32,
                (4, 2) => geom = packed(fr.bytes()?),
                _ => fr.skip(w)?,
            }
        }
        for kv in tags.chunks_exact(2) {
            if let (Some(k), Some(v)) = (keys.get(kv[0] as usize), vals.get(kv[1] as usize)) {
                ft.props.insert(k.clone(), v.clone());
            }
        }
        ft.parts = geometry(&geom);
        features.push(ft);
    }
    Some(Layer { name, extent, features })
}

/// Every layer in a tile. A broken tile gives what could be read.
pub fn decode(b: &[u8]) -> Vec<Layer> {
    let mut r = Rd { b, i: 0 };
    let mut out = Vec::new();
    while !r.done() {
        let Some(key) = r.varint() else { break };
        let (f, w) = (key >> 3, key & 7);
        if f == 3 && w == 2 {
            match r.bytes().and_then(layer) {
                Some(l) => out.push(l),
                None => break,
            }
        } else if r.skip(w).is_none() {
            break;
        }
    }
    out
}

/// Twice the signed area; positive for an outer ring in tile space (y down).
pub fn area2(ring: &[(f64, f64)]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum()
}

/// Groups rings into polygons: each outer ring with the holes that follow it.
pub fn polygons(parts: &[Vec<(f64, f64)>]) -> Vec<Vec<Vec<(f64, f64)>>> {
    let mut out: Vec<Vec<Vec<(f64, f64)>>> = Vec::new();
    for r in parts {
        if r.len() < 4 {
            continue;
        }
        let a = area2(r);
        if a > 0.0 || out.is_empty() {
            out.push(vec![r.clone()]);
        } else if let Some(p) = out.last_mut() {
            p.push(r.clone());
        }
    }
    out
}

/// Triangles for one simple ring (closing point optional), by ear clipping.
/// Returns indices into the ring. Holes are not cut (a courtyard gets a roof).
pub fn triangulate(ring: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let mut n = ring.len();
    if n >= 2 && ring[0] == ring[n - 1] {
        n -= 1;
    }
    if n < 3 {
        return vec![];
    }
    let pts = &ring[..n];
    let mut idx: Vec<usize> = (0..n).collect();
    // Work counter-clockwise in maths terms (y up); tile space is y down.
    if area2(pts) > 0.0 {
        idx.reverse();
    }
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let inside =
        |p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| cross(a, b, p) > 0.0 && cross(b, c, p) > 0.0 && cross(c, a, p) > 0.0;
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) >= 0.0 {
                continue;
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside(pts[j], a, c, b)) {
                continue;
            }
            cut = Some(i);
            out.push([ia, ib, ic]);
            break;
        }
        match cut {
            Some(i) => {
                idx.remove(i);
            }
            None => break,
        }
    }
    // Whatever is left (a messy ring) is fanned out so nothing is lost.
    for k in 1..idx.len().saturating_sub(1) {
        out.push([idx[0], idx[k], idx[k + 1]]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                break;
            }
            out.push(b | 0x80);
        }
    }
    fn field(f: u64, bytes: &[u8], out: &mut Vec<u8>) {
        vint(f << 3 | 2, out);
        vint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }
    fn enc_zz(v: i64) -> u64 {
        ((v << 1) ^ (v >> 63)) as u64
    }

    #[test]
    fn reads_a_building_tile() {
        // One square building, 10 m tall, outer ring clockwise in y-down space.
        let mut geom = Vec::new();
        let mut g = |v: u64| vint(v, &mut geom);
        g(1 << 3 | 1);
        g(enc_zz(10));
        g(enc_zz(10));
        g(3 << 3 | 2);
        for (dx, dy) in [(20, 0), (0, 20), (-20, 0)] {
            g(enc_zz(dx));
            g(enc_zz(dy));
        }
        g(7 | 1 << 3);
        let mut tags = Vec::new();
        vint(0, &mut tags);
        vint(0, &mut tags);
        let mut feat = Vec::new();
        field(2, &tags, &mut feat);
        vint(3 << 3, &mut feat);
        vint(3, &mut feat);
        field(4, &geom, &mut feat);
        let mut val = Vec::new();
        vint(2 << 3 | 5, &mut val);
        val.extend_from_slice(&10.0f32.to_le_bytes());
        let mut lay = Vec::new();
        field(1, b"building", &mut lay);
        field(2, &feat, &mut lay);
        field(3, b"render_height", &mut lay);
        field(4, &val, &mut lay);
        vint(5 << 3, &mut lay);
        vint(4096, &mut lay);
        let mut tile = Vec::new();
        field(3, &lay, &mut tile);
        let ls = decode(&tile);
        assert_eq!(ls.len(), 1);
        assert_eq!(ls[0].name, "building");
        assert_eq!(ls[0].extent, 4096.0);
        let f = &ls[0].features[0];
        assert_eq!(f.kind, 3);
        assert_eq!(f.get_num("render_height"), Some(10.0));
        assert_eq!(f.parts.len(), 1);
        assert_eq!(f.parts[0], vec![(10.0, 10.0), (30.0, 10.0), (30.0, 30.0), (10.0, 30.0), (10.0, 10.0)]);
        assert!(area2(&f.parts[0]) > 0.0);
        let polys = polygons(&f.parts);
        assert_eq!(polys.len(), 1);
        let t = triangulate(&f.parts[0]);
        assert_eq!(t.len(), 2);
        // Junk never panics.
        let _ = decode(&[0x1a, 0xff, 0xff, 0x03, 0x00]);
        let _ = decode(&[]);
    }

    #[test]
    fn concave_rings_cut_into_the_right_count() {
        // An L shape: 6 corners, 4 triangles, total area kept.
        let l = vec![(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0)];
        let t = triangulate(&l);
        assert_eq!(t.len(), 4);
        let a: f64 = t.iter().map(|tr| area2(&[l[tr[0]], l[tr[1]], l[tr[2]]]).abs()).sum();
        assert!((a - area2(&l).abs()).abs() < 1e-9, "{a}");
        // Same shape wound the other way.
        let mut r = l.clone();
        r.reverse();
        assert_eq!(triangulate(&r).len(), 4);
        // A hole after its outer ring stays with it.
        let outer = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)];
        let hole = vec![(2.0, 2.0), (2.0, 4.0), (4.0, 4.0), (4.0, 2.0), (2.0, 2.0)];
        let ps = polygons(&[outer, hole]);
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].len(), 2);
    }
}
