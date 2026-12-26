//! Trains and buses, both opt-in because their terms are each agency's own,
//! not one of the open licenses this app uses by default:
//! - NYC subway: MTA GTFS-realtime feeds (free, MTA terms), placed at the
//!   station each train is at or heading to (station list from data.ny.gov).
//! - Boston buses: MBTA V3 API (free, MassDOT developer license; 20 requests a
//!   minute without a key).

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, now_ms, s, valid_lat_lon};
use globe_core::model::Vehicle;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

pub const MTA_BASE: &str = "https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/nyct%2Fgtfs";
pub const MTA_FEEDS: &[&str] = &["", "-ace", "-bdfm", "-g", "-jz", "-nqrw", "-l", "-7", "-si"];
/// The MTA Subway Stations list on data.ny.gov (dataset 39hk-dx4f). The old
/// /api/views/…/rows.csv address now answers 410 Gone; these are the export
/// address the data.gov catalog lists and the dataset's SODA address.
pub const MTA_STATIONS: &str = "https://data.ny.gov/api/v3/views/39hk-dx4f/export.csv?accessType=DOWNLOAD";
pub const MTA_STATIONS_SODA: &str = "https://data.ny.gov/resource/39hk-dx4f.csv?$limit=5000";
pub const MBTA_URL: &str = "https://api-v3.mbta.com/vehicles?filter%5Broute_type%5D=3&include=route";
pub const MTA_TERMS: &str = "https://www.mta.info/developers/terms-and-conditions";
pub const MBTA_TERMS: &str = "https://www.mbta.com/developers/v3-api";

static STOPS: Mutex<Option<HashMap<String, (f64, f64, String)>>> = Mutex::new(None);

// ---- A small protocol-buffer reader, just enough for GTFS-realtime. ----

pub struct Pb<'a> {
    b: &'a [u8],
    i: usize,
}

pub enum Val<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    F32(f32),
    F64(f64),
}

impl<'a> Pb<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Pb { b, i: 0 }
    }

    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            v |= u64::from(c & 0x7f) << shift;
            if c & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(s)
    }
}

impl<'a> Iterator for Pb<'a> {
    type Item = (u64, Val<'a>);
    fn next(&mut self) -> Option<Self::Item> {
        if self.i >= self.b.len() {
            return None;
        }
        let key = self.varint()?;
        let (field, wire) = (key >> 3, key & 7);
        let v = match wire {
            0 => Val::Int(self.varint()?),
            1 => Val::F64(f64::from_le_bytes(self.take(8)?.try_into().ok()?)),
            2 => {
                let n = self.varint()? as usize;
                Val::Bytes(self.take(n)?)
            }
            5 => Val::F32(f32::from_le_bytes(self.take(4)?.try_into().ok()?)),
            _ => return None,
        };
        Some((field, v))
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// One vehicle from a GTFS-realtime feed: route, stop, status, position, time, label.
#[derive(Default, Debug, PartialEq)]
pub struct RtVehicle {
    pub route: String,
    pub trip: String,
    pub stop: String,
    pub status: u64,
    pub lat: f64,
    pub lon: f64,
    pub brg: f64,
    pub t: f64,
}

pub fn read_feed(b: &[u8]) -> Vec<RtVehicle> {
    let mut out = Vec::new();
    for (field, v) in Pb::new(b) {
        let (2, Val::Bytes(entity)) = (field, v) else { continue };
        for (ef, ev) in Pb::new(entity) {
            let (4, Val::Bytes(vp)) = (ef, ev) else { continue };
            let mut r = RtVehicle::default();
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
                                _ => {}
                            }
                        }
                    }
                    (4, Val::Int(x)) => r.status = x,
                    (5, Val::Int(x)) => r.t = x as f64 * 1000.0,
                    (7, Val::Bytes(x)) => r.stop = text(x),
                    _ => {}
                }
            }
            out.push(r);
        }
    }
    out
}

/// Station id -> (lat, lon, name) from the data.ny.gov station list.
pub fn read_stations(csv: &str) -> HashMap<String, (f64, f64, String)> {
    let mut lines = csv.lines();
    // Column names as the export writes them ("GTFS Stop ID") or as the SODA
    // address does ("gtfs_stop_id"); a byte-order mark may lead the file.
    let key = |h: &str| h.trim().trim_start_matches('\u{feff}').trim_matches('"').to_ascii_lowercase().replace(' ', "_");
    let head: Vec<String> = lines.next().unwrap_or("").split(',').map(key).collect();
    let col = |name: &str| head.iter().position(|h| *h == key(name));
    let (Some(id), Some(nm), Some(la), Some(lo)) = (col("GTFS Stop ID"), col("Stop Name"), col("GTFS Latitude"), col("GTFS Longitude"))
    else {
        return HashMap::new();
    };
    lines
        .filter_map(|l| {
            let c = split_csv(l);
            let lat: f64 = c.get(la)?.parse().ok()?;
            let lon: f64 = c.get(lo)?.parse().ok()?;
            let key = c.get(id)?.to_string();
            let name = c.get(nm)?.to_string();
            valid_lat_lon(lat, lon).then_some((key, (lat, lon, name)))
        })
        .collect()
}

