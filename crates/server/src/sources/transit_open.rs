//! Buses, trains, trams and ferries from agencies that publish their GTFS-realtime
//! vehicle positions under an open license with no key:
//! - South East Queensland, Australia: Translink (Queensland Government),
//!   Creative Commons Attribution 4.0. "Authentication is not required."
//! - Norway: Entur, every operator in the country, under the Norwegian Licence
//!   for Open Government Data (NLOD). Entur asks every caller to name itself in
//!   an ET-Client-Name header, and to be credited "Data made available by Entur".

use crate::http::Fetcher;
use crate::sources::transit::{Pb, Val};
use crate::sources::Out;
use crate::util::{now_ms, valid_lat_lon};
use globe_core::model::Vehicle;

pub const SEQ_URL: &str = "https://gtfsrt.api.translink.com.au/api/realtime/SEQ/VehiclePositions";
pub const SEQ_TERMS: &str = "https://translink.com.au/about-translink/open-data/gtfs-rt";
pub const NO_URL: &str = "https://api.entur.io/realtime/v1/gtfs-rt/vehicle-positions";
pub const NO_TERMS: &str = "https://developer.entur.org/pages-intro-setup-and-access";
/// How this app names itself to Entur ("company-application").
pub const ET_CLIENT: (&str, &str) = ("ET-Client-Name", "personal-globedashboard");
const MAX_AGE_MS: f64 = 15.0 * 60_000.0;
const MAX_VEHICLES: usize = 6000;

/// One vehicle from a GTFS-realtime feed, with the entity id and the vehicle's own label.
#[derive(Default, Debug, PartialEq)]
pub struct Rt {
    pub entity: String,
    pub trip: String,
    pub route: String,
    pub vehicle: String,
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub brg: f64,
    pub speed: Option<f64>,
    pub t: f64,
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).chars().filter(|c| !c.is_control()).take(80).collect()
}

