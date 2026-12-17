//! The 3D vehicle models (God's Eye View's fleet, MIT, unpacked to .gmesh in
//! CI): reading the file, and picking a model for a plane, ship or vehicle.

/// Floats per vertex once read: position 3, normal 3, colour 3.
pub const STRIDE: usize = 9;

pub struct Model {
    pub data: Vec<f32>,
    pub idx: Vec<u32>,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl Model {
    /// Longest side in metres, as built.
    pub fn length(&self) -> f32 {
        (0..3).map(|k| self.hi[k] - self.lo[k]).fold(0.0, f32::max)
    }
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn f32_at(b: &[u8], o: usize) -> Option<f32> {
    Some(f32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Reads a .gmesh file; None if it is cut short or doesn't add up.
pub fn parse(b: &[u8]) -> Option<Model> {
    if b.get(0..4)? != b"GMS1" {
        return None;
    }
    let v = u32_at(b, 4)? as usize;
    let n = u32_at(b, 8)? as usize;
    if v == 0 || v > 2_000_000 || n > 6_000_000 || n % 3 != 0 {
        return None;
    }
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for k in 0..3 {
        lo[k] = f32_at(b, 12 + k * 4)?;
        hi[k] = f32_at(b, 24 + k * 4)?;
    }
    let (po, no, co) = (36, 36 + v * 12, 36 + v * 16);
    let io = 36 + v * 20;
    if b.len() != io + n * 4 {
        return None;
    }
    let mut data = Vec::with_capacity(v * STRIDE);
    for i in 0..v {
        for k in 0..3 {
            let x = f32_at(b, po + i * 12 + k * 4)?;
            data.push(if x.is_finite() { x } else { 0.0 });
        }
        for k in 0..3 {
            data.push(b[no + i * 4 + k] as i8 as f32 / 127.0);
        }
        for k in 0..3 {
            data.push(b[co + i * 4 + k] as f32 / 255.0);
        }
    }
    let mut idx = Vec::with_capacity(n);
    for i in 0..n {
        let x = u32_at(b, io + i * 4)?;
        if x as usize >= v {
            return None;
        }
        idx.push(x);
    }
    Some(Model { data, idx, lo, hi })
}

/// The two crewed space stations have their own models; other satellites don't.
pub fn for_station(name: &str) -> Option<&'static str> {
    let up = name.to_uppercase();
    if up.starts_with("ISS") || up.contains("ZARYA") {
        Some("iss")
    } else if up.contains("TIANHE") || up.starts_with("CSS") || up.contains("TIANGONG") {
        Some("tiangong")
    } else {
        None
    }
}

/// Every plane gets the narrow-body airliner: the feed carries no aircraft type.
pub fn for_plane() -> &'static str {
    "a320"
}

pub fn for_ship(kind: &str, name: &str) -> &'static str {
    let up = name.to_uppercase();
    match kind {
        "cargo" => "general_cargo",
        "tanker" if up.contains("LNG") => "lng_carrier",
        "tanker" => "tanker",
        "passenger" => "ferry",
        "fishing" => "fishing_boat",
        "tug" => "tug",
        "pleasure" => "motor_yacht",
        _ => "generic_vessel",
    }
}

pub fn for_vehicle(system: &str) -> &'static str {
    let s = system.to_lowercase();
    if s.contains("subway") || s.contains("metro") || s.contains("mta") || s.contains("train") {
        "metro"
    } else {
        "city_bus"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut b = b"GMS1".to_vec();
        b.extend(3u32.to_le_bytes());
        b.extend(3u32.to_le_bytes());
        for x in [0.0f32, 0.0, 0.0, 2.0, 1.0, 0.5] {
            b.extend(x.to_le_bytes());
        }
        for p in [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.5]] {
            for x in p {
                b.extend(x.to_le_bytes());
            }
        }
        for _ in 0..3 {
            b.extend([0u8, 127, 0, 0]);
        }
        for _ in 0..3 {
            b.extend([255u8, 0, 51, 255]);
        }
        for i in [0u32, 1, 2] {
            b.extend(i.to_le_bytes());
        }
        b
    }

    #[test]
    fn reads_a_triangle() {
        let m = parse(&fixture()).unwrap();
        assert_eq!(m.idx, vec![0, 1, 2]);
        assert_eq!(m.data.len(), 27);
        assert_eq!(&m.data[9..18], &[2.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.2]);
        assert_eq!(m.length(), 2.0);
    }

    #[test]
    fn refuses_bad_files() {
        let good = fixture();
        assert!(parse(&good[..good.len() - 1]).is_none());
        let mut bad = good.clone();
        let last = bad.len() - 4;
        bad[last..].copy_from_slice(&9u32.to_le_bytes());
        assert!(parse(&bad).is_none(), "index past the end");
        assert!(parse(b"NOPE").is_none());
    }

    #[test]
    fn picks_models() {
        assert_eq!(for_ship("tanker", "Arctic LNG 2"), "lng_carrier");
        assert_eq!(for_ship("other", ""), "generic_vessel");
        assert_eq!(for_vehicle("NYC subway"), "metro");
        assert_eq!(for_vehicle("MBTA bus"), "city_bus");
    }
}
