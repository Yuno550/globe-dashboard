//! Tsunami messages from NOAA's two US warning centers on tsunami.gov: the
//! Pacific Tsunami Warning Center (PTWC, Hawaii) and the National Tsunami
//! Warning Center (NTWC, Alaska). US public domain, no key.
//! Each Atom feed holds the center's latest message; only messages from the
//! last two days are pinned, at the earthquake that set them off.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{now_ms, parse_time, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, decode_entities, hash_id, strip_tags};

pub const PTWC: &str = "https://www.tsunami.gov/events/xml/PHEBAtom.xml";
pub const NTWC: &str = "https://www.tsunami.gov/events/xml/PAAQAtom.xml";
const PAGE: &str = "https://www.tsunami.gov/";
pub const MAX_AGE_MS: f64 = 48.0 * 3_600_000.0;

/// Inner text of the first `<name>...</name>` (name may carry a prefix like geo:).
fn tag<'a>(block: &'a str, name: &str) -> &'a str {
    let open = format!("<{name}");
    let Some(i) = block.find(&open) else { return "" };
    let Some(gt) = block[i..].find('>') else { return "" };
    let body = i + gt + 1;
    if block[..body].ends_with("/>") {
        return "";
    }
    match block[body..].find(&format!("</{name}>")) {
        Some(end) => &block[body..body + end],
        None => "",
    }
}

