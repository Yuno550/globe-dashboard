//! Bike share stations from GBFS (General Bikeshare Feed Specification) feeds, no key.
//! Only systems whose own `system_information` names an open license are listed, and
//! that line is read again on every fetch: a system that stops naming it is left out.
//! Only station counts are read. The feeds of single bikes (`free_bike_status`,
//! `vehicle_status`) are never asked for, and GBFS carries nothing about riders.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, now_ms, parse_time, s, valid_lat_lon};
use globe_core::model::{BikeStation, BikeSystem};
use serde_json::Value;
use std::collections::HashMap;

/// One bike share system.
pub struct System {
    /// Starts each station id, so ids from two systems never meet.
    pub key: &'static str,
    pub name: &'static str,
    pub city: &'static str,
    /// The folder its GBFS files are in.
    pub base: &'static str,
    /// The `license_id` or `license_url` its `system_information` must carry, word for word.
    pub states: &'static str,
    pub license: &'static str,
    pub license_url: &'static str,
    /// The system's own site.
    pub site: &'static str,
}

const ODBL: &str = "https://spdx.org/licenses/ODbL-1.0.html";
const CC0: &str = "https://creativecommons.org/publicdomain/zero/1.0/";
/// JCDecaux's copy of the French state's Licence Ouverte / Open Licence: free reuse,
/// commercial too, naming the source and the date of its last update.
const LICENCE_OUVERTE: &str = "https://developer.jcdecaux.com/files/Open-Licence-fr.pdf";

pub const SYSTEMS: &[System] = &[
    System {
        key: "yvr",
        name: "Mobi by Rogers",
        city: "Vancouver",
        base: "https://gbfs.kappa.fifteen.eu/gbfs/3.0/mobi/en",
        states: ODBL,
        license: "ODbL 1.0",
        license_url: ODBL,
        site: "https://www.mobibikes.ca",
    },
    System {
        key: "mrs",
        name: "levélo",
        city: "Marseille",
        base: "https://gbfs.omega.fifteen.eu/gbfs/3.0/marseille/en",
        states: ODBL,
        license: "ODbL 1.0",
        license_url: ODBL,
        site: "https://www.levelo-mpm.fr",
    },
    System {
        key: "tyo",
        name: "docomo bike share",
        city: "Tokyo",
        base: "https://api-public.odpt.org/api/v4/gbfs/docomo-cycle-tokyo",
        states: "https://creativecommons.org/licenses/by/4.0/deed.ja",
        license: "CC BY 4.0",
        license_url: "https://creativecommons.org/licenses/by/4.0/",
        site: "https://docomo-cycle.jp/",
    },
    System {
        key: "vie",
        name: "WienMobil Rad",
        city: "Vienna",
        base: "https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_wr/de",
        states: "CC0-1.0",
        license: "CC0 1.0",
        license_url: CC0,
        site: "https://www.nextbike.at/wienmobilrad/",
    },
    System {
        key: "zag",
        name: "Bajs",
        city: "Zagreb",
        base: "https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_hd/hr",
        states: "CC0-1.0",
        license: "CC0 1.0",
        license_url: CC0,
        site: "https://bajs.zagreb.hr",
    },
    System {
        key: "got",
        name: "Styr & Ställ",
        city: "Gothenburg",
        base: "https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_zg/sv",
        states: "CC0-1.0",
        license: "CC0 1.0",
        license_url: CC0,
        site: "https://styrochstall.se/sv/",
    },
    System {
        key: "bcn",
        name: "AMBici",
        city: "Barcelona area",
        base: "https://gbfs.nextbike.net/maps/gbfs/v2/nextbike_bs/ca",
        states: "CC0-1.0",
        license: "CC0 1.0",
        license_url: CC0,
        site: "https://www.ambici.cat/",
    },
    System {
        key: "dub",
        name: "dublinbikes",
        city: "Dublin",
        base: "https://api.cyclocity.fr/contracts/dublin/gbfs/v3",
        states: LICENCE_OUVERTE,
        license: "Licence Ouverte / Open Licence, JCDecaux",
        license_url: LICENCE_OUVERTE,
        site: "https://www.dublinbikes.ie/",
    },
    System {
        key: "lys",
        name: "Vélo'v",
        city: "Lyon",
        base: "https://api.cyclocity.fr/contracts/lyon/gbfs/v3",
        states: LICENCE_OUVERTE,
        license: "Licence Ouverte / Open Licence, JCDecaux",
        license_url: LICENCE_OUVERTE,
        site: "https://velov.grandlyon.com/",
    },
];

