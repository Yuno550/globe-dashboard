//! Typhoons and tropical cyclones in the western Pacific, the Indian Ocean and
//! the Southern Hemisphere from the Joint Typhoon Warning Center (US Navy and
//! US Air Force). Fills the basins the NOAA NHC feed doesn't cover.
//! A US government work, so public domain in the US (17 U.S.C. 105). No key.
//!
//! The RSS feed lists each active storm's warning text; the app reads the
//! warning position, the top winds and the movement from that text.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{now_ms, valid_lat_lon};
use chrono::{Datelike, TimeZone, Utc};
use globe_core::model::Event;

pub const URL: &str = "https://www.metoc.navy.mil/jtwc/rss/jtwc.rss";
const PRODUCTS: &str = "https://www.metoc.navy.mil/jtwc/products/";
/// Basins the NHC doesn't issue for: western Pacific, Indian Ocean, Southern Hemisphere.
const BASINS: &[&str] = &["wp", "io", "sh"];
const MAX_STORMS: usize = 10;

/// Warning-text links in the feed, like `.../products/wp2826web.txt`, once each.
/// Invest numbers (90-99, formation alerts like `sh9427web.txt`) are left out.
pub fn warning_links(rss: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(i) = rss[at..].find(PRODUCTS) {
        let start = at + i;
        let rest = &rss[start + PRODUCTS.len()..];
        let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
        at = start + PRODUCTS.len();
        let lower = name.to_ascii_lowercase();
        let Some(stem) = lower.strip_suffix("web.txt") else { continue };
        // Numbers 90-99 are invests: a formation alert (TCFA) text with no warning position.
        if stem.len() == 6 && BASINS.contains(&&stem[..2]) && stem[2..].chars().all(|c| c.is_ascii_digit()) && !stem[2..4].starts_with('9')
        {
            let link = format!("{PRODUCTS}{lower}");
            if !out.contains(&link) {
                out.push(link);
            }
        }
    }
    out.truncate(MAX_STORMS);
    out
}

/// "22.7N" or "141.1E" as signed degrees.
fn coord(t: &str) -> Option<f64> {
    let t = t.trim();
    if !t.is_ascii() {
        return None;
    }
    let (num, hemi) = t.split_at(t.len().checked_sub(1)?);
    let v: f64 = num.parse().ok()?;
    match hemi {
        "N" | "E" => Some(v),
        "S" | "W" => Some(-v),
        _ => None,
    }
}

/// "141800Z" (day, hour, minute) as the latest such time not after `now`.
pub fn dtg(t: &str, now: f64) -> Option<f64> {
    let t = t.trim().strip_suffix('Z')?;
    if t.len() != 6 || !t.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (d, h, m): (u32, u32, u32) = (t[..2].parse().ok()?, t[2..4].parse().ok()?, t[4..].parse().ok()?);
    let n = Utc.timestamp_millis_opt(now as i64).single()?;
    let (mut y, mut mo) = (n.year(), n.month());
    for _ in 0..3 {
        if let Some(x) = Utc.with_ymd_and_hms(y, mo, d, h, m, 0).single() {
            let ms = x.timestamp_millis() as f64;
            if ms <= now + 3_600_000.0 {
                return Some(ms);
            }
        }
        if mo == 1 {
            mo = 12;
            y -= 1;
        } else {
            mo -= 1;
        }
    }
    None
}

