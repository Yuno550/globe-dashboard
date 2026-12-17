//! Buses, trams and metros across the Netherlands from the NDOV best-effort KV6 stream:
//! every operator's vehicle positions (KV6posinfo), published by the NDOV loket and
//! GOVI, who state that ND-OV data is available under CC0 (https://govi.nu/realtime.html);
//! DOVA's concession terms ("Concessiebijlage Datasets OV") release the data the
//! operators deliver as open data under CC0. The stream is ZeroMQ over plain TCP
//! (pubsub.besteffort.ndovloket.nl:7658), fair use, one connection per stream. Each
//! fetch opens one connection, subscribes to the operators' KV6 topics, listens for a
//! while and closes; the server keeps the last position of each vehicle for 15 minutes.
//! Positions come in the Dutch national grid (RD New) and are turned into degrees here.

use crate::sources::Out;
use crate::util::{now_ms, parse_time, valid_lat_lon};
use chrono::{Datelike, Duration as CDuration, NaiveDate, NaiveDateTime, Weekday};
use globe_core::model::Vehicle;
use std::collections::HashMap;
use std::io::Read;
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::Instant;

pub const ADDR: &str = "pubsub.besteffort.ndovloket.nl:7658";
/// GOVI's page that gives the stream's address, its topics, fair use and CC0.
pub const PAGE: &str = "https://govi.nu/realtime.html";
pub const LICENSE_URL: &str = "https://creativecommons.org/publicdomain/zero/1.0/";
/// One topic per operator group, as GOVI lists them (KV6posinfo alone can't be asked for).
pub const TOPICS: &[&str] = &[
    "/ARR/KV6posinfo",
    "/CXX/KV6posinfo",
    "/IVU/KV6posinfo",
    "/EBS/KV6posinfo",
    "/GVB/KV6posinfo",
    "/OPENOV/KV6posinfo",
    "/QBUZZ/KV6posinfo",
    "/RIG/KV6posinfo",
    "/KEOLIS/KV6posinfo",
];
pub const SYSTEM: &str = "Netherlands transit (NDOV)";
const LISTEN: Duration = Duration::from_secs(30);
/// At most this much is read in one listen, and one frame may be at most this big.
const MAX_READ: usize = 32 * 1024 * 1024;
const MAX_FRAME: usize = 8 * 1024 * 1024;
const MAX_XML: u64 = 8 * 1024 * 1024;
const MAX_VEHICLES: usize = 8000;
/// The server never remembers more vehicles than this, whatever the stream sends.
const MAX_KEPT: usize = 20_000;
const MAX_AGE_MS: f64 = 15.0 * 60_000.0;

/// One vehicle position from a KV6 message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pos {
    pub owner: String,
    pub line: String,
    pub vehicle: String,
    pub lat: f64,
    pub lon: f64,
    pub t: f64,
    /// Seconds late (negative: early), as the operator reports it.
    pub punctuality: Option<i64>,
}

/// RD New (EPSG:28992) metres to WGS84 degrees, with the published polynomial
/// approximation (Schreutelkamp and Strang van Hees), good to about a metre.
pub fn rd_to_wgs84(x: f64, y: f64) -> (f64, f64) {
    const LAT: &[(i32, i32, f64)] = &[
        (0, 1, 3235.65389),
        (2, 0, -32.58297),
        (0, 2, -0.24750),
        (2, 1, -0.84978),
        (0, 3, -0.06550),
        (2, 2, -0.01709),
        (1, 0, -0.00738),
        (4, 0, 0.00530),
        (2, 3, -0.00039),
        (4, 1, 0.00033),
        (1, 1, -0.00012),
    ];
    const LON: &[(i32, i32, f64)] = &[
        (1, 0, 5260.52916),
        (1, 1, 105.94684),
        (1, 2, 2.45656),
        (3, 0, -0.81885),
        (1, 3, 0.05594),
        (3, 1, -0.05607),
        (0, 1, 0.01199),
        (3, 2, -0.00256),
        (1, 4, 0.00128),
        (0, 2, 0.00022),
        (2, 0, -0.00022),
        (5, 0, 0.00026),
    ];
    let (dx, dy) = ((x - 155_000.0) * 1e-5, (y - 463_000.0) * 1e-5);
    let sum = |t: &[(i32, i32, f64)]| t.iter().map(|(p, q, k)| k * dx.powi(*p) * dy.powi(*q)).sum::<f64>();
    (52.155_174_40 + sum(LAT) / 3600.0, 5.387_206_21 + sum(LON) / 3600.0)
}

