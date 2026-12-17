//! Trains and buses that publish their positions as open data:
//! - Finland: every train's GPS position from Fintraffic's Digitraffic rail
//!   API (CC BY 4.0, no key), with its type and line from the live train list.
//! - Netherlands (opt-in): buses, trams, metros and trains from OVapi's
//!   GTFS-realtime feed (Stichting OpenGeo), which says "You are free to use
//!   this data" but names no standard license, so it stays off by default.

use crate::http::Fetcher;
use crate::sources::transit::{read_feed, RtVehicle};
use crate::sources::{ships, Out};
use crate::util::{f, now_ms, parse_time, s, valid_lat_lon};
use globe_core::model::Vehicle;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

pub const FI_URL: &str = "https://rata.digitraffic.fi/api/v1/train-locations/latest/";
pub const FI_TRAINS: &str = "https://rata.digitraffic.fi/api/v1/live-trains?version=0";
pub const FI_TERMS: &str = "https://www.digitraffic.fi/en/terms-of-service/";
pub const NL_URL: &str = "https://gtfs.ovapi.nl/nl/vehiclePositions.pb";
/// OVapi's own README, with its license line and usage policy.
pub const NL_TERMS: &str = "https://gtfs.ovapi.nl/README";
/// Positions older than this are left off.
const MAX_AGE_MS: f64 = 15.0 * 60_000.0;

/// Train number -> (type such as "IC", commuter line letter).
type FiMeta = HashMap<String, (String, String)>;
/// When the train list was last read, and what it said.
static FI_META: Mutex<(f64, Option<FiMeta>)> = Mutex::new((0.0, None));

/// "IC", "R" and the like for each train running today, from the live train list.
pub fn parse_fi_trains(v: &Value) -> FiMeta {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|t| {
            let key = format!("{}/{}", s(t, "departureDate"), s(t, "trainNumber"));
            (!s(t, "trainNumber").is_empty()).then(|| (key, (s(t, "trainType"), s(t, "commuterLineID"))))
        })
        .collect()
}

pub fn parse_fi(v: &Value, meta: &FiMeta, now: f64) -> Vec<Vehicle> {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| {
            let c = x.pointer("/location/coordinates")?.as_array()?;
            let (lon, lat) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            if !valid_lat_lon(lat, lon) {
                return None;
            }
            let (num, date) = (s(x, "trainNumber"), s(x, "departureDate"));
            if num.is_empty() {
                return None;
            }
            let t = parse_time(&s(x, "timestamp")).unwrap_or(0.0);
            if t > 0.0 && now - t > MAX_AGE_MS {
                return None;
            }
            let (kind, line) = meta.get(&format!("{date}/{num}")).cloned().unwrap_or_default();
            let label = if !line.is_empty() {
                format!("{line} train ({kind} {num})")
            } else if !kind.is_empty() {
                format!("{kind} {num}")
            } else {
                format!("Train {num}")
            };
            let speed = f(x, "speed").map(|k| format!("{k:.0} km/h")).unwrap_or_default();
            Some(Vehicle {
                id: format!("fi-{date}-{num}"),
                system: "Finland train".into(),
                route: if line.is_empty() { num } else { line },
                label,
                lat,
                lon,
                brg: 0.0,
                t,
                status: speed,
            })
        })
        .collect()
}

pub async fn fetch_fi(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let (h, v) = ships::USER_HEADER;
    // Train types change only when the day's timetable does: every 30 minutes is plenty.
    let stale = FI_META.lock().map(|m| m.1.is_none() || now - m.0 > 30.0 * 60_000.0).unwrap_or(true);
    if stale {
        if let Ok(list) = fx.json_with_header(FI_TRAINS, h, v).await {
            let m = parse_fi_trains(&list);
            if !m.is_empty() {
                if let Ok(mut g) = FI_META.lock() {
                    *g = (now, Some(m));
                }
            }
        }
    }
    let list = fx.json_with_header(FI_URL, h, v).await?;
    if !list.is_array() {
        return Err("Digitraffic sent no train list".into());
    }
    let meta = FI_META.lock().ok().and_then(|m| m.1.clone()).unwrap_or_default();
    let vehicles = parse_fi(&list, &meta, now);
    Ok(Out { note: format!("{} trains in Finland", vehicles.len()), vehicles, ..Default::default() })
}

