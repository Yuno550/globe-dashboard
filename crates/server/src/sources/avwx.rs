//! Airport weather reports (METAR) and the areas pilots are warned about (SIGMET, G-AIRMET),
//! from NOAA's Aviation Weather Center, no key. The Center is part of the US National Weather
//! Service, whose pages are "in the public domain, unless specifically noted otherwise, and
//! may be used without charge for any lawful purpose". Its API page asks programs to read the
//! ready-made files instead of large queries, so all reports come as one file every ten minutes.
//!
//! Both layers start switched off. The page asks for a list (`/api/avwx/...`) once its layer is
//! on, and only then is the Center asked: with a layer off, its feed rests (`resting`). Neither
//! list is part of the globe's own data. For looking at, never for flying.

use crate::http::Fetcher;
use crate::sources::{Id, Out};
use crate::util::{arr, f, now_ms, parse_time, s, valid_lat_lon};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use globe_core::avwx::{AirHazard, AvWx, Metar};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const TERMS: &str = "https://www.weather.gov/disclaimer";
pub const METARS: &str = "https://aviationweather.gov/data/cache/metars.cache.csv.gz";
const STATIONS: &str = "https://aviationweather.gov/data/cache/stations.cache.json.gz";
/// SIGMETs from every country but the US, US SIGMETs, and G-AIRMETs (the lower 48 states).
pub const SIGMETS: &str = "https://aviationweather.gov/api/data/isigmet?format=json";
const SIGMETS_US: &str = "https://aviationweather.gov/api/data/airsigmet?format=json";
const GAIRMETS: &str = "https://aviationweather.gov/api/data/gairmet?format=json";

const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_UNPACKED: u64 = 64 * 1024 * 1024;
const NAMES_KEEP_MS: f64 = 24.0 * 3_600_000.0;
/// A station with no report for this long is left out.
const OLD_MS: f64 = 3.0 * 3_600_000.0;
const MAX_POINTS: usize = 200;

/// Station names by code, and when they were read. They change rarely; the center makes the file once a day.
static NAMES: Mutex<Option<(f64, HashMap<String, String>)>> = Mutex::new(None);

/// When a page last asked for each list (ms): it does every five minutes while the layer is on.
static ASKED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Longer than the page's five minutes, so one late question doesn't stop a feed.
const ASKED_KEEP_MS: f64 = 12.0 * 60_000.0;
/// How soon a resting feed looks again whether its layer is on.
pub const REST_MS: f64 = 5_000.0;
pub const REST_NOTE: &str = "Asked for only while its layer is switched on";

fn asked(id: Id) -> Option<&'static AtomicU64> {
    match id {
        Id::Metars => Some(&ASKED[0]),
        Id::AirHazards => Some(&ASKED[1]),
        _ => None,
    }
}

/// Whether this feed has nobody to fetch for: one of these two, its layer off on every page.
pub fn resting(id: Id, now: f64) -> bool {
    asked(id).is_some_and(|t| now - t.load(Ordering::Relaxed) as f64 > ASKED_KEEP_MS)
}

fn unpack(body: &[u8]) -> Result<String, String> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(body)
        .take(MAX_UNPACKED)
        .read_to_string(&mut text)
        .map_err(|_| "aviationweather.gov sent a file that can't be unpacked".to_string())?;
    Ok(text)
}

fn station_names(v: &Value) -> HashMap<String, String> {
    let named = |x: &Value| (s(x, "icaoId"), globe_core::text::clip(&s(x, "site"), 60));
    v.as_array().into_iter().flatten().map(named).filter(|(id, site)| !id.is_empty() && !site.is_empty()).collect()
}

/// Puts the stations' names in. Without them the codes alone are shown.
async fn name(fx: &Fetcher, list: &mut [Metar]) {
    let fresh = NAMES.lock().is_ok_and(|n| n.as_ref().is_some_and(|n| now_ms() - n.0 < NAMES_KEEP_MS));
    if !fresh {
        match fx.bytes(STATIONS, "*/*", MAX_FILE).await.and_then(|b| crate::http::parse_json(unpack(&b)?.as_bytes(), "aviationweather.gov"))
        {
            Ok(v) => {
                let names = station_names(&v);
                if let Ok(mut n) = NAMES.lock() {
                    *n = Some((now_ms(), names));
                }
            }
            Err(e) => eprintln!("airport names: {e}"),
        }
    }
    let Ok(kept) = NAMES.lock() else { return };
    let Some((_, names)) = kept.as_ref() else { return };
    for m in list {
        m.name = names.get(&m.id).cloned().unwrap_or_default();
    }
}

