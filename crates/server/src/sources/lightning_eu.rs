//! Lightning in Europe from two national weather services' open data, both
//! CC BY 4.0 with no key:
//! - FMI (Finnish Meteorological Institute): the WFS stored query
//!   `fmi::observations::lightning::simple`, "all detected lightning strikes in
//!   Northern Europe" (mostly ground flashes, some cloud flashes).
//! - DMI (Danish Meteorological Institute): the Lightning Data API on
//!   opendataapi.dmi.dk (OGC API Features, GeoJSON), open without a key since
//!   2 December 2025.
//!
//! Each update asks for the last 15 minutes, the same window the GOES GLM
//! layer keeps. The two networks share sensors round the Baltic and the North
//! Sea, so the globe's data (build.rs) leaves out a DMI flash that FMI's latest
//! update already has. That is done when both are read, not inside DMI's fetch,
//! so it holds whichever of the two feeds updated last.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, now_ms, parse_time, s, valid_lat_lon};
use serde_json::Value;
use std::collections::HashSet;

pub const FMI_WFS: &str = "https://opendata.fmi.fi/wfs";
/// FMI's page naming CC BY 4.0 for its open data.
pub const FMI_LICENSE: &str = "https://en.ilmatieteenlaitos.fi/open-data-licence";
pub const DMI_API: &str = "https://opendataapi.dmi.dk/v2/lightningdata/collections/observation/items";
/// DMI's open data terms of use (CC BY 4.0).
pub const DMI_LICENSE: &str = "https://www.dmi.dk/friedata/dokumentation/terms-of-use";
/// Flashes kept on the map: the last 15 minutes.
const WINDOW_MS: f64 = 15.0 * 60_000.0;
/// At most this many flashes from one network in one update.
const MAX_STRIKES: usize = 20_000;

fn iso(ms: f64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms as i64).unwrap_or_default().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// FMI's address for flashes between `start` and `end` (ms). Only one value
/// per flash (peak current) is asked for, so each flash comes once.
pub fn fmi_url(start: f64, end: f64) -> String {
    format!(
        "{FMI_WFS}?service=WFS&version=2.0.0&request=getFeature&storedquery_id=fmi::observations::lightning::simple&parameters=peak_current&starttime={}&endtime={}",
        iso(start),
        iso(end)
    )
}

/// DMI's address for flashes between `start` and `end` (ms).
pub fn dmi_url(start: f64, end: f64) -> String {
    format!("{DMI_API}?datetime={}/{}&limit={MAX_STRIKES}", iso(start), iso(end))
}

/// The text inside the first element named `name` (any namespace prefix).
fn inner<'a>(seg: &'a str, name: &str) -> Option<&'a str> {
    let open = [format!(":{name}>"), format!("<{name}>")];
    let i = open.iter().filter_map(|o| seg.find(o.as_str()).map(|i| i + o.len())).min()?;
    let rest = &seg[i..];
    Some(rest[..rest.find('<').unwrap_or(rest.len())].trim())
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Flashes [t ms, lat, lon] from an FMI "simple" WFS answer. Each member holds
/// one value of one flash: `<gml:pos>lat lon</gml:pos>` and `<BsWfs:Time>`.
/// A flash repeated for several values is kept once.
pub fn parse_fmi(xml: &str) -> Vec<[f64; 3]> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for seg in xml.split("member>") {
        let Some(pos) = inner(seg, "pos") else { continue };
        let mut it = pos.split_whitespace().filter_map(|x| x.parse::<f64>().ok());
        let (Some(lat), Some(lon)) = (it.next(), it.next()) else { continue };
        let Some(t) = inner(seg, "Time").and_then(parse_time) else { continue };
        if !valid_lat_lon(lat, lon) || !seen.insert((t as i64, (lat * 1e5) as i64, (lon * 1e5) as i64)) {
            continue;
        }
        out.push([t, round(lat), round(lon)]);
        if out.len() >= MAX_STRIKES {
            break;
        }
    }
    out
}

/// Flashes [t ms, lat, lon] from a DMI GeoJSON answer.
pub fn parse_dmi(v: &Value) -> Vec<[f64; 3]> {
    arr(v, "features")
        .iter()
        .filter_map(|ft| {
            let c = ft.get("geometry")?.get("coordinates")?.as_array()?;
            let (lon, lat) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            let p = ft.get("properties")?;
            let t = parse_time(&s(p, "observed"))?;
            valid_lat_lon(lat, lon).then_some([t, round(lat), round(lon)])
        })
        .take(MAX_STRIKES)
        .collect()
}

