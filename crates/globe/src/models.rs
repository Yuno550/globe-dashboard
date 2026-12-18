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

/// Any satellite: the station models for the two stations, and a small
/// satellite built in code (body, two solar wings, a dish) for the rest.
pub fn for_sat(name: &str) -> &'static str {
    for_station(name).unwrap_or(SATELLITE)
}

/// ICAO aircraft type designator to (model, length in metres), sorted for a
/// binary search. Copied from God's Eye View's types.json (MIT), aircraft and
/// helicopters sections.
const AIRCRAFT: &[(&str, &str, f32)] = &[
    ("A109", "a139", 11.4),
    ("A119", "as50", 11.1),
    ("A139", "a139", 13.77),
    ("A169", "a139", 12.1),
    ("A189", "a139", 14.6),
    ("A19N", "a320", 33.84),
    ("A20N", "a320", 37.57),
    ("A21N", "a320", 44.51),
    ("A306", "a333", 54.08),
    ("A310", "a333", 46.66),
    ("A318", "a320", 31.44),
    ("A319", "a320", 33.84),
    ("A320", "a320", 37.57),
    ("A321", "a320", 44.51),
    ("A332", "a333", 58.82),
    ("A333", "a333", 63.69),
    ("A338", "a333", 58.82),
    ("A339", "a333", 63.66),
    ("A342", "a343", 59.4),
    ("A343", "a343", 63.69),
    ("A345", "a343", 67.9),
    ("A346", "a343", 75.36),
    ("A359", "a359", 66.8),
    ("A35K", "a359", 73.8),
    ("A388", "a388", 72.72),
    ("A400", "c30j", 45.1),
    ("AA5", "p28a", 6.7),
    ("AC68", "be20", 13.1),
    ("AS50", "as50", 10.93),
    ("AS55", "as50", 10.93),
    ("AS65", "s76", 11.6),
    ("AT43", "at72", 22.67),
    ("AT45", "at72", 22.67),
    ("AT46", "at72", 22.67),
    ("AT72", "at72", 27.17),
    ("AT75", "at72", 27.17),
    ("AT76", "at72", 27.17),
    ("B06", "b06", 9.5),
    ("B105", "ec45", 8.8),
    ("B190", "be20", 17.63),
    ("B206", "b06", 9.5),
    ("B212", "b407", 12.9),
    ("B350", "be20", 14.22),
    ("B37M", "b738", 35.56),
    ("B38M", "b738", 39.52),
    ("B39M", "b738", 42.16),
    ("B407", "b407", 10.6),
    ("B412", "b407", 12.9),
    ("B429", "ec35", 11.3),
    ("B505", "b06", 9.6),
    ("B712", "crj9", 37.8),
    ("B733", "b738", 33.4),
    ("B734", "b738", 36.4),
    ("B735", "b738", 31.0),
    ("B736", "b738", 31.24),
    ("B737", "b738", 33.63),
    ("B738", "b738", 39.47),
    ("B739", "b738", 42.11),
    ("B742", "b744", 70.66),
    ("B744", "b744", 70.66),
    ("B748", "b744", 76.3),
    ("B74S", "b744", 56.3),
    ("B752", "b738", 47.32),
    ("B753", "b738", 54.4),
    ("B762", "b763", 48.5),
    ("B763", "b763", 54.9),
    ("B764", "b763", 61.4),
    ("B772", "b77w", 63.7),
    ("B773", "b77w", 73.9),
    ("B778", "b77w", 70.9),
    ("B779", "b77w", 76.7),
    ("B77L", "b77w", 63.7),
    ("B77W", "b77w", 73.9),
    ("B788", "b789", 56.7),
    ("B789", "b789", 62.8),
    ("B78X", "b789", 68.3),
    ("BALL", "balloon", 17.0),
    ("BCS1", "bcs3", 35.0),
    ("BCS3", "bcs3", 38.7),
    ("BE20", "be20", 13.34),
    ("BE23", "p28a", 7.8),
    ("BE30", "be20", 13.34),
    ("BE33", "p28a", 7.7),
    ("BE35", "p28a", 8.0),
    ("BE36", "p28a", 8.38),
    ("BE40", "e55p", 14.8),
    ("BE50", "be20", 9.6),
    ("BE55", "be20", 8.5),
    ("BE58", "be20", 9.09),
    ("BE95", "be20", 7.8),
    ("BE9L", "be20", 10.82),
    ("BT7", "tex2", 9.6),
    ("C130", "c30j", 29.79),
    ("C150", "c172", 7.29),
    ("C152", "c172", 7.34),
    ("C17", "c17", 53.04),
    ("C170", "c172", 7.6),
    ("C172", "c172", 8.28),
    ("C177", "c172", 8.4),
    ("C180", "c172", 7.8),
    ("C182", "c172", 8.84),
    ("C206", "c172", 8.61),
    ("C208", "c172", 11.46),
    ("C210", "c172", 8.59),
    ("C25A", "e55p", 14.5),
    ("C25B", "e55p", 15.6),
    ("C25C", "e55p", 16.3),
    ("C30J", "c30j", 34.36),
    ("C310", "be20", 9.7),
    ("C320", "be20", 10.0),
    ("C402", "be20", 11.1),
    ("C414", "be20", 11.1),
    ("C421", "be20", 11.1),
    ("C500", "c56x", 13.26),
    ("C501", "c56x", 13.3),
    ("C510", "c56x", 12.4),
    ("C525", "e55p", 13.0),
    ("C550", "c56x", 14.4),
    ("C560", "c56x", 14.9),
    ("C56X", "c56x", 15.79),
    ("C680", "e55p", 19.4),
    ("C68A", "e55p", 19.7),
    ("C700", "e55p", 22.3),
    ("C72R", "c172", 8.28),
    ("C750", "c56x", 22.0),
    ("C82R", "c172", 8.84),
    ("C82S", "c172", 8.84),
    ("C82T", "c172", 8.84),
    ("CH7B", "ultralight", 6.6),
    ("CL30", "cl35", 20.92),
    ("CL35", "cl35", 20.92),
    ("CL60", "cl35", 20.85),
    ("COL4", "sr22", 7.7),
    ("CRJ2", "crj9", 26.77),
    ("CRJ7", "crj9", 32.5),
    ("CRJ9", "crj9", 36.2),
    ("CRJX", "crj9", 39.1),
    ("DA20", "sr22", 7.2),
    ("DA40", "p28a", 8.06),
    ("DA42", "be20", 8.56),
    ("DC10", "md11", 55.5),
    ("DH8A", "dh8d", 22.25),
    ("DH8B", "dh8d", 22.25),
    ("DH8C", "dh8d", 25.7),
    ("DH8D", "dh8d", 32.8),
    ("DRON", "mq9", 11.0),
    ("DV20", "sr22", 7.3),
    ("E135", "crj9", 26.33),
    ("E145", "crj9", 29.87),
    ("E170", "e175", 29.9),
    ("E190", "e175", 36.24),
    ("E195", "e175", 38.65),
    ("E290", "e175", 36.2),
    ("E295", "e175", 41.5),
    ("E35L", "crj9", 26.33),
    ("E3CF", "k35r", 46.61),
    ("E3TF", "k35r", 46.61),
    ("E45X", "crj9", 29.87),
    ("E50P", "e55p", 12.8),
    ("E545", "e55p", 19.7),
    ("E550", "e55p", 20.7),
    ("E55P", "e55p", 15.9),
    ("E75L", "e175", 31.68),
    ("E75S", "e175", 31.68),
    ("EC30", "as50", 10.68),
    ("EC35", "ec35", 10.2),
    ("EC45", "ec45", 11.6),
    ("EC55", "s76", 12.1),
    ("EC75", "s76", 13.7),
    ("EH10", "h60", 19.5),
    ("EPIC", "pc12", 10.8),
    ("EUFI", "t38", 15.96),
    ("F15", "t38", 19.43),
    ("F16", "t38", 15.06),
    ("F18", "t38", 17.1),
    ("F18S", "t38", 18.31),
    ("F22", "t38", 18.9),
    ("F2TH", "cl35", 20.2),
    ("F35", "t38", 15.7),
    ("F900", "cl35", 20.2),
    ("FA20", "cl35", 17.15),
    ("FA50", "cl35", 18.5),
    ("FA6X", "cl35", 25.7),
    ("FA7X", "cl35", 23.2),
    ("FA8X", "cl35", 24.5),
    ("G280", "cl35", 20.3),
    ("GA5C", "p28a", 6.7),
    ("GA6C", "glf4", 30.4),
    ("GA7", "be20", 9.1),
    ("GALX", "cl35", 18.97),
    ("GL5T", "glf4", 29.5),
    ("GL7T", "glf4", 33.8),
    ("GLAS", "p28a", 6.0),
    ("GLEX", "glf4", 30.3),
    ("GLF4", "glf4", 26.92),
    ("GLF5", "glf4", 29.4),
    ("GLF6", "glf4", 30.4),
    ("GLID", "glider", 6.8),
    ("GLIM", "glider", 7.0),
    ("GRND", "radio_mast", 1.9),
    ("GYRO", "r44", 5.0),
    ("H1", "h64", 13.6),
    ("H25B", "cl35", 15.6),
    ("H269", "r44", 6.8),
    ("H47", "h47", 15.46),
    ("H500", "r44", 7.0),
    ("H60", "h60", 15.26),
    ("H64", "h64", 15.06),
    ("HAWK", "t38", 12.43),
    ("HDJT", "e55p", 13.0),
    ("IL62", "md11", 53.1),
    ("K35R", "k35r", 41.53),
    ("L101", "md11", 54.2),
    ("LJ35", "e55p", 14.83),
    ("LJ45", "e55p", 17.7),
    ("LJ60", "e55p", 17.9),
    ("LJ75", "e55p", 17.7),
    ("LYNX", "s76", 12.0),
    ("M20P", "p28a", 7.52),
    ("M20T", "p28a", 8.15),
    ("M346", "t38", 11.49),
    ("MD11", "md11", 61.6),
    ("MD82", "crj9", 45.0),
    ("MD83", "crj9", 45.0),
    ("MD87", "crj9", 39.75),
    ("MD88", "crj9", 45.0),
    ("NH90", "h60", 16.1),
    ("P180", "be20", 14.4),
    ("P28A", "p28a", 7.25),
    ("P28B", "p28a", 7.5),
    ("P28R", "p28a", 7.5),
    ("P32R", "p28a", 8.4),
    ("P46T", "pc12", 9.0),
    ("P8", "b738", 39.47),
    ("PA18", "p28a", 6.9),
    ("PA23", "be20", 8.8),
    ("PA24", "p28a", 7.6),
    ("PA30", "be20", 7.7),
    ("PA31", "be20", 10.55),
    ("PA32", "p28a", 8.2),
    ("PA34", "be20", 8.72),
    ("PA44", "be20", 8.41),
    ("PA46", "p28a", 8.8),
    ("PC12", "pc12", 14.4),
    ("PC21", "tex2", 11.2),
    ("PC24", "e55p", 16.85),
    ("PC7", "tex2", 9.8),
    ("PC9", "tex2", 10.1),
    ("PIAT", "ultralight", 6.5),
    ("PIVI", "ultralight", 6.5),
    ("Q1", "mq9", 8.2),
    ("Q4", "mq9", 14.5),
    ("Q9", "mq9", 11.0),
    ("R22", "r44", 6.3),
    ("R44", "r44", 9.07),
    ("R66", "r44", 9.2),
    ("RV12", "p28a", 6.2),
    ("RV6", "p28a", 6.1),
    ("RV7", "p28a", 6.2),
    ("RV8", "p28a", 6.3),
    ("S22T", "sr22", 7.92),
    ("S76", "s76", 13.2),
    ("S92", "h60", 17.1),
    ("SB20", "at72", 27.28),
    ("SF34", "at72", 19.73),
    ("SF50", "sr22", 9.4),
    ("SHIP", "blimp", 75.0),
    ("SLG2", "glider", 6.5),
    ("SLG4", "glider", 6.5),
    ("SR20", "sr22", 7.92),
    ("SR22", "sr22", 7.92),
    ("T204", "b738", 46.1),
    ("T206", "c172", 8.61),
    ("T210", "c172", 8.6),
    ("T38", "t38", 14.14),
    ("T45", "t38", 11.99),
    ("T6", "tex2", 8.8),
    ("TB30", "tex2", 7.6),
    ("TBM7", "pc12", 10.7),
    ("TBM8", "pc12", 10.7),
    ("TBM9", "pc12", 10.7),
    ("TEX2", "tex2", 10.16),
    ("TIGR", "h64", 14.0),
    ("UH1", "b407", 12.8),
    ("ULAC", "ultralight", 6.0),
    ("V22", "v22", 17.48),
    ("ZVEH", "car", 4.61),
];