/// OVapi's trip ids read "2026-12-16:ARR:22702:1009": day, operator, line, journey.
pub fn nl(rt: Vec<RtVehicle>, now: f64) -> Vec<Vehicle> {
    rt.into_iter()
        .filter_map(|r| {
            if !valid_lat_lon(r.lat, r.lon) || (r.lat == 0.0 && r.lon == 0.0) || (r.t > 0.0 && now - r.t > MAX_AGE_MS) {
                return None;
            }
            let parts: Vec<&str> = r.trip.split(':').collect();
            let (op, line) = (parts.get(1).copied().unwrap_or(""), parts.get(2).copied().unwrap_or(""));
            let route = if r.route.is_empty() { line.to_string() } else { r.route.clone() };
            Some(Vehicle {
                id: format!("nl-{}", r.trip),
                system: "Netherlands transit".into(),
                label: format!("{op} line {line}").trim().to_string(),
                route,
                lat: r.lat,
                lon: r.lon,
                brg: r.brg,
                t: r.t,
                status: String::new(),
            })
        })
        .take(8000)
        .collect()
}

pub async fn fetch_nl(fx: &Fetcher) -> Result<Out, String> {
    let b = fx.bytes(NL_URL, "application/x-protobuf, application/octet-stream", 24 * 1024 * 1024).await?;
    let vehicles = nl(read_feed(&b), now_ms());
    if vehicles.is_empty() && b.len() < 16 {
        return Err("OVapi sent an empty feed".into());
    }
    Ok(Out { note: format!("{} buses, trams and trains in the Netherlands", vehicles.len()), vehicles, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finnish_trains() {
        let now = parse_time("2026-12-17T02:30:00.000Z").unwrap();
        let v = serde_json::json!([
            {"accuracy":0,"isGpsLocation":true,"location":{"type":"Point","coordinates":[25.473906,65.003078]},
             "speed":51,"trainNumber":30,"departureDate":"2026-12-17","timestamp":"2026-12-17T02:27:07.000Z"},
            {"accuracy":0,"isGpsLocation":true,"location":{"type":"Point","coordinates":[27.201042,63.560769]},
             "speed":0,"trainNumber":62,"departureDate":"2026-12-17","timestamp":"2026-12-17T01:27:07.000Z"},
            {"location":{"type":"Point","coordinates":[24.94,60.17]},"speed":40,"trainNumber":9611,"departureDate":"2026-12-17","timestamp":"2026-12-17T02:29:00.000Z"}
        ]);
        let meta = parse_fi_trains(&serde_json::json!([
            {"trainNumber":30,"departureDate":"2026-12-17","trainType":"IC","commuterLineID":""},
            {"trainNumber":9611,"departureDate":"2026-12-17","trainType":"HL","commuterLineID":"R"}
        ]));
        let t = parse_fi(&v, &meta, now);
        assert_eq!(t.len(), 2, "the hour-old position is left off");
        assert_eq!((t[0].id.as_str(), t[0].label.as_str(), t[0].status.as_str()), ("fi-2026-12-17-30", "IC 30", "51 km/h"));
        assert!((t[0].lat - 65.003078).abs() < 1e-9);
        assert_eq!((t[1].route.as_str(), t[1].label.as_str()), ("R", "R train (HL 9611)"));
    }

    #[test]
    fn dutch_vehicles() {
        let now = 1_766_000_000_000.0;
        let rt = vec![
            RtVehicle { trip: "2026-12-16:ARR:22702:1009".into(), lat: 52.37, lon: 4.89, t: now - 30_000.0, ..Default::default() },
            RtVehicle { trip: "2026-12-16:CXX:M097:12".into(), lat: 0.0, lon: 0.0, t: now, ..Default::default() },
        ];
        let v = nl(rt, now);
        assert_eq!(v.len(), 1, "no position, no pin");
        assert_eq!((v[0].label.as_str(), v[0].route.as_str()), ("ARR line 22702", "22702"));
    }
}
