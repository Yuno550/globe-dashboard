//! A small AIS decoder: NMEA `!xxVDM` sentences (IEC 61162 / ITU-R M.1371) to
//! ship positions and names. Only what the globe shows: position reports
//! (types 1, 2, 3, 18, 19) and static data (types 5, 19, 24).
//! Plain std only, so it can be tested on real sentences without a network.

use std::collections::HashMap;

/// One decoded AIS message, cut down to what the map needs.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Pos { mmsi: u32, lat: f64, lon: f64, sog: Option<f64>, cog: Option<f64>, hdg: Option<f64> },
    Static { mmsi: u32, name: Option<String>, kind: Option<i64>, dest: Option<String> },
}

/// One NMEA sentence, split into its parts.
#[derive(Debug, PartialEq)]
pub struct Sentence<'a> {
    pub total: u8,
    pub num: u8,
    pub seq: &'a str,
    pub channel: &'a str,
    pub payload: &'a str,
    pub fill: u8,
    /// Unix time in ms from an IEC 62320-1 tag block (`c:`), if there was one.
    pub time_ms: Option<f64>,
}

/// Reads one line: an optional `\tag block\` and an `!xxVDM` or `!xxVDO`
/// sentence with a good checksum. Anything else gives None.
pub fn sentence(line: &str) -> Option<Sentence<'_>> {
    let line = line.trim();
    let start = line.rfind('!')?;
    let time_ms = tag_time(&line[..start]);
    let s = &line[start..];
    let (body, sum) = s[1..].split_once('*')?;
    let want = u8::from_str_radix(sum.get(..2)?, 16).ok()?;
    if body.bytes().fold(0u8, |a, b| a ^ b) != want {
        return None;
    }
    let f: Vec<&str> = body.split(',').collect();
    if f.len() != 7 || !(f[0].ends_with("VDM") || f[0].ends_with("VDO")) || f[0].len() != 5 {
        return None;
    }
    let total: u8 = f[1].parse().ok()?;
    let num: u8 = f[2].parse().ok()?;
    let fill: u8 = f[6].parse().ok()?;
    if total == 0 || num == 0 || num > total || total > 9 || fill > 5 {
        return None;
    }
    Some(Sentence { total, num, seq: f[3], channel: f[4], payload: f[5], fill, time_ms })
}

/// The `c:` (unix seconds) field of a tag block such as `\s:2573345,c:1702000000*0B\`.
fn tag_time(t: &str) -> Option<f64> {
    let t = t.trim_matches('\\');
    let inner = t.split('*').next()?;
    inner.split(',').find_map(|kv| kv.strip_prefix("c:")).and_then(|v| v.parse::<f64>().ok()).map(|c| if c > 1e11 { c } else { c * 1000.0 })
}

/// The payload as six-bit values.
pub fn bits(payload: &str) -> Option<Vec<u8>> {
    payload
        .bytes()
        .map(|c| {
            let v = c.checked_sub(48)?;
            let v = if v > 40 { v - 8 } else { v };
            (v < 64).then_some(v)
        })
        .collect()
}

struct Bits<'a>(&'a [u8]);

impl Bits<'_> {
    fn len(&self) -> usize {
        self.0.len() * 6
    }

    fn u(&self, start: usize, n: usize) -> Option<u64> {
        if start + n > self.len() || n > 64 {
            return None;
        }
        let mut v = 0u64;
        for i in start..start + n {
            let bit = (self.0[i / 6] >> (5 - i % 6)) & 1;
            v = (v << 1) | u64::from(bit);
        }
        Some(v)
    }

    fn i(&self, start: usize, n: usize) -> Option<i64> {
        let v = self.u(start, n)? as i64;
        Some(if v & (1 << (n - 1)) != 0 { v - (1 << n) } else { v })
    }

    /// Six-bit text, with the "@" padding and spaces trimmed. Reads as far as the payload goes.
    fn text(&self, start: usize, n: usize) -> Option<String> {
        const T: &[u8; 64] = b"@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_ !\"#$%&'()*+,-./0123456789:;<=>?";
        let end = (start + n).min(self.len());
        let mut s = String::new();
        let mut i = start;
        while i + 6 <= end {
            s.push(T[self.u(i, 6)? as usize] as char);
            i += 6;
        }
        let s = s.split('@').next().unwrap_or("").trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn pos(b: &Bits, mmsi: u32, sog_at: usize, lon_at: usize, lat_at: usize, cog_at: usize, hdg_at: usize) -> Option<Msg> {
    let lon = b.i(lon_at, 28)? as f64 / 600_000.0;
    let lat = b.i(lat_at, 27)? as f64 / 600_000.0;
    // 181 and 91 mean "not available".
    if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) || (lat == 0.0 && lon == 0.0) {
        return None;
    }
    let sog = b.u(sog_at, 10).filter(|v| *v < 1023).map(|v| v as f64 / 10.0);
    let cog = b.u(cog_at, 12).filter(|v| *v < 3600).map(|v| v as f64 / 10.0);
    let hdg = b.u(hdg_at, 9).filter(|v| *v < 360).map(|v| v as f64);
    Some(Msg::Pos { mmsi, lat, lon, sog, cog, hdg })
}

