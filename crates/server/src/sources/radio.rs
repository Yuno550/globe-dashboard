//! Internet radio stations that list where they are, from the Radio Browser
//! community directory. Opt-in: the directory states no data license, so it
//! stays off unless RADIO=true. The app links to each station's own page and
//! never plays a stream itself.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, s, valid_lat_lon};
use globe_core::model::Radio;
use serde_json::Value;

/// Radio Browser asks apps to spread requests over its servers.
pub const SERVERS: &[&str] =
    &["https://de1.api.radio-browser.info", "https://fi1.api.radio-browser.info", "https://de2.api.radio-browser.info"];
pub const PATH: &str = "/json/stations/search?has_geo_info=true&hidebroken=true&order=clickcount&reverse=true&limit=1500";
pub const ABOUT: &str = "https://www.radio-browser.info/";

/// Public receiver maps (links only; nothing is fetched from them).
pub const RECEIVERS: &[(&str, &str)] = &[
    ("OpenWebRX and other receivers (receiverbook.de)", "https://www.receiverbook.de/map"),
    ("KiwiSDR public receivers", "https://www.kiwisdr.com/"),
];

pub fn parse(v: &Value) -> Vec<Radio> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|x| {
                    let (lat, lon) = (f(x, "geo_lat")?, f(x, "geo_long")?);
                    if !valid_lat_lon(lat, lon) || (lat == 0.0 && lon == 0.0) {
                        return None;
                    }
                    let home = s(x, "homepage");
                    Some(Radio {
                        id: format!("radio-{}", s(x, "stationuuid")),
                        name: s(x, "name").chars().take(80).collect(),
                        lat,
                        lon,
                        country: s(x, "country"),
                        tags: s(x, "tags").chars().take(80).collect(),
                        link: if home.starts_with("https://") { home } else { String::new() },
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let urls: Vec<String> = SERVERS.iter().map(|b| format!("{b}{PATH}")).collect();
    let refs: Vec<&str> = urls.iter().map(String::as_str).collect();
    let (v, url) = fx.json_from(&refs, |v| if v.is_array() { Ok(()) } else { Err("not a station list".into()) }).await?;
    let radios = parse(&v);
    Ok(Out { note: format!("{} stations with a location", radios.len()), radios, url, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations() {
        let v = serde_json::json!([
            {"stationuuid":"a","name":"WNYC","geo_lat":40.7,"geo_long":-74.0,"country":"USA","tags":"news","homepage":"https://www.wnyc.org/"},
            {"stationuuid":"b","name":"No place","geo_lat":0,"geo_long":0},
            {"stationuuid":"c","name":"Plain","geo_lat":51.5,"geo_long":-0.1,"homepage":"http://x.example/"}
        ]);
        let r = parse(&v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].link, "https://www.wnyc.org/");
        assert!(r[1].link.is_empty(), "only https pages are linked");
        assert!(RECEIVERS.iter().all(|(_, u)| u.starts_with("https://")));
    }
}
