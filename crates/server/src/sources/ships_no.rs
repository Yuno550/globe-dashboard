//! Ships off Norway from the Norwegian Coastal Administration (Kystverket):
//! its open AIS stream covers the Norwegian economic zone and the Svalbard and
//! Jan Mayen protection zones, free, with no registration, under NLOD 2.0
//! (fishing boats under 15 m and leisure craft under 45 m are left out by
//! Kystverket). The stream is raw AIS sentences over TCP, so each fetch
//! listens for a while and the server keeps what it heard for an hour.

use crate::sources::ais::{Assembler, Msg};
use crate::sources::{ships, Out};
use crate::util::now_ms;
use globe_core::model::Ship;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::TcpStream;

/// The address Kystverket gives for open AIS data.
pub const ADDR: &str = "153.44.253.27:5631";
/// Kystverket's page that states the address, the terms and NLOD.
pub const PAGE: &str = "https://www.kystverket.no/en/sea-transport-and-ports/ais/access-to-ais-data/";
pub const LICENSE_URL: &str = "https://data.norge.no/nlod/en/2.0";
const LISTEN: Duration = Duration::from_secs(40);
/// At most this much is read in one listen.
const MAX_READ: usize = 16 * 1024 * 1024;
const MAX_SHIPS: usize = 6000;
const MAX_AGE_MS: f64 = 60.0 * 60_000.0;

#[derive(Default)]
pub struct Heard {
    pub pos: HashMap<u32, Ship>,
    pub meta: HashMap<u32, ships::Meta>,
}

static HEARD: Mutex<Option<Heard>> = Mutex::new(None);

/// Adds what one message says to what has been heard.
pub fn apply(h: &mut Heard, m: Msg, t: f64) {
    match m {
        Msg::Pos { mmsi, lat, lon, sog, cog, hdg } => {
            let cog = cog.unwrap_or(0.0);
            let s = h.pos.entry(mmsi).or_default();
            if t < s.t {
                return;
            }
            *s = Ship {
                id: mmsi.to_string(),
                lat,
                lon,
                sog: sog.unwrap_or(0.0),
                cog,
                hdg: hdg.unwrap_or(cog),
                t,
                source: "Kystverket".into(),
                ..Default::default()
            };
        }
        Msg::Static { mmsi, name, kind, dest } => {
            let e = h.meta.entry(mmsi).or_default();
            if let Some(n) = name {
                e.name = n;
            }
            if let Some(k) = kind {
                e.kind = ships::kind(k).into();
            }
            if let Some(d) = dest {
                e.dest = d;
            }
        }
    }
}

/// The ships heard in the last hour, newest first, with names where known.
pub fn current(h: &mut Heard, now: f64) -> Vec<Ship> {
    h.pos.retain(|_, s| now - s.t <= MAX_AGE_MS);
    // Names of ships long gone would pile up over days: keep them only while the list is small.
    if h.meta.len() > 4 * MAX_SHIPS {
        let pos = &h.pos;
        h.meta.retain(|k, _| pos.contains_key(k));
    }
    let mut out: Vec<Ship> = h
        .pos
        .iter()
        .map(|(mmsi, s)| {
            let m = h.meta.get(mmsi).cloned().unwrap_or_default();
            Ship {
                name: if m.name.is_empty() { format!("MMSI {mmsi}") } else { m.name },
                kind: if m.kind.is_empty() { "other".into() } else { m.kind },
                dest: m.dest,
                ..s.clone()
            }
        })
        .collect();
    out.sort_by(|a, b| b.t.total_cmp(&a.t));
    out.truncate(MAX_SHIPS);
    out
}

