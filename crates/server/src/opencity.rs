//! Open 3D building models outside Japan, read through the providers' own
//! public APIs (CityGML or CityJSON) and turned into the same "GCM1" squares as PLATEAU.
//!
//! - North Rhine-Westphalia, Germany (Cologne, Düsseldorf, Dortmund, Essen, Bonn
//!   and the rest of the state): LoD2 buildings from Geobasis NRW's OGC API,
//!   under Datenlizenz Deutschland – Zero – Version 2.0.
//! - The Netherlands: 3DBAG (LoD2.2 buildings for the whole country) from its
//!   OGC API, under CC BY 4.0.
//!
//! - Berlin (Geoportal Berlin, dl-de/zero-2-0) and Bavaria (Bayerische
//!   Vermessungsverwaltung, CC BY 4.0): LoD2 CityGML tiles in UTM; see opentiles.rs.
//! - Brandenburg (Potsdam, Cottbus, Frankfurt (Oder); GeoBasis-DE/LGB,
//!   dl-de/by-2-0) and Mecklenburg-Vorpommern (Rostock, Schwerin, Stralsund,
//!   Greifswald; GeoBasis-DE/M-V, CC BY 4.0): LoD2 CityGML tiles in UTM 33, also
//!   in opentiles.rs.
//! - New York City (NYC Open Data, OTI building footprints with roof heights) and
//!   San Francisco (DataSF building footprints with LiDAR heights, PDDL 1.0):
//!   footprints stood up as blocks; see footprints.rs.
//! - Hong Kong: the Lands Department's building footprints with base and top
//!   heights, from the CSDI Portal's WFS (free reuse with credit under the
//!   portal's terms), raised into blocks; see opencity_hk.rs.
//! - France (IGN BD TOPO, Licence Ouverte 2.0) and Melbourne (City of Melbourne
//!   2023 Building Footprints, CC BY 4.0): footprints with heights stood up as
//!   blocks; and Boston (City of Boston, PDDL 1.0) and Edmonton (City of
//!   Edmonton Open Data Terms of Use), the same way; see footprints_world.rs.
//! - Vienna (City of Vienna Baukörpermodell building parts with eaves heights,
//!   CC BY 4.0): stood up as blocks the same way; see footprints_eu.rs.
//! - Belo Horizonte, Brazil (the city's building footprints with surveyed heights,
//!   Creative Commons Attribution): the same way; see footprints_south.rs.
//! - Zurich (swisstopo swissBUILDINGS3D 3.0 Beta, free use with the source named):
//!   real roofs and walls from zipped CityGML map sheets; see swiss.rs.
//!
//! These squares use their own grid, the same size as a JIS third mesh
//! (30" of latitude by 45" of longitude), named "E" plus ten digits.

use crate::citymodels::Building;
use serde_json::Value;

/// One open model provider outside Japan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Nrw,
    Bag,
    Berlin,
    Bavaria,
    Brandenburg,
    Mv,
    Nyc,
    Sf,
    Hk,
    France,
    Melbourne,
    Boston,
    Edmonton,
    Vienna,
    BeloHorizonte,
    Zurich,
}

pub struct ProviderInfo {
    pub provider: Provider,
    pub key: &'static str,
    pub label: &'static str,
    pub source: &'static str,
    pub credit: &'static str,
    pub license: &'static str,
    pub license_url: &'static str,
    pub url: &'static str,
    /// Boxes (south, west, north, east in degrees) where the provider has buildings.
    pub area: &'static [[f64; 4]],
}

pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo {
        provider: Provider::Nrw,
        key: "citymodels-nrw",
        label: "3D city models (Geobasis NRW, Germany)",
        source: "NRW",
        credit: "3D-Gebäudemodelle LoD2: Bezirksregierung Köln, Geobasis NRW, Datenlizenz Deutschland – Zero – Version 2.0 (dl-de/zero-2-0). Converted into simple 3D meshes by this app.",
        license: "Datenlizenz Deutschland – Zero – Version 2.0 (dl-de/zero-2-0)",
        license_url: "https://www.govdata.de/dl-de/zero-2-0",
        url: "https://ogc-api.nrw.de/3dg/v1/collections/building",
        area: &[[50.32, 5.86, 52.54, 9.47]],
    },
    ProviderInfo {
        provider: Provider::Bag,
        key: "citymodels-nl",
        label: "3D city models (3DBAG, Netherlands)",
        source: "3DBAG",
        credit: "3DBAG by 3DGI and the 3D geoinformation research group, TU Delft (CC BY 4.0), built from the Dutch BAG and AHN. Converted into simple 3D meshes by this app.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        url: "https://api.3dbag.nl/collections/pand",
        // Two boxes, so Cologne and Aachen (east of Dutch Limburg) stay out.
        area: &[[50.75, 3.35, 51.5, 6.23], [51.5, 3.35, 53.56, 7.23]],
    },
    ProviderInfo {
        provider: Provider::Berlin,
        key: "citymodels-berlin",
        label: "3D city models (Geoportal Berlin, Germany)",
        source: "BERLIN",
        credit: "3D-Gebäudemodelle LoD2: Geoportal Berlin, Senatsverwaltung für Stadtentwicklung, Bauen und Wohnen, Datenlizenz Deutschland – Zero – Version 2.0 (dl-de/zero-2-0). Converted into simple 3D meshes by this app.",
        license: "Datenlizenz Deutschland – Zero – Version 2.0 (dl-de/zero-2-0)",
        license_url: "https://www.govdata.de/dl-de/zero-2-0",
        url: "https://gdi.berlin.de/data/a_lod2/atom/0.atom",
        area: &[[52.33, 13.08, 52.68, 13.77]],
    },
    ProviderInfo {
        provider: Provider::Bavaria,
        key: "citymodels-bavaria",
        label: "3D city models (Bayerische Vermessungsverwaltung, Germany)",
        source: "BAYERN",
        credit: "3D-Gebäudemodelle (LoD2): Bayerische Vermessungsverwaltung – www.geodaten.bayern.de, CC BY 4.0. Converted into simple 3D meshes by this app (data changed).",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        url: "https://geodaten.bayern.de/opengeodata/OpenDataDetail.html?pn=lod2",
        // Bavaria in four boxes; tiles that don't exist (outside the state) are simply missing.
        area: &[[47.27, 9.53, 48.0, 13.1], [48.0, 9.95, 49.0, 13.84], [49.0, 8.97, 49.8, 13.0], [49.8, 8.97, 50.57, 12.3]],
    },
    ProviderInfo {
        provider: Provider::Brandenburg,
        key: "citymodels-brandenburg",
        label: "3D city models (GeoBasis-DE/LGB, Brandenburg, Germany)",
        source: "BRANDENBURG",
        credit: "3D-Gebäudemodelle LoD2: © GeoBasis-DE/LGB, dl-de/by-2-0 (Daten geändert: converted into simple 3D meshes by this app).",
        license: "Datenlizenz Deutschland – Namensnennung – Version 2.0 (dl-de/by-2-0)",
        license_url: "https://www.govdata.de/dl-de/by-2-0",
        url: "https://data.geobasis-bb.de/geobasis/daten/3d_gebaeude/lod2_gml/",
        // Brandenburg in two boxes (the north-west reaches past 12° E, the south-east to the Neisse).
        // Berlin's box lies inside; its squares ask both, and Brandenburg has no tiles there.
        area: &[[52.6, 11.26, 53.56, 14.5], [51.35, 12.2, 52.6, 14.77]],
    },
    ProviderInfo {
        provider: Provider::Mv,
        key: "citymodels-mv",
        label: "3D city models (GeoBasis-DE/M-V, Mecklenburg-Vorpommern, Germany)",
        source: "MV",
        credit: "3D-Gebäudemodelle LoD2: © GeoBasis-DE/M-V (year of the data delivery), CC BY 4.0. Converted into simple 3D meshes by this app (data changed).",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        url: "https://www.geodaten-mv.de/dienste/gebaeude_atom",
        // Mecklenburg-Vorpommern in two boxes, so Lübeck (west of 11° E, north of 53.8° N) stays out.
        area: &[[53.1, 10.58, 53.8, 11.0], [53.1, 11.0, 54.7, 14.43]],
    },
    ProviderInfo {
        provider: Provider::Nyc,
        key: "citymodels-nyc",
        label: "3D buildings (NYC Open Data building footprints, New York City)",
        source: "NYC",
        credit: "Source: NYC Open Data, \"BUILDING\" building footprints (dataset 5zhs-2jue) by the NYC Office of Technology and Innovation, version as fetched (fetch date). Changed by this app: each footprint stood up as a simple block from its ground elevation to its roof height.",
        license: "NYC Open Data: no restrictions on use (NYC Admin. Code § 23-502(d)); source, version and changes named",
        license_url: "https://codelibrary.amlegal.com/codes/newyorkcity/latest/NYCadmin/0-0-0-204577",
        url: "https://data.cityofnewyork.us/d/5zhs-2jue",
        // Manhattan, the Bronx, Queens and Brooklyn; then Staten Island and Bay Ridge (west of 74.03° W, south of 40.65° N, so Jersey City stays out).
        area: &[[40.54, -74.03, 40.92, -73.69], [40.49, -74.26, 40.65, -74.03]],
    },
    ProviderInfo {
        provider: Provider::Sf,
        key: "citymodels-sf",
        label: "3D buildings (DataSF building footprints, San Francisco)",
        source: "SF",
        credit: "Building Footprints: City and County of San Francisco, DataSF (ODC PDDL 1.0), with LiDAR ground and building heights. Stood up as simple blocks by this app.",
        license: "Open Data Commons Public Domain Dedication and License (PDDL) 1.0",
        license_url: "https://opendatacommons.org/licenses/pddl/1-0/",
        url: "https://data.sf.gov/d/ynuv-fyni",
        area: &[[37.70, -122.52, 37.84, -122.35]],
    },
    ProviderInfo {
        provider: Provider::Hk,
        key: "citymodels-hk",
        label: "3D buildings (Lands Department, Hong Kong)",
        source: "HK",
        credit: "Buildings: Lands Department, The Government of the Hong Kong SAR, from the CSDI Portal (portal.csdi.gov.hk); the Government and the relevant organisations own the intellectual property rights. Footprints raised to their recorded top heights by this app (data changed).",
        license: "CSDI Portal terms of use: free for commercial and non-commercial use, with the Government and the CSDI Portal named as the source",
        license_url: "https://portal.csdi.gov.hk/csdi-webpage/doc/TNC",
        url: "https://data.gov.hk/en-data/dataset/hk-landsd-openmap-landsd-building",
        // Hong Kong; squares north of the border (Shenzhen) find no buildings and are not asked again for two weeks.
        area: &[[22.13, 113.82, 22.57, 114.45]],
    },
    ProviderInfo {
        provider: Provider::France,
        key: "citymodels-france",
        label: "3D buildings (IGN BD TOPO, France)",
        source: "FR",
        credit: "Source : IGN – BD TOPO® (bâtiments), Licence Ouverte / Open Licence 2.0, (update date). Changed by this app: each building stood up as a simple block from its lowest ground to its height.",
        license: "Licence Ouverte / Open Licence 2.0 (Etalab)",
        license_url: "https://www.etalab.gouv.fr/licence-ouverte-open-licence/",
        url: "https://www.data.gouv.fr/datasets/bd-topo",
        // Metropolitan France in seven boxes (west, Brittany and the Cotentin, the Vendée
        // coast, the centre and south-east, the north-east, Alsace, the far north), Corsica,
        // and the overseas regions (Martinique, Guadeloupe, French Guiana's coast, Réunion,
        // Mayotte). Squares over a neighbour find no buildings and are not asked again for two weeks.
        area: &[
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
        ],
    },
    ProviderInfo {
        provider: Provider::Melbourne,
        key: "citymodels-melbourne",
        label: "3D buildings (City of Melbourne 2023 Building Footprints, Australia)",
        source: "MEL",
        credit: "2023 Building Footprints: City of Melbourne (CC BY 4.0), heights in metres AHD. Changed by this app: each footprint part stood up as a simple block from the building's lowest ground to the part's top.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        url: "https://data.melbourne.vic.gov.au/explore/dataset/2023-building-footprints/",
        // The City of Melbourne's municipal area (the dataset covers only the city's own land).
        area: &[[-37.86, 144.89, -37.77, 145.0]],
    },
    ProviderInfo {
        provider: Provider::Boston,
        key: "citymodels-boston",
        label: "3D buildings (City of Boston building roofprints)",
        source: "BOS",
        credit: "Boston Buildings with Roof Breaks: City of Boston Planning Department, from Analyze Boston (ODC PDDL 1.0), ground and roof elevations in feet. Stood up as simple blocks by this app.",
        license: "Open Data Commons Public Domain Dedication and License (PDDL) 1.0",
        license_url: "https://opendatacommons.org/licenses/pddl/1-0/",
        url: "https://data.boston.gov/dataset/boston-buildings-with-roof-breaks",
        // The City of Boston (Cambridge, Brookline and the other neighbours find no buildings).
        area: &[[42.22, -71.2, 42.4, -70.98]],
    },
    ProviderInfo {
        provider: Provider::Edmonton,
        key: "citymodels-edmonton",
        label: "3D buildings (City of Edmonton rooflines, Canada)",
        source: "EDM",
        credit: "Rooflines (as of 2019): City of Edmonton, publicly available under the City of Edmonton Open Data Terms of Use. Stood up as simple blocks from ground to rooftop elevation by this app; not endorsed by the City.",
        license: "City of Edmonton Open Data Terms of Use 2.1 (any lawful purpose, commercial use included)",
        license_url: "https://www.edmonton.ca/sites/default/files/public-files/assets/Web-version2.1-OpenDataAgreement.pdf",
        url: "https://data.edmonton.ca/d/jpxi-a9a5",
        area: &[[53.39, -113.72, 53.72, -113.27]],
    },
    ProviderInfo {
        provider: Provider::Vienna,
        key: "citymodels-vienna",
        label: "3D buildings (City of Vienna Baukörpermodell, Austria)",
        source: "WIEN",
        credit: "Datenquelle: Stadt Wien – data.wien.gv.at (Baukörpermodell, Flächen-Mehrzweckkarte, MA 41 Stadtvermessung), CC BY 4.0. Changed by this app: each building part stood up as a simple block from its lowest ground to its eaves height.",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        url: "https://www.data.gv.at/katalog/dataset/76c2e577-268f-4a93-bccd-7d5b43b14efd",
        // The City of Vienna (squares over Lower Austria around it find no buildings).
        area: &[[48.11, 16.18, 48.33, 16.58]],
    },
    ProviderInfo {
        provider: Provider::BeloHorizonte,
        key: "citymodels-belohorizonte",
        label: "3D buildings (Prefeitura de Belo Horizonte, Brazil)",
        source: "PBH",
        credit: "Edificação: Prefeitura de Belo Horizonte / Prodabel, dados.pbh.gov.br (Creative Commons Attribution), from the 2015 aerial survey. Changed by this app: each building stood up as a simple block from its lowest ground to its most common roof height.",
        license: "Creative Commons Attribution (cc-by, no version named)",
        license_url: "https://dados.pbh.gov.br/dataset/edificacao",
        url: "https://dados.pbh.gov.br/dataset/edificacao",
        // The city (squares over its neighbours, like Contagem, find no buildings).
        area: &[[-20.06, -44.07, -19.77, -43.85]],
    },
    ProviderInfo {
        provider: Provider::Zurich,
        key: "citymodels-zurich",
        label: "3D city model (swisstopo swissBUILDINGS3D, Zurich)",
        source: "SWISSTOPO",
        credit: "©swisstopo: swissBUILDINGS3D 3.0 Beta, Federal Office of Topography swisstopo. Converted into simple 3D meshes by this app (data changed: walls cut at the ground height, canopies left out).",
        license: "swisstopo terms of use for free geodata (OGD): free for any use, commercial too, with the source named",
        license_url: "https://www.swisstopo.admin.ch/ogd-conditions",
        url: "https://www.swisstopo.admin.ch/en/landscape-model-swissbuildings3d-3-0-beta",
        // The City of Zurich. The data covers all of Switzerland, but a map sheet is a download
        // of up to 260 MB and many sheets outside the larger cities have no CityGML file.
        area: &[[47.32, 8.448, 47.435, 8.626]],
    },
];

