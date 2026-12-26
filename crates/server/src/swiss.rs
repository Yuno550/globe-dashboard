//! Zurich's buildings: swissBUILDINGS3D 3.0 Beta from the Federal Office of Topography
//! swisstopo, real roofs and walls (LoD2). Free to use, change and pass on, commercially
//! too, as long as the source is named (swisstopo's terms for free geodata: "© swisstopo").
//!
//! The data comes as map sheets of 4375 m by 3000 m, listed by swisstopo's download
//! service (STAC, data.geo.admin.ch), each a zip holding one CityGML file in Swiss
//! metres (LV95, heights LN02). Central Zurich's sheet is about 260 MB zipped and 2.5 GB
//! unpacked, so it is read as a stream, keeping only the buildings near the square.

use std::io::{BufRead, Read};

use crate::citymodels::Building;

pub const ITEMS: &str = "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissbuildings3d_3_0/items";
/// The only folder sheets may come from.
pub const FILES: &str = "https://data.geo.admin.ch/ch.swisstopo.swissbuildings3d_3_0/";
/// What a square answers while its sheet isn't saved and the person hasn't asked for the download.
pub const ASK: &str = "swisstopo's map sheet is a big download; the page asks first";
/// The longest run of the file up to one ">" (a ring of corners is a few KB).
const MAX_RUN: u64 = 16 * 1024 * 1024;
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
    pts.map(|(la, lo)| wgs84_to_lv95(la, lo))
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, (e, n)| [b[0].min(e), b[1].min(n), b[2].max(e), b[3].max(n)])
}

/// A square of latitude and longitude as the LV95 box around it.
pub fn square95(s: f64, w: f64, dh: f64, dw: f64) -> Box95 {
    around([(s, w), (s, w + dw), (s + dh, w), (s + dh, w + dw)].into_iter())
}

/// The address that lists the sheets touching a square.
pub fn list_url(s: f64, w: f64, dh: f64, dw: f64) -> String {
    format!("{ITEMS}?bbox={w:.6},{s:.6},{:.6},{:.6}&limit=100", w + dw, s + dh)
}

/// True when the list of sheets was full and names another page.
pub fn list_cut(v: &serde_json::Value) -> bool {
    let list = |k: &str| v.get(k).and_then(|x| x.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    list("features").len() >= 100 && list("links").iter().any(|l| l.get("rel").and_then(|r| r.as_str()) == Some("next"))
}

/// One sheet's name ("2025_1091-41") and file.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub url: String,
}

/// The newest CityGML file of every sheet that really reaches into the square (sheets
/// are square to the Swiss grid, so their boxes in degrees overlap a little).
pub fn sheets(v: &serde_json::Value, square: Box95) -> Vec<Sheet> {
    let mut best: Vec<(&str, u32, Sheet)> = Vec::new();
    for f in v.get("features").and_then(|f| f.as_array()).into_iter().flatten() {
        // "swissbuildings3d_3_0_2025_1091-41"; the yearly files of the whole country have no sheet number.
        let Some(name) = f.get("id").and_then(|i| i.as_str()).and_then(|i| i.strip_prefix("swissbuildings3d_3_0_")) else { continue };
        let Some((year, sheet)) = name.split_once('_') else { continue };
        let Ok(year) = year.parse::<u32>() else { continue };
        if !sheet.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            continue;
        }
        let corners = f.pointer("/geometry/coordinates/0").and_then(|c| c.as_array()).into_iter().flatten();
        let b = around(corners.filter_map(|p| Some((p.get(1)?.as_f64()?, p.get(0)?.as_f64()?))));
        // A metre of play for the conversion's own error.
        if b[0] + 1.0 >= square[2] || b[2] - 1.0 <= square[0] || b[1] + 1.0 >= square[3] || b[3] - 1.0 <= square[1] {
            continue;
        }
        let url = f
            .get("assets")
            .and_then(|a| a.as_object())
            .into_iter()
            .flatten()
            .filter_map(|(_, a)| a.get("href").and_then(|h| h.as_str()))
            .find(|h| h.starts_with(FILES) && h.ends_with(".citygml.zip") && !h.contains(".."));
        let Some(url) = url else { continue };
        let found = Sheet { name: name.to_string(), url: url.to_string() };
        match best.iter_mut().find(|(s, ..)| *s == sheet) {
            Some(old) if old.1 < year => *old = (sheet, year, found),
            Some(_) => {}
            None => best.push((sheet, year, found)),
        }
    }
    best.into_iter().map(|(_, _, s)| s).collect()
}

/// Opens a zipped sheet; half a file or a web page is an error.
pub fn open_zip(file: std::fs::File) -> Result<zip::ZipArchive<std::io::BufReader<std::fs::File>>, String> {
    zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| "swisstopo's sheet wasn't a zip this app could read".into())
}