/// Shown in Feed Health; the other systems are in SYSTEMS.
pub const MAIN: &str = "https://gbfs.kappa.fifteen.eu/gbfs/3.0/mobi/en/station_status.json";
/// The specification's license fields, which every system here fills in.
pub const TERMS: &str = "https://github.com/MobilityData/gbfs/blob/master/gbfs.md";

/// A status file older than this says nothing about now.
const MAX_AGE_MS: f64 = 60.0 * 60_000.0;

/// Does the feed itself still name the open license this system is listed for?
fn states_license(info: &Value, sys: &System) -> bool {
    let d = info.get("data").unwrap_or(&Value::Null);
    s(d, "license_id") == sys.states || s(d, "license_url") == sys.states
}

/// GBFS 2 gives times as seconds since 1970, GBFS 3 as RFC 3339 text.
fn time_ms(v: &Value, k: &str) -> f64 {
    match v.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) * 1000.0,
        Some(Value::String(t)) => parse_time(t).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// GBFS 2 gives a name as text, GBFS 3 as a list with one text per language (English wins).
fn name(v: &Value) -> String {
    let list = arr(v, "name");
    let pick = list.iter().find(|n| s(n, "language").starts_with("en")).or(list.first());
    let text = pick.map(|n| s(n, "text")).unwrap_or_else(|| s(v, "name"));
    globe_core::text::clip(&text, 80)
}

fn count(v: &Value, k: &str) -> Option<u32> {
    f(v, k).filter(|n| (0.0..=10_000.0).contains(n)).map(|n| n as u32)
}

/// Older feeds write 1 and 0 for true and false.
fn yes(v: &Value, k: &str) -> bool {
    match v.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() == Some(1.0),
        _ => false,
    }
}

/// Joins where the stations are with what they hold now. Stations that are not
/// installed, or whose count is missing, are left out.
pub fn stations(key: &str, places: &Value, status: &Value) -> Vec<BikeStation> {
    let list = |v: &Value| v.get("data").map(|d| arr(d, "stations").to_vec()).unwrap_or_default();
    let now: HashMap<String, Value> = list(status).into_iter().map(|v| (s(&v, "station_id"), v)).collect();
    let mut out = Vec::new();
    for p in list(places) {
        let id = s(&p, "station_id");
        let plain = !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        let (Some(lat), Some(lon), Some(st)) = (f(&p, "lat"), f(&p, "lon"), now.get(&id)) else { continue };
        let Some(bikes) = count(st, "num_bikes_available").or_else(|| count(st, "num_vehicles_available")) else { continue };
        if !plain || !valid_lat_lon(lat, lon) || (lat == 0.0 && lon == 0.0) || !yes(st, "is_installed") {
            continue;
        }
        out.push(BikeStation {
            id: format!("{key}-{id}"),
            name: name(&p),
            lat,
            lon,
            bikes,
            // Gothenburg gives no station sizes and sends 0 free docks everywhere, which
            // would read as "full"; docks are shown only where the size is known.
            docks: count(&p, "capacity").and_then(|_| count(st, "num_docks_available")),
            renting: yes(st, "is_renting"),
            t: time_ms(st, "last_reported"),
        });
    }
    out
}

/// One system's stations, once its license line and the age of its counts are checked.
fn read(sys: &System, info: &Value, places: &Value, status: &Value, now: f64) -> Result<Vec<BikeStation>, String> {
    if !states_license(info, sys) {
        return Err("its feed no longer names the open license".into());
    }
    let made = time_ms(status, "last_updated");
    if now - made > MAX_AGE_MS {
        return Err("its counts are over an hour old".into());
    }
    let list = stations(sys.key, places, status);
    if list.is_empty() {
        return Err("it sent no stations".into());
    }
    Ok(list)
}

