//! More public road cameras (round 1). TEMPORARY discovery test below.

#[cfg(test)]
mod discover {
    #[tokio::test]
    async fn zz_discover_camera_catalogs() {
        let urls = [
            "https://datosabiertos.malaga.eu/recursos/transporte/trafico/da_camarasTrafico-4326.geojson",
            "https://app2.ge.ch/tercameras/CAM_1.jpg",
            "https://dot511.nebraska.gov/images/vid-001080403-00.jpg",
            "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://services.arcgis.com/pA2nEVnB6tquxgOW/arcgis/rest/services/CCTV/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=2",
            "https://services.arcgis.com/pA2nEVnB6tquxgOW/arcgis/rest/services/CCTV/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://services1.arcgis.com/CNPdEkvnGl65jCX8/arcgis/rest/services/Webcams/FeatureServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=2",
            "https://services1.arcgis.com/CNPdEkvnGl65jCX8/arcgis/rest/services/Webcams/FeatureServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://eapps.ncdot.gov/services/traffic-prod/v1/cameras",
            "https://api.qldtraffic.qld.gov.au/v1/webcams",
            "https://qldtraffic.qld.gov.au/media/more/Developers-and-Data/qldtraffic-website-api-specification-v1-9.pdf",
            "https://download.data.grandlyon.com/wfs/grandlyon?SERVICE=WFS&VERSION=2.0.0&request=GetFeature&typename=pvo_patrimoine_voirie.pvocameracriter&outputFormat=application/json;%20subtype=geojson&SRSNAME=EPSG:4326&count=3",
            "https://data.grandlyon.com/geoserver/metropole-de-lyon/ows?SERVICE=WFS&VERSION=2.0.0&request=GetFeature&typename=metropole-de-lyon:pvo_patrimoine_voirie.pvocameracriter&outputFormat=application/json&SRSNAME=EPSG:4326&count=3",
            "https://www.mto.gov.on.ca/kml/trafficcameras.kml",
            "https://services2.arcgis.com/jWXb6JPWtBjOCalT/arcgis/rest/services/MODOT_Traffic_Cameras/FeatureServer?f=json",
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
                Err(e) => out.push_str(&format!("ERR {e:?}\n")),
                Ok(r) => {
                    let st = r.status();
                    let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                    let b = r.bytes().await.unwrap_or_default();
                    out.push_str(&format!("STATUS {st} TYPE {ct} LEN {}\n", b.len()));
                    if ct.contains("pdf") {
                        let t = String::from_utf8_lossy(&b);
                        for w in ["apikey", "api_key", "key="] {
                            if let Some(i) = t.find(w) {
                                out.push_str(&format!("PDF has {w}: {}\n", &t[i.saturating_sub(80)..(i + 120).min(t.len())]));
                            }
                        }
                        continue;
                    }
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
