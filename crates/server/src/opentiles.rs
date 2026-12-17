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
//! - Brandenburg: "3D-Gebäudemodelle LoD2" from the Landesvermessung und
//!   Geobasisinformation Brandenburg (LGB), 1 km zipped CityGML tiles in ETRS89 /
//!   UTM zone 33N, under Datenlizenz Deutschland – Namensnennung – Version 2.0,
//!   credit "© GeoBasis-DE/LGB, dl-de/by-2-0".
//! - Mecklenburg-Vorpommern: LoD2 buildings from the Landesamt für innere
//!   Verwaltung M-V (LAiV), 2 km zipped CityGML tiles in ETRS89 / UTM zone 33N
//!   named in its INSPIRE ATOM feed, under CC BY 4.0, credit "© GeoBasis-DE/M-V"
//!   and the year of the data delivery.
//!
//! Tiles are named by their south-west corner in whole kilometres.

use crate::citymodels::Building;

/// Where Berlin's tiles are listed (INSPIRE ATOM feed) and served.
pub const BERLIN_BASE: &str = "https://gdi.berlin.de/data/a_lod2/atom/";
/// Bavaria's two tile hosts, as named for every tile in the state's own Metalink files.
pub const BAVARIA_BASE: &str = "https://download1.bayernwolke.de/a/lod2/citygml/";
pub const BAVARIA_MIRROR: &str = "https://download2.bayernwolke.de/a/lod2/citygml/";
/// Brandenburg's tile folder on the LGB's open data server.
pub const BRANDENBURG_BASE: &str = "https://data.geobasis-bb.de/geobasis/daten/3d_gebaeude/lod2_gml/";
/// M-V's tile download, as named for every tile in its ATOM dataset feed
/// (https://www.geodaten-mv.de/dienste/gebaeude_atom).
pub const MV_BASE: &str = "https://www.geodaten-mv.de/dienste/gebaeude_download?index=0&dataset=8397b554-5cb9-4274-8be8-c20490d9a6e8&file=";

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
pub const BRANDENBURG: Layout = Layout { zone: 33, km: 1 };
pub const MV: Layout = Layout { zone: 33, km: 2 };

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

/// The same tile at both of Bavaria's hosts.
pub fn bavaria_urls(e: u32, n: u32) -> Vec<String> {
    vec![bavaria_url(e, n), format!("{BAVARIA_MIRROR}{e}_{n}.gml")]
}

/// Brandenburg's tiles: "lod2_33" then the easting and northing in km ("lod2_33368-5806.zip").
pub fn brandenburg_url(e: u32, n: u32) -> String {
    format!("{BRANDENBURG_BASE}lod2_33{e}-{n}.zip")
}

/// M-V's tiles: "lod2_33_" easting "_" northing "_2_gml.zip", both even km.
pub fn mv_url(e: u32, n: u32) -> String {
    format!("{MV_BASE}lod2_33_{e}_{n}_2_gml.zip")
}

/// The newest year in a tile's creation dates (`<core:creationDate>2024-05-02`), which
/// M-V's credit line carries.
pub fn newest_year(t: &str) -> Option<u32> {
    let mut best = None;
    let mut at = 0;
    while let Some(i) = t[at..].find("creationDate>").map(|i| i + at + 13) {
        at = i;
        if let Some(y) = t.get(i..i + 4).and_then(|y| y.parse::<u32>().ok()).filter(|y| (1990..=2100).contains(y)) {
            best = best.max(Some(y));
        }
    }
    best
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
        assert_eq!(
            bavaria_urls(678, 5340),
            [
                "https://download1.bayernwolke.de/a/lod2/citygml/678_5340.gml",
                "https://download2.bayernwolke.de/a/lod2/citygml/678_5340.gml"
            ]
        );
    }

    /// One building laid out the way the AdV LoD2-DE tiles of Brandenburg and M-V
    /// are (UTM 33 metres, a lod2Solid made of links to the boundedBy surfaces, a
    /// gable roof in two halves), cut down to a ground face, one wall and the roof.
    const LOD2_DE: &str = r##"<core:cityObjectMember>
