//! Headlines from RSS feeds, pinned on the place they name and marked
//! good, bad or neutral. Stories that name no place stay off the globe.

use crate::http::{host, Fetcher};
use crate::sources::Out;
use crate::util::{now_ms, parse_time};
use globe_core::model::Event;
use globe_core::mood::{classify, news_level};
use globe_core::places::{jitter, Finder};
use globe_core::rss::{parse_feed, FeedItem};
use globe_core::text::{clip, hash_id, hash_num};
use std::collections::HashSet;

fn norm(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ')
        .collect::<String>()
        .split_whitespace()
        .filter(|w| w.len() > 3)
        .take(6)
        .collect::<Vec<_>>()
        .join(" ")
}

/// "positive.news (answered 403)": which feed failed and why, for Feed Health.
pub fn why_failed(url: &str, err: &str) -> String {
    let h = host(url);
    // The fetcher's messages start with the host or "couldn't reach <host>"; keep just the reason.
    let reason = err.strip_prefix(&format!("couldn't reach {h}: ")).or_else(|| err.strip_prefix(&format!("{h} "))).unwrap_or(err);
    format!("{h} ({})", globe_core::text::clip(reason, 90))
}

/// A headline as plain text for the Raw payload view.
pub fn item_raw(it: &FeedItem) -> String {
    format!("title: {}\nlink: {}\npublished: {}\nfeed: {}\nsummary: {}", it.title, it.link, it.time, it.source, it.summary)
}

pub struct Opts {
    pub lean: f64,
    pub prefix: &'static str,
    pub max_age_hours: f64,
    pub limit: usize,
}

pub fn to_events(items: &[(FeedItem, Option<f64>)], o: &Opts, now: f64) -> Vec<Event> {
    let finder = Finder::new();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (it, t) in items {
        if let Some(t) = t {
            if now - t > o.max_age_hours * 3_600_000.0 {
                continue;
            }
        }
        if !seen.insert(norm(&it.title)) {
            continue;
        }
        let Some(place) = finder.find(&it.title, &it.summary) else { continue };
        let m = classify(&it.title, &it.summary, o.lean);
        let mood = if o.lean > 0.0 && m.mood == "neutral" { "good" } else { m.mood };
        let (lat, lon) = jitter(place.lat, place.lon, hash_num(&[&it.link]) % 100_000);
        let why = if !m.words.is_empty() {
            let colour = match mood {
                "good" => "Green",
                "bad" => "Red",
                _ => "Grey",
            };
            format!("{colour} because of: {}", m.words.join(", "))
        } else if o.lean > 0.0 {
            "From a good-news feed".into()
        } else {
            String::new()
        };
        out.push(Event {
            id: format!("{}-{}", o.prefix, hash_id(&[&it.link])),
            kind: "news".into(),
            mood: mood.into(),
            level: news_level(m.score, 1),
            title: it.title.clone(),
            place: place.name,
            lat,
            lon,
            t: t.unwrap_or(now),
            source: if it.source.is_empty() { it.source_host.clone() } else { it.source.clone() },
            link: it.link.clone(),
            why,
            detail: clip(&it.summary, 320),
            words: m.words.iter().map(|w| w.to_string()).collect(),
            raw: item_raw(it),
            ..Default::default()
        });
        if out.len() >= o.limit {
            break;
        }
    }
    out
}

pub async fn fetch(fx: &Fetcher, feeds: &[String], good: bool) -> Result<Out, String> {
    let mut set = tokio::task::JoinSet::new();
    for (i, url) in feeds.iter().enumerate() {
        let (fx, url) = (fx.clone(), url.clone());
        set.spawn(async move {
            let r = fx.feed_text(&url).await;
            (i, url, r)
        });
    }
    let mut items: Vec<(FeedItem, Option<f64>)> = Vec::new();
    let mut failed = Vec::new();
    while let Some(done) = set.join_next().await {
        let Ok((_, url, r)) = done else { continue };
        match r {
            Ok(xml) => items.extend(parse_feed(&xml, &url).into_iter().map(|it| {
                let t = parse_time(&it.time);
                (it, t)
            })),
            Err(e) => failed.push(why_failed(&url, &e)),
        }
    }
    if items.is_empty() && !failed.is_empty() {
        return Err(format!("No feeds loaded ({})", failed.join(", ")));
    }
    items.sort_by(|a, b| b.1.unwrap_or(0.0).partial_cmp(&a.1.unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
    let opts = if good {
        Opts { lean: 1.5, prefix: "good", max_age_hours: 24.0 * 7.0, limit: 20 }
    } else {
        Opts { lean: 0.0, prefix: "news", max_age_hours: 36.0, limit: 40 }
    };
    let note = if failed.is_empty() { String::new() } else { format!("Couldn't load {}", failed.join(", ")) };
    Ok(Out { events: to_events(&items, &opts, now_ms()), note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, link: &str) -> (FeedItem, Option<f64>) {
        (FeedItem { title: title.into(), link: link.into(), source: "BBC News".into(), ..Default::default() }, Some(1000.0))
    }

    #[test]
    fn pins_and_dedupes() {
        let items = vec![
            item("Airstrike kills dozens in Gaza", "https://bbc.example/1"),
            item("Airstrike kills dozens in Gaza", "https://bbc.example/2"),
            item("Markets rise on hopes", "https://bbc.example/3"),
            item("Reef recovers off Australia", "https://bbc.example/4"),
        ];
        let o = Opts { lean: 0.0, prefix: "news", max_age_hours: 36.0, limit: 40 };
        let ev = to_events(&items, &o, 2000.0);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].mood, "bad");
        assert_eq!(ev[0].place, "Gaza");
        assert_eq!(ev[0].source, "BBC News");
        assert!(ev[0].why.starts_with("Red because of"));
        assert_eq!(ev[1].mood, "good");
    }

    #[test]
    fn says_why_a_feed_failed() {
        assert_eq!(why_failed("https://www.positive.news/feed/", "positive.news answered 403"), "positive.news (answered 403)");
        assert_eq!(why_failed("https://www.positive.news/feed/", "couldn't reach positive.news: timed out"), "positive.news (timed out)");
    }

    #[test]
    fn drops_old_stories() {
        let items = vec![item("Floods in Pakistan", "https://x.example/1")];
        let o = Opts { lean: 0.0, prefix: "news", max_age_hours: 1.0, limit: 40 };
        assert!(to_events(&items, &o, 1000.0 + 7_200_000.0).is_empty());
    }
}