/// The value after a bold label in the summary, like "Category:".
fn field(summary_text: &str, label: &str) -> String {
    let Some(i) = summary_text.find(label) else { return String::new() };
    let rest = &summary_text[i + label.len()..];
    let stop = ["Category:", "Bulletin Issue Time:", "Preliminary Magnitude:", "Lat/Lon:", "Affected Region:", "Note:", "Definition:"]
        .iter()
        .filter_map(|l| rest.find(l))
        .min()
        .unwrap_or(rest.len());
    rest[..stop].split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The link with this rel, if it is https.
fn link(entry: &str, rel: &str) -> String {
    let mut at = 0;
    while let Some(i) = entry[at..].find("<link") {
        let start = at + i;
        let end = entry[start..].find('>').map(|e| start + e).unwrap_or(entry.len());
        let l = &entry[start..end];
        at = end;
        if l.contains(&format!("rel=\"{rel}\"")) {
            if let Some(h) = l.split("href=\"").nth(1).and_then(|h| h.split('"').next()) {
                return crate::util::https_only(&decode_entities(h));
            }
        }
    }
    String::new()
}

/// The center's own note says this quake makes no tsunami ("There is NO
/// tsunami danger from this earthquake", "no tsunami threat").
pub fn no_threat(note: &str) -> bool {
    let n = note.to_ascii_lowercase();
    ["no tsunami danger", "no tsunami threat", "not expected to generate a tsunami", "no destructive tsunami"].iter().any(|w| n.contains(w))
}

pub fn level(category: &str, text: &str) -> u8 {
    if text.to_ascii_uppercase().contains("CANCEL") || no_threat(text) {
        return 0;
    }
    match category.to_ascii_lowercase().as_str() {
        c if c.contains("warning") => 3,
        c if c.contains("watch") || c.contains("advisory") || c.contains("threat") => 2,
        _ => 1,
    }
}

/// Messages in one feed. `center` names who sent them.
pub fn parse(xml: &str, center: &str, now: f64) -> Vec<Event> {
    let feed_title = {
        let head = xml.split("<entry").next().unwrap_or("");
        strip_tags(tag(head, "title")).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut out = Vec::new();
    for chunk in xml.split("<entry").skip(1).take(10) {
        let entry = chunk.split("</entry>").next().unwrap_or("");
        let lat: Option<f64> = tag(entry, "geo:lat").trim().parse().ok();
        let lon: Option<f64> = tag(entry, "geo:long").trim().parse().ok();
        let (Some(lat), Some(lon)) = (lat, lon) else { continue };
        if !valid_lat_lon(lat, lon) {
            continue;
        }
        let t = parse_time(&strip_tags(tag(entry, "updated"))).unwrap_or(0.0);
        if t <= 0.0 || now - t > MAX_AGE_MS {
            continue;
        }
        let region = strip_tags(tag(entry, "title")).split_whitespace().collect::<Vec<_>>().join(" ");
        let summary = strip_tags(tag(entry, "summary"));
        let category = field(&summary, "Category:");
        let magnitude = field(&summary, "Preliminary Magnitude:");
        let note = field(&summary, "Note:");
        let lv = level(&category, &format!("{feed_title} {note}"));
        let kind_words = if no_threat(&note) && !category.to_ascii_lowercase().contains("warning") {
            "No tsunami threat".to_string()
        } else if category.is_empty() {
            "Tsunami message".to_string()
        } else {
            format!("Tsunami {}", category.to_lowercase())
        };
        let bulletin = link(entry, "alternate");
        let mut detail = String::new();
        if !feed_title.is_empty() {
            detail.push_str(&format!("{feed_title}. "));
        }
        if !magnitude.is_empty() {
            detail.push_str(&format!("Earthquake, preliminary magnitude {magnitude}. "));
        }
        if !note.is_empty() {
            detail.push_str(&format!("{note} "));
        }
        detail.push_str(&format!("From the {center}."));
        out.push(Event {
            id: format!("tsunami-{}", hash_id(&[center, &strip_tags(tag(entry, "id"))])),
            raw: crate::util::cap(entry, 16_000),
            kind: "tsunami".into(),
            mood: "bad".into(),
            level: lv,
            title: if region.is_empty() { kind_words.clone() } else { format!("{kind_words}: {}", title_region(&region)) },
            place: title_region(&region),
            lat,
            lon,
            t,
            source: center.into(),
            link: if bulletin.is_empty() { PAGE.into() } else { bulletin },
            why: if magnitude.is_empty() {
                kind_words
            } else {
                format!("{kind_words}, M{}", magnitude.split('(').next().unwrap_or("").trim())
            },
            detail: clip(&detail, 900),
            value: magnitude.split('(').next().and_then(|m| m.trim().parse().ok()),
            ..Default::default()
        });
    }
    out
}

/// "BONIN ISLANDS  JAPAN REGION" as "Bonin Islands Japan Region". A region
/// already in mixed case ("45 miles NW of Amchitka, Alaska") is kept as sent.
fn title_region(t: &str) -> String {
    if t.chars().any(|c| c.is_lowercase()) {
        return t.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    t.split_whitespace()
        .map(|w| {
            let w = w.to_lowercase();
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let mut events = Vec::new();
    let mut errs = Vec::new();
    for (url, center) in [(PTWC, "Pacific Tsunami Warning Center"), (NTWC, "National Tsunami Warning Center")] {
        match fx.feed_text(url).await {
            Ok(x) if x.contains("<feed") => events.extend(parse(&x, center, now)),
            Ok(_) => errs.push(format!("{center} sent something that isn't its feed")),
            Err(e) => errs.push(e),
        }
    }
    if errs.len() == 2 {
        return Err(errs.join("; "));
    }
    let mut note = if events.is_empty() { "No tsunami messages in the last two days.".to_string() } else { String::new() };
    if let Some(e) = errs.first() {
        note = format!("{note} {e}").trim().to_string();
    }
    Ok(Out { events, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    // An entry as the PTWC feed sent it (25 Oct 2026), with the feed's own title.
    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:geo="http://www.w3.org/2003/01/geo/wgs84_pos#">
<title>TSUNAMI INFORMATION STATEMENT NUMBER   1</title>
<entry>
    <title>BONIN ISLANDS  JAPAN REGION</title><updated>2026-10-25T02:27:01Z</updated>
<geo:lat>28.</geo:lat>
<geo:long>139.9</geo:long>
<summary type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">
     <strong>Category:</strong> Information<br/><strong>Bulletin Issue Time: </strong> 2026.10.25 02:27:01 UTC <br/><strong>Preliminary Magnitude: </strong>7.0(Mwp)<br/><strong>Lat/Lon: </strong>28. / 139.9<br/><strong>Affected Region: </strong>BONIN ISLANDS  JAPAN REGION<br/><b>Note:</b>  <br/><strong>Definition: </strong><a href="https://www.tsunami.gov/events/PHEB/2026/10/24/26297050/1/WEGM42/WEGM42.txt">View bulletin</a>
 </div></summary>
<link rel="alternate" title="Bulletin" href="https://www.tsunami.gov/events/PHEB/2026/10/24/26297050/1/WEGM42/WEGM42.txt"/>
</entry>
</feed>"#;

    // The NTWC entry as it came in the CI live check (16 Dec 2026).
    const NTWC_NO_DANGER: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:geo="http://www.w3.org/2003/01/geo/wgs84_pos#">
<title>Tsunami Information Statement Number 1</title>
   <entry>
    <title>45 miles NW of Amchitka, Alaska</title><updated>2026-12-16T21:21:21Z</updated>
<geo:lat>51.900</geo:lat>
<geo:long>178.200</geo:long>
<summary type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">
     <strong>Category:</strong> Information<br/><strong>Bulletin Issue Time: </strong> 2026.12.16 21:21:21 UTC <br/><strong>Preliminary Magnitude: </strong>5.5(Mwp)<br/><strong>Lat/Lon: </strong>51.900 / 178.200<br/><strong>Affected Region: </strong>45 miles NW of Amchitka, Alaska<br/><b>Note:</b>  * There is NO tsunami danger from this earthquake.<br/><strong>Definition: </strong>An information statement indicates that an earthquake has occurred, but does not pose a tsunami threat.
 </div></summary>
</entry>
</feed>"#;

    #[test]
    fn a_no_danger_statement_says_so_and_raises_no_alarm() {
        let now = parse_time("2026-12-17T05:00:00Z").unwrap();
        let ev = parse(NTWC_NO_DANGER, "National Tsunami Warning Center", now);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].title, "No tsunami threat: 45 miles NW of Amchitka, Alaska");
        assert_eq!(ev[0].level, 0, "no alert sound or banner for a no-danger message");
        assert_eq!(ev[0].why, "No tsunami threat, M5.5");
        assert!(ev[0].detail.contains("There is NO tsunami danger"));
        assert_eq!(level("Warning", "a warning"), 3);
        assert!(!no_threat("Tsunami waves are expected"));
    }

    #[test]
    fn parses_ptwc() {
        let now = parse_time("2026-10-25T05:00:00Z").unwrap();
        let ev = parse(FEED, "Pacific Tsunami Warning Center", now);
        assert_eq!(ev.len(), 1);
        let e = &ev[0];
        assert_eq!((e.lat, e.lon), (28.0, 139.9));
        assert_eq!(e.level, 1);
        assert_eq!(e.kind, "tsunami");
        assert_eq!(e.title, "Tsunami information: Bonin Islands Japan Region");
        assert_eq!(e.why, "Tsunami information, M7.0");
        assert_eq!(e.value, Some(7.0));
        assert!(e.link.ends_with("WEGM42.txt") && e.link.starts_with("https://www.tsunami.gov/"));
        assert!(e.detail.starts_with("TSUNAMI INFORMATION STATEMENT NUMBER 1."));
        // Old messages stay off the globe.
        assert!(parse(FEED, "PTWC", now + 3.0 * 86_400_000.0).is_empty());
        assert_eq!(level("Warning", ""), 3);
        assert_eq!(level("Watch", ""), 2);
        assert_eq!(level("Warning", "TSUNAMI WARNING CANCELLATION"), 0);
    }
}