<bldg:Building gml:id="DEBBAL0000xyz">
<core:creationDate>2023-04-12</core:creationDate>
<bldg:roofType>3100</bldg:roofType>
<bldg:measuredHeight uom="urn:adv:uom:m">9.4</bldg:measuredHeight>
<bldg:lod2Solid><gml:Solid srsName="urn:adv:crs:ETRS89_UTM33*DE_DHHN2016_NH" srsDimension="3"><gml:exterior><gml:CompositeSurface>
<gml:surfaceMember xlink:href="#P1"/><gml:surfaceMember xlink:href="#P2"/><gml:surfaceMember xlink:href="#P3"/><gml:surfaceMember xlink:href="#P4"/>
</gml:CompositeSurface></gml:exterior></gml:Solid></bldg:lod2Solid>
<bldg:boundedBy><bldg:GroundSurface gml:id="G1"><bldg:lod2MultiSurface><gml:MultiSurface><gml:surfaceMember><gml:Polygon gml:id="P1"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">368290.0 5806240.0 32.0 368290.0 5806250.0 32.0 368300.0 5806250.0 32.0 368300.0 5806240.0 32.0 368290.0 5806240.0 32.0</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:GroundSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:WallSurface gml:id="W1"><bldg:lod2MultiSurface><gml:MultiSurface><gml:surfaceMember><gml:Polygon gml:id="P2"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">368290.0 5806240.0 32.0 368300.0 5806240.0 32.0 368300.0 5806240.0 38.0 368290.0 5806240.0 38.0 368290.0 5806240.0 32.0</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:WallSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:RoofSurface gml:id="R1"><bldg:lod2MultiSurface><gml:MultiSurface><gml:surfaceMember><gml:Polygon gml:id="P3"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">368290.0 5806240.0 38.0 368300.0 5806240.0 38.0 368300.0 5806245.0 41.4 368290.0 5806245.0 41.4 368290.0 5806240.0 38.0</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:RoofSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:RoofSurface gml:id="R2"><bldg:lod2MultiSurface><gml:MultiSurface><gml:surfaceMember><gml:Polygon gml:id="P4"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">368290.0 5806245.0 41.4 368300.0 5806245.0 41.4 368300.0 5806250.0 38.0 368290.0 5806250.0 38.0 368290.0 5806245.0 41.4</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:RoofSurface></bldg:boundedBy>
</bldg:Building>
</core:cityObjectMember>"##;

    #[test]
    fn brandenburg_and_mv_tiles_are_named_and_read() {
        let (dh, dw) = (1.0 / 120.0, 1.0 / 80.0);
        // Potsdam (Sanssouci side of the centre) is in Brandenburg's tile 368-5806.
        let (e, n) = wgs84_to_utm(33, 52.3906, 13.0645);
        assert_eq!(((e / 1000.0).floor(), (n / 1000.0).floor()), (368.0, 5806.0), "{e} {n}");
        let t = tiles_for(BRANDENBURG, 52.3833, 13.0625, dh, dw);
        assert!(t.contains(&(368, 5806)) && t.len() <= 4, "{t:?}");
        assert_eq!(brandenburg_url(368, 5806), "https://data.geobasis-bb.de/geobasis/daten/3d_gebaeude/lod2_gml/lod2_33368-5806.zip");
        // The first tile in M-V's ATOM feed, lod2_33_206_5920_2_gml.zip, has the bbox
        // "53.34724100070755 10.580527823872094 53.366273213606554 10.61234025687867":
        // the 2 km square from (206 km, 5920 km) in UTM 33 gives the same box.
        let corners = [(206_000.0, 5_920_000.0), (208_000.0, 5_920_000.0), (206_000.0, 5_922_000.0), (208_000.0, 5_922_000.0)]
            .map(|(e, n)| utm_to_wgs84(33, e, n));
        let lat = |f: fn(f64, f64) -> f64| corners.iter().map(|c| c.0).fold(corners[0].0, f);
        let lon = |f: fn(f64, f64) -> f64| corners.iter().map(|c| c.1).fold(corners[0].1, f);
        for (got, want) in [
            (lat(f64::min), 53.347_241_000_707_55),
            (lon(f64::min), 10.580_527_823_872_094),
            (lat(f64::max), 53.366_273_213_606_554),
            (lon(f64::max), 10.612_340_256_878_67),
        ] {
            assert!((got - want).abs() < 1e-7, "{got} vs {want}");
        }
        // Rostock's centre falls in an even 2 km tile.
        let r = tiles_for(MV, 54.0833, 12.1375, dh, dw);
        assert!(!r.is_empty() && r.len() <= 4 && r.iter().all(|(e, n)| e % 2 == 0 && n % 2 == 0), "{r:?}");
        assert!(r.contains(&(312, 5996)), "{r:?}");
        assert_eq!(
            mv_url(206, 5920),
            "https://www.geodaten-mv.de/dienste/gebaeude_download?index=0&dataset=8397b554-5cb9-4274-8be8-c20490d9a6e8&file=lod2_33_206_5920_2_gml.zip"
        );
        // One AdV LoD2-DE building: the ground face goes, one wall and two roof halves stay.
        let b = parse_utm(33, LOD2_DE);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].polys.len(), 3, "wall and two roof halves");
        let p = b[0].polys[0][0][0];
        assert!((p[0] - 52.3906).abs() < 0.001 && (p[1] - 13.0645).abs() < 0.001 && p[2] == 32.0, "{p:?}");
        assert_eq!(newest_year(LOD2_DE), Some(2023));
        assert_eq!(newest_year("<core:creationDate>2021-01-01</core:creationDate><core:creationDate>2024-07-30"), Some(2024));
        assert_eq!(newest_year("no dates"), None);
    }
}
