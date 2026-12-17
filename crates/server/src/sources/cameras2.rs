//! More public road cameras (round 1). TEMPORARY discovery test below.

#[cfg(test)]
mod discover {
    #[tokio::test]
    async fn zz_discover_camera_catalogs() {
        let urls = [
            "https://data.grandlyon.com/geoserver/metropole-de-lyon/ows?SERVICE=WFS&VERSION=2.0.0&request=GetFeature&typename=metropole-de-lyon:pvo_patrimoine_voirie.pvocameracriter&outputFormat=application/json&SRSNAME=EPSG:4326",
            "https://download.data.grandlyon.com/files/rdata/pvo_patrimoine_voirie.pvocameracriter/CWBR043.JPG",
            "https://ctraficomovilidad.malaga.eu/recursos/movilidad/camaras_trafico/TV-87.jpg",
            "https://www.cita.lu/info_trafic/cameras/images/cccam_6006.jpg",
            "https://udottraffic.utah.gov/1_devices/aux17343.jpeg",
            "https://mapping.modot.org/arcgis/rest/services/TravelerInformation/NWSDATA/MapServer/0/query?where=1%3D1&outFields=*&outSR=4326&f=json&resultRecordCount=2",
            "https://mapping.modot.org/arcgis/rest/services/TravelerInformation/NWSDATA/MapServer/0/query?where=1%3D1&returnCountOnly=true&f=json",
            "https://mapping.modot.org/arcgis/rest/services/TravelerInformation/NWSDATA/MapServer?f=json",
            "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/0/query?where=1%3D1&outFields=IRISID,PhotoURL,Status,location&outSR=4326&f=json",
            "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/0?f=json",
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
                            let mut seen = std::collections::BTreeMap::new();
                            for f in fs {
                                let a = f.get("attributes").or(f.get("properties"));
                                for k in ["Status", "typecamera", "PhotoURL", "url"] {
                                    if let Some(v) = a.and_then(|a| a.get(k)).and_then(|v| v.as_str()) {
                                        let v: String = v.chars().take(40).collect();
                                        *seen.entry(format!("{k}={v}")).or_insert(0) += 1;
                                    }
                                }
                            }
                            out.push_str(&format!("VALUES {:?}\n", seen.iter().filter(|(_, n)| **n > 1).take(30).collect::<Vec<_>>()));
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