async fn one(fx: &Fetcher, sys: &System) -> Result<Vec<BikeStation>, String> {
    let at = |file: &str| format!("{}/{file}.json", sys.base);
    let (info, places, status) = (at("system_information"), at("station_information"), at("station_status"));
    let (info, places, status) = tokio::join!(fx.json(&info), fx.json(&places), fx.json(&status));
    read(sys, &info?, &places?, &status?, now_ms())
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let mut set = tokio::task::JoinSet::new();
    for (i, sys) in SYSTEMS.iter().enumerate() {
        let fx = fx.clone();
        set.spawn(async move { (i, one(&fx, sys).await) });
    }
    let mut got: Vec<(usize, Result<Vec<BikeStation>, String>)> = Vec::new();
    while let Some(r) = set.join_next().await {
        got.extend(r.ok());
    }
    got.sort_by_key(|g| g.0);
    let mut out = Out::default();
    let mut missing = Vec::new();
    for (i, r) in got {
        let sys = &SYSTEMS[i];
        match r {
            Ok(list) => {
                out.bike_systems.push(BikeSystem {
                    key: sys.key.into(),
                    name: sys.name.into(),
                    city: sys.city.into(),
                    license: sys.license.into(),
                    license_url: sys.license_url.into(),
                    site: sys.site.into(),
                });
                out.bikes.extend(list);
            }
            Err(e) => missing.push(format!("{}: {e}", sys.city)),
        }
    }
    if out.bikes.is_empty() {
        return Err(if missing.is_empty() { "no bike share system answered".into() } else { missing.join("; ") });
    }
    out.note = format!("{} stations in {} cities", out.bikes.len(), out.bike_systems.len());
    if !missing.is_empty() {
        out.note.push_str(&format!(". Left out now: {}", missing.join("; ")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Vancouver's Mobi (GBFS 3.0), as sent on 24 Dec 2026, cut to two stations.
    fn vancouver() -> (Value, Value, Value) {
        let info = json!({"data": {"languages": ["en"], "license_url": "https://spdx.org/licenses/ODbL-1.0.html",
            "name": [{"language": "en", "text": "Mobi by Rogers (Vancouver)"}], "system_id": "Mobibikes_CA_Vancouver",
            "timezone": "America/Vancouver"}, "last_updated": "2026-12-24T03:07:14Z", "ttl": 60, "version": "3.0"});
        let places = json!({"data": {"stations": [
            {"address": "2310 Ash St, Vancouver, BC V5Z 3C3, Canada", "capacity": 16, "is_virtual_station": false,
             "lat": 49.26496, "lon": -123.116934, "name": [{"language": "en", "text": "7th & Ash"}], "station_id": "0008"},
            {"capacity": 14, "is_virtual_station": false, "lat": 49.275679, "lon": -123.116963,
             "name": [{"language": "en", "text": "Beatty & Nelson"}], "station_id": "0027"}]}});
        let status = json!({"data": {"stations": [
            {"is_installed": true, "is_renting": true, "is_returning": true, "last_reported": "2026-12-24T03:07:40Z",
             "num_docks_available": 1, "num_vehicles_available": 15, "station_id": "0008"},
            {"is_installed": true, "is_renting": true, "is_returning": true, "last_reported": "2026-12-24T03:07:40Z",
             "num_docks_available": 0, "num_vehicles_available": 14, "station_id": "0027"}]},
            "last_updated": "2026-12-24T03:07:38Z", "ttl": 60, "version": "3.0"});
        (info, places, status)
    }

    const NOW: f64 = 1_798_081_700_000.0; // 24 Dec 2026, 03:08:20 UTC

    #[test]
    fn reads_gbfs_3() {
        let (info, places, status) = vancouver();
        let l = read(&SYSTEMS[0], &info, &places, &status, NOW).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].id.as_str(), l[0].name.as_str(), l[0].bikes, l[0].docks), ("yvr-0008", "7th & Ash", 15, Some(1)));
        assert!(l[0].renting && l[1].bikes == 14);
        assert_eq!(l[0].t, 1_798_081_660_000.0);
        // The page gets each station as a short list, and reads the same station back.
        let sent = serde_json::to_string(&l[0]).unwrap();
        assert_eq!(sent, r#"["yvr-0008","7th & Ash",49.26496,-123.116934,15,1,true,1798081660]"#);
        assert_eq!(serde_json::from_str::<BikeStation>(&sent).unwrap(), l[0]);
    }

    #[test]
    fn reads_gbfs_2() {
        // docomo bike share, Tokyo (GBFS 2.3), 24 Dec 2026.
        let places = json!({"data": {"stations": [
            {"lat": 35.760939, "lon": 139.609264, "name": "T2-54.土支田農業公園", "capacity": 9, "region_id": "9", "station_id": "1131"},
            {"lat": 35.68991, "lon": 139.69026, "name": "D6-05.新宿中央公園（水の広場）", "capacity": 9, "region_id": "5", "station_id": "10188"}]}});
        let status = json!({"ttl": 60, "last_updated": 1_798_081_658, "data": {"stations": [
            {"is_renting": true, "station_id": "1131", "is_installed": true, "is_returning": true, "last_reported": 1_798_081_658,
             "num_bikes_available": 1, "num_docks_available": 8},
            {"is_renting": true, "station_id": "10188", "is_installed": true, "is_returning": true, "last_reported": 1_798_081_658,
             "num_bikes_available": 4, "num_docks_available": 5}]}});
        let l = stations("tyo", &places, &status);
        assert_eq!(l.len(), 2);
        assert_eq!((l[1].id.as_str(), l[1].bikes, l[1].docks, l[1].t), ("tyo-10188", 4, Some(5), 1_798_081_658_000.0));
        assert!(l[1].name.contains("新宿中央公園"));
    }

    #[test]
    fn closed_and_removed_stations() {
        // Lyon and Dublin, 24 Dec 2026: an event stand that was taken away, and a
        // station that rents nothing overnight.
        let places = json!({"data": {"stations": [
            {"station_id": "1", "name": [{"text": "WOOSTOWER 2025", "language": "fr"}], "lat": 45.72463, "lon": 4.829195, "capacity": 6},
            {"station_id": "2", "name": [{"text": "BLESSINGTON STREET", "language": "en"}], "lat": 53.356769, "lon": -6.26814, "capacity": 20}]}});
        let status = json!({"data": {"stations": [
            {"station_id": "1", "num_vehicles_available": 0, "num_docks_available": 0, "is_installed": false, "is_renting": false,
             "last_reported": "2025-07-15T07:41:26Z"},
            {"station_id": "2", "num_vehicles_available": 1, "num_docks_available": 19, "is_installed": true, "is_renting": false,
             "last_reported": "2026-12-24T00:37:44Z"}]}});
        let l = stations("dub", &places, &status);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].id.as_str(), l[0].bikes, l[0].renting), ("dub-2", 1, false));
    }

    #[test]
    fn free_docks_need_a_known_size() {
        // Styr & Ställ, Gothenburg, 24 Dec 2026: no capacity, and 0 docks at every station.
        let places = json!({"data": {"stations": [
            {"station_id": "28031717", "name": "Dalgångsgatan", "short_name": "41100", "lat": 57.673431, "lon": 11.97932,
             "region_id": "658", "is_virtual_station": false}]}});
        let status = json!({"data": {"stations": [
            {"station_id": "28031717", "num_bikes_available": 6, "num_docks_available": 0, "is_installed": true, "is_renting": true,
             "is_returning": true, "last_reported": 1_798_081_678}]}});
        let l = stations("got", &places, &status);
        assert_eq!((l[0].bikes, l[0].docks), (6, None));
    }

    #[test]
    fn a_system_without_its_license_line_or_with_old_counts_is_left_out() {
        let (mut info, places, status) = vancouver();
        assert!(read(&SYSTEMS[0], &info, &places, &status, NOW + 2.0 * MAX_AGE_MS).unwrap_err().contains("old"));
        info["data"]["license_url"] = json!("https://example.org/our-own-terms");
        assert!(read(&SYSTEMS[0], &info, &places, &status, NOW).unwrap_err().contains("license"));
        // nextbike names its license by id.
        let vie = SYSTEMS.iter().find(|x| x.key == "vie").unwrap();
        assert!(states_license(&json!({"data": {"system_id": "nextbike_wr", "license_id": "CC0-1.0"}}), vie));
        assert!(!states_license(&json!({"data": {"system_id": "nextbike_wr"}}), vie));
    }

    #[test]
    fn systems_are_complete() {
        let mut keys = std::collections::HashSet::new();
        for x in SYSTEMS {
            assert!(keys.insert(x.key) && x.key.bytes().all(|b| b.is_ascii_lowercase()), "{}", x.key);
            for u in [x.base, x.license_url, x.site] {
                assert!(u.starts_with("https://"), "{} needs https: {u}", x.key);
            }
            assert!(!x.states.is_empty() && !x.license.is_empty() && !x.city.is_empty());
        }
        assert_eq!(MAIN, format!("{}/station_status.json", SYSTEMS[0].base));
    }
}
