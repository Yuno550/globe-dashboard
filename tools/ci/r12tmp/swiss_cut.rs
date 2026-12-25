








use std::io::BufRead;

use crate::citymodels::Building;

pub const ITEMS: &str = "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissbuildings3d_3_0/items";
/// The only folder sheets may come from.
pub const FILES: &str = "https://data.geo.admin.ch/ch.swisstopo.swissbuildings3d_3_0/";
/// Buildings are kept when their first corner is within this many metres of the square.
const PAD: f64 = 400.0;
/// Canopies (a roof with nothing under it) and what lies underground are not stood up.
const SKIP: [&str; 2] = ["Flugdach", "Unterirdisches Gebaeude"];

/// Swiss LV95 easting and northing to WGS84 latitude and longitude, by swisstopo's own
/// approximate formulas (good to about a metre).
pub fn lv95_to_wgs84(e: f64, n: f64) -> (f64, f64) {
    let (y, x) = ((e - 2_600_000.0) / 1e6, (n - 1_200_000.0) / 1e6);
    let lon = 2.677_909_4 + 4.728_982 * y + 0.791_484 * y * x + 0.1306 * y * x * x - 0.0436 * y.powi(3);
    let lat = 16.902_389_2 + 3.238_272 * x - 0.270_978 * y * y - 0.002_528 * x * x - 0.0447 * y * y * x - 0.0140 * x.powi(3);
    (lat / 0.36, lon / 0.36)
}

/// The same way back.
pub fn wgs84_to_lv95(lat: f64, lon: f64) -> (f64, f64) {
    let (p, l) = ((lat * 3600.0 - 169_028.66) / 1e4, (lon * 3600.0 - 26_782.5) / 1e4);
    let e = 2_600_072.37 + 211_455.93 * l - 10_938.51 * l * p - 0.36 * l * p * p - 44.54 * l.powi(3);
    let n = 1_200_147.07 + 308_807.95 * p + 3745.25 * l * l + 76.63 * p * p - 194.56 * l * l * p + 119.79 * p.powi(3);
    (e, n)
}

/// A box in LV95 metres: west, south, east, north.
pub type Box95 = [f64; 4];

fn around(pts: impl Iterator<Item = (f64, f64)>) -> Box95 {
    pts.map(|(la, lo)| wgs84_to_lv95(la, lo)).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, (e, n)| {
        [b[0].min(e), b[1].min(n), b[2].max(e), b[3].max(n)]
    })
}

/// A square of latitude and longitude as the LV95 box around it.
pub fn square95(s: f64, w: f64, dh: f64, dw: f64) -> Box95 {
    around([(s, w), (s, w + dw), (s + dh, w), (s + dh, w + dw)].into_iter())
}

/// The address that lists the sheets touching a square.
pub fn list_url(s: f64, w: f64, dh: f64, dw: f64) -> String {
    format!("{ITEMS}?bbox={w:.6},{s:.6},{:.6},{:.6}&limit=100", w + dw, s + dh)
}

/// One sheet's name ("2025_1091-41") and file.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub url: String,
}

/// The newest CityGML file of every sheet that really reaches into the square (sheets
/// are square to the Swiss grid, so their boxes in degrees overlap a little).

/// The buildings near the square in a zipped sheet.

type Poly = Vec<Vec<[f64; 3]>>;

/// A building's own shape, or that of one of its parts.
#[derive(Default)]
struct Part {
    kind: Option<String>,
    /// Height of the ground there (GELAENDEPUNKT).
    ground: Option<f64>,
    walls: Vec<Poly>,
    roofs: Vec<Poly>,
    solid: Vec<Poly>,
}

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Wall,
    Roof,
    Ground,
}