/// ADS-B emitter category to (model, length), for planes with no known type.
const CATEGORIES: &[(&str, &str, f32)] = &[
    ("A0", "generic_plane", 36.0),
    ("A1", "c172", 8.3),
    ("A2", "be20", 14.0),
    ("A3", "a320", 37.6),
    ("A4", "b738", 47.3),
    ("A5", "b77w", 70.0),
    ("A6", "t38", 15.0),
    ("A7", "generic_heli", 11.0),
    ("B1", "glider", 6.8),
    ("B2", "balloon", 17.0),
    ("B3", "ultralight", 5.0),
    ("B4", "ultralight", 6.5),
    ("B6", "mq9", 11.0),
    ("B7", "ultralight", 4.0),
];

/// The model and life-size length (metres) for a plane, from the type code the
/// feed sends (ICAO designator such as "B738"), else its ADS-B emitter
/// category ("A3"), else a plain airliner shape.
pub fn for_plane(typ: &str, cat: &str) -> (&'static str, f64) {
    let t = typ.trim().to_uppercase();
    if !t.is_empty() {
        if let Ok(i) = AIRCRAFT.binary_search_by(|r| r.0.cmp(t.as_str())) {
            return (AIRCRAFT[i].1, AIRCRAFT[i].2 as f64);
        }
    }
    let c = cat.trim().to_uppercase();
    if let Some(r) = CATEGORIES.iter().find(|r| r.0 == c) {
        return (r.1, r.2 as f64);
    }
    ("generic_plane", 0.0)
}