fn last_sunday(year: i32, month: u32) -> Option<NaiveDate> {
    let next = if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1)? } else { NaiveDate::from_ymd_opt(year, month + 1, 1)? };
    let mut d = next.pred_opt()?;
    while d.weekday() != Weekday::Sun {
        d = d.pred_opt()?;
    }
    Some(d)
}

/// Summer time in the EU: from 01:00 UTC on the last Sunday in March to 01:00 UTC on
/// the last Sunday in October.
fn eu_summer(utc: NaiveDateTime) -> bool {
    let y = utc.year();
    match (last_sunday(y, 3).and_then(|d| d.and_hms_opt(1, 0, 0)), last_sunday(y, 10).and_then(|d| d.and_hms_opt(1, 0, 0))) {
        (Some(a), Some(b)) => utc >= a && utc < b,
        _ => false,
    }
}

/// KV6 times are Dutch local time with no offset ("2026-12-17T23:21:01"); a time
/// that carries its own offset is read as it is.
pub fn nl_time(s: &str) -> Option<f64> {
    let s = s.trim();
    let tail = s.get(19..).unwrap_or("");
    if s.ends_with('Z') || tail.contains('+') || tail.contains('-') {
        return parse_time(s);
    }
    let local = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    let summer = local - CDuration::hours(2);
    let utc = if eu_summer(summer) { summer } else { local - CDuration::hours(1) };
    Some(utc.and_utc().timestamp_millis() as f64)
}

fn tag<'a>(b: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let i = b.find(&open)? + open.len();
    let j = b[i..].find(&format!("</{name}>"))?;
    Some(b[i..i + j].trim())
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && *c != '<' && *c != '>').take(40).collect()
}

