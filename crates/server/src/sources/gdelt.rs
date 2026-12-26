//! Conflict reports of the last 24 hours from the GDELT Project's event files: one small zip
//! every 15 minutes (about 30 KB), so a day is about 3 MB once and then one file at a time.
//!
//! GDELT is software reading the news. It gets much wrong, so the page says so on every card.
//! Its files also name people and groups ("actors"): those columns are never read. Assaults on
//! single people (CAMEO 181, 182, 185, 186) are left out too: they are crime news about private lives.

use crate::http::Fetcher;
use crate::sources::{Id, Out};
use crate::state::Store;
use crate::util::{https_only, now_ms, valid_lat_lon};
use chrono::{DateTime, NaiveDateTime};
use globe_core::hazmap::Report;
use globe_core::text::{clip, hash_id};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;

pub const TERMS: &str = "https://www.gdeltproject.org/about.html";
pub const LATEST: &str = "https://data.gdeltproject.org/gdeltv2/lastupdate.txt";
const DIR: &str = "https://data.gdeltproject.org/gdeltv2/";
const STEP_S: i64 = 900;
const FILES: i64 = 96;
const AT_ONCE: usize = 4;
/// Stop a slow first read here and go on at the next one (a fetch may take 4 minutes).
const SPEND: std::time::Duration = std::time::Duration::from_secs(150);
const MAX_ZIP: usize = 2 * 1024 * 1024;
const MAX_CSV: u64 = 16 * 1024 * 1024;
/// Kept rows of one file (about 20 is usual) and the longest article address.
const MAX_ROWS: usize = 2000;
const MAX_LINK: usize = 1000;
const MAX_PLACES: usize = 1500;

/// One coded event, without who.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Coded {
    pub place: String,
    pub lat: f64,
    pub lon: f64,
    pub code: String,
    pub articles: u32,
    pub t: f64,
    pub link: String,
}

fn kept(code: &str) -> bool {
    code.starts_with("183") || code.starts_with("19") || code.starts_with("20")
}

/// Reads one file's rows (tab-separated, 61 columns, no header).
pub fn parse(text: &str, t: f64) -> Vec<Coded> {
    text.lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            // The article's main event, at a city or landmark: a country's or state's middle says nothing.
            if c.len() != 61 || c[25] != "1" || !kept(c[26]) || !matches!(c[51], "3" | "4") {
                return None;
            }
            let (lat, lon) = (c[56].parse::<f64>().ok()?, c[57].parse::<f64>().ok()?);
            let place = clip(c[52].trim(), 80);
            if !valid_lat_lon(lat, lon) || (lat == 0.0 && lon == 0.0) || place.is_empty() {
                return None;
            }
            let link = Some(https_only(c[60])).filter(|l| l.len() <= MAX_LINK).unwrap_or_default();
            Some(Coded { place, lat, lon, code: c[26].into(), articles: c[33].parse().unwrap_or(1), t, link })
        })
        .take(MAX_ROWS)
        .collect()
}

/// One report for each place. Places with nothing but "military force" (190) are left out: that
/// is the catch-all code, which sports, crime and history stories often get.
pub fn by_place(rows: &[Coded]) -> Vec<Report> {
    let mut places: BTreeMap<(i64, i64), Vec<&Coded>> = BTreeMap::new();
    for r in rows {
        places.entry(((r.lat * 1000.0).round() as i64, (r.lon * 1000.0).round() as i64)).or_default().push(r);
    }
    let mut out: Vec<Report> = places
        .into_iter()
        .filter(|(_, l)| l.iter().any(|r| r.code != "190"))
        .map(|((a, b), l)| {
            let mut codes: BTreeMap<&str, u32> = BTreeMap::new();
            for r in &l {
                *codes.entry(&r.code).or_default() += 1;
            }
            let mut codes: Vec<(&str, u32)> = codes.into_iter().collect();
            codes.sort_by_key(|c| std::cmp::Reverse(c.1));
            // Not an article that only got the catch-all code, when there is another.
            let best = l.iter().filter(|r| !r.link.is_empty()).max_by_key(|r| (r.code != "190", r.articles));
            let link = best.map(|r| r.link.clone()).unwrap_or_default();
            Report {
                id: hash_id(&[&a.to_string(), &b.to_string()]),
                place: l[0].place.clone(),
                lat: l[0].lat,
                lon: l[0].lon,
                events: l.len() as u32,
                articles: l.iter().map(|r| r.articles).fold(0, u32::saturating_add),
                codes: codes.into_iter().take(5).map(|c| c.0.to_string()).collect(),
                t: l.iter().map(|r| r.t).fold(0.0, f64::max),
                link,
            }
        })
        .collect();
    out.sort_by(|a, b| b.articles.cmp(&a.articles).then_with(|| a.id.cmp(&b.id)));
    out.truncate(MAX_PLACES);
    out
}