/// Decodes one whole payload (all parts joined).
pub fn decode(payload: &str) -> Vec<Msg> {
    let Some(raw) = bits(payload) else { return vec![] };
    let b = Bits(&raw);
    let (Some(kind), Some(mmsi)) = (b.u(0, 6), b.u(8, 30)) else { return vec![] };
    let mmsi = mmsi as u32;
    if mmsi == 0 {
        return vec![];
    }
    let mut out = Vec::new();
    match kind {
        1..=3 => out.extend(pos(&b, mmsi, 50, 61, 89, 116, 128)),
        18 => out.extend(pos(&b, mmsi, 46, 57, 85, 112, 124)),
        19 => {
            out.extend(pos(&b, mmsi, 46, 57, 85, 112, 124));
            out.push(Msg::Static { mmsi, name: b.text(143, 120), kind: b.u(263, 8).map(|v| v as i64), dest: None });
        }
        5 => out.push(Msg::Static { mmsi, name: b.text(112, 120), kind: b.u(232, 8).map(|v| v as i64), dest: b.text(302, 120) }),
        24 => match b.u(38, 2) {
            Some(0) => out.push(Msg::Static { mmsi, name: b.text(40, 120), kind: None, dest: None }),
            Some(1) => out.push(Msg::Static { mmsi, name: None, kind: b.u(40, 8).map(|v| v as i64), dest: None }),
            _ => {}
        },
        _ => {}
    }
    out
}

/// Joins multi-part messages. Parts that never complete are dropped after a while.
#[derive(Default)]
pub struct Assembler {
    parts: HashMap<String, (u8, Vec<String>, u64)>,
    n: u64,
}

impl Assembler {
    /// Feeds one line; returns the messages it completed, with the tag-block time if any.
    pub fn line(&mut self, line: &str) -> (Vec<Msg>, Option<f64>) {
        let Some(s) = sentence(line) else { return (vec![], None) };
        self.n += 1;
        if s.total == 1 {
            return (decode(s.payload), s.time_ms);
        }
        let key = format!("{}|{}", s.seq, s.channel);
        if s.num == 1 {
            self.parts.insert(key.clone(), (s.total, vec![s.payload.to_string()], self.n));
        } else if let Some(p) = self.parts.get_mut(&key) {
            if p.0 == s.total && p.1.len() + 1 == s.num as usize {
                p.1.push(s.payload.to_string());
            } else {
                self.parts.remove(&key);
            }
        }
        let done = self.parts.get(&key).is_some_and(|p| p.1.len() == p.0 as usize);
        // Old unfinished parts go.
        let n = self.n;
        self.parts.retain(|_, p| n - p.2 < 200);
        if done {
            let (_, list, _) = self.parts.remove(&key).unwrap_or_default();
            return (decode(&list.concat()), s.time_ms);
        }
        (vec![], None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_report() {
        let s = sentence("!AIVDM,1,1,,A,15RTgt0PAso;90TKcjM8h6g208CQ,0*4A").expect("a sentence");
        assert_eq!((s.total, s.num, s.channel), (1, 1, "A"));
        let m = decode(s.payload);
        let Msg::Pos { mmsi, lat, lon, sog, cog, hdg } = m[0].clone() else { panic!("{m:?}") };
        assert_eq!(mmsi, 371_798_000);
        assert!((lat - 48.38163).abs() < 1e-4 && (lon + 123.395383).abs() < 1e-4, "{lat} {lon}");
        assert_eq!((sog, cog, hdg), (Some(12.3), Some(224.0), Some(215.0)));
        assert!(sentence("!AIVDM,1,1,,A,15RTgt0PAso;90TKcjM8h6g208CQ,0*4B").is_none(), "bad checksum");
        assert!(sentence("$GPGGA,1,2*00").is_none());
    }

    #[test]
    fn static_report_in_two_parts_with_tag_block() {
        let mut a = Assembler::default();
        let (m, _) =
            a.line("\\s:2573345,c:1766000000*0B\\!AIVDM,2,1,1,A,55?MbV02;H;s<HtKR20EHE:0@T4@Dn2222222216L961O5Gf0NSQEp6ClRp8,0*1C");
        assert!(m.is_empty());
        let (m, t) = a.line("\\s:2573345,c:1766000000*0B\\!AIVDM,2,2,1,A,88888888880,2*25");
        assert_eq!(t, Some(1_766_000_000_000.0));
        assert_eq!(
            m,
            vec![Msg::Static { mmsi: 351_759_000, name: Some("EVER DIADEM".into()), kind: Some(70), dest: Some("NEW YORK".into()) }]
        );
    }

    #[test]
    fn junk_is_ignored() {
        assert!(decode("").is_empty());
        assert!(decode("~~~~").is_empty());
        let mut a = Assembler::default();
        assert!(a.line("!AIVDM,2,2,7,B,88888888880,2*21").0.is_empty(), "a second part alone");
    }
}