/// Ship name words that mark a container line or a car carrier.
const CONTAINER_LINES: &[&str] = &["MSC ", "MAERSK", "EVER ", "CMA CGM", "COSCO", "HMM ", "ONE ", "YM ", "HAPAG", "OOCL", "ZIM "];
const CAR_CARRIERS: &[&str] = &[" LEADER ", " HIGHWAY ", " ACE ", " GLOVIS ", " HOEGH ", " SPIRIT OF "];
const CRUISE_LINES: &[&str] = &[" CELEBRITY ", " PRINCESS ", " OF THE SEAS ", " CARNIVAL ", " NORWEGIAN ", " AIDA", " COSTA "];

pub fn for_ship(kind: &str, name: &str) -> &'static str {
    let up = format!(" {} ", name.trim().to_uppercase());
    let has = |list: &[&str]| list.iter().any(|w| up.contains(w));
    let line = |list: &[&str]| list.iter().any(|w| up[1..].starts_with(w));
    match kind {
        "cargo" if has(CAR_CARRIERS) => "car_carrier",
        "cargo" if line(CONTAINER_LINES) => "container_ship",
        "cargo" => "general_cargo",
        "tanker" if up.contains(" LNG ") || up.contains(" GAS ") => "lng_carrier",
        "tanker" => "tanker",
        "passenger" if has(CRUISE_LINES) => "cruise_ship",
        "passenger" => "ferry",
        "fishing" => "fishing_boat",
        "tug" => "tug",
        "pleasure" => "motor_yacht",
        _ => "generic_vessel",
    }
}