/// Splits one CSV line, keeping commas inside quotes.
pub fn split_csv(l: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut q = false;
    for ch in l.chars() {
        match ch {
            '"' => q = !q,
            ',' if !q => out.push(String::new()),
            c => out.last_mut().expect("one field").push(c),
        }
    }
    out.iter().map(|s| s.trim().to_string()).collect()
}

pub fn subway(rt: Vec<RtVehicle>, stops: &HashMap<String, (f64, f64, String)>) -> Vec<Vehicle> {
    rt.into_iter()
        .filter_map(|r| {
            let base = r.stop.trim_end_matches(['N', 'S']);
            let (slat, slon, name) = stops.get(base)?;
            // Most MTA feeds give only the stop; use the train's own position when one is sent.
            let (lat, lon) = if r.lat != 0.0 && valid_lat_lon(r.lat, r.lon) { (r.lat, r.lon) } else { (*slat, *slon) };
            let word = match r.status {
                1 => "at",
                0 => "arriving at",
                _ => "heading to",
            };
            Some(Vehicle {
                id: format!("nyc-{}", r.trip),
                system: "NYC subway".into(),
                label: format!("{} train", r.route),
                status: format!("{word} {name}"),
                route: r.route,
                lat,
                lon,
                brg: r.brg,
                t: r.t,
            })
        })
        .collect()
}

pub fn mbta(v: &Value) -> Vec<Vehicle> {
    let routes: HashMap<String, String> = v
        .get("included")
        .and_then(Value::as_array)
        .map(|l| l.iter().map(|r| (s(r, "id"), r.get("attributes").map(|a| s(a, "short_name")).unwrap_or_default())).collect())
        .unwrap_or_default();
    v.get("data")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|x| {
                    let a = x.get("attributes")?;
                    let (lat, lon) = (f(a, "latitude")?, f(a, "longitude")?);
                    if !valid_lat_lon(lat, lon) {
                        return None;
                    }
                    let rid = x.pointer("/relationships/route/data/id").and_then(Value::as_str).unwrap_or("").to_string();
                    let route = routes.get(&rid).filter(|r| !r.is_empty()).cloned().unwrap_or(rid);
                    Some(Vehicle {
                        id: format!("mbta-{}", s(x, "id")),
                        system: "Boston bus".into(),
                        label: format!("Bus {route}"),
                        route,
                        lat,
                        lon,
                        brg: f(a, "bearing").unwrap_or(0.0),
                        t: crate::util::parse_time(&s(a, "updated_at")).unwrap_or(0.0),
                        status: s(a, "current_status").to_lowercase().replace('_', " "),
                    })
                })
                .take(2000)
                .collect()
        })
        .unwrap_or_default()
}

pub async fn fetch_nyc(fx: &Fetcher) -> Result<Out, String> {
    let have = STOPS.lock().map(|s| s.as_ref().is_some_and(|m| !m.is_empty())).unwrap_or(false);
    if !have {
        let mut m = HashMap::new();
        let mut errs = Vec::new();
        for url in [MTA_STATIONS, MTA_STATIONS_SODA] {
            match fx.text(url, "text/csv").await {
                Ok(csv) => {
                    m = read_stations(&csv);
                    if !m.is_empty() {
                        break;
                    }
                    errs.push(format!("{}: the station list had no stations", crate::http::host(url)));
                }
                Err(e) => errs.push(e),
            }
        }
        if m.is_empty() {
            return Err(format!("couldn't load the NYC station list ({})", errs.join("; then ")));
        }
        if let Ok(mut s) = STOPS.lock() {
            *s = Some(m);
        }
    }
    let stops = STOPS.lock().ok().and_then(|s| s.clone()).unwrap_or_default();
    let mut vehicles = Vec::new();
    let mut errs = 0;
    for suffix in MTA_FEEDS {
        match fx.bytes(&format!("{MTA_BASE}{suffix}"), "application/x-protobuf", 8 * 1024 * 1024).await {
            Ok(b) => vehicles.extend(subway(read_feed(&b), &stops)),
            Err(_) => errs += 1,
        }
    }
    if vehicles.is_empty() && errs > 0 {
        return Err(format!("{errs} of {} subway feeds failed", MTA_FEEDS.len()));
    }
    let now = now_ms();
    vehicles.retain(|v| v.t == 0.0 || now - v.t < 15.0 * 60_000.0);
    let gaps = if errs > 0 { format!(" · {errs} of {} line groups didn't load", MTA_FEEDS.len()) } else { String::new() };
    Ok(Out { note: format!("{} trains{gaps}", vehicles.len()), vehicles, ..Default::default() })
}

