//! Undersea cables beside the OpenStreetMap copy (web/data/cables.txt), from two open sources:
//!
//! - US waters: NOAA's ENC Direct to GIS, the cables drawn on its Electronic Navigational
//!   Charts, one map per chart scale. A work of the US government; NOAA's agreement for the
//!   charts says "You may download, use, and redistribute them without restriction".
//! - Europe: EMODnet Human Activities, the "actual routes" of telecom and power cables,
//!   CC BY 4.0, gathered by Cogea from national agencies. Never its "schematic routes", and
//!   not the German power cables (29 MB in one answer).
//!
//! TeleGeography's map is for non-commercial use and is not read. Cables their source marks
//! as out of use, planned or a mooring line are left out.
//!
//! The OpenStreetMap copy is under the ODbL, and the OpenStreetMap Foundation counts "all ...
//! not found in the OpenStreetMap data layers" as made from it (Horizontal Map Layers guideline):
//! - NOAA's lines are cut to the stretches that the copy or a more exact chart lacks
//!   (globe_core::cables). They are in the public domain, so that selection is under the ODbL.
//! - EMODnet's lines are never compared with the copy or with NOAA's, only with each other: CC BY
//!   4.0 data may not simply be put under the ODbL. A cable both maps have is drawn twice. The
//!   guideline may ask for share-alike even so, hence CABLES_EU is off until switched on.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, s, valid_lat_lon};
use globe_core::cables::{additions, row, Drawn, Group, Line, NEAR_KM};
use globe_core::infra::Carries;
use serde_json::Value;
use std::time::Duration;

pub const US_TERMS: &str = "https://charts.noaa.gov/ENCs/Agreement.shtml";
pub const US_MAIN: &str = "https://encdirect.noaa.gov/arcgis/rest/services/encdirect/enc_harbour/MapServer";
pub const EU_TERMS: &str = "https://creativecommons.org/licenses/by/4.0/";
pub const EU_MAIN: &str = "https://ows.emodnet-humanactivities.eu/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=emodnet:shomcables&outputFormat=application/json&srsName=EPSG:4326";

/// NOAA's chart scales, the most exact first, and how far off (km) each may draw a cable.
const BANDS: [(&str, f64); 6] =
    [("berthing", NEAR_KM), ("harbour", NEAR_KM), ("approach", NEAR_KM), ("coastal", 3.0), ("general", 5.0), ("overview", 8.0)];
const PAGE: usize = 1000;
const MAX_PAGES: usize = 8;

/// EMODnet's layers of actual routes and the start of their cables' ids.
const LAYERS: [(&str, &str); 8] = [
    ("sigcables", "sig"),
    ("shomcables", "shom"),
    ("bshcontiscables", "bsh"),
    ("cicacables", "cica"),
    ("maltacables", "malta"),
    ("ukfibrecables", "oga"),
    ("pcablesshom", "shomp"),
    ("pcablesnve", "nve"),
];

/// A feature's lines as (lat, lon), whether it is one line or several.
fn paths(x: &Value) -> Vec<Vec<(f64, f64)>> {
    let Some(g) = x.get("geometry") else { return vec![] };
    let line = |c: &Value| -> Vec<(f64, f64)> {
        c.as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .filter_map(|p| Some((p.get(1)?.as_f64()?, p.get(0)?.as_f64()?)))
            .filter(|p| valid_lat_lon(p.0, p.1))
            .collect()
    };
    let all = match s(g, "type").as_str() {
        "LineString" => g.get("coordinates").map(|c| vec![line(c)]).unwrap_or_default(),
        "MultiLineString" => arr(g, "coordinates").iter().map(line).collect(),
        _ => vec![],
    };
    all.into_iter().filter(|l| l.len() > 1).collect()
}

/// What a source says of one cable; None when it is not one to draw.
type Said = Option<(Carries, String, String)>;

fn lines(v: &Value, tag: &str, read: impl Fn(&Value) -> Said) -> Vec<Line> {
    let mut out = vec![];
    for x in arr(v, "features") {
        // "shomcables.53" or 26434.
        let id = s(x, "id");
        let num = id.rsplit('.').next().unwrap_or("");
        let Some((carries, name, operator)) = x.get("properties").and_then(&read) else { continue };
        if num.is_empty() || num.len() > 20 || !num.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        for (n, path) in paths(x).into_iter().enumerate() {
            let id = if n == 0 { format!("{tag}{num}") } else { format!("{tag}{num}.{n}") };
            out.push(Line { id, carries, name: globe_core::text::clip(&name, 70), operator: globe_core::text::clip(&operator, 70), path });
        }
    }
    out
}