/// How far apart in time one flash may be in the two networks: FMI gives
/// whole seconds (12:07:18Z) where DMI gives milliseconds (12:07:18.489Z).
const TWIN_MS: f64 = 1500.0;

/// True when two flashes lie within about 5 km and 1.5 seconds of each other.
fn twins(a: &[f64; 3], b: &[f64; 3]) -> bool {
    (a[0] - b[0]).abs() <= TWIN_MS && (a[1] - b[1]).abs() <= 0.05 && (a[2] - b[2]).abs() <= 0.05 / a[1].to_radians().cos().max(0.2)
}

/// Drops each flash in `more` that one in `have` already shows (the same flash
/// seen by both FMI and DMI). Sorts `have` by time first.
pub fn drop_twins(more: &mut Vec<[f64; 3]>, have: &mut [[f64; 3]]) {
    if have.is_empty() {
        return;
    }
    have.sort_by(|a, b| a[0].total_cmp(&b[0]));
    more.retain(|m| {
        let i = have.partition_point(|h| h[0] < m[0] - TWIN_MS);
        !have[i..].iter().take_while(|h| h[0] <= m[0] + TWIN_MS).any(|h| twins(h, m))
    });
}

fn note(n: usize, net: &str) -> String {
    if n == 0 {
        format!("No flashes in the last 15 minutes ({net} network)")
    } else {
        format!("{n} flashes in the last 15 minutes ({net} network)")
    }
}

pub async fn fetch_fmi(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let url = fmi_url(now - WINDOW_MS, now);
    let xml = fx.text(&url, "application/xml, text/xml").await?;
    if !xml.contains("FeatureCollection") {
        return Err("FMI sent something that isn't a WFS answer".into());
    }
    let strikes = parse_fmi(&xml);
    Ok(Out { note: note(strikes.len(), "FMI"), strikes, url, ..Default::default() })
}

