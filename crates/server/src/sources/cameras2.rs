//! More public road cameras (round 1). TEMPORARY discovery test below.

#[cfg(test)]
mod discover {
    #[tokio::test]
    async fn zz_discover_camera_catalogs() {
        let urls = [
            "https://www.cita.lu/kml/cameras.kml",
            "https://www.cita.lu/info_trafic/cameras/images/cccam_3.jpg",
            "https://www.mto.gov.on.ca/kml/trafficcameras.kml",
            "https://data.grandlyon.com/geoserver/metropole-de-lyon/ows?SERVICE=WFS&VERSION=2.0.0&request=GetFeature&typename=metropole-de-lyon:pvo_patrimoine_voirie.pvocameracriter&outputFormat=application/json&SRSNAME=EPSG:4326",
            "https://ge.ch/terags/rest/services/SITG/INFOMOB_CAMERA_TEMPS_REEL/MapServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json",
            "https://gis.siouxfalls.gov/arcgis/rest/services/Data/Traffic/MapServer/8/query?where=1%3D1&outFields=*&outSR=4326&f=json",
            "https://kygisserver.ky.gov/arcgis/rest/services/WGS84WM_Services/Ky_WebCams_WGS84WM/MapServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://kygisserver.ky.gov/arcgis/rest/services/WGS84WM_Services/Ky_WebCams_WGS84WM/MapServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://services2.arcgis.com/CcI36Pduqd0OR4W9/arcgis/rest/services/trafficCamerasCur_Prd/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://services2.arcgis.com/CcI36Pduqd0OR4W9/arcgis/rest/services/trafficCamerasCur_Prd/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://services2.arcgis.com/jWXb6JPWtBjOCalT/arcgis/rest/services/MODOT_Traffic_Cameras/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://services2.arcgis.com/jWXb6JPWtBjOCalT/arcgis/rest/services/MODOT_Traffic_Cameras/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer?f=json",
            "https://services.arcgis.com/ZOyb2t4B0UYuYNYH/arcgis/rest/services/SDOT_Traffic_Cameras/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://maps2.dcgis.dc.gov/dcgis/rest/services/DCGIS_DATA/Transportation_Sensors_WebMercator/MapServer/93/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://enterprise.firstmap.delaware.gov/arcgis/rest/services/Transportation/DE_TMC_Traffic_Feeds/FeatureServer/1/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://utility.arcgis.com/usrsvcs/servers/c5b5971a1c1248faa95649d081849aa1/rest/services/AGOL/OpenData/MapServer/7/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=3",
            "https://services.arcgis.com/uUvqNMGPm7axC2dD/arcgis/rest/services/TripCheck_Cameras/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=2",
        ];
        let c = reqwest::Client::builder()
            .user_agent("globe-dashboard/0.3 (personal dashboard)")
            .timeout(std::time::Duration::from_secs(40))
            .build()
            .unwrap();
        let mut out = String::new();
        for u in urls {
            out.push_str(&format!("\n=====URL {u}\n"));
            match c.get(u).header("Accept", "*/*").send().await {
                Err(e) => out.push_str(&format!("ERR {e}\n")),
                Ok(r) => {
                    let st = r.status();
                    let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                    let b = r.bytes().await.unwrap_or_default();
                    out.push_str(&format!("STATUS {st} TYPE {ct} LEN {}\n", b.len()));
                    if ct.starts_with("image") {
                        out.push_str(&format!("FIRST {:?}\n", &b[..b.len().min(8)]));
                        continue;
                    }
                    let t = String::from_utf8_lossy(&b);
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) {
                        if let Some(fs) = v.get("features").and_then(|x| x.as_array()) {
                            out.push_str(&format!("FEATURES {} exceeded={:?}\n", fs.len(), v.get("exceededTransferLimit")));
                            for f in fs.iter().take(2) {
                                out.push_str(&format!("{}\n", f.to_string().chars().take(1500).collect::<String>()));
                            }
                            continue;
                        }
                    }
                    out.push_str(&t.chars().take(2500).collect::<String>());
                    out.push('\n');
                }
            }
        }
        panic!("DISCOVERY OUTPUT{out}");
    }
}