fn has(text: &str, words: &[&str]) -> bool {
    let t = text.to_lowercase();
    words.iter().any(|w| t.contains(w))
}

/// What the words on a cable say it carries, when its category doesn't.
fn by_words(text: &str) -> Carries {
    if has(text, &["fiber", "fibre", "optic", "telephone", "telecom", "telegraph", "phone"]) {
        Carries::Telecom
    } else if has(text, &["power", "electric"]) {
        Carries::Power
    } else {
        Carries::Unsaid
    }
}

fn noaa(p: &Value) -> Said {
    let (cat, name, more) = (s(p, "CATCBL"), s(p, "OBJNAM"), s(p, "INFORM"));
    if has(&cat, &["mooring"]) || has(&format!("{name} {more}"), &["abandon", "disused", "not in use", "out of service", "mooring"]) {
        return None;
    }
    let carries = match by_words(&cat) {
        Carries::Unsaid => by_words(&format!("{name} {more}")),
        c => c,
    };
    Some((carries, name, String::new()))
}

/// EMODnet passes each agency's own fields on, so each layer is read its own way.
fn emodnet(layer: &str, p: &Value) -> Said {
    let status = s(p, "status");
    let none = String::new;
    match layer {
        // Shom's own specification: category 1 electric, 4 telephone, 5 telegraph, 6 mooring;
        // status empty for in service, 4 for "not used, decommissioned".
        "shomcables" | "pcablesshom" => {
            let cat = crate::util::f(p, "catcbl").unwrap_or(0.0) as i64;
            let carries = match cat {
                1 => Carries::Power,
                4 | 5 => Carries::Telecom,
                _ => Carries::Unsaid,
            };
            (status.is_empty() && cat != 6).then(|| (carries, none(), none()))
        }
        // Every cable with a removal date is a 2, and so are TAT-8, TAT-9 and others long retired.
        "sigcables" => (status == "1" && s(p, "dism_year").is_empty()).then(|| (Carries::Telecom, s(p, "name"), none())),
        "bshcontiscables" => (status == "inUse").then(|| (Carries::Telecom, s(p, "name_"), none())),
        // The only two names are "telephone cables, abandoned" and "telephone cables, working".
        "cicacables" => has(&s(p, "name"), &["operativos"]).then(|| (Carries::Telecom, none(), none())),
        "maltacables" => Some((Carries::Telecom, s(p, "name"), none())),
        "ukfibrecables" => {
            let name = s(p, "pipe_name");
            let words = format!("{name} {}", s(p, "desc_"));
            // Listed under FIBRE, but some are the power cables between platforms.
            let carries = if has(&words, &["power", "electric"]) { Carries::Power } else { Carries::Telecom };
            (status == "ACTIVE" && s(p, "end_date").is_empty()).then(|| (carries, name, s(p, "operator")))
        }
        "pcablesnve" => Some((Carries::Power, s(p, "navn"), s(p, "eier"))),
        _ => None,
    }
}

/// What NOAA's charts add to the shipped copy.
async fn beside_copy(groups: Vec<Group>) -> Result<Vec<Line>, String> {
    let copy = crate::embed::text("data/cables.txt").ok_or("the cable copy is missing from this build")?;
    compare(copy, groups).await
}

/// What the groups add to a copy's rows (none: only to each other). Some seconds of plain arithmetic at most.
async fn compare(copy: String, groups: Vec<Group>) -> Result<Vec<Line>, String> {
    tokio::task::spawn_blocking(move || additions(&mut Drawn::from_cables(&globe_core::infra::cables(&copy)), groups))
        .await
        .map_err(|_| "comparing the cables stopped".to_string())
}

fn out(sent: usize, new: Vec<Line>, more: &str) -> Out {
    let km: f64 = new.iter().map(Line::km).sum();
    Out {
        note: format!("{sent} cable lines read, {} stretches kept ({} km){more}", new.len(), globe_core::geo::commas(km.round())),
        cables: new.iter().map(row).collect(),
        ..Default::default()
    }
}