/// Reads whole lines from the stream for `LISTEN`, feeding each to `each`.
async fn listen(mut each: impl FnMut(&str)) -> Result<usize, String> {
    let stream = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(ADDR))
        .await
        .map_err(|_| "Kystverket's AIS stream didn't answer in 15 seconds".to_string())?
        .map_err(|e| format!("Kystverket's AIS stream refused the connection ({e})"))?;
    let end = tokio::time::Instant::now() + LISTEN;
    let (mut total, mut lines) = (0usize, 0usize);
    let mut buf = vec![0u8; 64 * 1024];
    let mut rest: Vec<u8> = Vec::new();
    while total < MAX_READ {
        match tokio::time::timeout_at(end, stream.readable()).await {
            Err(_) => break,
            Ok(Err(e)) => return if lines > 0 { Ok(lines) } else { Err(format!("Kystverket's AIS stream broke off ({e})")) },
            Ok(Ok(())) => {}
        }
        let n = match stream.try_read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => return if lines > 0 { Ok(lines) } else { Err(format!("Kystverket's AIS stream broke off ({e})")) },
        };
        total += n;
        rest.extend_from_slice(&buf[..n]);
        while let Some(i) = rest.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = rest.drain(..=i).collect();
            each(&String::from_utf8_lossy(&line));
            lines += 1;
        }
        // A line never runs this long; drop junk rather than grow.
        if rest.len() > 4096 {
            rest.clear();
        }
    }
    Ok(lines)
}

pub async fn fetch() -> Result<Out, String> {
    let mut asm = Assembler::default();
    let mut msgs: Vec<(Msg, Option<f64>)> = Vec::new();
    let lines = listen(|l| {
        let (m, t) = asm.line(l);
        msgs.extend(m.into_iter().map(|x| (x, t)));
    })
    .await?;
    if msgs.is_empty() {
        return Err(format!("Kystverket's AIS stream sent {lines} lines but no ship reports"));
    }
    let now = now_ms();
    let heard = msgs.len();
    let ships = {
        let mut g = HEARD.lock().map_err(|_| "ship list lock".to_string())?;
        let h = g.get_or_insert_with(Heard::default);
        for (m, t) in msgs {
            // A tag-block time from the future is not believed.
            apply(h, m, t.filter(|t| *t <= now + 60_000.0).unwrap_or(now));
        }
        current(h, now)
    };
    let note = format!("{} ships off Norway in the last hour ({heard} reports in {} s)", ships.len(), LISTEN.as_secs());
    Ok(Out { ships, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_names_and_drops_old_reports() {
        let mut h = Heard::default();
        let mut a = Assembler::default();
        let now = 1_766_000_000_000.0;
        for l in [
            "!AIVDM,2,1,1,A,55?MbV02;H;s<HtKR20EHE:0@T4@Dn2222222216L961O5Gf0NSQEp6ClRp8,0*1C",
            "!AIVDM,2,2,1,A,88888888880,2*25",
            "!AIVDM,1,1,,A,15RTgt0PAso;90TKcjM8h6g208CQ,0*4A",
        ] {
            for m in a.line(l).0 {
                apply(&mut h, m, now - 60_000.0);
            }
        }
        apply(&mut h, Msg::Pos { mmsi: 351_759_000, lat: 60.39, lon: 5.32, sog: Some(10.0), cog: Some(90.0), hdg: None }, now);
        apply(&mut h, Msg::Pos { mmsi: 1, lat: 70.0, lon: 20.0, sog: None, cog: None, hdg: None }, now - 2.0 * 3_600_000.0);
        let s = current(&mut h, now);
        assert_eq!(s.len(), 2, "the two-hour-old report is dropped");
        let ever = s.iter().find(|x| x.id == "351759000").expect("named ship");
        assert_eq!((ever.name.as_str(), ever.kind.as_str(), ever.dest.as_str()), ("EVER DIADEM", "cargo", "NEW YORK"));
        assert_eq!((ever.lat, ever.hdg, ever.source.as_str()), (60.39, 90.0, "Kystverket"));
        let other = s.iter().find(|x| x.id == "371798000").expect("unnamed ship");
        assert_eq!(other.name, "MMSI 371798000");
    }
}