/// Every KV6 block with a known position (rd-x and rd-y; -1 means unknown).
pub fn parse_kv6(xml: &str) -> Vec<Pos> {
    let starts: Vec<usize> = xml.match_indices("<dataownercode>").map(|(i, _)| i).collect();
    let mut out = Vec::new();
    for (n, &i) in starts.iter().enumerate() {
        let block = &xml[i..starts.get(n + 1).copied().unwrap_or(xml.len())];
        let num = |k: &str| tag(block, k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let (Some(x), Some(y)) = (num("rd-x"), num("rd-y")) else { continue };
        // RD New covers the Netherlands with x and y in these ranges; -1 marks no fix.
        if !(-7_000.0..=300_000.0).contains(&x) || !(289_000.0..=629_000.0).contains(&y) || x <= 0.0 {
            continue;
        }
        let vehicle = clean(tag(block, "vehiclenumber").unwrap_or(""));
        let owner = clean(tag(block, "dataownercode").unwrap_or(""));
        if vehicle.is_empty() || owner.is_empty() {
            continue;
        }
        let (lat, lon) = rd_to_wgs84(x, y);
        if !valid_lat_lon(lat, lon) {
            continue;
        }
        out.push(Pos {
            owner,
            line: clean(tag(block, "lineplanningnumber").unwrap_or("")),
            vehicle,
            lat,
            lon,
            t: tag(block, "timestamp").and_then(nl_time).unwrap_or(0.0),
            punctuality: tag(block, "punctuality").and_then(|v| v.parse::<i64>().ok()),
        });
    }
    out
}

/// The last place and heading of each vehicle heard.
pub struct Track {
    pub p: Pos,
    pub brg: f64,
}

static SEEN: Mutex<Option<HashMap<String, Track>>> = Mutex::new(None);

fn bearing(a: &Pos, b: &Pos) -> f64 {
    let (p1, p2) = (a.lat.to_radians(), b.lat.to_radians());
    let dl = (b.lon - a.lon).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// Adds one position, keeping the heading from the vehicle's last move of 15 m or more.
pub fn apply(m: &mut HashMap<String, Track>, p: Pos) {
    let key = format!("{}-{}", p.owner, p.vehicle);
    if let Some(tr) = m.get_mut(&key) {
        if p.t < tr.p.t {
            return;
        }
        let (dy, dx) = ((p.lat - tr.p.lat) * 111_320.0, (p.lon - tr.p.lon) * 111_320.0 * p.lat.to_radians().cos());
        if dx.hypot(dy) >= 15.0 {
            tr.brg = bearing(&tr.p, &p);
        }
        tr.p = p;
        return;
    }
    if m.len() < MAX_KEPT {
        m.insert(key, Track { p, brg: 0.0 });
    }
}

fn status(p: Option<i64>) -> String {
    match p {
        Some(s) if s.abs() < 60 => "on time".into(),
        Some(s) if s > 0 => format!("{} min late", s / 60),
        Some(s) => format!("{} min early", -s / 60),
        None => String::new(),
    }
}

/// The vehicles heard in the last 15 minutes, newest first.
pub fn current(m: &mut HashMap<String, Track>, now: f64) -> Vec<Vehicle> {
    m.retain(|_, tr| tr.p.t > 0.0 && now - tr.p.t <= MAX_AGE_MS && tr.p.t <= now + 120_000.0);
    let mut v: Vec<&Track> = m.values().collect();
    v.sort_by(|a, b| b.p.t.total_cmp(&a.p.t));
    v.into_iter()
        .take(MAX_VEHICLES)
        .map(|tr| {
            let p = &tr.p;
            Vehicle {
                id: format!("ndov-{}-{}", p.owner, p.vehicle),
                system: SYSTEM.into(),
                route: p.line.clone(),
                label: if p.line.is_empty() {
                    format!("{} vehicle {}", p.owner, p.vehicle)
                } else {
                    format!("{} line {}", p.owner, p.line)
                },
                lat: p.lat,
                lon: p.lon,
                brg: tr.brg,
                t: p.t,
                status: status(p.punctuality),
            }
        })
        .collect()
}

// ---- A small ZeroMQ (ZMTP 3.0, NULL security) subscriber, just enough for this stream. ----

/// Our greeting: signature, version 3.0, the NULL mechanism, not a server.
pub fn greeting() -> Vec<u8> {
    let mut g = vec![0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0x7f, 3, 0];
    let mut mech = b"NULL".to_vec();
    mech.resize(20, 0);
    g.extend(mech);
    g.push(0);
    g.extend([0u8; 31]);
    g
}

/// One ZMTP frame: flags (1 more, 2 long, 4 command), size, body.
pub fn frame(flags: u8, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(body.len() + 9);
    if body.len() < 256 {
        f.extend([flags, body.len() as u8]);
    } else {
        f.push(flags | 2);
        f.extend((body.len() as u64).to_be_bytes());
    }
    f.extend_from_slice(body);
    f
}

/// The READY command of a SUB socket.
pub fn ready() -> Vec<u8> {
    let mut b = b"\x05READY\x0bSocket-Type".to_vec();
    b.extend(3u32.to_be_bytes());
    b.extend(b"SUB");
    b
}

enum Stop {
    /// The listening time is up, or enough was read.
    Done,
    Err(String),
}

struct Conn {
    s: TcpStream,
    buf: Vec<u8>,
    end: Instant,
    total: usize,
}

impl Conn {
    async fn write(&mut self, b: &[u8]) -> Result<(), String> {
        let mut i = 0;
        while i < b.len() {
            match tokio::time::timeout(Duration::from_secs(10), self.s.writable()).await {
                Err(_) => return Err("the NDOV stream did not take our request".into()),
                Ok(Err(e)) => return Err(format!("the NDOV stream broke off ({e})")),
                Ok(Ok(())) => {}
            }
            match self.s.try_write(&b[i..]) {
                Ok(n) => i += n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(format!("the NDOV stream broke off ({e})")),
            }
        }
        Ok(())
    }

    async fn need(&mut self, n: usize) -> Result<Vec<u8>, Stop> {
        let mut tmp = vec![0u8; 64 * 1024];
        while self.buf.len() < n {
            if self.total >= MAX_READ {
                return Err(Stop::Done);
            }
            match tokio::time::timeout_at(self.end, self.s.readable()).await {
                Err(_) => return Err(Stop::Done),
                Ok(Err(e)) => return Err(Stop::Err(format!("the NDOV stream broke off ({e})"))),
                Ok(Ok(())) => {}
            }
            match self.s.try_read(&mut tmp) {
                Ok(0) => return Err(Stop::Err("the NDOV stream closed the connection".into())),
                Ok(k) => {
                    self.total += k;
                    self.buf.extend_from_slice(&tmp[..k]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(Stop::Err(format!("the NDOV stream broke off ({e})"))),
            }
        }
        Ok(self.buf.drain(..n).collect())
    }

    /// One frame: (flags, body).
    async fn frame(&mut self) -> Result<(u8, Vec<u8>), Stop> {
        let flags = self.need(1).await?[0];
        let len = if flags & 2 != 0 {
            let b = self.need(8).await?;
            u64::from_be_bytes(b.try_into().map_err(|_| Stop::Err("bad frame".into()))?) as usize
        } else {
            self.need(1).await?[0] as usize
        };
        if len > MAX_FRAME {
            return Err(Stop::Err("the NDOV stream sent a frame that is too big".into()));
        }
        Ok((flags, self.need(len).await?))
    }

    /// One whole message (all its frames), or None for a command.
    async fn message(&mut self) -> Result<Option<Vec<Vec<u8>>>, Stop> {
        let (mut flags, body) = self.frame().await?;
        if flags & 4 != 0 {
            return Ok(None);
        }
        let mut parts = vec![body];
        while flags & 1 != 0 && parts.len() < 8 {
            let (f, b) = self.frame().await?;
            flags = f;
            parts.push(b);
        }
        Ok(Some(parts))
    }
}

/// The XML of a KV6 message body (gzip, or plain XML).
pub fn unpack(body: &[u8]) -> Option<String> {
    let mut s = String::new();
    if body.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(body).take(MAX_XML).read_to_string(&mut s).ok()?;
    } else {
        s = String::from_utf8_lossy(&body[..body.len().min(MAX_XML as usize)]).into_owned();
    }
    Some(s)
}

/// Listens to the operators' KV6 topics for `LISTEN`, handing each message's XML to `each`.
async fn listen(mut each: impl FnMut(&str)) -> Result<usize, String> {
    let s = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(ADDR))
        .await
        .map_err(|_| "the NDOV stream didn't answer in 15 seconds".to_string())?
        .map_err(|e| format!("the NDOV stream refused the connection ({e})"))?;
    let mut c = Conn { s, buf: Vec::new(), end: Instant::now() + LISTEN, total: 0 };
    let stop = |e: Stop| match e {
        Stop::Done => "the NDOV stream sent nothing in time".to_string(),
        Stop::Err(e) => e,
    };
    c.write(&greeting()).await?;
    let g = c.need(64).await.map_err(stop)?;
    if g[0] != 0xff || g[9] != 0x7f || g[10] < 3 {
        return Err("the NDOV address did not answer as a ZeroMQ 3 stream".into());
    }
    c.write(&frame(4, &ready())).await?;
    for t in TOPICS {
        let mut b = vec![1u8];
        b.extend(t.as_bytes());
        c.write(&frame(0, &b)).await?;
    }
    let mut msgs = 0usize;
    loop {
        match c.message().await {
            Ok(None) => {}
            Ok(Some(parts)) => {
                let kv6 = String::from_utf8_lossy(&parts[0]).ends_with("KV6posinfo");
                if let (true, Some(xml)) = (kv6, parts.get(1).and_then(|b| unpack(b))) {
                    each(&xml);
                    msgs += 1;
                }
            }
            Err(Stop::Done) => break,
            Err(Stop::Err(e)) => {
                if msgs > 0 {
                    break;
                }
                return Err(e);
            }
        }
    }
    Ok(msgs)
}

pub async fn fetch() -> Result<Out, String> {
    let mut got: Vec<Pos> = Vec::new();
    let msgs = listen(|xml| got.extend(parse_kv6(xml))).await?;
    if msgs == 0 {
        return Err(format!("the NDOV stream sent no vehicle messages in {} s", LISTEN.as_secs()));
    }
    let now = now_ms();
    let heard = got.len();
    let vehicles = {
        let mut g = SEEN.lock().map_err(|_| "vehicle list lock".to_string())?;
        let m = g.get_or_insert_with(HashMap::new);
        for p in got {
            apply(m, p);
        }
        current(m, now)
    };
    let note = format!(
        "{} buses, trams and metros in the Netherlands in the last 15 minutes ({heard} positions in {} s)",
        vehicles.len(),
        LISTEN.as_secs()
    );
    Ok(Out { vehicles, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rd_to_degrees() {
        // The RD origin (Amersfoort) and the Westertoren in Amsterdam, the published test point.
        let (lat, lon) = rd_to_wgs84(155_000.0, 463_000.0);
        assert!((lat - 52.155_174_4).abs() < 1e-7 && (lon - 5.387_206_21).abs() < 1e-7);
        let (lat, lon) = rd_to_wgs84(120_700.723, 487_525.501);
        assert!((lat - 52.374_532_5).abs() < 2e-5 && (lon - 4.883_525_6).abs() < 2e-5, "{lat} {lon}");
    }

    #[test]
    fn dutch_local_time() {
        // Winter: UTC+1. Summer: UTC+2.
        assert_eq!(nl_time("2026-12-17T23:21:01"), parse_time("2026-12-17T22:21:01Z"));
        assert_eq!(nl_time("2026-07-01T12:00:00"), parse_time("2026-07-01T10:00:00Z"));
        assert_eq!(nl_time("2026-07-01T12:00:00+02:00"), parse_time("2026-07-01T10:00:00Z"));
        assert_eq!(nl_time("not a time"), None);
    }

    /// A KV6 message as the stream sends it (real ONROUTE block, Arriva, 17 Dec 2026),
    /// with an ARRIVAL that has no position.
    const KV6: &str = "<VV_TM_PUSH><KV6posinfo><ARRIVAL><dataownercode>ARR</dataownercode><lineplanningnumber>23371</lineplanningnumber><userstopcode>72200760</userstopcode><timestamp>2026-12-17T23:20:01</timestamp><source>VEHICLE</source><vehiclenumber>9447</vehiclenumber><punctuality>120</punctuality></ARRIVAL><ONROUTE><dataownercode>ARR</dataownercode><lineplanningnumber>23371</lineplanningnumber><operatingday>2026-12-17</operatingday><journeynumber>1286</journeynumber><reinforcementnumber>0</reinforcementnumber><userstopcode>72200760</userstopcode><passagesequencenumber>0</passagesequencenumber><timestamp>2026-12-17T23:21:01</timestamp><source>VEHICLE</source><vehiclenumber>9447</vehiclenumber><punctuality>158</punctuality><distancesincelastuserstop>0</distancesincelastuserstop><rd-x>104661</rd-x><rd-y>399022</rd-y></ONROUTE><ONROUTE><dataownercode>GVB</dataownercode><vehiclenumber>2001</vehiclenumber><timestamp>2026-12-17T23:21:00</timestamp><rd-x>-1</rd-x><rd-y>-1</rd-y></ONROUTE></KV6posinfo></VV_TM_PUSH>";

    #[test]
    fn reads_kv6_positions() {
        let p = parse_kv6(KV6);
        assert_eq!(p.len(), 1, "blocks with no fix are left off");
        let a = &p[0];
        assert_eq!((a.owner.as_str(), a.line.as_str(), a.vehicle.as_str(), a.punctuality), ("ARR", "23371", "9447", Some(158)));
        assert!((51.4..51.6).contains(&a.lat) && (4.5..4.8).contains(&a.lon), "{} {}", a.lat, a.lon);
        assert_eq!(Some(a.t), parse_time("2026-12-17T22:21:01Z"));

        let mut m = HashMap::new();
        apply(&mut m, a.clone());
        let mut later = a.clone();
        later.t += 30_000.0;
        later.lat += 0.001;
        apply(&mut m, later);
        let mut older = a.clone();
        older.t -= 60_000.0;
        apply(&mut m, older);
        let v = current(&mut m, a.t + 60_000.0);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].id.as_str(), v[0].label.as_str(), v[0].status.as_str()), ("ndov-ARR-9447", "ARR line 23371", "2 min late"));
        assert!(v[0].brg < 1.0 || v[0].brg > 359.0, "moving north: {}", v[0].brg);
        assert!(current(&mut m, a.t + 20.0 * 60_000.0).is_empty(), "positions over 15 minutes old are dropped");
    }

    #[test]
    fn zmtp_frames() {
        let g = greeting();
        assert_eq!(g.len(), 64);
        assert_eq!((&g[..2], g[9], g[10], &g[12..16]), (&[0xffu8, 0][..], 0x7f, 3, &b"NULL"[..]));
        assert_eq!(frame(0, b"\x01/ARR/KV6posinfo")[..2], [0, 16]);
        let long = frame(1, &[0u8; 300]);
        assert_eq!((long[0], long.len()), (3, 309));
        assert!(ready().ends_with(b"\x00\x00\x00\x03SUB"));
        assert_eq!(unpack(b"<a/>").as_deref(), Some("<a/>"));
    }
}