pub fn info(p: Provider) -> &'static ProviderInfo {
    PROVIDERS.iter().find(|i| i.provider == p).expect("a provider")
}

const DLAT: f64 = 1.0 / 120.0;
const DLON: f64 = 1.0 / 80.0;

/// The south-west corner and size, in degrees, of an "E" square.
pub fn square_box(code: &str) -> Option<(f64, f64, f64, f64)> {
    let d = code.strip_prefix('E')?;
    if d.len() != 10 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let la: u32 = d[..5].parse().ok()?;
    let lo: u32 = d[5..].parse().ok()?;
    if la >= 180 * 120 || lo >= 360 * 80 {
        return None;
    }
    Some((la as f64 * DLAT - 90.0, lo as f64 * DLON - 180.0, DLAT, DLON))
}

/// The "E" square holding a spot, when an open model provider covers that area.
pub fn square_code(lat: f64, lon: f64) -> Option<String> {
    if !(-90.0..90.0).contains(&lat) || !(-180.0..180.0).contains(&lon) {
        return None;
    }
    if !PROVIDERS.iter().any(|p| p.area.iter().any(|a| inside(*a, lat, lon))) {
        return None;
    }
    let la = ((lat + 90.0) / DLAT).floor() as u32;
    let lo = ((lon + 180.0) / DLON).floor() as u32;
    Some(format!("E{la:05}{lo:05}"))
}

fn inside(a: [f64; 4], lat: f64, lon: f64) -> bool {
    lat >= a[0] && lat <= a[2] && lon >= a[1] && lon <= a[3]
}