pub async fn fetch_metars(fx: &Fetcher) -> Result<Out, String> {
    let text = unpack(&fx.bytes(METARS, "*/*", MAX_FILE).await?)?;
    let mut metars = globe_core::avwx::metars(&text, parse_time);
    if metars.is_empty() {
        return Err("aviationweather.gov sent no airport reports".into());
    }
    let now = now_ms();
    metars.retain(|m| now - m.t < OLD_MS);
    name(fx, &mut metars).await;
    let bad = metars.iter().filter(|m| matches!(m.cat.as_str(), "IFR" | "LIFR")).count();
    Ok(Out { note: format!("{} airports, {bad} with low clouds or poor visibility", metars.len()), metars, ..Default::default() })
}

/// The outlines of one item: a list of points, or (a warning in several areas) a list of such lists.
fn rings(coords: &Value) -> Vec<Vec<[f64; 2]>> {
    let list = coords.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if list.first().is_some_and(Value::is_array) {
        return list.iter().flat_map(rings).collect();
    }
    let all: Vec<[f64; 2]> = list.iter().filter_map(|p| Some([f(p, "lat")?, f(p, "lon")?])).filter(|p| valid_lat_lon(p[0], p[1])).collect();
    let step = all.len().div_ceil(MAX_POINTS).max(1);
    Some(all.into_iter().step_by(step).collect::<Vec<_>>()).filter(|r| r.len() >= 3).into_iter().collect()
}

