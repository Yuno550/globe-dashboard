//! More public cameras (round 6): GeoNet's volcano cameras in New Zealand
//! (CC BY 3.0 NZ, on by default) and the USGS Ashcam list of volcano and FAA
//! weather cameras, mostly in Alaska (opt-in: USGS's own pictures are US public
//! domain, but the list mixes in FAA and partner cameras with no stated license).
//! The feed facts sit with the others in cameras.rs; this file holds their
//! parsers and the one image folder each may serve pictures from.

use super::cameras::{cam, features, feed_for, Camera};
use crate::sources::Id;
use crate::util::{arr, f, s};
use serde_json::Value;
use std::collections::HashSet;

/// The only folder on a feed's image host that pictures may come from.
pub fn folder(id: Id) -> Option<&'static str> {
    match id {
        Id::CamGeonet => Some("/volcano/cameras/latest/"),
        Id::CamUsgs => Some("/ashcam-api/images/webcams/"),
        _ => None,
    }
}

/// GeoNet's list: one GeoJSON FeatureCollection per volcano, so a camera that
/// looks at two volcanoes comes twice (kept once). Its points are written
/// [lat, lon], the other way round from GeoJSON, and its pictures are relative
/// to the list ("latest/<camera id>.jpg").
pub fn parse_geonet(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamGeonet);
    let mut seen = HashSet::new();
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .flat_map(features)
        .filter_map(|x| {
            let c = x.get("geometry")?.get("coordinates")?.as_array()?;
            let (a, b) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            // New Zealand's longitudes are all past 90 degrees (Raoul Island's is
            // west of 180), so the latitude is whichever number is within 90.
            let (lat, lon) = if a.abs() <= 90.0 && b.abs() > 90.0 {
                (a, b)
            } else if b.abs() <= 90.0 && a.abs() > 90.0 {
                (b, a)
            } else {
                return None;
            };
            let p = x.get("properties")?;
            let rel = s(p, "latest-image-large");
            if !rel.starts_with("latest/") || !rel.ends_with(".jpg") {
                return None;
            }
            cam(fd, &s(x, "id"), &s(p, "title"), lat, lon, format!("https://images.geonet.org.nz/volcano/cameras/{rel}"))
        })
        .filter(|c| seen.insert(c.id.clone()))
        .collect()
}

/// A picture older than this (by the list's own last-picture time) is a camera
/// that has gone quiet, so it is left off.
pub const USGS_MAX_AGE_S: i64 = 2 * 86_400;