/// The providers whose area touches a square.
pub fn providers_for(code: &str) -> Vec<Provider> {
    let Some((s, w, dh, dw)) = square_box(code) else { return vec![] };
    PROVIDERS
        .iter()
        .filter(|p| p.area.iter().any(|a| s <= a[2] && s + dh >= a[0] && w <= a[3] && w + dw >= a[1]))
        .map(|p| p.provider)
        .collect()
}

/// Dutch RD New (EPSG:28992) metres to WGS84 latitude and longitude. The
/// Schreutelkamp and Strang van Hees approximation, within a metre of the
/// full transformation over the Netherlands (checked in CI against PROJ).
pub fn rd_to_wgs84(x: f64, y: f64) -> (f64, f64) {
    let dx = (x - 155_000.0) * 1e-5;
    let dy = (y - 463_000.0) * 1e-5;
    let n = 3235.65389 * dy
        - 32.58297 * dx.powi(2)
        - 0.2475 * dy.powi(2)
        - 0.84978 * dx.powi(2) * dy
        - 0.0655 * dy.powi(3)
        - 0.01709 * dx.powi(2) * dy.powi(2)
        - 0.00738 * dx
        + 0.0053 * dx.powi(4)
        - 0.00039 * dx.powi(2) * dy.powi(3)
        + 0.00033 * dx.powi(4) * dy
        - 0.00012 * dx * dy;
    let e = 5260.52916 * dx + 105.94684 * dx * dy + 2.45656 * dx * dy.powi(2) - 0.81885 * dx.powi(3) + 0.05594 * dx * dy.powi(3)
        - 0.05607 * dx.powi(3) * dy
        + 0.01199 * dy
        - 0.00256 * dx.powi(3) * dy.powi(2)
        + 0.00128 * dx * dy.powi(4)
        + 0.00022 * dy.powi(2)
        - 0.00022 * dx.powi(2)
        + 0.00026 * dx.powi(5);
    (52.155_174_40 + n / 3600.0, 5.387_206_21 + e / 3600.0)
}

/// WGS84 latitude and longitude to Dutch RD New metres (the same approximation, inverted).
pub fn wgs84_to_rd(lat: f64, lon: f64) -> (f64, f64) {
    let f = 0.36 * (lat - 52.155_174_40);
    let l = 0.36 * (lon - 5.387_206_21);
    let x = 190_094.945 * l
        - 11_832.228 * f * l
        - 114.221 * f.powi(2) * l
        - 32.391 * l.powi(3)
        - 0.705 * f
        - 2.340 * f.powi(3) * l
        - 0.608 * f * l.powi(3)
        - 0.008 * l.powi(2)
        + 0.148 * f.powi(2) * l.powi(3);
    let y = 309_056.544 * f + 3638.893 * l.powi(2) + 73.077 * f.powi(2) - 157.984 * f * l.powi(2) + 59.788 * f.powi(3) + 0.433 * l
        - 6.439 * f.powi(2) * l.powi(2)
        - 0.032 * f * l
        + 0.092 * l.powi(4)
        - 0.054 * f * l.powi(4);
    (155_000.0 + x, 463_000.0 + y)
}

/// Every surface (a list of rings of vertex numbers) in a CityJSON geometry,
/// whatever its type: MultiSurface, Solid, MultiSolid and the composites.
fn surfaces(v: &Value, out: &mut Vec<Vec<Vec<usize>>>, depth: usize) {
    let Some(a) = v.as_array() else { return };
    let is_surface = a.first().and_then(Value::as_array).is_some_and(|r| r.first().is_some_and(Value::is_number));
    if is_surface {
        let rings: Vec<Vec<usize>> =
            a.iter().filter_map(|r| r.as_array().map(|r| r.iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect())).collect();
        out.push(rings);
    } else if depth < 4 {
        for c in a {
            surfaces(c, out, depth + 1);
        }
    }
}