fn check(v: &Value) -> Result<(), String> {
    match v.get("error") {
        Some(e) => Err(format!("NOAA's chart service answered error {}: {}", s(e, "code"), globe_core::text::clip(&s(e, "message"), 120))),
        None => Ok(()),
    }
}

/// The number of a chart map's cable layer: numbers move when NOAA changes its layers, names don't.
fn cable_layer(v: &Value) -> Option<u64> {
    arr(v, "layers").iter().find(|l| s(l, "name").ends_with("Cable_Submarine_line")).and_then(|l| l.get("id")?.as_u64())
}

/// One of the many small requests a read takes: asked once more after a pause, so that a
/// single slow answer doesn't lose the rest.
async fn ask(fx: &Fetcher, url: &str) -> Result<Value, String> {
    let wait = Duration::from_secs(60);
    match fx.json_slow(url, wait).await {
        Ok(v) => Ok(v),
        Err(_) => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            fx.json_slow(url, wait).await
        }
    }
}

pub async fn fetch_us(fx: &Fetcher) -> Result<Out, String> {
    let mut groups = vec![];
    let mut sent = 0;
    for (band, near_km) in BANDS {
        let map = format!("https://encdirect.noaa.gov/arcgis/rest/services/encdirect/enc_{band}/MapServer");
        let page = ask(fx, &format!("{map}?f=json")).await?;
        check(&page)?;
        let layer = cable_layer(&page).ok_or_else(|| format!("NOAA's {band} charts list no cable layer"))?;
        let mut group = vec![];
        for n in 0..MAX_PAGES {
            // Every field: with only some of them asked for, the answer leaves the ids out.
            let url = format!("{map}/{layer}/query?where=1%3D1&outFields=*&outSR=4326&geometryPrecision=4&maxAllowableOffset=0.003&resultRecordCount={PAGE}&resultOffset={}&f=geojson", n * PAGE);
            let v = ask(fx, &url).await?;
            check(&v)?;
            crate::http::has_list("features")(&v)?;
            sent += arr(&v, "features").len();
            group.extend(lines(&v, &format!("noaa-{}", &band[..1]), noaa));
            if arr(&v, "features").len() < PAGE {
                break;
            }
        }
        groups.push(Group { near_km, lines: group });
    }
    if groups.iter().all(|g| g.lines.is_empty()) {
        return Err(format!("none of the {sent} cable lines NOAA's charts sent could be read"));
    }
    Ok(out(sent, beside_copy(groups).await?, ""))
}