/// A train, tram or bus, by the system that sent it and its label
/// ("R train (HL 9876)", "IC 27", "GVB line 2").
pub fn for_vehicle(system: &str, label: &str) -> &'static str {
    let s = system.to_lowercase();
    if s.contains("finland") {
        // Digitraffic's train type is the first word in the brackets, or the first word.
        let inner = label.split('(').nth(1).unwrap_or(label);
        let kind = inner.split_whitespace().next().unwrap_or("").trim_end_matches(')');
        return match kind {
            _ if label.contains(" train (") => "commuter_emu",
            "S" => "high_speed",
            "HL" | "HDM" | "HV" => "commuter_emu",
            "IC" | "IC2" | "P" | "PYO" | "AE" | "H" | "MV" => "intercity",
            _ => "regional_dmu",
        };
    }
    if s.contains("netherlands") {
        // OVapi's operator code comes first; NS runs the national trains.
        return if label.split_whitespace().next() == Some("NS") { "intercity" } else { "city_bus" };
    }
    // GTFS-realtime feeds name the route first ("Route CLSH-4489 · DK12").
    let route = label.strip_prefix("Route ").and_then(|r| r.split(" · ").next()).unwrap_or("");
    if s.contains("queensland") {
        // Translink route ids: rail lines are four letters (CLSH, BDVL, IPCA ...), CityCat and
        // ferries F1, F11 ..., Brisbane Metro M1 and M2; numbered routes are buses.
        let code = route.split('-').next().unwrap_or("");
        let digits_after = |p: char| code.strip_prefix(p).is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
        return if code.len() == 4 && code.bytes().all(|b| b.is_ascii_uppercase()) {
            "commuter_emu"
        } else if digits_after('F') {
            "fast_ferry"
        } else if digits_after('M') {
            "articulated_bus"
        } else {
            "city_bus"
        };
    }
    if s.contains("norway") {
        // Entur route ids start with the operator's codespace: Vy (VYG), Go-Ahead (GOA)
        // and Flytoget (FLT) run trains; Vy Express (VYX) runs coaches.
        let space = route.split(':').next().unwrap_or("");
        let line = route.rsplit(':').next().unwrap_or("");
        return match space {
            "FLT" => "high_speed",
            "VYG" if line.starts_with("RE") => "intercity",
            "VYG" if line.starts_with('L') => "commuter_emu",
            "VYG" | "GOA" => "regional_dmu",
            "VYX" => "coach",
            _ => "city_bus",
        };
    }
    if s.contains("helsinki") {
        // HSL route ids: the metro lines are 31M1 and 31M2, commuter trains 3001 or 3002
        // and the line letter (3001I, 3002U); numbered routes are buses and trams.
        let train = route.len() == 5 && route.starts_with("300") && route.as_bytes()[4].is_ascii_alphabetic();
        return if route.contains('M') && route.starts_with("31") {
            "metro"
        } else if train {
            "commuter_emu"
        } else {
            "city_bus"
        };
    }
    if s.contains("subway") || s.contains("metro") || s.contains("mta") || s.contains("train") {
        "metro"
    } else {
        "city_bus"
    }
}