pub async fn fetch_mbta(fx: &Fetcher) -> Result<Out, String> {
    let v = fx.json(MBTA_URL).await?;
    let vehicles = mbta(&v);
    if vehicles.is_empty() && v.get("data").is_none() {
        return Err("the MBTA sent no vehicle list".into());
    }
    Ok(Out { note: format!("{} buses", vehicles.len()), vehicles, ..Default::default() })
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
                break;
            }
            out.push(b | 0x80);
        }
    }
    fn field(n: u64, bytes: &[u8], out: &mut Vec<u8>) {
        varint(n << 3 | 2, out);
        varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    #[test]
    fn reads_gtfs_realtime() {
        let mut trip = Vec::new();
        field(1, b"T123", &mut trip);
        field(5, b"A", &mut trip);
        let mut pos = Vec::new();
        varint(1 << 3 | 5, &mut pos);
        pos.extend_from_slice(&40.75f32.to_le_bytes());
        varint(2 << 3 | 5, &mut pos);
        pos.extend_from_slice(&(-73.99f32).to_le_bytes());
        let mut vp = Vec::new();
        field(1, &trip, &mut vp);
        field(2, &pos, &mut vp);
        varint(4 << 3, &mut vp);
        varint(1, &mut vp);
        varint(5 << 3, &mut vp);
        varint(1_766_000_000, &mut vp);
        field(7, b"A27N", &mut vp);
        let mut ent = Vec::new();
        field(1, b"e1", &mut ent);
        field(4, &vp, &mut ent);
        let mut msg = Vec::new();
        field(1, b"header", &mut msg);
        field(2, &ent, &mut msg);
        let r = read_feed(&msg);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].route.as_str(), r[0].stop.as_str(), r[0].status), ("A", "A27N", 1));
        assert!((r[0].lat - 40.75).abs() < 1e-4 && r[0].t == 1_766_000_000_000.0);
        let stops = read_stations(
            "\"GTFS Stop ID\",\"Stop Name\",\"GTFS Latitude\",\"GTFS Longitude\"\nA27,\"42 St, Port Authority\",40.757,-73.989\n",
        );
        assert_eq!(stops["A27"].2, "42 St, Port Authority");
        let v = subway(r, &stops);
        assert_eq!(v[0].status, "at 42 St, Port Authority");
        assert!((v[0].lat - 40.75).abs() < 1e-4, "the train's own position wins when it sends one");
        // The SODA address writes field names, and Excel-style files start with a BOM.
        let soda = read_stations(
            "\u{feff}\"gtfs_stop_id\",\"station_id\",\"stop_name\",\"gtfs_latitude\",\"gtfs_longitude\"\n\"A27\",\"1\",\"42 St-Port Authority Bus Terminal\",\"40.757308\",\"-73.989735\"\n",
        );
        assert_eq!(soda["A27"].2, "42 St-Port Authority Bus Terminal");
        let mut no_pos = read_feed(&msg);
        no_pos[0].lat = 0.0;
        no_pos[0].lon = 0.0;
        assert!((subway(no_pos, &soda)[0].lat - 40.757308).abs() < 1e-6, "a train with no position sits at its station");
        assert!(MTA_STATIONS.starts_with("https://data.ny.gov/") && !MTA_STATIONS.contains("rows.csv"));
        assert!(read_feed(&[0xff, 0xff]).is_empty());
    }

    #[test]
    fn reads_mbta() {
        let v = serde_json::json!({"data":[{"id":"y1","attributes":{"latitude":42.35,"longitude":-71.06,"bearing":90,"label":"1234","current_status":"IN_TRANSIT_TO","updated_at":"2026-12-15T20:00:00-05:00"},
            "relationships":{"route":{"data":{"id":"39","type":"route"}}}}],
            "included":[{"id":"39","type":"route","attributes":{"short_name":"39"}}]});
        let b = mbta(&v);
        assert_eq!(b.len(), 1);
        assert_eq!((b[0].label.as_str(), b[0].status.as_str()), ("Bus 39", "in transit to"));
    }
}