pub async fn fetch_eu(fx: &Fetcher) -> Result<Out, String> {
    let mut groups = vec![];
    let (mut sent, mut missing) = (0, vec![]);
    for (layer, tag) in LAYERS {
        let url = EU_MAIN.replace("shomcables", layer);
        let got = ask(fx, &url).await.and_then(|v| crate::http::has_list("features")(&v).map(|_| v));
        match got {
            Ok(v) => {
                sent += arr(&v, "features").len();
                groups.push(Group { near_km: NEAR_KM, lines: lines(&v, &format!("{tag}-"), |p| emodnet(layer, p)) });
            }
            Err(e) => missing.push((layer, e)),
        }
    }
    // One agency's layer being out leaves the others; more than that is EMODnet's own trouble.
    if missing.len() > 1 || groups.iter().all(|g| g.lines.is_empty()) {
        return Err(missing
            .into_iter()
            .next()
            .map_or_else(|| format!("none of the {sent} cable lines EMODnet sent could be read"), |m| m.1));
    }
    let more = missing.first().map(|m| format!("; {} did not answer", m.0)).unwrap_or_default();
    // Never beside_copy: see the top of this file.
    Ok(out(sent, compare(String::new(), groups).await?, &more))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Features as EMODnet sent them on 25 Dec 2026.
    #[test]
    fn emodnet_lines_as_sent() {
        let one = |layer: &str, f: Value| lines(&json!({"features": [f]}), "x-", |p| emodnet(layer, p));
        let shom = json!({"type": "Feature", "id": "shomcables.53", "geometry": {"type": "MultiLineString", "coordinates": [[[0.73288, 49.5241], [0.73196, 49.52096]]]},
            "geometry_name": "the_geom", "properties": {"catcbl": 4.0, "status": null, "inspireid": "FR 0000101779 00003"}});
        let got = one("shomcables", shom.clone());
        assert_eq!((got[0].id.as_str(), got[0].carries, got[0].path[0]), ("x-53", Carries::Telecom, (49.5241, 0.73288)));
        let mut old = shom;
        old["properties"]["status"] = json!("4");
        assert!(one("shomcables", old).is_empty(), "Shom marks it as decommissioned");
        let sig = json!({"type": "Feature", "id": "sigcables.41", "geometry": {"type": "MultiLineString", "coordinates": [[[1.068583, 49.9263], [1.061517, 49.9381], [1.058317, 49.943433], [1.047483, 49.9541]]]},
            "properties": {"name": "UK-FR3", "sgc_id": "41", "status": "1", "inst_year": "01/01/1989", "dism_year": null, "length": "142.54", "location": "Offshore"}});
        assert_eq!(one("sigcables", sig.clone())[0].name, "UK-FR3");
        let mut old = sig;
        old["properties"]["status"] = json!("2");
        assert!(one("sigcables", old).is_empty());
        let bsh = json!({"type": "Feature", "id": "bshcontiscables.22", "geometry": {"type": "MultiLineString", "coordinates": [[[11.2154797, 54.5043604], [11.28110945, 54.59828971]]]},
            "properties": {"featureid": 1002, "featurespe": "FiberOpticDataCable", "status": "Unknown", "featuretyp": "Data Cables", "name_": null, "uuid": "67483dc8-a550-43c9-b706-71481770ab7b"}});
        assert!(one("bshcontiscables", bsh).is_empty(), "only cables BSH says are in use");
        let cica = json!({"type": "Feature", "id": "cicacables.16", "geometry": {"type": "MultiLineString", "coordinates": [[[-5.43045784, 36.10192938], [-5.43782236, 36.10383468]]]},
            "properties": {"length": 696.28, "name": "CABLES DE TELEFONO ABANDONADOS", "location": "Offshore"}});
        assert!(one("cicacables", cica).is_empty());
        let uk = json!({"type": "Feature", "id": "ukfibrecables.17", "geometry": {"type": "MultiLineString", "coordinates": [[[1.61923642, 59.448099], [1.61843041, 59.44801299]]]},
            "properties": {"id": 510002091, "pipe_dtino": "PLU4092", "pipe_name": "PLU4092", "desc_": "S211 POWER/SIGNAL JUMPER", "fluid": "FIBRE", "status": "ACTIVE", "operator": "APACHE", "end_date": null}});
        let got = one("ukfibrecables", uk);
        assert_eq!((got[0].carries, got[0].operator.as_str()), (Carries::Power, "APACHE"));
        let nve = json!({"type": "Feature", "id": "pcablesnve.771", "geometry": {"type": "MultiLineString", "coordinates": [[[5.071736, 60.61924133], [4.87466555, 60.63031275]]]},
            "properties": {"objekttype": "EL_Sjøkabel", "eier": "BKK NETT AS", "navn": null, "spenning_k": 24.0}});
        let got = one("pcablesnve", nve);
        assert_eq!((got[0].carries, got[0].name.as_str(), got[0].operator.as_str()), (Carries::Power, "", "BKK NETT AS"));
        for (layer, tag) in LAYERS {
            assert!(globe_core::cables::publisher(&format!("{tag}-1")).is_some(), "{layer} is credited");
            assert!(EU_MAIN.replace("shomcables", layer).contains(&format!("emodnet:{layer}&")));
        }
    }

    /// The first two as NOAA sent them on 25 Dec 2026 (its longest text fields cut); the others are
    /// the same shape with other values it uses, and one without its id.
    #[test]
    fn noaa_lines_as_sent() {
        let v = json!({"type": "FeatureCollection", "features": [
            {"type": "Feature", "id": 155241, "geometry": {"type": "LineString", "coordinates": [[-70.8, 38.611], [-72.0, 38.6296]]}, "properties": {"OBJECTID": 155241, "OBJL": 22, "BURDEP": null, "CATCBL": " ", "CONDTN": null, "OBJNAM": null, "VERDAT": null, "INFORM": null, "SCAMIN": 999999, "SORDAT": "20020415", "DSNM": "US3NJ1AD.000", "SHAPE.LEN": 1.20014413474004}},
            {"type": "Feature", "id": 134392, "geometry": {"type": "LineString", "coordinates": [[151.5838, 10.0], [152.3994, 9.4167]]}, "properties": {"OBJECTID": 134392, "OBJL": 22, "BURDEP": null, "CATCBL": " ", "CONDTN": null, "OBJNAM": null, "VERDAT": null, "INFORM": null, "SCAMIN": 9999999, "SORDAT": null, "SORIND": null, "DSNM": "US2SP03M.000", "SHAPE.LEN": 1.00274609416269}},
            {"type": "Feature", "id": 7, "geometry": {"type": "LineString", "coordinates": [[151.5838, 10.0], [152.3994, 9.4167]]}, "properties": {"CATCBL": " ", "OBJNAM": "TGN G5 Cable", "INFORM": "Fiber optic"}},
            {"type": "Feature", "geometry": {"type": "LineString", "coordinates": [[151.5838, 10.0], [152.3994, 9.4167]]}, "properties": {"CATCBL": " ", "OBJNAM": null, "INFORM": null}},
            {"type": "Feature", "id": 3, "geometry": {"type": "LineString", "coordinates": [[-70.8, 38.611], [-72.0, 38.6296]]}, "properties": {"CATCBL": "telephone", "OBJNAM": null, "INFORM": "Abandoned"}},
            {"type": "Feature", "id": 4, "geometry": {"type": "LineString", "coordinates": [[-70.8, 38.611], [-72.0, 38.6296]]}, "properties": {"CATCBL": "mooring cable/chain", "OBJNAM": null, "INFORM": null}},
            {"type": "Feature", "id": 5, "geometry": {"type": "LineString", "coordinates": [[-70.8, 38.611], [-72.0, 38.6296]]}, "properties": {"CATCBL": "power line", "OBJNAM": "Electric Cable No 2", "INFORM": null}},
            {"type": "Feature", "id": 6, "geometry": null, "properties": {"CATCBL": "telephone"}}
        ]});
        let got = lines(&v, "noaa-c", noaa);
        let seen: Vec<_> = got.iter().map(|l| (l.id.as_str(), l.carries, l.name.as_str())).collect();
        assert_eq!(
            seen,
            [
                ("noaa-c155241", Carries::Unsaid, ""),
                ("noaa-c134392", Carries::Unsaid, ""),
                ("noaa-c7", Carries::Telecom, "TGN G5 Cable"),
                ("noaa-c5", Carries::Power, "Electric Cable No 2"),
            ]
        );
        assert_eq!(got[0].path[0], (38.611, -70.8));
        let page = json!({"layers": [{"id": 74, "name": "Coastal.Cable_Overhead_line"}, {"id": 88, "name": "Coastal.Cable_Submarine_line"}, {"id": 126, "name": "Coastal.Cable_Area"}]});
        assert_eq!(cable_layer(&page), Some(88));
        assert!(check(&json!({"error": {"code": 404, "message": "Service not found"}})).unwrap_err().contains("Service not found"));
    }

    #[tokio::test]
    async fn only_what_the_copy_lacks_is_kept() {
        // The first row of the shipped copy, and an open stretch of the South Pacific.
        let copy = crate::embed::text("data/cables.txt").unwrap();
        let known = globe_core::infra::cables(&copy).remove(0);
        let line = |id: &str, path| Line { id: id.into(), carries: known.carries, name: String::new(), operator: String::new(), path };
        let old = line("noaa-c1", known.path.iter().map(|v| globe_core::geo::from_vec(*v)).collect());
        let new = line("noaa-c2", vec![(-50.0, -130.0), (-50.0, -129.0)]);
        let sent = vec![Group { near_km: NEAR_KM, lines: vec![old, new] }];
        assert_eq!(compare(String::new(), sent.clone()).await.unwrap().len(), 2, "EMODnet's lines stay whole, whatever the copy shows");
        let got = beside_copy(sent).await.unwrap();
        let o = out(2, got, "");
        assert_eq!(o.cables.len(), 1);
        assert!(o.cables[0].contains("|noaa-c2|") && o.note.starts_with("2 cable lines read, 1 stretches kept ("), "{}", o.note);
    }
}
