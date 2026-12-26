//! More live buses, trams, trains and ferries from agencies that publish GTFS-realtime
//! vehicle positions with no key, under an open license (round 6). Each is read with
//! the same GTFS-realtime reader as Queensland and Norway (`transit_open`):
//! - Helsinki region, Finland: HSL, Creative Commons BY 4.0 ("© HSL").
//! - Adelaide, South Australia: Adelaide Metro (Department for Infrastructure and
//!   Transport), CC BY 4.0 on data.sa.gov.au.
//! - Calgary, Canada: Calgary Transit on Open Calgary, Open Government Licence –
//!   City of Calgary.
//! - Halifax, Canada: Halifax Transit, Open Government Licence – Halifax (based on
//!   the Open Government Licence – Canada 2.0).

use crate::http::Fetcher;
use crate::sources::transit::{Pb, Val};
use crate::sources::transit_open::{read, vehicles};
use crate::sources::{Id, Out};
use crate::util::now_ms;

/// One agency's feed: where it is, its terms, and how its vehicles are named.
pub struct Feed {
    pub id: Id,
    pub key: &'static str,
    pub label: &'static str,
    /// The `system` on each vehicle; the page picks the card heading and credit from it.
    pub system: &'static str,
    /// Vehicle id prefix, so ids from two agencies never meet.
    pub prefix: &'static str,
    pub url: &'static str,
    pub license: &'static str,
    /// The agency's own page that states the license for this feed.
    pub terms: &'static str,
    /// The Feed Health note: "{n} {what}".
    pub what: &'static str,
    /// False when the feed's per-vehicle times can't be trusted and the feed's own
    /// time is used for every vehicle instead.
    pub vehicle_times: bool,
}

pub const FEEDS: &[Feed] = &[
    Feed {
        id: Id::TransitHelsinki,
        key: "transit-hsl",
        label: "Buses, trams, metro, trains and ferries, Helsinki region (HSL)",
        system: "Helsinki transit",
        prefix: "hsl",
        url: "https://realtime.hsl.fi/realtime/vehicle-positions/v2/hsl",
        license: "CC BY 4.0, © HSL",
        terms: "https://www.hsl.fi/en/opendata",
        what: "buses, trams, metro trains, commuter trains and ferries in the Helsinki region",
        vehicle_times: true,
    },
    Feed {
        id: Id::TransitAdelaide,
        key: "transit-adl",
        label: "Buses, trains and trams, Adelaide (Adelaide Metro)",
        system: "Adelaide transit",
        prefix: "adl",
        url: "https://gtfs.adelaidemetro.com.au/v1/realtime/vehicle_positions",
        license: "CC BY 4.0, Adelaide Metro – Department for Infrastructure and Transport, South Australia",
        terms: "https://data.sa.gov.au/data/dataset/adelaide-metro-real-time-passenger-information",
        what: "buses, trains and trams in Adelaide",
        vehicle_times: true,
    },
    Feed {
        id: Id::TransitCalgary,
        key: "transit-yyc",
        label: "Buses and CTrains, Calgary (Calgary Transit)",
        system: "Calgary transit",
        prefix: "yyc",
        url: "https://data.calgary.ca/download/am7c-qe3u/application%2Foctet-stream",
        license: "Open Government Licence – City of Calgary",
        terms: "https://data.calgary.ca/stories/s/Open-Calgary-Terms-of-Use/u45n-7awa",
        what: "buses and CTrains in Calgary",
        // Calgary's vehicles move from one update to the next, but most carry times from
        // early 2025; the feed's own time (every 30 s) stands for those.
        vehicle_times: false,
    },
    Feed {
        id: Id::TransitHalifax,
        key: "transit-hfx",
        label: "Buses and ferries, Halifax (Halifax Transit)",
        system: "Halifax transit",
        prefix: "hfx",
        url: "https://gtfs.halifax.ca/realtime/Vehicle/VehiclePositions.pb",
        license: "Open Government Licence – Halifax",
        terms: "https://data-hrm.hub.arcgis.com/pages/open-data-licence",
        what: "buses and ferries in Halifax",
        vehicle_times: true,
    },
];