pub async fn fetch_dmi(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let url = dmi_url(now - WINDOW_MS, now);
    let v = fx.json(&url).await?;
    if v.get("features").and_then(Value::as_array).is_none() {
        return Err("DMI's answer has no feature list".into());
    }
    let mut strikes = parse_dmi(&v);
    strikes.retain(|x| now - x[0] <= WINDOW_MS + 60_000.0);
    let more = f(&v, "numberReturned").is_some_and(|n| n as usize >= MAX_STRIKES);
    let mut n = note(strikes.len(), "DMI");
    n.push_str("; the map leaves out those FMI also shows");
    if more {
        n.push_str("; more were left out");
    }
    Ok(Out { note: n, strikes, url, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Field values from a real FMI answer for 5 Aug 2026, 12:00-13:00 UTC
    // (the first flash, with two of its four values).
    const FMI: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<wfs:FeatureCollection timeStamp="2026-12-17T18:40:50Z" numberMatched="300" numberReturned="300" xmlns:wfs="http://www.opengis.net/wfs/2.0" xmlns:gml="http://www.opengis.net/gml/3.2" xmlns:BsWfs="http://xml.fmi.fi/schema/wfs/2.0">
<wfs:member>
  <BsWfs:BsWfsElement gml:id="BsWfsElement.1.1">
    <BsWfs:Location><gml:Point gml:id="BsWfsElementP.1.1" srsDimension="2" srsName="http://www.opengis.net/def/crs/EPSG/0/4258"><gml:pos>59.36560 2.96600 </gml:pos></gml:Point></BsWfs:Location>
    <BsWfs:Time>2026-08-05T12:07:18Z</BsWfs:Time>
    <BsWfs:ParameterName>multiplicity</BsWfs:ParameterName>
    <BsWfs:ParameterValue>1</BsWfs:ParameterValue>
  </BsWfs:BsWfsElement>
</wfs:member>
<wfs:member>
  <BsWfs:BsWfsElement gml:id="BsWfsElement.1.2">
    <BsWfs:Location><gml:Point gml:id="BsWfsElementP.1.2" srsDimension="2" srsName="http://www.opengis.net/def/crs/EPSG/0/4258"><gml:pos>59.36560 2.96600 </gml:pos></gml:Point></BsWfs:Location>
    <BsWfs:Time>2026-08-05T12:07:18Z</BsWfs:Time>
    <BsWfs:ParameterName>peak_current</BsWfs:ParameterName>
    <BsWfs:ParameterValue>-6</BsWfs:ParameterValue>
  </BsWfs:BsWfsElement>
</wfs:member>
</wfs:FeatureCollection>"#;

    // The first two features of a real DMI answer for the same hour.
    const DMI: &str = r#"{"type":"FeatureCollection","features":[
{"type":"Feature","id":"u4838q17859342142330001-15","geometry":{"type":"Point","coordinates":[0.3707,59.3597]},"properties":{"strokes":1,"sensors":"3,5,6,60,61,62,63,64,65","amp":-1.5,"created":"2026-08-05T12:53:05.178567Z","type":0,"observed":"2026-08-05T12:50:14.233000Z"}},
{"type":"Feature","id":"u499j417859318256290001-11","geometry":{"type":"Point","coordinates":[2.3327,59.251]},"properties":{"strokes":1,"sensors":"3,4,6,60,61,62,63","amp":-1.1,"created":"2026-08-05T12:13:05.363314Z","type":0,"observed":"2026-08-05T12:10:25.629000Z"}}],
"timeStamp":"2026-12-17T18:41:49Z","numberReturned":2}"#;

    #[test]
    fn reads_fmi() {
        let v = parse_fmi(FMI);
        assert_eq!(v.len(), 1, "two values of one flash make one flash");
        assert_eq!(v[0], [parse_time("2026-08-05T12:07:18Z").unwrap(), 59.37, 2.97]);
        assert!(parse_fmi("<wfs:FeatureCollection numberReturned=\"0\"></wfs:FeatureCollection>").is_empty());
    }

    #[test]
    fn reads_dmi() {
        let v: Value = serde_json::from_str(DMI).unwrap();
        let s = parse_dmi(&v);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0][1..], [59.36, 0.37]);
        assert_eq!(s[1][0], parse_time("2026-08-05T12:10:25.629Z").unwrap());
    }

    #[test]
    fn twins_go() {
        let t = 1_000_000.0;
        let mut have = [[t + 9000.0, 60.0, 25.0], [t, 59.36, 2.96]];
        let mut more = vec![[t + 400.0, 59.37, 2.97], [t + 5000.0, 59.36, 2.96], [t, 59.36, 3.5], [t + 8500.0, 60.01, 25.02]];
        drop_twins(&mut more, &mut have);
        assert_eq!(more, vec![[t + 5000.0, 59.36, 2.96], [t, 59.36, 3.5]], "near-twins go; a later or farther flash stays");
    }

    #[test]
    fn one_real_flash_in_both_networks_shows_once() {
        // 5 Aug 2026: FMI's first flash of 12:07:18Z (whole seconds) and DMI's
        // only flash between 12:07 and 12:08 (12:07:18.489Z, lon 2.9653, lat 59.365).
        let mut fmi = parse_fmi(FMI);
        let dmi: Value = serde_json::from_str(
            r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[2.9653,59.365]},"properties":{"strokes":1,"amp":-3.1,"type":0,"observed":"2026-08-05T12:07:18.489000Z"}}],"numberReturned":1}"#,
        )
        .unwrap();
        let mut more = parse_dmi(&dmi);
        assert_eq!(more.len(), 1);
        drop_twins(&mut more, &mut fmi);
        assert!(more.is_empty(), "DMI's copy of FMI's flash is left out");
        let mut none: [[f64; 3]; 0] = [];
        let mut keep = parse_dmi(&dmi);
        drop_twins(&mut keep, &mut none);
        assert_eq!(keep.len(), 1, "with no FMI update, DMI's flash shows");
    }

    #[test]
    fn addresses() {
        let t = parse_time("2026-08-05T12:00:00Z").unwrap();
        let u = fmi_url(t, t + WINDOW_MS);
        assert!(u.starts_with("https://opendata.fmi.fi/wfs?") && u.contains("starttime=2026-08-05T12:00:00Z&endtime=2026-08-05T12:15:00Z"));
        assert!(dmi_url(t, t + WINDOW_MS).ends_with("?datetime=2026-08-05T12:00:00Z/2026-08-05T12:15:00Z&limit=20000"));
    }
}
