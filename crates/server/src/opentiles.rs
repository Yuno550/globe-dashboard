//! Open 3D building models published as fixed CityGML tiles in UTM metres,
//! turned into the same "E" squares as the providers in opencity.rs.
//!
//! - Berlin: "3D-Gebäudemodelle im Level of Detail 2 (LoD 2)" from the Geoportal
//!   Berlin (Senatsverwaltung für Stadtentwicklung, Bauen und Wohnen), 1 km tiles,
//!   each a zip holding CityGML in ETRS89 / UTM zone 33N (EPSG:25833), under
//!   Datenlizenz Deutschland – Zero – Version 2.0.
//! - Bavaria: "3D-Gebäudemodelle (LoD2)" from the Bayerische Vermessungsverwaltung,
//!   2 km tiles of plain CityGML in ETRS89 / UTM zone 32N (EPSG:25832), under
//!   CC BY 4.0 with the source line "Bayerische Vermessungsverwaltung – www.geodaten.bayern.de".
//!
//! Tiles are named by their south-west corner in whole kilometres.

use crate::citymodels::Building;

/// Where Berlin's tiles are listed (INSPIRE ATOM feed) and served.
pub const BERLIN_BASE: &str = "https://gdi.berlin.de/data/a_lod2/atom/";
/// Bavaria's tile host, as named in the state's own Metalink files.
pub const BAVARIA_BASE: &str = "https://download1.bayernwolke.de/a/lod2/citygml/";

/// One tiled provider's layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// UTM zone of the tiles' coordinates.
    pub zone: u32,
    /// Tile edge in kilometres.
    pub km: u32,
}

pub const BERLIN: Layout = Layout { zone: 33, km: 1 };
pub const BAVARIA: Layout = Layout { zone: 32, km: 2 };

// GRS80, the ellipsoid of ETRS89.
const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_222_101;
const K0: f64 = 0.9996;
const E0: f64 = 500_000.0;

struct Series {
    n: f64,
    big_a: f64,
    alpha: [f64; 3],
    beta: [f64; 3],
    delta: [f64; 3],
}

/// Krüger's series to third order in n (well under a millimetre on GRS80).
fn series() -> Series {
    let n = F / (2.0 - F);
    let (n2, n3) = (n * n, n * n * n);
    Series {
        n,
        big_a: A / (1.0 + n) * (1.0 + n2 / 4.0 + n2 * n2 / 64.0),
        alpha: [n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0, 13.0 * n2 / 48.0 - 3.0 * n3 / 5.0, 61.0 * n3 / 240.0],
        beta: [n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0, n2 / 48.0 + n3 / 15.0, 17.0 * n3 / 480.0],
        delta: [2.0 * n - 2.0 * n2 / 3.0 - 2.0 * n3, 7.0 * n2 / 3.0 - 8.0 * n3 / 5.0, 56.0 * n3 / 15.0],
    }
}

fn central_meridian(zone: u32) -> f64 {
    zone as f64 * 6.0 - 183.0
}

/// ETRS89 / UTM (northern hemisphere) easting and northing to latitude and longitude in degrees.
pub fn utm_to_wgs84(zone: u32, e: f64, n: f64) -> (f64, f64) {
    let s = series();
    let xi = n / (K0 * s.big_a);
    let eta = (e - E0) / (K0 * s.big_a);
    let (mut xp, mut ep) = (xi, eta);
    for (j, b) in s.beta.iter().enumerate() {
        let k = 2.0 * (j + 1) as f64;
        xp -= b * (k * xi).sin() * (k * eta).cosh();
        ep -= b * (k * xi).cos() * (k * eta).sinh();
    }
    let chi = (xp.sin() / ep.cosh()).asin();
    let mut phi = chi;
    for (j, d) in s.delta.iter().enumerate() {
        phi += d * (2.0 * (j + 1) as f64 * chi).sin();
    }
    let lam = central_meridian(zone).to_radians() + ep.sinh().atan2(xp.cos());
    (phi.to_degrees(), lam.to_degrees())
}

