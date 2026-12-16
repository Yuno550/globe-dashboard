//! Have I Been Pwned: the most recently added data breach. No key needed.
//! The data is CC BY 4.0 and HIBP asks for a clear, visible link to
//! haveibeenpwned.com wherever it's shown, so the panel row links there.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, parse_time, raw_json, s};
use globe_core::model::SideItem;
use globe_core::text::{clip, decode_entities, strip_tags};
use serde_json::Value;

pub const URL: &str = "https://haveibeenpwned.com/api/v3/latestbreach";
pub const SITE: &str = "https://haveibeenpwned.com/";

pub fn parse(v: &Value) -> Option<SideItem> {
    let name = s(v, "Name");
    if name.is_empty() {
        return None;
    }
    let title = if s(v, "Title").is_empty() { name.clone() } else { s(v, "Title") };
    let count = f(v, "PwnCount").unwrap_or(0.0);
    let classes: Vec<String> = v
        .get("DataClasses")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).take(6).map(String::from).collect())
        .unwrap_or_default();
    let added = parse_time(&s(v, "AddedDate")).unwrap_or(0.0);
    let level = if count >= 10_000_000.0 { 2 } else { u8::from(count >= 100_000.0) };
    // The description comes as HTML; only its plain text is kept.
    let about = clip(&decode_entities(&strip_tags(&s(v, "Description"))), 400);
    Some(SideItem {
        id: format!("hibp-{}", name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>()),
        kind: "breach".into(),
        level,
        title: format!("Breach: {title}"),
        sub: format!(
            "{} accounts · {}",
            fmt_count(count),
            if classes.is_empty() { "data types not listed".into() } else { classes.join(", ") }
        ),
        t: added,
        source: "Have I Been Pwned".into(),
        link: SITE.into(),
        detail: format!("Breached on {}. {about}", s(v, "BreachDate")),
        raw: raw_json(v),
        ..Default::default()
    })
}

pub fn fmt_count(n: f64) -> String {
    if n >= 1e9 {
        format!("{:.1}B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.0}K", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let v = fx.json(URL).await?;
    let item = parse(&v).ok_or("HIBP's answer had no breach name")?;
    Ok(Out { side: vec![item], note: "Data from Have I Been Pwned (haveibeenpwned.com), CC BY 4.0".into(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_latest_breach_as_plain_text() {
        let v = serde_json::json!({"Name": "Acme", "Title": "Acme Corp", "BreachDate": "2026-11-01", "AddedDate": "2026-12-14T10:00:00Z",
            "PwnCount": 2500000, "Description": "In 2026, <a href=\"https://x\">Acme</a> had a breach &amp; more.", "DataClasses": ["Email addresses", "Passwords"]});
        let it = parse(&v).unwrap();
        assert_eq!(it.title, "Breach: Acme Corp");
        assert_eq!(it.sub, "2.5M accounts · Email addresses, Passwords");
        assert_eq!(it.link, SITE);
        assert!(it.detail.contains("Acme had a breach & more.") && !it.detail.contains('<'));
        assert_eq!(it.level, 1);
        assert!(parse(&serde_json::json!({})).is_none());
    }
}