/// The buildings near the square in a zipped sheet.
pub fn read_zip(file: std::fs::File, square: Box95) -> Result<Vec<(String, Building)>, String> {
    let mut z = open_zip(file)?;
    let mut out = Vec::new();
    let mut seen = false;
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|_| "swisstopo's sheet was a broken zip")?;
        if !f.name().to_ascii_lowercase().ends_with(".gml") {
            continue;
        }
        seen = true;
        out.extend(read(std::io::BufReader::with_capacity(1 << 18, f), square)?);
    }
    if !seen {
        return Err("swisstopo's sheet held no CityGML".into());
    }
    Ok(out)
}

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
        let n = r.by_ref().take(MAX_RUN).read_until(b'>', &mut tok).map_err(|_| "swisstopo's sheet broke off")?;
        if n == 0 {
            break;
        }
        if n as u64 == MAX_RUN {
            return Err("swisstopo's sheet wasn't CityGML this app could read".into());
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
            b"gen:stringAttribute" | b"gen:doubleAttribute" | b"gen:intAttribute" => {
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
    let n: Option<Vec<f64>> =
        std::str::from_utf8(t).ok()?.split_ascii_whitespace().map(|x| x.parse().ok().filter(|v: &f64| v.is_finite())).collect();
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
        let mut shape = if !p.walls.is_empty() && !p.roofs.is_empty() { p.walls.into_iter().chain(p.roofs).collect() } else { p.solid };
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

#[cfg(test)]
mod tests {
    use super::*;

    /// One whole building of the 2025 sheet 1091-41 (central Zurich), as swisstopo sends it.
    const REAL: &str = include_str!("testdata/swissbuildings_zurich.gml");
    const EVERYWHERE: Box95 = [2_400_000.0, 1_000_000.0, 2_900_000.0, 1_400_000.0];

    #[test]
    fn swiss_metres_match_swisstopos_own_corners() {
        // The corners of sheet 1091-41 as the STAC answer gives them: 4375 m by 3000 m.
        for (la, lo, e, n) in [
            (47.3778253, 8.5145202, 2_681_250.0, 1_248_000.0),
            (47.350845, 8.5139758, 2_681_250.0, 1_245_000.0),
            (47.3502913, 8.5718715, 2_685_625.0, 1_245_000.0),
            (47.3772713, 8.5724451, 2_685_625.0, 1_248_000.0),
        ] {
            let (e2, n2) = wgs84_to_lv95(la, lo);
            assert!((e2 - e).abs() < 1.0 && (n2 - n).abs() < 1.0, "{e2} {n2}");
            let (la2, lo2) = lv95_to_wgs84(e, n);
            assert!((la2 - la).abs() < 1e-5 && (lo2 - lo).abs() < 1e-5, "{la2} {lo2}");
        }
    }

    #[test]
    fn a_real_building_is_read_once_and_cut_at_the_ground() {
        let b = read(REAL.as_bytes(), EVERYWHERE).unwrap();
        assert_eq!(b.len(), 1);
        let (id, b) = &b[0];
        assert!(id.starts_with("ID_"), "{id}");
        // The walls and roofs only: not the ground, and not the solid that repeats them all.
        let count =
            |a: &str, z: &str| REAL.split(a).skip(1).map(|t| t.split(z).next().unwrap().matches("<gml:Polygon").count()).sum::<usize>();
        let want = count("<bldg:WallSurface", "</bldg:WallSurface") + count("<bldg:RoofSurface", "</bldg:RoofSurface");
        assert_eq!(b.polys.len(), want);
        assert!(want > 0 && want < REAL.matches("<gml:Polygon").count());
        // From the ground height up, the building is as tall as swisstopo measured it.
        let num = |a: &str| -> f64 {
            REAL.split(a).nth(1).unwrap().split('>').nth(1).unwrap().split('<').next().unwrap().trim().parse().unwrap()
        };
        let ground: f64 = REAL
            .split("\"GELAENDEPUNKT\"")
            .nth(1)
            .unwrap()
            .split("<gen:value>")
            .nth(1)
            .unwrap()
            .split('<')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let z = || b.polys.iter().flatten().flatten().map(|p| p[2]);
        let (lo, hi) = (z().fold(f64::MAX, f64::min), z().fold(f64::MIN, f64::max));
        assert_eq!(lo, ground);
        assert!((hi - lo - num("<bldg:measuredHeight")).abs() < 0.05, "{hi} {lo}");
        let p = b.polys[0][0][0];
        assert!((47.34..47.39).contains(&p[0]) && (8.50..8.59).contains(&p[1]), "{p:?}");
    }

    #[test]
    fn far_canopies_and_cut_files() {
        // A square elsewhere in the city keeps nothing of it.
        assert!(read(REAL.as_bytes(), square95(47.42, 8.45, 1.0 / 120.0, 1.0 / 80.0)).unwrap().is_empty());
        // A canopy is a roof with nothing under it.
        let canopy = REAL.replace("Gebaeude Einzelhaus", "Flugdach");
        assert_ne!(canopy, REAL);
        assert!(read(canopy.as_bytes(), EVERYWHERE).unwrap().is_empty());
        // A sheet that stops half way is an error, not a short list.
        assert!(read(&REAL.as_bytes()[..REAL.len() - 40], EVERYWHERE).is_err());
        // Nor is a file that never closes a tag read into memory whole.
        assert!(read(std::io::BufReader::new(std::io::repeat(b'x')), EVERYWHERE).is_err());
        // An attribute with no value doesn't hand its name to the next one.
        let bare = REAL
            .replacen("<gen:value>Gebaeude Einzelhaus</gen:value>", "", 1)
            .replacen("<gen:stringAttribute name=\"GRUND_AENDERUNG\">", "<gen:intAttribute name=\"GRUND_AENDERUNG\">", 1)
            .replacen("Verbessert", "Flugdach", 1);
        assert_ne!(bare, REAL);
        assert_eq!(read(bare.as_bytes(), EVERYWHERE).unwrap().len(), 1);
        // A part without a kind or ground of its own takes the building's.
        let part = REAL
            .replacen("<bldg:lod2Solid>", "<bldg:consistsOfBuildingPart><bldg:BuildingPart><bldg:lod2Solid>", 1)
            .replace("</bldg:Building>", "</bldg:BuildingPart></bldg:consistsOfBuildingPart></bldg:Building>");
        let (a, b) = (read(REAL.as_bytes(), EVERYWHERE).unwrap(), read(part.as_bytes(), EVERYWHERE).unwrap());
        assert_eq!(a[0].1.polys, b[0].1.polys);
    }

    #[test]
    fn newest_sheets_that_reach_the_square() {
        // The STAC answer for a spot by the Grossmünster, cut to the fields read here.
        let item = |id: &str, corners: serde_json::Value, files: &[&str]| {
            let assets: serde_json::Map<String, serde_json::Value> = files
                .iter()
                .map(|k| (format!("{id}_2056_5728.{k}"), serde_json::json!({"href": format!("{FILES}{id}/{id}_2056_5728.{k}")})))
                .collect();
            serde_json::json!({"id": id, "geometry": {"type": "Polygon", "coordinates": [corners]}, "assets": assets})
        };
        let c41 = serde_json::json!([
            [8.5145202, 47.3778253],
            [8.5139758, 47.350845],
            [8.5718715, 47.3502913],
            [8.5724451, 47.3772713],
            [8.5145202, 47.3778253]
        ]);
        let c23 = serde_json::json!([
            [8.5150651, 47.4048054],
            [8.5730194, 47.4042511],
            [8.5724451, 47.3772713],
            [8.5145202, 47.3778253],
            [8.5150651, 47.4048054]
        ]);
        let all = serde_json::json!([[5.22, 45.32], [11.25, 45.32], [11.25, 48.24], [5.22, 48.24], [5.22, 45.32]]);
        let v = serde_json::json!({"features": [
            item("swissbuildings3d_3_0_2019_1091-41", c41.clone(), &["citygml.zip", "dwg.zip", "gdb.zip"]),
            item("swissbuildings3d_3_0_2025", all, &["gdb.zip"]),
            item("swissbuildings3d_3_0_2025_1091-41", c41, &["citygml.zip", "dwg.zip", "gdb.zip"]),
            item("swissbuildings3d_3_0_2016_1091-23", c23.clone(), &["dwg.zip", "gdb.zip"]),
            item("swissbuildings3d_3_0_2019_1091-23", c23, &["citygml.zip"]),
        ]});
        let (dh, dw) = (1.0 / 120.0, 1.0 / 80.0);
        let names = |s: f64, w: f64| sheets(&v, square95(s, w, dh, dw)).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names(47.366_666_667, 8.5375), ["2025_1091-41"]);
        assert_eq!(names(47.375, 8.5375), ["2025_1091-41", "2019_1091-23"]);
        assert_eq!(names(47.383_333_333, 8.5375), ["2019_1091-23"]);
        assert_eq!(
            sheets(&v, square95(47.366_666_667, 8.5375, dh, dw))[0].url,
            "https://data.geo.admin.ch/ch.swisstopo.swissbuildings3d_3_0/swissbuildings3d_3_0_2025_1091-41/swissbuildings3d_3_0_2025_1091-41_2056_5728.citygml.zip"
        );
        // Five items are the whole list, whatever its links say; a full page with a next one is not.
        assert!(!list_cut(&v));
        let page = |n: usize, rel: &str| serde_json::json!({"features": vec![0; n], "links": [{"rel": rel}]});
        assert!(list_cut(&page(100, "next")) && !list_cut(&page(100, "self")) && !list_cut(&page(5, "next")));
        // A file anywhere else is never fetched.
        let moved: serde_json::Value = serde_json::from_str(&v.to_string().replace("data.geo.admin.ch", "example.com")).unwrap();
        assert!(sheets(&moved, square95(47.366_666_667, 8.5375, dh, dw)).is_empty());
        assert_eq!(list_url(47.375, 8.5375, dh, dw), format!("{ITEMS}?bbox=8.537500,47.375000,8.550000,47.383333&limit=100"));
    }
}