/// FeedMessage.entity (2) -> FeedEntity { id (1), vehicle (4) }.
pub fn read(b: &[u8]) -> Vec<Rt> {
    let mut out = Vec::new();
    for (field, v) in Pb::new(b) {
        let (2, Val::Bytes(entity)) = (field, v) else { continue };
        let mut r = Rt::default();
        let mut has_vehicle = false;
        for (ef, ev) in Pb::new(entity) {
            match (ef, ev) {
                (1, Val::Bytes(x)) => r.entity = text(x),
                (4, Val::Bytes(vp)) => {
                    has_vehicle = true;
                    for (vf, vv) in Pb::new(vp) {
                        match (vf, vv) {
                            (1, Val::Bytes(trip)) => {
                                for (tf, tv) in Pb::new(trip) {
                                    match (tf, tv) {
                                        (1, Val::Bytes(x)) => r.trip = text(x),
                                        (5, Val::Bytes(x)) => r.route = text(x),
                                        _ => {}
                                    }
                                }
                            }
                            (2, Val::Bytes(pos)) => {
                                for (pf, pv) in Pb::new(pos) {
                                    match (pf, pv) {
                                        (1, Val::F32(x)) => r.lat = x as f64,
                                        (2, Val::F32(x)) => r.lon = x as f64,
                                        (3, Val::F32(x)) => r.brg = x as f64,
                                        (5, Val::F32(x)) => r.speed = Some(x as f64),
                                        _ => {}
                                    }
                                }
                            }
                            (5, Val::Int(x)) => r.t = x as f64 * 1000.0,
                            (8, Val::Bytes(veh)) => {
                                for (df, dv) in Pb::new(veh) {
                                    match (df, dv) {
                                        (1, Val::Bytes(x)) => r.vehicle = text(x),
                                        (2, Val::Bytes(x)) => r.label = text(x),
                                        _ => {}
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if has_vehicle {
            out.push(r);
        }
    }
    out
}

/// Turns feed vehicles into map vehicles for one system ("Queensland transit").
pub fn vehicles(rt: Vec<Rt>, prefix: &str, system: &str, now: f64) -> Vec<Vehicle> {
    let mut seen = std::collections::HashSet::new();
    rt.into_iter()
        .filter_map(|r| {
            if !valid_lat_lon(r.lat, r.lon) || (r.lat == 0.0 && r.lon == 0.0) || (r.t > 0.0 && now - r.t > MAX_AGE_MS) {
                return None;
            }
            let key = [&r.vehicle, &r.entity, &r.trip].into_iter().find(|k| !k.is_empty())?.clone();
            if !seen.insert(key.clone()) {
                return None;
            }
            let route = r.route.clone();
            let label = match (route.is_empty(), r.label.is_empty()) {
                (false, false) => format!("Route {route} · {}", r.label),
                (false, true) => format!("Route {route}"),
                (true, false) => r.label.clone(),
                (true, true) => "Vehicle".to_string(),
            };
            Some(Vehicle {
                id: format!("{prefix}-{key}"),
                system: system.into(),
                route,
                label,
                lat: r.lat,
                lon: r.lon,
                brg: r.brg,
                t: r.t,
                status: r.speed.filter(|s| s.is_finite() && *s >= 0.0).map(|s| format!("{:.0} km/h", s * 3.6)).unwrap_or_default(),
            })
        })
        .take(MAX_VEHICLES)
        .collect()
}

const PB: &str = "application/x-protobuf, application/octet-stream";

pub async fn fetch_seq(fx: &Fetcher) -> Result<Out, String> {
    let b = fx.bytes(SEQ_URL, PB, 16 * 1024 * 1024).await?;
    if crate::http::looks_like_html(&b) {
        return Err("Translink sent a web page instead of the feed".into());
    }
    let now = now_ms();
    let vehicles = vehicles(read(&b), "seq", "Queensland transit", now);
    crate::sources::transit_world::not_frozen(&b, vehicles.len(), now)?;
    Ok(Out {
        note: format!("{} buses, trains, trams and ferries in South East Queensland", vehicles.len()),
        vehicles,
        ..Default::default()
    })
}

pub async fn fetch_norway(fx: &Fetcher) -> Result<Out, String> {
    let b = fx.bytes_with_header(NO_URL, PB, 24 * 1024 * 1024, ET_CLIENT.0, ET_CLIENT.1).await?;
    if crate::http::looks_like_html(&b) {
        return Err("Entur sent a web page instead of the feed".into());
    }
    let now = now_ms();
    let vehicles = vehicles(read(&b), "no", "Norway transit", now);
    crate::sources::transit_world::not_frozen(&b, vehicles.len(), now)?;
    Ok(Out { note: format!("{} buses, trains, trams and boats in Norway", vehicles.len()), vehicles, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }
    fn bytes(field: u64, body: &[u8], out: &mut Vec<u8>) {
        varint(field << 3 | 2, out);
        varint(body.len() as u64, out);
        out.extend_from_slice(body);
    }
    fn f32f(field: u64, x: f32, out: &mut Vec<u8>) {
        varint(field << 3 | 5, out);
        out.extend_from_slice(&x.to_le_bytes());
    }

    /// A FeedMessage with one vehicle, built the way GTFS-realtime lays it out.
    #[allow(clippy::too_many_arguments)]
    fn feed(entity: &str, trip: &str, route: &str, veh: &str, label: &str, lat: f32, lon: f32, t: u64) -> Vec<u8> {
        let mut td = Vec::new();
        bytes(1, trip.as_bytes(), &mut td);
        bytes(5, route.as_bytes(), &mut td);
        let mut pos = Vec::new();
        f32f(1, lat, &mut pos);
        f32f(2, lon, &mut pos);
        f32f(3, 90.0, &mut pos);
        f32f(5, 10.0, &mut pos);
        let mut vd = Vec::new();
        bytes(1, veh.as_bytes(), &mut vd);
        bytes(2, label.as_bytes(), &mut vd);
        let mut vp = Vec::new();
        bytes(1, &td, &mut vp);
        bytes(2, &pos, &mut vp);
        varint(5 << 3, &mut vp);
        varint(t, &mut vp);
        bytes(8, &vd, &mut vp);
        let mut ent = Vec::new();
        bytes(1, entity.as_bytes(), &mut ent);
        bytes(4, &vp, &mut ent);
        let mut msg = Vec::new();
        bytes(2, &ent, &mut msg);
        msg
    }

    #[test]
    fn reads_vehicles() {
        let mut b = feed("VU-1", "trip-1", "66", "bus-42", "Cultural Centre", -27.47, 153.02, 1_797_000_000);
        b.extend(feed("VU-2", "trip-2", "", "", "", 0.0, 0.0, 1_797_000_000));
        let rt = read(&b);
        assert_eq!(rt.len(), 2);
        assert_eq!((rt[0].entity.as_str(), rt[0].vehicle.as_str(), rt[0].route.as_str()), ("VU-1", "bus-42", "66"));
        assert!((rt[0].lat + 27.47).abs() < 1e-4);
        let v = vehicles(rt, "seq", "Queensland transit", 1_797_000_060_000.0);
        assert_eq!(v.len(), 1, "no position, no pin");
        assert_eq!(v[0].id, "seq-bus-42");
        assert_eq!(v[0].label, "Route 66 · Cultural Centre");
        assert_eq!(v[0].status, "36 km/h");
        let old = vehicles(read(&b), "seq", "Queensland transit", 1_797_000_000_000.0 + 3_600_000.0);
        assert!(old.is_empty(), "positions over 15 minutes old are left off");
    }
}