pub fn feed(id: Id) -> Option<&'static Feed> {
    FEEDS.iter().find(|f| f.id == id)
}

/// Halifax's server answers 406 unless the request also accepts any type.
const PB: &str = "application/x-protobuf, application/octet-stream, */*";

pub async fn fetch(id: Id, fx: &Fetcher) -> Result<Out, String> {
    let f = feed(id).ok_or("not a transit feed")?;
    let b = fx.bytes(f.url, PB, 16 * 1024 * 1024).await?;
    if crate::http::looks_like_html(&b) {
        return Err("the agency sent a web page instead of the feed".into());
    }
    // A GTFS-realtime message starts with its header (field 1, 0x0a); Adelaide Metro
    // sends the same bytes written out as base64 text.
    let b = if b.first() == Some(&0x0a) { b } else { from_base64(&b).ok_or("the agency sent something other than GTFS-realtime")? };
    let now = now_ms();
    let mut rt = read(&b);
    if !f.vehicle_times {
        let t = feed_time(header_time(&b), now)?;
        for r in &mut rt {
            // A vehicle's own time is kept when it is fresh; a stale or future one gives
            // way to the file's time.
            if !fresh(r.t, now) {
                r.t = t;
            }
        }
    }
    let mut vehicles = vehicles(rt, f.prefix, f.system, now);
    not_frozen(&b, vehicles.len(), now)?;
    // Calgary names neither route nor vehicle label: say which vehicle it is.
    for v in vehicles.iter_mut().filter(|v| v.label == "Vehicle") {
        v.label = format!("Vehicle {}", v.id.strip_prefix(f.prefix).unwrap_or(&v.id).trim_start_matches('-'));
    }
    Ok(Out { note: format!("{} {}", vehicles.len(), f.what), vehicles, ..Default::default() })
}

/// Within the last 15 minutes, and not over a minute ahead of this computer's clock.
fn fresh(t: f64, now: f64) -> bool {
    t > 0.0 && t <= now + 60_000.0 && now - t <= 15.0 * 60_000.0
}

/// No vehicles in a file that was made long ago is a feed that stopped, not empty streets.
pub fn not_frozen(b: &[u8], shown: usize, now: f64) -> Result<(), String> {
    match header_time(b) {
        Some(t) if shown == 0 && t > 0.0 && now - t > 15.0 * 60_000.0 => {
            Err(format!("the agency's file is {:.0} minutes old, so none of its vehicles are shown", (now - t) / 60_000.0))
        }
        _ => Ok(()),
    }
}

/// The file's own time, when it can stand for its vehicles' times.
pub fn feed_time(t: Option<f64>, now: f64) -> Result<f64, String> {
    match t {
        Some(t) if fresh(t, now) => Ok(t),
        Some(t) if t > now => Err("the agency's file is dated in the future, so its vehicles' times can't be told".into()),
        Some(_) => Err("the agency's file is over 15 minutes old".into()),
        None => Err("the agency's file carries no time, so its vehicles' times can't be told".into()),
    }
}

/// The feed's own time (FeedMessage.header.timestamp), in ms.
pub fn header_time(b: &[u8]) -> Option<f64> {
    for (field, v) in Pb::new(b) {
        if let (1, Val::Bytes(h)) = (field, v) {
            for (hf, hv) in Pb::new(h) {
                if let (3, Val::Int(t)) = (hf, hv) {
                    return Some(t as f64 * 1000.0);
                }
            }
        }
    }
    None
}