// ---- Models built in code ----

/// The name of the satellite built in code (no file behind it).
pub const SATELLITE: &str = "satellite";

/// A model made here rather than read from a file, by name.
pub fn builtin(name: &str) -> Option<Model> {
    (name == SATELLITE).then(satellite)
}

/// Adds a box (centre, half sizes, colour) to the vertex and index lists.
fn add_box(data: &mut Vec<f32>, idx: &mut Vec<u32>, c: [f32; 3], h: [f32; 3], col: [f32; 3]) {
    // Each face: its normal axis and sign; four corners built from the other two axes.
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = (data.len() / STRIDE) as u32;
            for (u, v) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut p = c;
                p[axis] += sign * h[axis];
                p[a] += u * h[a];
                p[b] += v * h[b];
                let mut n = [0.0f32; 3];
                n[axis] = sign;
                data.extend_from_slice(&p);
                data.extend_from_slice(&n);
                data.extend_from_slice(&col);
            }
            idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

/// A plain communications or Earth-watching satellite, about 14 m across the
/// wings: a gold-foil body, two dark solar wings on booms, and a white dish.
/// Axes as the file models: y up, x along the body, wings along z.
fn satellite() -> Model {
    let (mut data, mut idx) = (Vec::new(), Vec::new());
    let foil = [0.78, 0.6, 0.22];
    let cell = [0.07, 0.11, 0.3];
    let frame = [0.62, 0.64, 0.68];
    let white = [0.9, 0.9, 0.88];
    add_box(&mut data, &mut idx, [0.0, 0.0, 0.0], [1.1, 1.0, 1.0], foil);
    for side in [-1.0f32, 1.0] {
        // Boom, then two panels with a frame line between them.
        add_box(&mut data, &mut idx, [0.0, 0.0, side * 1.6], [0.06, 0.06, 0.6], frame);
        add_box(&mut data, &mut idx, [0.0, 0.0, side * 3.5], [0.9, 0.03, 1.3], cell);
        add_box(&mut data, &mut idx, [0.0, 0.0, side * 4.85], [0.92, 0.045, 0.05], frame);
        add_box(&mut data, &mut idx, [0.0, 0.0, side * 6.2], [0.9, 0.03, 1.3], cell);
    }
    // Dish on the Earth-facing side (down), and a short mast on top.
    add_box(&mut data, &mut idx, [0.0, -1.15, 0.0], [0.12, 0.15, 0.12], frame);
    add_box(&mut data, &mut idx, [0.0, -1.38, 0.0], [0.75, 0.08, 0.75], white);
    add_box(&mut data, &mut idx, [0.6, 1.3, 0.0], [0.05, 0.3, 0.05], frame);
    Model { data, idx, lo: [-1.1, -1.46, -7.5], hi: [1.1, 1.6, 7.5] }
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
        assert_eq!(for_ship("cargo", "MSC Irina"), "container_ship");
        assert_eq!(for_ship("cargo", "Hoegh Target"), "car_carrier");
        assert_eq!(for_ship("passenger", "Viking Grace"), "ferry");
        assert_eq!(for_vehicle("NYC subway", "A train"), "metro");
        assert_eq!(for_vehicle("MBTA bus", "Route 1"), "city_bus");
        assert_eq!(for_vehicle("Finland train", "S 45"), "high_speed");
        assert_eq!(for_vehicle("Finland train", "IC 27"), "intercity");
        assert_eq!(for_vehicle("Finland train", "R train (HL 9876)"), "commuter_emu");
        assert_eq!(for_vehicle("Netherlands transit", "NS line 3500"), "intercity");
        // Route ids as the real feeds send them (Translink SEQ, Entur).
        assert_eq!(for_vehicle("Queensland transit", "Route CLSH-4489 · DK12"), "commuter_emu");
        assert_eq!(for_vehicle("Queensland transit", "Route F1-4489 · 1"), "fast_ferry");
        assert_eq!(for_vehicle("Queensland transit", "Route M2-4489 · 2"), "articulated_bus");
        assert_eq!(for_vehicle("Queensland transit", "Route 66-4489 · 1"), "city_bus");
        assert_eq!(for_vehicle("Norway transit", "Route VYG:Line:R10"), "regional_dmu");
        assert_eq!(for_vehicle("Norway transit", "Route VYG:Line:RE11"), "intercity");
        assert_eq!(for_vehicle("Norway transit", "Route FLT:Line:FLY1"), "high_speed");
        assert_eq!(for_vehicle("Norway transit", "Route VYX:Line:200"), "coach");
        assert_eq!(for_vehicle("Norway transit", "Route ATB:Line:2_3"), "city_bus");
        assert_eq!(for_vehicle("Helsinki transit", "Route 31M2 · 40/104"), "metro");
        assert_eq!(for_vehicle("Helsinki transit", "Route 3001I · 90/6012"), "commuter_emu");
        assert_eq!(for_vehicle("Helsinki transit", "Route 2165 · 18/1206"), "city_bus");
        assert_eq!(for_vehicle("Netherlands transit (NDOV)", "GVB line 2"), "city_bus");
        assert_eq!(for_vehicle("Calgary transit", "Vehicle"), "city_bus");
    }

    #[test]
    fn picks_planes_by_type_then_category() {
        assert!(AIRCRAFT.windows(2).all(|w| w[0].0 < w[1].0), "table must stay sorted");
        assert_eq!(for_plane("B744", "A5").0, "b744");
        assert_eq!(for_plane("b38m", "").0, "b738");
        assert_eq!(for_plane("R44", "A7").0, "r44");
        assert_eq!(for_plane("ZZZZ", "A7").0, "generic_heli");
        assert_eq!(for_plane("", ""), ("generic_plane", 0.0));
        let (_, len) = for_plane("A321", "A3");
        assert!((len - 44.51).abs() < 0.01);
    }

    #[test]
    fn every_picked_model_has_a_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/models");
        let has = |m: &str| builtin(m).is_some() || dir.join(format!("{m}.gmesh")).is_file();
        let mut names: Vec<&str> = AIRCRAFT.iter().map(|r| r.1).chain(CATEGORIES.iter().map(|r| r.1)).collect();
        names.push(for_plane("", "").0);
        for kind in ["cargo", "tanker", "passenger", "fishing", "tug", "pleasure", "other"] {
            for name in ["", "MSC Irina", "Hoegh Target", "Arctic LNG 2", "Celebrity Edge"] {
                names.push(for_ship(kind, name));
            }
        }
        for (sys, label) in [
            ("Finland train", "S 45"),
            ("Finland train", "IC 27"),
            ("Finland train", "R train (HL 9876)"),
            ("Finland train", "T 1234"),
            ("Netherlands transit", "NS line 3500"),
            ("Netherlands transit", "GVB line 2"),
            ("NYC subway", "A train"),
            ("Boston bus", "Route 1"),
            ("Queensland transit", "Route 66"),
            ("Norway transit", "Line 2"),
        ] {
            names.push(for_vehicle(sys, label));
        }
        for sat in ["ISS (ZARYA)", "CSS (TIANHE)", "NOAA 19"] {
            names.push(for_sat(sat));
        }
        for m in names {
            assert!(has(m), "no model file for {m}");
        }
    }

    #[test]
    fn builds_a_satellite() {
        let m = builtin(SATELLITE).unwrap();
        assert_eq!(m.data.len() % STRIDE, 0);
        let v = (m.data.len() / STRIDE) as u32;
        assert!(m.idx.iter().all(|&i| i < v) && m.idx.len() % 3 == 0);
        assert!((m.length() - 15.0).abs() < 0.01);
        assert!(builtin("a320").is_none());
        assert_eq!(for_sat("ISS (ZARYA)"), "iss");
        assert_eq!(for_sat("NOAA 19"), SATELLITE);
    }
}
