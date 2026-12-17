//! More public road cameras (round 1): Luxembourg's CITA (CC0 1.0), the Canton
//! of Geneva (opendata.swiss, open use with source), the Métropole de Lyon
//! (Licence Ouverte 2.0), and Nebraska DOT (opt-in: no license stated).
//! The feed facts sit with the others in cameras.rs; this file holds their
//! parsers and the one image folder each may serve pictures from.

use super::cameras::{cam, esri, features, feed_for, point, stem, tag, unescape, Camera};
use crate::sources::Id;
use crate::util::s;
use serde_json::Value;
use std::collections::HashSet;

/// The only folder on a feed's image host that pictures may come from.
pub fn folder(id: Id) -> Option<&'static str> {
    match id {
        Id::CamLuxembourg => Some("/info_trafic/cameras/images/"),
        Id::CamGeneva => Some("/tercameras/"),
        Id::CamLyon => Some("/files/rdata/pvo_patrimoine_voirie.pvocameracriter/"),
        Id::CamNebraska => Some("/images/"),
        _ => None,
    }
}

/// `text` without its <!-- … --> comments (CITA keeps retired cameras in one).
fn no_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(a) = rest.find("<!--") {
        out.push_str(&rest[..a]);
        match rest[a + 4..].find("-->") {
            Some(b) => rest = &rest[a + 4 + b + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// CITA's KML: `<Placemark id="camera_N">` with a name and "lon,lat,0";
/// camera N's still picture is …/cameras/images/cccam_N.jpg.
pub fn parse_luxembourg(kml: &str) -> Vec<Camera> {
    let fd = feed_for(Id::CamLuxembourg);
    no_comments(kml)
        .split("<Placemark")
        .skip(1)
        .filter_map(|p| {
            let n = p.split("id=\"camera_").nth(1)?.split('"').next()?;
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut c = tag(p, "coordinates").split(',');
            let lon = c.next()?.trim().parse::<f64>().ok()?;
            let lat = c.next()?.trim().parse::<f64>().ok()?;
            let img = format!("https://www.cita.lu/info_trafic/cameras/images/cccam_{n}.jpg");
            cam(fd, n, &unescape(tag(p, "name")), lat, lon, img)
        })
        .collect()
}

/// The canton's camera layer: NOM (the site), LABEL1 (where it looks), IMAGE.
pub fn parse_geneva(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamGeneva);
    esri(v)
        .filter_map(|(a, lat, lon)| {
            let img = s(a, "IMAGE");
            let (site, to) = (s(a, "NOM"), s(a, "LABEL1"));
            let name = if to.is_empty() { site } else { format!("{site}, toward {to}") };
            cam(fd, &stem(&img), &name, lat, lon, img)
        })
        .collect()
}

/// The Métropole's Criter web cameras (WFS GeoJSON).
pub fn parse_lyon(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamLyon);
    features(v)
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            let (lat, lon) = point(x.get("geometry"))?;
            let img = s(p, "url");
            let mut id = s(p, "numeromaintenance");
            if id.is_empty() {
                id = stem(&img);
            }
            let (place, view) = (s(p, "libellelong"), s(p, "observation"));
            let name = if view.is_empty() { place } else { format!("{place}, {view}") };
            cam(fd, &id, &name, lat, lon, img)
        })
        .collect()
}