fn add(out: &mut Vec<AirHazard>, coords: &Value, h: AirHazard) {
    for (n, ring) in rings(coords).into_iter().enumerate() {
        // Warnings are told apart by their own words; the same one can come from both lists.
        let words = format!("{}|{}|{}|{}|{:?}", h.product, h.hazard, h.from, h.raw, ring.first());
        let id = format!("{}-{n}", globe_core::text::hash_id(&[&words]));
        if !out.iter().any(|o| o.id == id) {
            out.push(AirHazard { id, ring, ..h.clone() });
        }
    }
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// SIGMETs of the US (`airSigmetType`) and of everywhere else, those over by now left out.
pub fn sigmets(v: &Value, now: f64, out: &mut Vec<AirHazard>) {
    for x in list(v) {
        let us = x.get("airSigmetType").is_some();
        // The US list may still carry AIRMETs, which G-AIRMETs replaced.
        if us && s(x, "airSigmetType") != "SIGMET" {
            continue;
        }
        let (from, to) = (f(x, "validTimeFrom").unwrap_or(0.0) * 1000.0, f(x, "validTimeTo").unwrap_or(0.0) * 1000.0);
        if to <= now {
            continue;
        }
        let h = AirHazard {
            product: "SIGMET".into(),
            hazard: s(x, "hazard").to_uppercase(),
            qual: globe_core::text::clip(&s(x, "qualifier"), 40),
            region: if us { "US".into() } else { globe_core::text::clip(&s(x, "firName"), 60) },
            base_ft: f(x, if us { "altitudeLow1" } else { "base" }),
            top_ft: f(x, if us { "altitudeHi1" } else { "top" }),
            from,
            to,
            raw: globe_core::text::clip(&s(x, if us { "rawAirSigmet" } else { "rawSigmet" }), 900),
            ..Default::default()
        };
        add(out, x.get("coords").unwrap_or(&Value::Null), h);
    }
}

/// G-AIRMET areas (not the freezing level lines) for the moment nearest to now.
pub fn gairmets(v: &Value, now: f64, out: &mut Vec<AirHazard>) {
    let at = |x: &Value| parse_time(&s(x, "validTime"));
    let Some(t) = list(v).iter().filter_map(at).min_by(|a, b| (a - now).abs().total_cmp(&(b - now).abs())) else { return };
    // Heights come in hundreds of feet ("180"), or as a word for the ground.
    let feet = |x: &Value, k: &str| if s(x, k) == "SFC" { Some(0.0) } else { f(x, k).map(|n| n * 100.0) };
    for x in list(v).iter().filter(|x| at(x) == Some(t) && s(x, "geom") == "AREA" && s(x, "hazard") != "FZLVL") {
        let h = AirHazard {
            product: "G-AIRMET".into(),
            hazard: s(x, "hazard").to_uppercase(),
            qual: globe_core::text::clip(&s(x, "severity"), 20),
            region: "US".into(),
            base_ft: feet(x, "base"),
            top_ft: feet(x, "top"),
            from: t,
            to: t,
            raw: globe_core::text::clip(&s(x, "due_to"), 200),
            ..Default::default()
        };
        add(out, x.get("coords").unwrap_or(&Value::Null), h);
    }
}

/// One list. No warnings in force is an empty answer (204), not a failure.
async fn ask(fx: &Fetcher, url: &str) -> Result<Value, String> {
    let b = fx.bytes(url, "application/json", MAX_FILE).await?;
    if b.is_empty() {
        return Ok(Value::Array(vec![]));
    }
    let v = crate::http::parse_json(&b, "aviationweather.gov")?;
    if v.is_array() {
        Ok(v)
    } else {
        Err("aviationweather.gov sent no list of warnings".into())
    }
}

pub async fn fetch_hazards(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let mut all = vec![];
    // Every list or none: a missing one would read as "no warnings there".
    sigmets(&ask(fx, SIGMETS).await?, now, &mut all);
    sigmets(&ask(fx, SIGMETS_US).await?, now, &mut all);
    let n = all.len();
    gairmets(&ask(fx, GAIRMETS).await?, now, &mut all);
    let note = format!("{n} SIGMET and {} G-AIRMET areas", all.len() - n);
    Ok(Out { air_hazards: all, note, ..Default::default() })
}

/// GET /api/avwx/metar or /api/avwx/avhaz, asked once that layer is on. A recording has neither.
pub async fn get_list(State(app): State<Arc<crate::App>>, Path(what): Path<String>) -> Response {
    let id = match what.as_str() {
        "metar" => Id::Metars,
        "avhaz" => Id::AirHazards,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let got = match &app.play {
        Some(_) => None,
        None => {
            if let Some(t) = asked(id) {
                t.store(now_ms() as u64, Ordering::Relaxed);
            }
            app.store.with(id, |slot| AvWx { at: slot.updated_at, metars: slot.out.metars.clone(), hazards: slot.out.air_hazards.clone() })
        }
    };
    crate::no_store(Json(got.unwrap_or_default()).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use globe_core::avwx::Kind;

    // From what the center sent on December 26, 2026 (outlines and words shortened).
    const NOW: f64 = 1_798_272_000_000.0;

    #[test]
    fn nothing_is_fetched_with_the_layer_off() {
        let now = 1e12;
        assert!(resting(Id::Metars, now) && resting(Id::AirHazards, now), "nobody asked yet");
        asked(Id::Metars).unwrap().store(now as u64, Ordering::Relaxed);
        assert!(!resting(Id::Metars, now + 300_000.0) && resting(Id::AirHazards, now), "only the layer that is on");
        assert!(resting(Id::Metars, now + ASKED_KEEP_MS + 1.0), "switched off since");
        assert!(!resting(Id::Planes, now), "no other feed waits for this");
    }

    #[test]
    fn sigmets_from_both_lists() {
        let world: Value = serde_json::json!([
            {"icaoId":"WAAA","firId":"WAAF","firName":"WAAF UJUNG PANDANG","validTimeFrom":1798254000,"validTimeTo":1798275600,"seriesId":"01","hazard":"VA","qualifier":"ERUPTION MT IBU","base":0,"top":7000,"geom":"AREA",
             "coords":[{"lon":127.717,"lat":1.433},{"lon":127.267,"lat":1},{"lon":126.933,"lat":1.217},{"lon":127.717,"lat":1.433}],"rawSigmet":"WVID21 WAAA 260300\nWAAF SIGMET 01 VALID 260300/260900 WAAA- WAAF UJUNG PANDANG FIR VA"},
            {"firName":"OVER BY NOW","validTimeFrom":1798254000,"validTimeTo":1798271000,"hazard":"TS","coords":[{"lon":1,"lat":1},{"lon":2,"lat":1},{"lon":2,"lat":2}]},
            {"firName":"IN TWO PARTS","validTimeFrom":1798254000,"validTimeTo":1798275600,"hazard":"TURB","qualifier":"SEV","base":null,"top":null,"geom":"AREAS",
             "coords":[[{"lon":1,"lat":1},{"lon":2,"lat":1},{"lon":2,"lat":2}],[{"lon":11,"lat":1},{"lon":12,"lat":1},{"lon":12,"lat":2}]]}
        ]);
        let us: Value = serde_json::json!([
            {"icaoId":"KKCI","seriesId":"2W","validTimeFrom":1798271700,"validTimeTo":1798275300,"airSigmetType":"SIGMET","hazard":"CONVECTIVE","altitudeHi1":35000,"altitudeHi2":35000,"altitudeLow1":null,"altitudeLow2":null,
             "rawAirSigmet":"WSUS33 KKCI 260755\nCONVECTIVE SIGMET 2W","severity":5,"coords":[{"lon":-124.894,"lat":45.165},{"lon":-124.84,"lat":41.74},{"lon":-127.114,"lat":41.507},{"lon":-124.894,"lat":45.165}]}
        ]);
        let mut a = vec![];
        sigmets(&world, NOW, &mut a);
        sigmets(&us, NOW, &mut a);
        sigmets(&us, NOW, &mut a);
        assert_eq!(a.len(), 4, "one is over, one has two parts, and none comes twice");
        assert_eq!((a[0].title().as_str(), a[0].heights().as_str()), ("Volcanic ash", "surface to 7,000 ft"));
        assert_eq!((a[0].region.as_str(), a[0].ring[0]), ("WAAF UJUNG PANDANG", [1.433, 127.717]));
        assert_eq!(a[1].title(), "Severe turbulence");
        assert_ne!(a[1].id, a[2].id);
        assert_eq!((a[3].kind(), a[3].heights().as_str(), a[3].to), (Kind::Storm, "up to 35,000 ft", 1_798_275_300_000.0));
    }

    #[test]
    fn gairmet_areas_for_the_nearest_time() {
        let area = |hour: &str, hazard: &str, geom: &str| {
            serde_json::json!({"tag":"1W","validTime":format!("2026-12-26T{hour}:00:00.000Z"),"hazard":hazard,"severity":"MOD","due_to":"MTN WAVE","top":"390","base":"180","product":"TANGO","geom":geom,
                "coords":[{"lat":"49.02","lon":"-117.16"},{"lat":"48.91","lon":"-114.84"},{"lat":"37.75","lon":"-103.67"}]})
        };
        let v = Value::Array(vec![area("09", "TURB-HI", "AREA"), area("09", "FZLVL", "LINE"), area("12", "TURB-HI", "AREA")]);
        let mut a = vec![];
        gairmets(&v, NOW, &mut a);
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].title().as_str(), a[0].heights().as_str()), ("Moderate turbulence at high altitude", "18,000 ft to 39,000 ft"));
        assert_eq!(a[0].from, a[0].to);
        gairmets(&Value::Array(vec![]), NOW, &mut a);
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn names_and_packed_files() {
        let v = serde_json::json!([{"icaoId":"KJFK","iataId":"JFK","site":"New York/JF Kennedy Intl"},{"icaoId":null,"site":"No code"}]);
        let n = station_names(&v);
        assert_eq!((n.len(), n["KJFK"].as_str()), (1, "New York/JF Kennedy Intl"));
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        std::io::Write::write_all(&mut z, b"raw_text,station_id").unwrap();
        assert_eq!(unpack(&z.finish().unwrap()).unwrap(), "raw_text,station_id");
        assert!(unpack(b"<html>").is_err());
    }
}