/// Latitude and longitude in degrees to ETRS89 / UTM easting and northing in a given zone.
pub fn wgs84_to_utm(zone: u32, lat: f64, lon: f64) -> (f64, f64) {
    let s = series();
    let (phi, dl) = (lat.to_radians(), (lon - central_meridian(zone)).to_radians());
    let c = 2.0 * s.n.sqrt() / (1.0 + s.n);
    let t = (phi.sin().atanh() - c * (c * phi.sin()).atanh()).sinh();
    let xp = t.atan2(dl.cos());
    let ep = (dl.sin() / (1.0 + t * t).sqrt()).atanh();
    let (mut x, mut y) = (ep, xp);
    for (j, a) in s.alpha.iter().enumerate() {
        let k = 2.0 * (j + 1) as f64;
        x += a * (k * xp).cos() * (k * ep).sinh();
        y += a * (k * xp).sin() * (k * ep).cosh();
    }
    (E0 + K0 * s.big_a * x, K0 * s.big_a * y)
}

/// The tiles (south-west corner in km, easting then northing) that a square touches.
pub fn tiles_for(l: Layout, s: f64, w: f64, dh: f64, dw: f64) -> Vec<(u32, u32)> {
    let pts = [(s, w), (s, w + dw), (s + dh, w), (s + dh, w + dw), (s, w + dw / 2.0), (s + dh, w + dw / 2.0)];
    let utm: Vec<(f64, f64)> = pts.iter().map(|&(a, b)| wgs84_to_utm(l.zone, a, b)).collect();
    let size = l.km as f64 * 1000.0;
    let lo = |v: f64| ((v / size).floor() as i64 * l.km as i64).max(0) as u32;
    let (e0, e1) = (lo(utm.iter().map(|p| p.0).fold(f64::MAX, f64::min)), lo(utm.iter().map(|p| p.0).fold(f64::MIN, f64::max)));
    let (n0, n1) = (lo(utm.iter().map(|p| p.1).fold(f64::MAX, f64::min)), lo(utm.iter().map(|p| p.1).fold(f64::MIN, f64::max)));
    let mut out = Vec::new();
    let mut e = e0;
    while e <= e1 {
        let mut n = n0;
        while n <= n1 {
            out.push((e, n));
            n += l.km;
        }
        e += l.km;
    }
    out
}

pub fn berlin_url(e: u32, n: u32) -> String {
    format!("{BERLIN_BASE}LoD2_{e}_{n}.zip")
}

pub fn bavaria_url(e: u32, n: u32) -> String {
    format!("{BAVARIA_BASE}{e}_{n}.gml")
}

/// The buildings in one tile's CityGML text, with every corner moved from UTM
/// metres (easting, northing, height) to latitude, longitude and height.
pub fn parse_utm(zone: u32, t: &str) -> Vec<Building> {
    let mut out = crate::citymodels::parse(t);
    for b in &mut out {
        for p in b.polys.iter_mut().flatten().flatten() {
            let (la, lo) = utm_to_wgs84(zone, p[0], p[1]);
            *p = [la, lo, p[2]];
        }
    }
    out.retain(|b| b.polys.iter().flatten().flatten().all(|p| p.iter().all(|v| v.is_finite())));
    out
}

