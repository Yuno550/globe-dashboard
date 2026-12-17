//! Security headlines from BleepingComputer, Krebs on Security and The Hacker
//! News RSS. Headline and link only, with the mood words that rated them.

use crate::http::Fetcher;
use crate::sources::news::item_raw;
use crate::sources::Out;
use crate::util::{now_ms, parse_time};
use globe_core::model::SideItem;
use globe_core::mood::classify;
use globe_core::rss::parse_feed;
use globe_core::text::hash_id;

pub const FEEDS: &[(&str, &str)] = &[
    ("BleepingComputer", "https://www.bleepingcomputer.com/feed/"),
    ("Krebs on Security", "https://krebsonsecurity.com/feed/"),
    ("The Hacker News", "https://feeds.feedburner.com/TheHackersNews"),
];
pub const LIMIT: usize = 12;

pub fn to_items(xml: &str, name: &str, url: &str, now: f64) -> Vec<SideItem> {
    parse_feed(xml, url)
        .into_iter()
        .filter(|it| it.link.starts_with("https://"))
        .take(6)
        .map(|it| {
            let m = classify(&it.title, "", 0.0);
            let t = parse_time(&it.time).unwrap_or(now);
            SideItem {
                id: format!("sec-{}", hash_id(&[&it.link])),
                kind: "secnews".into(),
                level: u8::from(m.mood == "bad"),
                title: it.title.clone(),
                sub: if m.words.is_empty() {
                    String::new()
                } else {
                    format!("{} because of: {}", if m.mood == "bad" { "Red" } else { "Grey" }, m.words.join(", "))
                },
                t,
                source: name.into(),
                link: it.link.clone(),
                words: m.words.clone(),
                raw: item_raw(&it),
                ..Default::default()
            }
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let mut side = Vec::new();
    let mut failed = Vec::new();
    for (name, url) in FEEDS {
        match fx.feed_text(url).await {
            Ok(xml) => side.extend(to_items(&xml, name, url, now)),
            Err(e) => failed.push(crate::sources::news::why_failed(url, &e)),
        }
    }
    if side.is_empty() && !failed.is_empty() {
        return Err(format!("No security feeds loaded ({})", failed.join(", ")));
    }
    side.sort_by(|a, b| b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal));
    side.truncate(LIMIT);
    let note = if failed.is_empty() { String::new() } else { format!("Couldn't load {}", failed.join(", ")) };
    Ok(Out { side, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_feed_with_mood_words() {
        let xml = r#"<?xml version="1.0"?><rss><channel><title>T</title>
<item><title>Ransomware attack hits hospital</title><link>https://ex.example/a</link><pubDate>Tue, 15 Dec 2026 10:00:00 GMT</pubDate></item>
<item><title>Plain item</title><link>http://insecure.example/b</link></item>
</channel></rss>"#;
        let v = to_items(xml, "Example", "https://ex.example/feed", 0.0);
        assert_eq!(v.len(), 1, "http links are dropped");
        assert_eq!(v[0].source, "Example");
        assert!(v[0].raw.contains("https://ex.example/a"));
        assert!(v[0].t > 0.0);
    }
}