fn lod(g: &Value) -> f64 {
    match g.get("lod") {
        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// The buildings in one CityJSON document or feature: every city object's
/// most detailed geometry up to LoD 2.2 (footprints alone are skipped).
/// `to_lat_lon` turns a real-world vertex into latitude, longitude and height.
pub fn buildings(
    objects: &Value,
    vertices: &Value,
    transform: &Value,
    to_lat_lon: impl Fn(f64, f64, f64) -> (f64, f64, f64),
) -> Vec<(String, Building)> {
    let (Some(objs), Some(verts)) = (objects.as_object(), vertices.as_array()) else { return vec![] };
    let num = |v: Option<&Value>, i: usize, d: f64| v.and_then(|a| a.get(i)).and_then(Value::as_f64).unwrap_or(d);
    let (sc, tr) = (transform.get("scale"), transform.get("translate"));
    let real: Vec<Option<(f64, f64, f64)>> = verts
        .iter()
        .map(|p| {
            let p = p.as_array()?;
            let c = |i: usize| p.get(i).and_then(Value::as_f64).map(|x| x * num(sc, i, 1.0) + num(tr, i, 0.0));
            let (la, lo, h) = to_lat_lon(c(0)?, c(1)?, c(2)?);
            (la.is_finite() && lo.is_finite() && h.is_finite()).then_some((la, lo, h))
        })
        .collect();
    let mut out = Vec::new();
    for (id, o) in objs {
        let Some(geoms) = o.get("geometry").and_then(Value::as_array) else { continue };
        let Some(g) = geoms.iter().filter(|g| (1.0..=2.25).contains(&lod(g))).max_by(|a, b| lod(a).total_cmp(&lod(b))) else { continue };
        let mut surf = Vec::new();
        if let Some(b) = g.get("boundaries") {
            surfaces(b, &mut surf, 0);
        }
        let mut polys = Vec::new();
        for s in surf {
            let rings: Option<Vec<Vec<[f64; 3]>>> = s
                .iter()
                .map(|r| r.iter().map(|&i| real.get(i).copied().flatten().map(|(a, b, c)| [a, b, c])).collect::<Option<Vec<_>>>())
                .collect();
            if let Some(rings) = rings {
                if rings.first().is_some_and(|r| r.len() >= 3) {
                    polys.push(rings.into_iter().filter(|r| r.len() >= 3).collect());
                }
            }
        }
        if !polys.is_empty() {
            out.push((id.chars().take(80).collect(), Building { polys }));
        }
    }
    out
}

/// True when the building's middle lies in the square, so a building on a
/// square's edge is drawn by one square only.
pub fn centred_in(b: &Building, s: f64, w: f64, dh: f64, dw: f64) -> bool {
    let (mut la, mut lo, mut n) = (0.0, 0.0, 0.0);
    for p in b.polys.iter().flatten().flatten() {
        la += p[0];
        lo += p[1];
        n += 1.0;
    }
    if n == 0.0 {
        return false;
    }
    let (la, lo) = (la / n, lo / n);
    la >= s && la < s + dh && lo >= w && lo < w + dw
}

/// True unless an answer is plainly something else than CityGML. An empty one counts as cut short.
pub fn starts_as_citygml(b: &[u8]) -> bool {
    b.is_empty() || b[..b.len().min(2000)].windows(15).any(|w| w == b"<core:CityModel")
}

/// NRW's answer (CityGML in WGS84 longitude, latitude, height): its buildings by
/// their ids and how many top-level buildings the page held. None when the text
/// stops before its end.
pub fn parse_nrw(t: &str) -> Option<(Vec<(String, Building)>, usize)> {
    if !t.contains("<core:CityModel") || !t.trim_end().ends_with("</core:CityModel>") {
        return None;
    }
    let (mut out, mut tops, mut at) = (Vec::new(), 0, 0);
    while let Some(i) = t[at..].find("<bldg:Building ").map(|i| i + at) {
        let end = t[i..].find("</bldg:Building>").map(|e| e + i + 16)?;
        let blk = &t[i..end];
        at = end;
        tops += 1;
        let tag = &blk[..blk.find('>').unwrap_or(0)];
        let id = match tag.split_once("gml:id=\"").and_then(|(_, r)| r.split_once('"')) {
            Some((id, _)) => id.chars().take(80).collect(),
            None => format!("at{i}"),
        };
        for mut b in crate::citymodels::parse(blk) {
            for p in b.polys.iter_mut().flatten().flatten() {
                *p = [p[1], p[0], p[2]];
            }
            out.push((id.clone(), b));
        }
    }
    Some((out, tops))
}

/// One page from 3DBAG's API: its buildings (in RD New and NAP heights) and the next page's address.
pub fn parse_bag(v: &Value) -> (Vec<(String, Building)>, Option<String>) {
    let t = v.pointer("/metadata/transform").cloned().unwrap_or(Value::Null);
    let mut out = Vec::new();
    for f in v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
        let objs = f.get("CityObjects").cloned().unwrap_or(Value::Null);
        out.extend(buildings(&objs, f.get("vertices").unwrap_or(&Value::Null), &t, |x, y, z| {
            let (la, lo) = rd_to_wgs84(x, y);
            (la, lo, z)
        }));
    }
    let next = v
        .get("links")
        .and_then(Value::as_array)
        .and_then(|l| l.iter().find(|x| x.get("rel").and_then(Value::as_str) == Some("next")))
        .and_then(|x| x.get("href").and_then(Value::as_str))
        .filter(|h| bag_page(h))
        .map(str::to_string);
    (out, next)
}

/// True for a page of buildings at 3DBAG: its API, or the archive its API sends
/// requests on to since December 2026 ("https://archive.3dbag.nl/v20250903/api/features/...").
fn bag_page(h: &str) -> bool {
    let known = h.starts_with(BAG_ITEMS) || (h.starts_with(BAG_ARCHIVE) && h.contains("/collections/pand/items?"));
    known && !h.contains('@') && !h.contains('#') && !h.contains("..")
}

/// True when a 3DBAG answer names a next page, wherever it is.
pub fn bag_has_next(v: &Value) -> bool {
    v.get("links").and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| x.get("rel").and_then(Value::as_str) == Some("next")))
}

pub const NRW_ITEMS: &str = "https://ogc-api.nrw.de/3dg/v1/collections/building/items?";
pub const BAG_ITEMS: &str = "https://api.3dbag.nl/collections/pand/items?";
pub const BAG_ARCHIVE: &str = "https://archive.3dbag.nl/v";

/// The first page address for a piece of a square at NRW. The server offers CityGML,
/// glTF and HTML; it stopped offering CityJSON in December 2026 (400 Bad Request).
pub fn nrw_url(s: f64, w: f64, n: f64, e: f64, limit: usize, offset: usize) -> String {
    format!("{NRW_ITEMS}f=citygml&bbox={w:.6},{s:.6},{e:.6},{n:.6}&limit={limit}&offset={offset}")
}