/// The buildings near the square in a sheet's CityGML, read tag by tag. A shape is written
/// twice in the file, as a closed solid and as walls, roofs and ground: the walls and roofs
/// are used, or the solid where there are none. Walls reach some metres into the earth in
/// this model, so they are cut at the ground height the file gives.
pub fn read(mut r: impl BufRead, sq: Box95) -> Result<Vec<(String, Building)>, String> {
    let mut out = Vec::new();
    let mut tok: Vec<u8> = Vec::new();
    // Inside a building: its id, its shapes (its own first, then its parts), where we are.
    let mut id: Option<String> = None;
    let mut parts: Vec<Part> = Vec::new();
    let (mut cur, mut face, mut solid, mut far, mut placed) = (0, None, false, false, false);
    let mut key = "";
    let mut poly: Poly = Vec::new();
    let mut whole = false;
    loop {
        tok.clear();
        if r.read_until(b'>', &mut tok).map_err(|_| "swisstopo's sheet broke off")? == 0 {
            break;
        }
        let Some(lt) = tok.iter().rposition(|&c| c == b'<') else { continue };
        let text = &tok[..lt];
        let tag = tok[lt + 1..].strip_suffix(b">").unwrap_or(&tok[lt + 1..]);
        let name = tag.split(|c| c.is_ascii_whitespace()).next().unwrap_or(b"");
        whole |= name == b"/core:CityModel";
        if name == b"bldg:Building" {
            id = Some(attr(tag, "gml:id=\"").unwrap_or_default().to_string());
            parts = vec![Part::default()];
            (cur, face, solid, far, placed, key) = (0, None, false, false, false, "");
            continue;
        }
        if id.is_none() || (far && name != b"/bldg:Building") {
            continue;
        }
        match name {
            b"/bldg:Building" => {
                let id = id.take().unwrap_or_default();
                if far {
                    continue;
                }
                if let Some(b) = building(std::mem::take(&mut parts)) {
                    out.push((id, b));
                }
            }
            b"bldg:BuildingPart" => {
                parts.push(Part::default());
                cur = parts.len() - 1;
            }
            b"/bldg:BuildingPart" => cur = 0,
            b"bldg:WallSurface" => face = Some(Face::Wall),
            b"bldg:RoofSurface" => face = Some(Face::Roof),
            b"bldg:GroundSurface" => face = Some(Face::Ground),
            b"/bldg:WallSurface" | b"/bldg:RoofSurface" | b"/bldg:GroundSurface" => face = None,
            b"bldg:lod2Solid" => solid = true,
            b"/bldg:lod2Solid" => solid = false,
            b"gen:stringAttribute" | b"gen:doubleAttribute" => {
                key = match attr(tag, "name=\"") {
                    Some("OBJEKTART") => "kind",
                    Some("GELAENDEPUNKT") => "ground",
                    _ => "",
                }
            }
            b"/gen:value" if !key.is_empty() => {
                let t = std::str::from_utf8(text).unwrap_or("").trim();
                if key == "kind" {
                    parts[cur].kind.get_or_insert_with(|| t.to_string());
                } else if parts[cur].ground.is_none() {
                    parts[cur].ground = t.parse().ok().filter(|g: &f64| g.is_finite());
                }
                key = "";
            }
            b"gml:Polygon" => poly.clear(),
            b"/gml:posList" => {
                let Some(ring) = ring(text) else { continue };
                if !placed {
                    placed = true;
                    let p = ring[0];
                    far = p[0] < sq[0] - PAD || p[0] > sq[2] + PAD || p[1] < sq[1] - PAD || p[1] > sq[3] + PAD;
                }
                poly.push(ring);
            }
            b"/gml:Polygon" if !poly.is_empty() => {
                let p = std::mem::take(&mut poly);
                match (solid, face) {
                    (true, _) => parts[cur].solid.push(p),
                    (_, Some(Face::Wall)) => parts[cur].walls.push(p),
                    (_, Some(Face::Roof)) => parts[cur].roofs.push(p),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if !whole {
        return Err("swisstopo's sheet broke off".into());
    }
    Ok(out)
}

/// The value of an attribute, given as `name="`.
fn attr<'a>(tag: &'a [u8], name: &str) -> Option<&'a str> {
    let t = std::str::from_utf8(tag).ok()?;
    let i = t.find(name)? + name.len();
    Some(&t[i..i + t[i..].find('"')?])
}

fn ring(t: &[u8]) -> Option<Vec<[f64; 3]>> {
    let n: Option<Vec<f64>> = std::str::from_utf8(t).ok()?.split_ascii_whitespace().map(|x| x.parse().ok().filter(|v: &f64| v.is_finite())).collect();
    let n = n?;
    if n.len() % 3 != 0 {
        return None;
    }
    let mut p: Vec<[f64; 3]> = n.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    if p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    (p.len() >= 3).then_some(p)
}

/// One building from its own shape and its parts', in latitude, longitude and height.
fn building(parts: Vec<Part>) -> Option<Building> {
    let (kind, ground) = (parts[0].kind.clone(), parts[0].ground);
    let mut polys: Vec<Poly> = Vec::new();
    for p in parts {
        let kind = p.kind.as_ref().or(kind.as_ref());
        if kind.is_some_and(|k| SKIP.contains(&k.as_str())) {
            continue;
        }
        let mut shape = if !p.walls.is_empty() && !p.roofs.is_empty() {
            p.walls.into_iter().chain(p.roofs).collect()
        } else {
            p.solid
        };
        let top = shape.iter().flatten().flatten().map(|c| c[2]).fold(f64::MIN, f64::max);
        if let Some(g) = p.ground.or(ground).filter(|g| *g < top - 1.0) {
            for c in shape.iter_mut().flatten().flatten() {
                c[2] = c[2].max(g);
            }
        }
        polys.extend(shape);
    }
    for c in polys.iter_mut().flatten().flatten() {
        let (la, lo) = lv95_to_wgs84(c[0], c[1]);
        *c = [la, lo, c[2]];
    }
    (!polys.is_empty()).then_some(Building { polys })
}