/// The time (seconds) of the newest events file that lastupdate.txt names.
fn newest(text: &str) -> Option<i64> {
    let at = text.find(".export.CSV.zip")?;
    let stamp = text.get(at.checked_sub(14)?..at)?;
    NaiveDateTime::parse_from_str(stamp, "%Y%m%d%H%M%S").ok().map(|d| d.and_utc().timestamp())
}

/// The server is there, but not this file.
fn missing(e: &str) -> bool {
    e.ends_with("answered 404")
}

/// The time (seconds) of a file that is surely up by now, without asking which is the newest.
fn by_clock(now: f64) -> i64 {
    ((now / 1000.0) as i64 - 600).div_euclid(STEP_S) * STEP_S
}

fn file_url(at: i64) -> String {
    let stamp = DateTime::from_timestamp(at, 0).map(|d| d.format("%Y%m%d%H%M%S").to_string()).unwrap_or_default();
    format!("{DIR}{stamp}.export.CSV.zip")
}

fn unzip(bytes: Vec<u8>) -> Result<String, String> {
    let bad = |_| "a GDELT file wasn't a zip this app could read".to_string();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(bad)?;
    let mut raw = vec![];
    // However small the zip is, no more than this is unpacked.
    z.by_index(0).map_err(bad)?.take(MAX_CSV + 1).read_to_end(&mut raw).map_err(|_| "a GDELT file broke off".to_string())?;
    if raw.len() as u64 > MAX_CSV {
        return Err("a GDELT file was far larger than usual".into());
    }
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

pub async fn fetch(fx: &Fetcher, store: &Store) -> Result<Out, String> {
    let (mut coded, mut files) = store.with(Id::Conflict, |s| (s.out.coded.clone(), s.out.coded_files.clone())).unwrap_or_default();
    let last = match fx.text(LATEST, "text/plain").await {
        Ok(list) => newest(&list).ok_or("GDELT's list named no events file")?,
        // The list is missing at times; the files are named by the clock, every quarter of an hour.
        Err(e) if missing(&e) => files.iter().copied().max().unwrap_or(0).max(by_clock(now_ms())),
        Err(e) => return Err(e),
    };
    let first = last - (FILES - 1) * STEP_S;
    files.retain(|f| (first..=last).contains(f));
    coded.retain(|r| r.t >= first as f64 * 1000.0);
    let have: HashSet<i64> = files.iter().copied().collect();
    let todo: Vec<i64> = (0..FILES).map(|i| last - i * STEP_S).filter(|t| !have.contains(t)).collect();
    let started = std::time::Instant::now();
    let mut failed = String::new();
    let (mut asked, mut read, mut skipped) = (0, 0, vec![]);
    'all: for group in todo.chunks(AT_ONCE) {
        if started.elapsed() > SPEND {
            break;
        }
        let mut jobs = tokio::task::JoinSet::new();
        for &at in group {
            let fx = fx.clone();
            jobs.spawn(async move { (at, fx.bytes(&file_url(at), "application/zip", MAX_ZIP).await.and_then(unzip)) });
        }
        let mut out = 0;
        while let Some(done) = jobs.join_next().await {
            match done {
                Ok((at, Ok(text))) => {
                    coded.extend(parse(&text, at as f64 * 1000.0));
                    files.push(at);
                    read += 1;
                }
                // GDELT skips a file now and then; an old one won't come any more.
                Ok((at, Err(e))) if missing(&e) => {
                    if now_ms() / 1000.0 - at as f64 > 7200.0 {
                        skipped.push(at);
                    }
                    failed = e;
                }
                Ok((_, Err(e))) => (failed, out) = (e, out + 1),
                Err(_) => out += 1,
            }
        }
        asked += group.len();
        // All of them failed, or three hours of files are missing: the server is out, so leave it alone.
        if (out == group.len() && group.len() > 1) || (read == 0 && asked >= 12) {
            break 'all;
        }
    }
    if read > 0 {
        files.extend(skipped);
    }
    if files.is_empty() {
        return Err(if failed.is_empty() { "GDELT sent no events file".into() } else { failed });
    }
    let reports = by_place(&coded);
    let events: u32 = reports.iter().map(|r| r.events).sum();
    let note = format!("{events} coded events at {} places, {} of {FILES} files of the last 24 hours", reports.len(), files.len());
    Ok(Out { reports, coded, coded_files: files, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows in GDELT's layout; the first is as it was sent on 26 Dec 2026, less who it names.
    fn row(set: &[(usize, &str)]) -> String {
        let mut c = vec![String::new(); 61];
        for (i, v) in [
            (1, "20261226"),
            (6, "ACTOR ONE"),
            (16, "ACTOR TWO"),
            (25, "1"),
            (26, "193"),
            (28, "19"),
            (33, "8"),
            (51, "4"),
            (52, "New Delhi, Delhi, India"),
            (56, "28.6667"),
            (57, "77.2167"),
            (60, "https://news.example/story"),
        ]
        .iter()
        .chain(set)
        {
            c[*i] = v.to_string();
        }
        c.join("\t")
    }

    #[test]
    fn names_the_newest_file_without_the_list() {
        // 26 Dec 2026, 14:34:10: the file of 14:15; at 14:41 the one of 14:30.
        assert!(file_url(by_clock(1_798_295_650_000.0)).ends_with("/20261226141500.export.CSV.zip"));
        assert!(file_url(by_clock(1_798_296_060_000.0)).ends_with("/20261226143000.export.CSV.zip"));
        assert!(missing("data.gdeltproject.org answered 404") && !missing("data.gdeltproject.org answered 503"));
    }

    #[test]
    fn keeps_fighting_at_known_places_and_never_who() {
        let text = [
            row(&[]),
            row(&[(26, "190"), (33, "3"), (60, "http://plain.example/x")]),
            row(&[(26, "1821")]),
            row(&[(26, "181")]),
            row(&[(26, "043")]),
            row(&[(25, "0")]),
            row(&[(51, "1")]),
            row(&[(56, "")]),
            "short\trow".into(),
            row(&[(26, "190"), (56, "40.0"), (57, "-75.0"), (52, "Stadium, Somewhere")]),
            row(&[(26, "190"), (56, "40.0"), (57, "-75.0"), (52, "Stadium, Somewhere")]),
        ]
        .join("\n");
        let got = parse(&text, 5000.0);
        assert_eq!(got.len(), 4);
        assert_eq!(got[1].link, "", "https links only");
        assert!(!serde_json::to_string(&got).unwrap().contains("ACTOR"));
        let r = by_place(&got);
        assert_eq!(r.len(), 1, "the catch-all code alone is not a report");
        assert_eq!((r[0].events, r[0].articles, r[0].place.as_str(), r[0].t), (2, 11, "New Delhi, Delhi, India", 5000.0));
        assert_eq!(r[0].link, "https://news.example/story");
        assert_eq!(r[0].codes.len(), 2);
    }

    #[test]
    fn only_plain_https_links_and_never_too_much() {
        let long = format!("https://news.example/{}", "a".repeat(MAX_LINK));
        for l in [
            "javascript:alert(1)",
            " JavaScript:alert(1)",
            "data:text/html,x",
            "https://a@b.example/",
            "https://",
            "https://x.example/\"><b>",
            long.as_str(),
        ] {
            assert_eq!(parse(&row(&[(60, l)]), 1.0)[0].link, "", "{l}");
        }
        assert_eq!(parse(&(row(&[]) + "\n").repeat(MAX_ROWS + 5), 1.0).len(), MAX_ROWS);
        // The article of a fight is linked before a wider-read one with only the catch-all code.
        let two = [row(&[]), row(&[(26, "190"), (33, "900"), (60, "https://sport.example/")])].join("\n");
        assert_eq!(by_place(&parse(&two, 1.0))[0].link, "https://news.example/story");
    }

    #[test]
    fn file_names_from_the_list() {
        let list = "32957 0123456789abcdef http://data.gdeltproject.org/gdeltv2/20261226084500.export.CSV.zip\n43539 0123 http://data.gdeltproject.org/gdeltv2/20261226084500.mentions.CSV.zip";
        let at = newest(list).unwrap();
        assert_eq!(file_url(at), format!("{DIR}20261226084500.export.CSV.zip"));
        assert_eq!(file_url(at - 9 * 3600), format!("{DIR}20261225234500.export.CSV.zip"));
        assert!(newest("nothing here").is_none() && newest(".export.CSV.zip").is_none());
    }

    #[test]
    fn unpacks_a_file() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file("x.export.CSV", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(row(&[]).as_bytes()).unwrap();
            w.finish().unwrap();
        }
        assert_eq!(parse(&unzip(buf.into_inner()).unwrap(), 1.0).len(), 1);
        assert!(unzip(b"<html>".to_vec()).is_err());
        // A small zip that unpacks to a great deal is turned away.
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file("x.export.CSV", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(&vec![b'a'; MAX_CSV as usize + 1]).unwrap();
            w.finish().unwrap();
        }
        let small = buf.into_inner();
        assert!(small.len() < MAX_ZIP && unzip(small).unwrap_err().contains("larger than usual"));
    }
}