/// The CityGML text inside one of Berlin's zips (every .gml or .xml member, joined).
pub fn unzip_gml(bytes: &[u8], max: usize) -> Result<String, String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "the tile wasn't a zip this app could read")?;
    let mut out = String::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|_| "the tile's zip was broken")?;
        let name = f.name().to_ascii_lowercase();
        if f.is_dir() || !(name.ends_with(".gml") || name.ends_with(".xml")) {
            continue;
        }
        if f.size() as usize > max || out.len() + f.size() as usize > max {
            return Err("the tile was too big".into());
        }
        let mut buf = Vec::with_capacity(f.size() as usize);
        (&mut f).take(max as u64 + 1).read_to_end(&mut buf).map_err(|_| "the tile's zip was broken")?;
        out.push_str(&String::from_utf8_lossy(&buf));
    }
    if out.is_empty() {
        return Err("the tile's zip held no CityGML".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Distance along the meridian from the equator, by plain numerical
    /// integration: an independent check of the series' scale.
    fn meridian_arc(lat: f64) -> f64 {
        let e2 = F * (2.0 - F);
        let m = |p: f64| A * (1.0 - e2) / (1.0 - e2 * p.sin().powi(2)).powf(1.5);
        let (steps, h) = (20_000, lat.to_radians() / 20_000.0);
        let mut sum = m(0.0) + m(lat.to_radians());
        for i in 1..steps {
            sum += m(i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
        }
        sum * h / 3.0
    }

    /// Snyder's transverse Mercator (USGS Professional Paper 1395, eq. 8-9, 8-10),
    /// a second, separately derived formula for points off the central meridian.
    fn snyder(zone: u32, lat: f64, lon: f64) -> (f64, f64) {
        let e2 = F * (2.0 - F);
        let ep2 = e2 / (1.0 - e2);
        let phi = lat.to_radians();
        let nn = A / (1.0 - e2 * phi.sin().powi(2)).sqrt();
        let t = phi.tan().powi(2);
        let c = ep2 * phi.cos().powi(2);
        let a = (lon - central_meridian(zone)).to_radians() * phi.cos();
        let m = meridian_arc(lat);
        let x = K0 * nn * (a + (1.0 - t + c) * a.powi(3) / 6.0 + (5.0 - 18.0 * t + t * t + 72.0 * c - 58.0 * ep2) * a.powi(5) / 120.0);
        let y = K0
            * (m + nn
                * phi.tan()
                * (a * a / 2.0
                    + (5.0 - t + 9.0 * c + 4.0 * c * c) * a.powi(4) / 24.0
                    + (61.0 - 58.0 * t + t * t + 600.0 * c - 330.0 * ep2) * a.powi(6) / 720.0));
        (E0 + x, y)
    }

    #[test]
    fn utm_matches_independent_formulas() {
        // On the central meridian the northing is the scaled meridian arc.
        for lat in [0.0, 47.5, 52.5] {
            let (e, n) = wgs84_to_utm(33, lat, 15.0);
            assert!((e - E0).abs() < 1e-6 && (n - K0 * meridian_arc(lat)).abs() < 0.001, "{lat}: {e} {n}");
        }
        // Berlin in zone 33 and Munich, Nuremberg and Passau in zone 32 (Passau
        // lies 4.5° east of zone 32's meridian, as Bavaria's own tiles do).
        for (z, la, lo) in [(33, 52.5163, 13.3777), (32, 48.1374, 11.5755), (32, 49.4521, 11.0767), (32, 48.5667, 13.4319)] {
            let (e, n) = wgs84_to_utm(z, la, lo);
            let (se, sn) = snyder(z, la, lo);
            let tol = if (lo - central_meridian(z)).abs() > 3.0 { 0.05 } else { 0.01 };
            assert!((e - se).abs() < tol && (n - sn).abs() < tol, "{la},{lo}: {e} {n} vs {se} {sn}");
            let (la2, lo2) = utm_to_wgs84(z, e, n);
            assert!((la2 - la).abs() < 1e-8 && (lo2 - lo).abs() < 1e-8, "round trip {la2} {lo2}");
        }
        // The Brandenburg Gate is in Berlin's tile 389_5819 and Munich's Marienplatz in Bavaria's 690_5334.
        let (e, n) = wgs84_to_utm(33, 52.5163, 13.3777);
        assert_eq!(((e / 1000.0).floor(), (n / 1000.0).floor()), (389.0, 5819.0), "{e} {n}");
        let (e, n) = wgs84_to_utm(32, 48.1374, 11.5755);
        assert_eq!(((e / 2000.0).floor() * 2.0, (n / 2000.0).floor() * 2.0), (690.0, 5334.0), "{e} {n}");
    }

    #[test]
    fn squares_map_to_their_tiles() {
        let (s, w, dh, dw) = (52.5, 13.375, 1.0 / 120.0, 1.0 / 80.0);
        let t = tiles_for(BERLIN, s, w, dh, dw);
        assert!((1..=4).contains(&t.len()), "{t:?}");
        assert!(t.contains(&(389, 5819)) || t.contains(&(390, 5819)) || t.iter().any(|x| x.1 == 5818), "{t:?}");
        for (e, n) in &t {
            assert!((370..=416).contains(e) && (5798..=5838).contains(n), "{e} {n}");
        }
        let b = tiles_for(BAVARIA, 48.1333, 11.5625, dh, dw);
        assert!(!b.is_empty() && b.len() <= 4 && b.iter().all(|(e, n)| e % 2 == 0 && n % 2 == 0), "{b:?}");
        assert!(b.contains(&(690, 5334)), "{b:?}");
        assert_eq!(berlin_url(392, 5819), "https://gdi.berlin.de/data/a_lod2/atom/LoD2_392_5819.zip");
        assert_eq!(bavaria_url(678, 5340), "https://download1.bayernwolke.de/a/lod2/citygml/678_5340.gml");
    }
}

/// TEMPORARY (removed before hand-off): run only on GitHub Actions, writes what
/// the real tiles look like into shots/ so it lands in the run's screenshot artifact.
#[cfg(test)]
mod live_probe {
    use super::*;
    use std::fmt::Write;

    fn counts(t: &str) -> String {
        let tags = [
            "<bldg:Building ",
            "<bldg:Building>",
            "<bldg:BuildingPart",
            "<bldg:lod2Solid",
            "<bldg:lod2MultiSurface",
            "<bldg:lod1Solid",
            "<bldg:RoofSurface",
            "<bldg:WallSurface",
            "<bldg:GroundSurface",
            "<bldg:ClosureSurface",
            "<gml:posList",
            "<gml:pos>",
            "<gml:pos ",
            "<gml:coordinates",
            "<gml:Polygon",
            "<gml:interior",
            "xlink:href",
            "srsName",
            "<core:cityObjectMember",
            "<cityObjectMember",
            "<Building ",
        ];
        tags.iter().map(|g| format!("{g:28} {}\n", t.matches(g).count())).collect()
    }

    fn report(name: &str, zone: u32, km: u32, e: u32, n: u32, t: &str, out: &mut String) {
        let _ = writeln!(out, "----- {name}: {} chars", t.len());
        let _ = writeln!(out, "{}", &t[..t.len().min(3000)]);
        if let Some(i) = t.find("<bldg:Building ") {
            let j = t[i..].find("</bldg:Building>").map(|j| i + j + 16).unwrap_or(t.len()).min(i + 6000);
            let _ = writeln!(out, "--- first building (cut):\n{}", &t[i..j]);
        }
        let _ = writeln!(out, "{}", counts(t));
        let start = std::time::Instant::now();
        let b = parse_utm(zone, t);
        let _ = writeln!(out, "parse_utm: {} buildings in {:?}", b.len(), start.elapsed());
        let (mut inside, mut polys) = (0, 0);
        for x in &b {
            polys += x.polys.len();
            let pts: Vec<&[f64; 3]> = x.polys.iter().flatten().flatten().collect();
            let k = pts.len() as f64;
            let (la, lo) = (pts.iter().map(|p| p[0]).sum::<f64>() / k, pts.iter().map(|p| p[1]).sum::<f64>() / k);
            let (ee, nn) = wgs84_to_utm(zone, la, lo);
            let size = km as f64 * 1000.0;
            if ee >= e as f64 * 1000.0 && ee < e as f64 * 1000.0 + size && nn >= n as f64 * 1000.0 && nn < n as f64 * 1000.0 + size {
                inside += 1;
            }
        }
        let _ = writeln!(out, "polygons {polys}; building middles inside tile {e}_{n}: {inside} of {}", b.len());
        if let Some(x) = b.first() {
            let _ = writeln!(out, "first building first corner (lat, lon, h): {:?}", x.polys[0][0][0]);
        }
    }

    #[test]
    fn live_probe_on_github_actions() {
        if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
            return;
        }
        let Ok(ws) = std::env::var("GITHUB_WORKSPACE") else { return };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut out = String::new();
        rt.block_on(async {
            let c = reqwest::Client::builder().user_agent("globe-dashboard (+https://github.com/Yuno550/globe-dashboard)").build().unwrap();
            let get = |u: String| {
                let c = c.clone();
                async move {
                    let t = std::time::Instant::now();
                    match c.get(&u).send().await {
                        Ok(r) => {
                            let st = r.status().as_u16();
                            let h = format!("{:?}", r.headers());
                            let b = r.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
                            (st, h, b, t.elapsed())
                        }
                        Err(e) => (0, e.to_string(), Vec::new(), t.elapsed()),
                    }
                }
            };
            // Berlin's tile list.
            let (st, _, b, _) = get("https://gdi.berlin.de/data/a_lod2/atom/0.atom".into()).await;
            let atom = String::from_utf8_lossy(&b).to_string();
            let names: Vec<&str> = atom.match_indices("LoD2_").map(|(i, _)| &atom[i..(i + 20).min(atom.len())]).collect();
            let _ = writeln!(
                out,
                "===== BERLIN ATOM {st}: {} bytes, {} tile names, first {:?}",
                b.len(),
                names.len(),
                &names[..names.len().min(5)]
            );
            for (e, n) in [(389u32, 5819u32), (392, 5820)] {
                let (st, h, b, took) = get(berlin_url(e, n)).await;
                let _ = writeln!(out, "===== BERLIN TILE {e}_{n}: status {st} bytes {} in {took:?}\n{h}", b.len());
                if st == 200 {
                    if let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(&b[..])) {
                        for i in 0..z.len() {
                            if let Ok(f) = z.by_index(i) {
                                let _ = writeln!(out, "  member {} {} bytes", f.name(), f.size());
                            }
                        }
                    }
                    match unzip_gml(&b, 400 << 20) {
                        Ok(t) => report("berlin", 33, 1, e, n, &t, &mut out),
                        Err(er) => {
                            let _ = writeln!(out, "unzip failed: {er}");
                        }
                    }
                }
            }
            for (e, n) in [(690u32, 5334u32), (678, 5340)] {
                let (st, h, b, took) = get(bavaria_url(e, n)).await;
                let _ = writeln!(out, "===== BAVARIA TILE {e}_{n}: status {st} bytes {} in {took:?}\n{h}", b.len());
                if st == 200 {
                    report("bavaria", 32, 2, e, n, &String::from_utf8_lossy(&b), &mut out);
                }
            }
            let (st, _, b, _) = get("https://download1.bayernwolke.de/a/lod2/citygml/1000_1000.gml".into()).await;
            let _ = writeln!(out, "===== BAVARIA missing tile: status {st} {:?}", String::from_utf8_lossy(&b[..b.len().min(200)]));
            let (st, _, b, _) = get("https://gdi.berlin.de/data/a_lod2/atom/LoD2_300_5000.zip".into()).await;
            let _ = writeln!(out, "===== BERLIN missing tile: status {st} {:?}", String::from_utf8_lossy(&b[..b.len().min(200)]));
            for u in [
                "https://geodaten.bayern.de/opengeodata/OpenDataDetail.html?pn=lod2",
                "https://www.geodaten.bayern.de/odd/m/3/html/nutzungsbedingungen.html",
            ] {
                let (st, _, b, _) = get(u.into()).await;
                let t = String::from_utf8_lossy(&b).to_string();
                let _ = writeln!(out, "===== {u}: status {st} {} bytes", b.len());
                for l in t.lines().filter(|l| {
                    let l = l.to_lowercase();
                    l.contains("lizenz")
                        || l.contains("cc by")
                        || l.contains("creative")
                        || l.contains("quellenvermerk")
                        || l.contains(".js\"")
                        || l.contains(".json")
                }) {
                    let _ = writeln!(out, "  {}", l.trim().chars().take(300).collect::<String>());
                }
            }
            let r = c.head("https://s-media.nyc.gov/agencies/oti/DA_WISE_GML.zip").send().await;
            let _ = writeln!(
                out,
                "===== NYC DoITT GML zip HEAD: {:?}",
                r.map(|r| (r.status().as_u16(), r.headers().get("content-length").cloned()))
            );
        });
        let dir = std::path::Path::new(&ws).join("shots");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("build3d-probe.txt"), &out);
        // Straight to the process's stderr, past the test harness's capture, so it shows in the job log.
        let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("\nBUILD3D-PROBE-START\n{out}\nBUILD3D-PROBE-END\n").as_bytes());
    }
}