/// The first page addresses for a square at 3DBAG: the square's RD box in 2 by 2 pieces, fetched side by side.
pub fn bag_urls(s: f64, w: f64, dh: f64, dw: f64) -> Vec<String> {
    let corners = [(s, w), (s, w + dw), (s + dh, w), (s + dh, w + dw)].map(|(a, b)| wgs84_to_rd(a, b));
    let x0 = corners.iter().map(|c| c.0).fold(f64::MAX, f64::min).floor();
    let x1 = corners.iter().map(|c| c.0).fold(f64::MIN, f64::max).ceil();
    let y0 = corners.iter().map(|c| c.1).fold(f64::MAX, f64::min).floor();
    let y1 = corners.iter().map(|c| c.1).fold(f64::MIN, f64::max).ceil();
    let (xm, ym) = (((x0 + x1) / 2.0).round(), ((y0 + y1) / 2.0).round());
    [(x0, y0, xm, ym), (xm, y0, x1, ym), (x0, ym, xm, y1), (xm, ym, x1, y1)]
        .iter()
        .map(|(a, b, c, d)| format!("{BAG_ITEMS}bbox={a},{b},{c},{d}&limit=100"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_cover_cologne_and_amsterdam_only() {
        let c = square_code(50.9413, 6.9583).expect("Cologne Cathedral");
        let (s, w, dh, dw) = square_box(&c).unwrap();
        assert!(s <= 50.9413 && 50.9413 < s + dh && w <= 6.9583 && 6.9583 < w + dw, "{c}");
        assert_eq!(providers_for(&c), vec![Provider::Nrw]);
        let a = square_code(52.3731, 4.8922).expect("Amsterdam Dam Square");
        assert_eq!(providers_for(&a), vec![Provider::Bag]);
        assert_eq!(providers_for(&square_code(48.8566, 2.3522).expect("Paris")), vec![Provider::France]);
        for (la, lo, name) in [
            (43.2965, 5.3698, "Marseille"),
            (45.764, 4.8357, "Lyon"),
            (48.5734, 7.7521, "Strasbourg"),
            (50.6292, 3.0573, "Lille"),
            (48.3904, -4.4861, "Brest"),
            (47.2184, -1.5536, "Nantes"),
            (43.4832, -1.5586, "Biarritz"),
            (43.7102, 7.262, "Nice"),
            (41.9192, 8.7386, "Ajaccio"),
            (14.6161, -61.0588, "Fort-de-France"),
            (-20.8823, 55.4504, "Saint-Denis, Réunion"),
        ] {
            let c = square_code(la, lo).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(providers_for(&c), vec![Provider::France], "{name}");
        }
        assert!(square_code(51.5074, -0.1278).is_none(), "London has no provider");
        assert!(square_code(40.4168, -3.7038).is_none(), "Madrid has no provider");
        assert!(square_code(41.3874, 2.1686).is_none(), "Barcelona is in Spain");
        assert_eq!(providers_for(&square_code(-37.8136, 144.9631).expect("Melbourne CBD")), vec![Provider::Melbourne]);
        assert!(square_code(-33.8688, 151.2093).is_none(), "Sydney has no provider");
        assert_eq!(providers_for(&square_code(42.3601, -71.0589).expect("Boston City Hall")), vec![Provider::Boston]);
        assert_eq!(providers_for(&square_code(53.5444, -113.4909).expect("Edmonton downtown")), vec![Provider::Edmonton]);
        assert!(square_code(51.0447, -114.0719).is_none(), "Calgary has no provider");
        let berlin = square_code(52.5163, 13.3777).expect("Brandenburg Gate");
        assert_eq!(providers_for(&berlin)[0], Provider::Berlin);
        let munich = square_code(48.1374, 11.5755).expect("Marienplatz");
        assert_eq!(providers_for(&munich), vec![Provider::Bavaria]);
        assert_eq!(providers_for(&square_code(49.4521, 11.0767).expect("Nuremberg")), vec![Provider::Bavaria]);
        // Vienna is outside Bavaria, and has its own provider.
        assert_eq!(providers_for(&square_code(48.2082, 16.3738).expect("Vienna")), vec![Provider::Vienna]);
        assert!(square_code(48.1486, 17.1077).is_none(), "Bratislava has no provider");
        assert_eq!(providers_for(&square_code(-19.9191, -43.9386).expect("Praça Sete")), vec![Provider::BeloHorizonte]);
        assert!(square_code(-22.9068, -43.1729).is_none(), "Rio de Janeiro has no provider");
        assert_eq!(providers_for(&square_code(47.3699, 8.5441).expect("Grossmünster")), vec![Provider::Zurich]);
        assert!(square_code(47.4988, 8.7237).is_none(), "Winterthur has no provider");
        let potsdam = square_code(52.3906, 13.0645).expect("Potsdam");
        assert_eq!(providers_for(&potsdam), vec![Provider::Brandenburg]);
        assert_eq!(providers_for(&square_code(51.7563, 14.3329).expect("Cottbus")), vec![Provider::Brandenburg]);
        assert_eq!(providers_for(&square_code(54.0887, 12.1405).expect("Rostock")), vec![Provider::Mv]);
        assert_eq!(providers_for(&square_code(53.6355, 11.4012).expect("Schwerin")), vec![Provider::Mv]);
        // Central Berlin asks Berlin and Brandenburg (whose tiles stop at the city line).
        assert!(providers_for(&berlin).contains(&Provider::Brandenburg));
        assert!(square_code(53.8655, 10.6866).is_none(), "Lübeck is in Schleswig-Holstein");
        assert!(square_code(53.4285, 14.5528).is_none(), "Szczecin is in Poland");
        assert!(square_code(51.3397, 12.3731).is_none(), "Leipzig is in Saxony");
        assert!(square_code(53.5511, 9.9937).is_none(), "Hamburg has no provider yet");
        assert_eq!(providers_for(&square_code(40.7484, -73.9857).expect("Empire State Building")), vec![Provider::Nyc]);
        assert_eq!(providers_for(&square_code(40.6437, -74.0736).expect("St. George, Staten Island")), vec![Provider::Nyc]);
        assert_eq!(providers_for(&square_code(37.7952, -122.4028).expect("Transamerica Pyramid")), vec![Provider::Sf]);
        assert!(square_code(40.7178, -74.0431).is_none(), "Jersey City is in New Jersey");
        assert!(square_code(40.7357, -74.1724).is_none(), "Newark is in New Jersey");
        assert!(square_code(37.8044, -122.2712).is_none(), "Oakland is across the bay");
        assert!(square_code(34.05, -118.24).is_none());
        assert!(square_box("E1234").is_none() && square_box("53393586").is_none() && square_box("E99999999999").is_none());
        // Near the border both providers are asked.
        let b = square_code(51.84, 6.0).unwrap();
        assert_eq!(providers_for(&b).len(), 2);
    }

    #[test]
    fn page_keeps_the_same_areas() {
        // The page decides which squares to ask for from its own copy of these boxes.
        let page = include_str!("../../globe/src/city.rs");
        let start = page.find("const OPEN_AREAS").expect("the page's list");
        let start = start + page[start..].find('=').expect("a value");
        let body = &page[start..start + page[start..].find("];").expect("its end")];
        let nums: Vec<f64> = body
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|x| !x.is_empty() && *x != "-")
            .map(|x| x.parse().unwrap())
            .collect();
        let page_boxes: Vec<&[f64]> = nums.chunks(4).collect();
        let ours: Vec<[f64; 4]> = PROVIDERS.iter().flat_map(|p| p.area.iter().copied()).collect();
        assert_eq!(page_boxes.len(), ours.len(), "{page_boxes:?}");
        for a in &ours {
            assert!(page_boxes.iter().any(|b| b == a), "the page lacks {a:?}");
        }
    }

    #[test]
    fn page_credits_every_source() {
        // The page writes each square's credit from its source tag (ground.rs `source_credit`);
        // a tag it doesn't know falls back to PLATEAU's credit, which would be wrong.
        let page = include_str!("../../globe/src/ground.rs");
        let start = page.find("fn source_credit").expect("the page's credit list");
        let body = &page[start..start + page[start..].find("\n}\n").expect("its end")];
        for p in PROVIDERS {
            let tag = p.source;
            assert!(
                body.contains(&format!("\"{tag}\" =>")) || body.contains(&format!("starts_with(\"{tag}\")")),
                "the page has no credit for {tag}"
            );
        }
    }

    #[test]
    fn rd_conversion_hits_known_places() {
        // Amersfoort's old tower is the origin of RD; PROJ gives 52.3698262, 4.8879708 for 121000, 487000.
        let (la, lo) = rd_to_wgs84(155_000.0, 463_000.0);
        assert!((la - 52.155_17).abs() < 1e-4 && (lo - 5.387_21).abs() < 1e-4);
        let (la, lo) = rd_to_wgs84(121_000.0, 487_000.0);
        assert!((la - 52.369_826).abs() < 2e-5 && (lo - 4.887_971).abs() < 3e-5, "{la} {lo}");
        let (x, y) = wgs84_to_rd(la, lo);
        assert!((x - 121_000.0).abs() < 1.0 && (y - 487_000.0).abs() < 1.0, "{x} {y}");
    }

    #[test]
    fn cityjson_solids_become_buildings() {
        let v = serde_json::json!({
            "type": "CityJSON", "version": "1.1",
            "transform": {"scale": [1e-7, 1e-7, 0.001], "translate": [6.95, 50.94, 50.0]},
            "CityObjects": {
                "b1": {"type": "Building", "children": ["p1"], "geometry": []},
                "p1": {"type": "BuildingPart", "parents": ["b1"], "geometry": [
                    {"type": "MultiSurface", "lod": "0", "boundaries": [[[0, 1, 2, 3]]]},
                    {"type": "Solid", "lod": "2", "boundaries": [[[[0, 1, 2, 3]], [[4, 5, 6, 7]], [[0, 1, 5, 4]]]]}
                ]}
            },
            "vertices": [[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,0,10000],[1000,0,10000],[1000,1000,10000],[0,1000,10000]]
        });
        let b = buildings(&v["CityObjects"], &v["vertices"], &v["transform"], |lon, lat, h| (lat, lon, h));
        assert_eq!(b.len(), 1, "only the part with a shape");
        assert_eq!(b[0].1.polys.len(), 3, "LoD2 solid wins over the footprint");
        let p = b[0].1.polys[1][0][0];
        assert!((p[0] - 50.94).abs() < 1e-9 && (p[1] - 6.95).abs() < 1e-9 && (p[2] - 60.0).abs() < 1e-9, "{p:?}");
        assert!(centred_in(&b[0].1, 50.93, 6.94, 0.1, 0.1));
        assert!(!centred_in(&b[0].1, 50.95, 6.94, 0.1, 0.1));
    }

    // One real building from NRW's answer for the Cologne Cathedral square (Dec 24, 2026),
    // cut down to its ground, its flat roof and two of its walls.
    const NRW: &str = r##"<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<core:CityModel xmlns:gml="http://www.opengis.net/gml" xmlns:core="http://www.opengis.net/citygml/1.0" xmlns:bldg="http://www.opengis.net/citygml/building/1.0"><gml:name>Gebäude</gml:name>
<core:cityObjectMember><bldg:Building gml:id="DENW37AL1000qqwX"><core:creationDate>2026-01-24</core:creationDate>
<bldg:function>31001_2000</bldg:function><bldg:roofType>1000</bldg:roofType><bldg:measuredHeight uom="urn:adv:uom:m">6.415</bldg:measuredHeight>
<bldg:boundedBy><bldg:GroundSurface gml:id="ID_07d6f83f-a1a1-4b3f-ac72-2bb46c4d2d22"><bldg:lod2MultiSurface><gml:MultiSurface srsName="http://www.opengis.net/def/crs/OGC/0/CRS84h"><gml:surfaceMember><gml:Polygon gml:id="ID_07d6f83f-a1a1-4b3f-ac72-2bb46c4d2d22_0"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">6.9499488 50.9385560 52.956 6.9499740 50.9386373 52.956 6.9500359 50.9386296 52.956 6.9500371 50.9386334 52.956 6.9500728 50.9386289 52.956 6.9500577 50.9385407 52.956 6.9499488 50.9385560 52.956</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:GroundSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:RoofSurface gml:id="ID_62f078e3-9e95-44df-9fc8-38f609afe00d"><bldg:lod2MultiSurface><gml:MultiSurface srsName="http://www.opengis.net/def/crs/OGC/0/CRS84h"><gml:surfaceMember><gml:Polygon gml:id="ID_62f078e3-9e95-44df-9fc8-38f609afe00d_0"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">6.9500577 50.9385407 59.371 6.9500728 50.9386289 59.371 6.9500371 50.9386334 59.371 6.9500359 50.9386296 59.371 6.9499740 50.9386373 59.371 6.9499488 50.9385560 59.371 6.9500577 50.9385407 59.371</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:RoofSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:WallSurface gml:id="ID_635e66bd-3bda-400d-8d29-1749f5290fcc"><bldg:lod2MultiSurface><gml:MultiSurface srsName="http://www.opengis.net/def/crs/OGC/0/CRS84h"><gml:surfaceMember><gml:Polygon gml:id="ID_635e66bd-3bda-400d-8d29-1749f5290fcc_0"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">6.9500577 50.9385407 59.371 6.9499488 50.9385560 59.371 6.9499488 50.9385560 52.956 6.9500577 50.9385407 52.956 6.9500577 50.9385407 59.371</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:WallSurface></bldg:boundedBy>
<bldg:boundedBy><bldg:WallSurface gml:id="ID_6f30e6e6-b4e9-418d-83f8-77b72eb58115"><bldg:lod2MultiSurface><gml:MultiSurface srsName="http://www.opengis.net/def/crs/OGC/0/CRS84h"><gml:surfaceMember><gml:Polygon gml:id="ID_6f30e6e6-b4e9-418d-83f8-77b72eb58115_0"><gml:exterior><gml:LinearRing><gml:posList srsDimension="3">6.9499488 50.9385560 59.371 6.9499740 50.9386373 59.371 6.9499740 50.9386373 52.956 6.9499488 50.9385560 52.956 6.9499488 50.9385560 59.371</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:WallSurface></bldg:boundedBy>
</bldg:Building></core:cityObjectMember>
</core:CityModel>
"##;

    #[test]
    fn nrw_citygml_becomes_buildings() {
        let (b, tops) = parse_nrw(NRW).expect("a whole answer");
        assert_eq!((b.len(), tops), (1, 1));
        assert_eq!(b[0].0, "DENW37AL1000qqwX");
        assert_eq!(b[0].1.polys.len(), 3, "the roof and two walls; the ground face is left out");
        let p = b[0].1.polys[0][0][0];
        assert!((p[0] - 50.9385407).abs() < 1e-9 && (p[1] - 6.9500577).abs() < 1e-9 && (p[2] - 59.371).abs() < 1e-9, "{p:?}");
        assert!(centred_in(&b[0].1, 50.93, 6.94, 0.0125, 0.0125));
        let sh = crate::citymodels::shape(&b[0].1, 50.9385, 6.95).expect("a mesh");
        let top = sh.pts.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
        assert!((top - 6.415).abs() < 0.01, "the height the state measured: {top}");
    }

    #[test]
    fn nrw_pages_past_the_end_or_cut_short() {
        // Past the last building the server sends an empty model.
        let empty = "<?xml version=\"1.0\"?>\n<core:CityModel xmlns:core=\"x\"><gml:name>Gebäude</gml:name>\n</core:CityModel>";
        let (b, tops) = parse_nrw(empty).expect("a whole answer");
        assert!(b.is_empty() && tops == 0);
        // An answer cut off anywhere is not taken as a short (last) page.
        assert!(parse_nrw(&NRW[..NRW.len() / 2]).is_none());
        assert!(parse_nrw(&NRW[..NRW.len() - 12]).is_none());
        assert!(parse_nrw("<!DOCTYPE HTML><html></html>").is_none());
        // Half an answer is asked for again in pieces; a web page or an error text isn't.
        assert!(starts_as_citygml(&NRW.as_bytes()[..NRW.len() / 2]) && starts_as_citygml(b""));
        assert!(!starts_as_citygml(b"<!DOCTYPE HTML><html></html>") && !starts_as_citygml(b"{\"title\":\"Bad Request\"}"));
        // Parts belong to their building: one top-level building.
        let part = NRW.replace("<bldg:function>", "<bldg:consistsOfBuildingPart><bldg:BuildingPart gml:id=\"p\"></bldg:BuildingPart></bldg:consistsOfBuildingPart><bldg:function>");
        assert_eq!(parse_nrw(&part).map(|(b, t)| (b.len(), t)), Some((1, 1)));
        // The live probe asks for exactly the page the app asks for.
        let (s, w, dh, dw) = square_box("E1691214956").unwrap();
        let u = nrw_url(s, w, s + dh, w + dw, 250, 0);
        assert!(include_str!("../../../tools/ci/probe-nrw.sh").contains(&u), "the probe lacks {u}");
    }

    #[test]
    fn bag_pages_follow_only_3dbag_links() {
        let v = serde_json::json!({
            "type": "FeatureCollection",
            "metadata": {"transform": {"scale": [0.001, 0.001, 0.001], "translate": [121000.0, 487000.0, 0.0]}},
            "features": [{"type": "CityJSONFeature", "id": "NL.1", "CityObjects": {
                "NL.1-0": {"type": "BuildingPart", "geometry": [
                    {"type": "Solid", "lod": "1.2", "boundaries": [[[[0, 1, 2]]]]},
                    {"type": "Solid", "lod": "2.2", "boundaries": [[[[0, 1, 2]], [[0, 2, 1]]]]}
                ]}}, "vertices": [[0, 0, 5000], [10000, 0, 5000], [0, 10000, 5000]]}],
            "links": [{"rel": "next", "href": "https://api.3dbag.nl/collections/pand/items?bbox=1,2,3,4&offset=101&limit=100"}]
        });
        let (b, next) = parse_bag(&v);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].1.polys.len(), 2, "LoD 2.2 chosen");
        let p = b[0].1.polys[0][0][0];
        assert!((p[0] - 52.369_83).abs() < 1e-4 && (p[1] - 4.887_97).abs() < 1e-4 && (p[2] - 5.0).abs() < 1e-9, "{p:?}");
        assert!(next.unwrap().starts_with(BAG_ITEMS));
        let bad = serde_json::json!({"features": [], "links": [{"rel": "next", "href": "https://evil.example.com/?x"}]});
        assert!(parse_bag(&bad).1.is_none());
        assert!(bag_has_next(&bad) && !bag_has_next(&serde_json::json!({"features": [], "links": [{"rel": "self", "href": "x"}]})));
        // The next page as 3DBAG's archive names it (Dec 24, 2026).
        let next = "https://archive.3dbag.nl/v20250903/api/features/collections/pand/items?bbox=121000.0,487000.0,121200.0,487200.0&offset=11&limit=10";
        let moved = serde_json::json!({"features": [], "links": [{"rel": "next", "href": next}]});
        assert_eq!(parse_bag(&moved).1.as_deref(), Some(next));
        for bad in [
            "https://archive.3dbag.nl.example.com/v1/collections/pand/items?x",
            "https://archive.3dbag.nl/v1/other?x",
            "http://archive.3dbag.nl/v1/collections/pand/items?x",
        ] {
            assert!(!bag_page(bad), "{bad}");
        }
        assert_eq!(bag_urls(52.37, 4.89, DLAT, DLON).len(), 4);
        assert!(nrw_url(50.9, 6.9, 51.0, 7.0, 250, 0).starts_with(NRW_ITEMS));
    }
}