/// Standard base64 (spaces and surrounding quotes ignored), or None if it isn't base64.
pub fn from_base64(b: &[u8]) -> Option<Vec<u8>> {
    let t: Vec<u8> = b.iter().copied().filter(|c| !c.is_ascii_whitespace() && *c != b'"').collect();
    if t.len() < 4 || !t.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')) {
        return None;
    }
    let val = |c: u8| -> u32 {
        match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            _ => 63,
        }
    };
    let mut out = Vec::with_capacity(t.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in t.iter().take_while(|c| **c != b'=') {
        acc = (acc << 6) | val(c);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feed_that_stopped_is_a_failure_not_empty_streets() {
        // FeedMessage { header { version "2.0", timestamp 1_766_000_000 } } and no vehicles.
        let mut head = vec![0x0a, 0x03, b'2', b'.', b'0', 0x18];
        let mut t = 1_766_000_000u64;
        while t > 0x7f {
            head.push((t & 0x7f) as u8 | 0x80);
            t >>= 7;
        }
        head.push(t as u8);
        let mut b = vec![0x0a, head.len() as u8];
        b.extend(head);
        let made = 1_766_000_000_000.0;
        assert_eq!(header_time(&b), Some(made));
        assert!(not_frozen(&b, 0, made + 60_000.0).is_ok(), "a fresh file with nobody out is just a quiet night");
        assert!(not_frozen(&b, 0, made + 7_200_000.0).unwrap_err().contains("120 minutes"));
        assert!(not_frozen(&b, 5, made + 7_200_000.0).is_ok(), "vehicles with fresh times of their own still show");
    }

    #[test]
    fn reads_base64() {
        // The first characters of Adelaide Metro's vehicle positions answer (17 Dec 2026).
        assert_eq!(from_base64(b"Cg0KAzEuMBAA").unwrap(), [0x0a, 0x0d, 0x0a, 0x03, b'1', b'.', b'0', 0x10, 0x00]);
        assert_eq!(from_base64(b"\"aGk=\"\n").unwrap(), b"hi");
        assert!(from_base64(&[0x0a, 0x0d, 0x0a, 0x03]).is_none());
        assert!(from_base64(b"<html>").is_none());
    }

    #[test]
    fn reads_the_feed_time() {
        // Calgary's header: gtfs_realtime_version "0.1", timestamp 1797547134 (17 Dec 2026).
        let mut b = vec![0x0a, 0x0b, 0x0a, 0x03, b'0', b'.', b'1', 0x18];
        let mut t: u64 = 1_797_547_134;
        while t >= 0x80 {
            b.push((t as u8 & 0x7f) | 0x80);
            t >>= 7;
        }
        b.push(t as u8);
        assert_eq!(b.len(), 13);
        assert_eq!(header_time(&b), Some(1_797_547_134_000.0));
        assert_eq!(header_time(&[]), None);
        // The CI check of 17 Dec 2026: header 1797548527, read at 1797548546.
        let now = 1_797_548_546_000.0;
        assert_eq!(feed_time(Some(1_797_548_527_000.0), now), Ok(1_797_548_527_000.0));
        assert!(feed_time(Some(1_797_548_527_000.0), now + 20.0 * 60_000.0).unwrap_err().contains("15 minutes"));
        assert!(feed_time(Some(now + 10.0 * 60_000.0), now).unwrap_err().contains("future"));
        assert!(feed_time(None, now).is_err());
        // Calgary's vehicles carried 1736979200 (Jan 2025), or a fresh time such as 1797548513.
        assert!(!fresh(1_736_979_200_000.0, now) && fresh(1_797_548_513_000.0, now));
    }

    #[test]
    fn feeds_are_complete() {
        let mut seen = std::collections::HashSet::new();
        for f in FEEDS {
            assert!(seen.insert(f.prefix), "{} prefix is used twice", f.key);
            assert!(f.url.starts_with("https://") && f.terms.starts_with("https://"), "{} needs https", f.key);
            assert!(f.system.ends_with(" transit"), "{}: the page reads the system name", f.key);
            assert_eq!(feed(f.id).map(|x| x.key), Some(f.key));
        }
        assert!(feed(Id::Quakes).is_none());
    }
}