/// Ashcam's list: every webcam with its code, name, place and current picture.
/// Only cameras with a picture from the last two days, a real place and a
/// current picture in Ashcam's own webcam folder are kept, one per code.
pub fn parse_usgs(v: &Value, now_s: i64) -> Vec<Camera> {
    let fd = feed_for(Id::CamUsgs);
    let mut seen = HashSet::new();
    arr(v, "webcams")
        .iter()
        .filter(|c| s(c, "hasImages") == "Y")
        .filter(|c| f(c, "lastImageTimestamp").is_some_and(|t| now_s - (t as i64) < USGS_MAX_AGE_S))
        .filter_map(|c| {
            let (lat, lon) = (f(c, "latitude")?, f(c, "longitude")?);
            // A camera listed at 0 degrees has no place yet.
            if lat == 0.0 || lon == 0.0 {
                return None;
            }
            let mut name = s(c, "webcamName");
            let volcano = s(c, "vName");
            if !volcano.is_empty() && !name.to_lowercase().contains(&volcano.to_lowercase()) {
                name = format!("{name} (looks toward {volcano})");
            }
            cam(fd, &s(c, "webcamCode"), &name, lat, lon, s(c, "currentImageUrl"))
        })
        .filter(|c| seen.insert(c.id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::cameras::{allowed, feed_of};
    use super::*;
    use serde_json::json;

    /// Two records as Ashcam sent them (shortened): one whose last picture is
    /// from 2025-03-31 and one that has no pictures.
    fn ashcam() -> Value {
        json!({"webcams":[
            {"webcamCode":"akunIsland-N","webcamName":"Akun Island - N","latitude":54.146948,"longitude":-165.60517,
             "externalUrl":"http://avcams.faa.gov/viewsite.php?bookmark=74IBZOLY","faaInd":"Y","vnum":"311320","vName":"Akutan",
             "hasImages":"Y","lastImageTimestamp":1743400286,
             "currentImageUrl":"https://avo-volcview.wr.usgs.gov/ashcam-api/images/webcams/akunIsland-N/current.jpg"},
            {"webcamCode":"akunIsland-NW","webcamName":"Akun Island - NW","latitude":54.146948,"longitude":-165.60517,
             "hasImages":"N","lastImageTimestamp":null,"currentImageUrl":null}
        ]})
    }

    #[test]
    fn usgs_keeps_cameras_with_a_recent_picture() {
        // An hour after its last picture the camera is kept, with the volcano it looks at.
        let c = parse_usgs(&ashcam(), 1743400286 + 3600);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].id, "cam-usgs-akunIsland-N");
        assert_eq!(c[0].name, "Akun Island - N (looks toward Akutan)");
        assert_eq!(c[0].img, "https://avo-volcview.wr.usgs.gov/ashcam-api/images/webcams/akunIsland-N/current.jpg");
        assert!((c[0].lat - 54.146948).abs() < 1e-9 && (c[0].lon + 165.60517).abs() < 1e-9);
        // Three days on it has gone quiet and is left off.
        assert!(parse_usgs(&ashcam(), 1743400286 + 3 * 86_400).is_empty());
    }

    /// GeoNet's all.json as it was sent on 2026-12-17 (shortened): the camera that
    /// looks at both Ngauruhoe and Tongariro is in both volcanoes' lists.
    fn geonet() -> Value {
        json!([
            {"features":[
                {"geometry":{"crs":{"type":"name","properties":{"name":"EPSG:4326"}},"type":"Point","coordinates":[-39.16732,175.48055]},
                 "volcano-id":["ngauruhoe"],"volcano-title":["Ngauruhoe"],
                 "properties":{"latest-image-medium":"latest/m-ngauruhoe.jpg","title":"Ngauruhoe from West","latest-image-thumb":"latest/t-ngauruhoe.jpg",
                   "latest-timestamp":"11:50 am (NZDT) 18 Dec 2026","height":881,"latest-image-large":"latest/ngauruhoe.jpg","azimuth":84,"ground":4},
                 "type":"Feature","id":"ngauruhoe"},
                {"geometry":{"crs":{"type":"name","properties":{"name":"EPSG:4326"}},"type":"Point","coordinates":[-39.29642,175.7663]},
                 "volcano-id":["ngauruhoe","tongariro"],"volcano-title":["Ngauruhoe","Tongariro"],
                 "properties":{"latest-image-medium":"latest/m-ngauruhoetongariro.jpg","title":"Ngauruhoe & Tongariro from South East",
                   "latest-image-thumb":"latest/t-ngauruhoetongariro.jpg","latest-timestamp":"11:50 am (NZDT) 18 Dec 2026","height":1366,
                   "latest-image-large":"latest/ngauruhoetongariro.jpg","azimuth":331,"ground":1.9},
                 "type":"Feature","id":"ngauruhoetongariro"}
            ],"type":"FeatureCollection"},
            {"features":[
                {"geometry":{"crs":{"type":"name","properties":{"name":"EPSG:4326"}},"type":"Point","coordinates":[-39.29642,175.7663]},
                 "volcano-id":["ngauruhoe","tongariro"],"volcano-title":["Ngauruhoe","Tongariro"],
                 "properties":{"title":"Ngauruhoe & Tongariro from South East","latest-image-large":"latest/ngauruhoetongariro.jpg"},
                 "type":"Feature","id":"ngauruhoetongariro"}
            ],"type":"FeatureCollection"}
        ])
    }

    #[test]
    fn geonet_reads_lat_lon_and_keeps_each_camera_once() {
        let c = parse_geonet(&geonet());
        assert_eq!(c.len(), 2, "{c:?}");
        assert_eq!(c[0].id, "cam-nz-volc-ngauruhoe");
        assert_eq!(c[0].name, "Ngauruhoe from West");
        assert_eq!(c[0].img, "https://images.geonet.org.nz/volcano/cameras/latest/ngauruhoe.jpg");
        assert!((c[0].lat + 39.16732).abs() < 1e-9 && (c[0].lon - 175.48055).abs() < 1e-9);
        assert_eq!(c[1].name, "Ngauruhoe & Tongariro from South East");
    }

    #[test]
    fn pictures_only_from_each_agency_folder() {
        let us = feed_for(Id::CamUsgs);
        assert!(allowed(us, "https://avo-volcview.wr.usgs.gov/ashcam-api/images/webcams/akutan_aksd/current.jpg"));
        assert!(!allowed(us, "https://avo-volcview.wr.usgs.gov/ashcam-api/webcamApi/webcams"));
        assert!(!allowed(us, "http://avo-volcview.wr.usgs.gov/ashcam-api/images/webcams/a/current.jpg"));
        assert!(!allowed(us, "https://avo-volcview.wr.usgs.gov/ashcam-api/images/webcams/../../x.jpg"));
        let nz = feed_for(Id::CamGeonet);
        assert!(allowed(nz, "https://images.geonet.org.nz/volcano/cameras/latest/ruapehunorth.jpg"));
        assert!(!allowed(nz, "https://images.geonet.org.nz/volcano/cameras/all.json"));
        assert!(!allowed(nz, "https://images.geonet.org.nz.evil.example/volcano/cameras/latest/a.jpg"));
        assert_eq!(feed_of("cam-usgs-akutan_aksd").map(|f| f.id), Some(Id::CamUsgs));
        assert_eq!(feed_of("cam-nz-volc-ruapehunorth").map(|f| f.id), Some(Id::CamGeonet));
    }
}