/// NDOT's camera layer: only cameras marked "In Service", one per id.
pub fn parse_nebraska(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamNebraska);
    let mut seen = HashSet::new();
    esri(v)
        .filter(|(a, _, _)| s(a, "Status").eq_ignore_ascii_case("In Service"))
        .filter_map(|(a, lat, lon)| {
            let img = s(a, "PhotoURL");
            let mut id = s(a, "IRISID");
            if id.is_empty() {
                id = stem(&img);
            }
            cam(fd, &id, &s(a, "location"), lat, lon, img)
        })
        .filter(|c| seen.insert(c.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::cameras::{allowed, feed_of};
    use super::*;
    use serde_json::json;

    #[test]
    fn luxembourg_skips_commented_out_cameras() {
        let kml = r#"<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>cita_cameras</name>
<Folder><name>Cameras</name>
<Placemark id="camera_3"><name>A6 - Camera 3</name><description><![CDATA[<iframe src="https://www.cita.lu/webcam/map/3" width="270" height="245" scrolling="no"></iframe>]]></description>
<styleUrl>#camera</styleUrl><Point><coordinates>5.921276000000001,49.63694099999999,0</coordinates></Point></Placemark>
<!--<Placemark id="camera_57"><name>A3 - Camera 57</name><Point><coordinates>6.1,49.5,0</coordinates></Point></Placemark>-->
<Placemark id="camera_6006"><name>A6 - Camera 6006</name><Point><coordinates>5.962785,49.636012,0</coordinates></Point></Placemark>
<Placemark id="camera_x"><name>bad</name><Point><coordinates>5.9,49.6,0</coordinates></Point></Placemark>
</Folder></Document></kml>"#;
        let c = parse_luxembourg(kml);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-lu-3", "A6 - Camera 3"));
        assert_eq!(c[0].img, "https://www.cita.lu/info_trafic/cameras/images/cccam_3.jpg");
        assert!((c[0].lat - 49.63694099999999).abs() < 1e-9 && (c[0].lon - 5.921276).abs() < 1e-6);
        assert_eq!(c[1].id, "cam-lu-6006");
    }

    #[test]
    fn geneva() {
        let v = json!({"features":[
            {"attributes":{"NOM":"Vengeron","DIRECTION":"toLausanne","LABEL1":"Lausanne","IMAGE":"https://app2.ge.ch/tercameras/CAM_1.jpg"},
             "geometry":{"x":6.1460,"y":46.2440}},
            {"attributes":{"NOM":"Elsewhere","LABEL1":"","IMAGE":"https://app2.ge.ch/other/CAM_2.jpg"},"geometry":{"x":6.1,"y":46.2}}
        ]});
        let c = parse_geneva(&v);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-ge-CAM_1", "Vengeron, toward Lausanne"));
    }

    #[test]
    fn lyon() {
        let v = json!({"features":[{"geometry":{"coordinates":[4.92010936,45.72302422],"type":"Point"},
            "properties":{"fournisseur":"CRITER","gid":37,"identifiant":255,"libellelong":"Boulevard de l'Université / Rue A.Bouloche",
            "nom":"Porte des Alpes","numeromaintenance":"CWBR043","observation":"Direction : Porte des Alpes","typecamera":"Web",
            "url":"https://download.data.grandlyon.com/files/rdata/pvo_patrimoine_voirie.pvocameracriter/CWBR043.JPG"}}]});
        let c = parse_lyon(&v);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].id, "cam-lyon-CWBR043");
        assert_eq!(c[0].name, "Boulevard de l'Université / Rue A.Bouloche, Direction : Porte des Alpes");
        assert!((c[0].lat - 45.72302422).abs() < 1e-9);
    }

    #[test]
    fn nebraska_keeps_cameras_in_service() {
        let v = json!({"features":[
            {"attributes":{"IRISID":"vid-001080403-00","PhotoURL":"https://dot511.nebraska.gov/images/vid-001080403-00.jpg","Status":"In Service","location":"Lincoln - N 27th St"},
             "geometry":{"x":-96.68189848016242,"y":40.886978762525395}},
            {"attributes":{"IRISID":"vid-001080403-00","PhotoURL":"https://dot511.nebraska.gov/images/vid-001080403-00.jpg","Status":"In Service","location":"Again"},
             "geometry":{"x":-96.68,"y":40.88}},
            {"attributes":{"IRISID":"vid-9","PhotoURL":"https://dot511.nebraska.gov/images/vid-9.jpg","Status":"Program","location":"Planned"},
             "geometry":{"x":-96.6,"y":40.8}}
        ]});
        let c = parse_nebraska(&v);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-ne-vid-001080403-00", "Lincoln - N 27th St"));
    }

    #[test]
    fn pictures_only_from_each_agency_folder() {
        let lu = feed_for(Id::CamLuxembourg);
        assert!(allowed(lu, "https://www.cita.lu/info_trafic/cameras/images/cccam_3.jpg"));
        assert!(!allowed(lu, "https://www.cita.lu/kml/cameras.kml"));
        assert!(!allowed(lu, "http://www.cita.lu/info_trafic/cameras/images/cccam_3.jpg"));
        let ge = feed_for(Id::CamGeneva);
        assert!(allowed(ge, "https://app2.ge.ch/tercameras/CAM_1.jpg"));
        assert!(!allowed(ge, "https://app2.ge.ch/tercameras/../admin/x.jpg"));
        let ly = feed_for(Id::CamLyon);
        assert!(!allowed(ly, "https://download.data.grandlyon.com/files/other/x.jpg"));
        let ne = feed_for(Id::CamNebraska);
        assert!(!allowed(ne, "https://dot511.nebraska.gov.evil.example/images/a.jpg"));
        assert_eq!(feed_of("cam-lyon-CWBR043").map(|f| f.id), Some(Id::CamLyon));
        assert_eq!(feed_of("cam-lu-3").map(|f| f.id), Some(Id::CamLuxembourg));
    }
}

#[cfg(test)]
mod temp_probe {
    #[test]
    fn zz_temp_run_probe_script() {
        let o = std::process::Command::new("bash").arg("../../tools/ci/probe-cams2.sh").output().expect("bash");
        panic!("PROBE OUTPUT status={:?}\n{}\n{}", o.status.code(), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}