fn title_case(t: &str) -> String {
    t.split_whitespace()
        .map(|w| {
            let w = w.to_lowercase();
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Number before a word, like "030 KT" → 30.
fn num_before(t: &str, word: &str) -> Option<f64> {
    let i = t.find(word)?;
    t[..i].split_whitespace().last()?.trim_matches(',').parse().ok()
}

/// One storm from its warning text.
pub fn parse_warning(text: &str, link: &str, now: f64) -> Option<Event> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    // SUBJ/TROPICAL DEPRESSION 28W (TWENTYEIGHT) WARNING NR 012//
    let subj = lines.iter().find_map(|l| l.trim().strip_prefix("SUBJ/"))?.trim_end_matches('/');
    let head = subj.split(" WARNING NR").next()?.trim();
    let nr = subj.split(" WARNING NR").nth(1).map(|x| x.trim().trim_start_matches('0').to_string()).unwrap_or_default();
    let (class_id, name) = match head.split_once(" (") {
        Some((a, b)) => (a.trim(), b.trim_end_matches(')').trim()),
        None => (head, ""),
    };
    let mut parts: Vec<&str> = class_id.split_whitespace().collect();
    let storm_no = parts.pop()?.to_string();
    let class = title_case(&parts.join(" "));
    // WARNING POSITION:  /  141800Z --- NEAR 22.7N 141.1E
    let pos_at = lines.iter().position(|l| l.trim().starts_with("WARNING POSITION"))?;
    let pos = lines.get(pos_at + 1)?;
    let (when, near) = pos.split_once("---")?;
    let mut it = near.trim().trim_start_matches("NEAR").split_whitespace();
    let lat = coord(it.next()?)?;
    let lon = coord(it.next()?)?;
    if !valid_lat_lon(lat, lon) {
        return None;
    }
    let after = &lines[pos_at..];
    let winds = after.iter().find(|l| l.contains("MAX SUSTAINED WINDS -")).copied().unwrap_or("");
    let wind_kt = winds.split('-').nth(1).and_then(|w| num_before(w, "KT"));
    let gust_kt = winds.split("GUSTS").nth(1).and_then(|w| num_before(w, "KT"));
    let moving = after.iter().find(|l| l.contains("MOVEMENT PAST SIX HOURS")).and_then(|l| {
        let deg = num_before(l, "DEGREES")?;
        let kt = num_before(l, "KTS")?;
        Some(format!(" Moving toward {deg:.0}° at {kt:.0} knots."))
    });
    let kt = wind_kt.unwrap_or(0.0);
    let level = if kt >= 96.0 {
        3
    } else if kt >= 34.0 {
        2
    } else {
        1
    };
    let mph = (kt * 1.15078).round();
    let basin = link.rsplit('/').next().unwrap_or("").get(..6).unwrap_or("").to_string();
    let label = if class.is_empty() { "Tropical cyclone".to_string() } else { class.clone() };
    let named = if name.is_empty() { storm_no.clone() } else { format!("{} ({storm_no})", title_case(name)) };
    let region = match basin.get(..2) {
        Some("wp") => "Western Pacific",
        Some("io") => "North Indian Ocean",
        Some("sh") => "Southern Hemisphere",
        _ => "Tropics",
    };
    let why = if wind_kt.is_some() { format!("{label}, winds {mph} mph") } else { label.clone() };
    let gusts = gust_kt.map(|g| format!(", gusts {:.0} mph", (g * 1.15078).round())).unwrap_or_default();
    Some(Event {
        id: format!("storm-jtwc-{basin}"),
        raw: crate::util::cap(text, 16_000),
        kind: "storm".into(),
        mood: "bad".into(),
        level,
        title: format!("{label} {named}"),
        place: region.into(),
        lat,
        lon,
        t: dtg(when, now).unwrap_or(0.0),
        source: "JTWC".into(),
        link: link.into(),
        why,
        detail: format!(
            "Winds {mph} mph ({kt:.0} kt, one-minute average){gusts}.{} Warning {nr} from the Joint Typhoon Warning Center.",
            moving.unwrap_or_default()
        ),
        value: wind_kt.map(|_| mph),
        ..Default::default()
    })
}

/// What the fetch gives back. Storms listed whose texts all failed to load or read are a
/// failure, not "no storms": the last good copy stays up.
fn outcome(events: Vec<Event>, failed: usize) -> Result<Out, String> {
    if events.is_empty() && failed > 0 {
        return Err(format!("JTWC lists {failed} active storms, but none of their warning texts could be read"));
    }
    let mut note = if events.is_empty() {
        "No active typhoons or cyclones outside the NHC's area.".to_string()
    } else {
        format!("{} active storms", events.len())
    };
    if failed > 0 {
        note = format!("{note}; {failed} warning texts couldn't be read");
    }
    Ok(Out { events, note, ..Default::default() })
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let rss = fx.feed_text(URL).await?;
    if !rss.contains("<rss") && !rss.contains("<channel") {
        return Err("JTWC sent something that isn't its RSS feed".into());
    }
    let now = now_ms();
    let mut events = Vec::new();
    let mut failed = 0;
    for link in warning_links(&rss) {
        match fx.text(&link, "text/plain").await {
            Ok(t) if !crate::http::looks_like_html(t.as_bytes()) => match parse_warning(&t, &link, now) {
                Some(e) => events.push(e),
                None => failed += 1,
            },
            _ => failed += 1,
        }
    }
    outcome(events, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storms_that_cant_be_read_are_a_failure_not_a_quiet_sea() {
        assert!(outcome(vec![], 0).unwrap().note.starts_with("No active"));
        assert!(outcome(vec![], 2).unwrap_err().contains("2 active storms"));
        let one = outcome(vec![Event::default()], 1).unwrap();
        assert!(one.note.contains("1 active storms; 1 warning texts"), "{}", one.note);
    }

    // Cut from a real JTWC warning (wp2826web.txt, 14 Nov 2026).
    const WARN: &str = "WTPN31 PGTW 142100\r
MSGID/GENADMIN/JOINT TYPHOON WRNCEN PEARL HARBOR HI//\r
SUBJ/TROPICAL DEPRESSION 28W (TWENTYEIGHT) WARNING NR 012//\r
RMKS/\r
1. TROPICAL DEPRESSION 28W (TWENTYEIGHT) WARNING NR 012\r
   02 ACTIVE TROPICAL CYCLONES IN NORTHWESTPAC\r
   MAX SUSTAINED WINDS BASED ON ONE-MINUTE AVERAGE\r
   WIND RADII VALID OVER OPEN WATER ONLY\r
    ---\r
   WARNING POSITION:\r
   141800Z --- NEAR 22.7N 141.1E\r
     MOVEMENT PAST SIX HOURS - 305 DEGREES AT 12 KTS\r
     POSITION ACCURATE TO WITHIN 060 NM\r
     POSITION BASED ON CENTER LOCATED BY SATELLITE\r
   PRESENT WIND DISTRIBUTION:\r
   MAX SUSTAINED WINDS - 030 KT, GUSTS 040 KT\r
   WIND RADII VALID OVER OPEN WATER ONLY\r
   REPEAT POSIT: 22.7N 141.1E\r
";

    #[test]
    fn reads_a_warning() {
        let now = crate::util::parse_time("2026-11-15T00:00:00Z").unwrap();
        let link = "https://www.metoc.navy.mil/jtwc/products/wp2826web.txt";
        let e = parse_warning(WARN, link, now).unwrap();
        assert_eq!(e.title, "Tropical Depression Twentyeight (28W)");
        assert_eq!((e.lat, e.lon), (22.7, 141.1));
        assert_eq!(e.level, 1);
        assert_eq!(e.id, "storm-jtwc-wp2826");
        assert_eq!(e.why, "Tropical Depression, winds 35 mph");
        assert!(e.detail.contains("gusts 46 mph") && e.detail.contains("toward 305° at 12 knots") && e.detail.contains("Warning 12"));
        assert_eq!(e.t, crate::util::parse_time("2026-11-14T18:00:00Z").unwrap());
        assert_eq!(e.place, "Western Pacific");
        // A southern, western position comes out negative.
        assert_eq!(coord("18.5S"), Some(-18.5));
        assert_eq!(coord("170.2W"), Some(-170.2));
        assert!(parse_warning("not a warning", link, now).is_none());
    }

    #[test]
    fn dates_roll_back_a_month() {
        let now = crate::util::parse_time("2026-12-01T02:00:00Z").unwrap();
        assert_eq!(dtg("301800Z", now), crate::util::parse_time("2026-11-30T18:00:00Z"));
        assert_eq!(dtg("010000Z", now), crate::util::parse_time("2026-12-01T00:00:00Z"));
        assert_eq!(dtg("bad", now), None);
    }

    #[test]
    fn finds_warning_links() {
        // Links as they appear in the feed (16 Dec 2026), plus the eastern Pacific, which the NHC covers.
        let rss = r#"<rss><channel><item><description><![CDATA[<li><a href='https://www.metoc.navy.mil/jtwc/products/sh0527web.txt'>TC Warning Text </a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/sh0527.gif'>TC Warning Graphic</a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/sh0527prog.txt'>Prognostic Reasoning</a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/sh0727web.txt'>TC Warning Text </a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/ep0526web.txt'>TC Warning Text </a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/abpwweb.txt'>ABPW10</a></li>]]></description></item></channel></rss>"#;
        assert_eq!(
            warning_links(rss),
            vec!["https://www.metoc.navy.mil/jtwc/products/sh0527web.txt", "https://www.metoc.navy.mil/jtwc/products/sh0727web.txt"]
        );
    }

    #[test]
    fn skips_invest_formation_alerts() {
        // The feed on 21 Dec 2026 listed only a formation alert for invest 94P.
        let rss = r#"<li><a href='https://www.metoc.navy.mil/jtwc/products/sh9427web.txt' target='newwin'>TCFA Text </a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/sh9427.gif' target='newwin'>TCFA Graphic</a></li>
<li><a href='https://www.metoc.navy.mil/jtwc/products/sh9427fix.txt' target='newwin'>Satellite Fix Bulletin</a></li>
<li><a href="https://www.metoc.navy.mil/jtwc/products/abpwweb.txt" target='newwin'>ABPW10 (Western/South Pacific Ocean)</a></li>"#;
        assert!(warning_links(rss).is_empty());
        let both = format!("{rss}<li><a href='https://www.metoc.navy.mil/jtwc/products/sh0527web.txt'>TC Warning Text </a></li>");
        assert_eq!(warning_links(&both), vec!["https://www.metoc.navy.mil/jtwc/products/sh0527web.txt"]);
    }
}
