//! A small RSS 2.0 / Atom reader. Ported from the World Dashboard.
//! It only looks for a few tags, so odd feeds degrade to fewer items, never a crash.

use crate::text::{host_name, safe_link, strip_tags};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FeedItem {
    pub title: String,
    pub link: String,
    pub summary: String,
    /// The date as the feed wrote it; the server parses it.
    pub time: String,
    pub source: String,
    pub source_host: String,
}

/// Byte position of `<name` followed by a space, `>` or `/`, searching from `from`.
fn open_tag(lower: &str, name: &str, from: usize) -> Option<usize> {
    let pat = format!("<{name}");
    let mut at = from;
    while let Some(i) = lower[at..].find(&pat) {
        let start = at + i;
        let next = lower[start + pat.len()..].chars().next();
        if matches!(next, Some(' ' | '>' | '/' | '\n' | '\r' | '\t')) {
            return Some(start);
        }
        at = start + pat.len();
    }
    None
}

/// Inner text of the first `<name>...</name>` in `block`.
fn tag(block: &str, name: &str) -> String {
    let lower = block.to_ascii_lowercase();
    let Some(start) = open_tag(&lower, name, 0) else { return String::new() };
    let Some(gt) = lower[start..].find('>') else { return String::new() };
    let body_start = start + gt + 1;
    if lower[..body_start].ends_with("/>") {
        return String::new();
    }
    match lower[body_start..].find(&format!("</{name}>")) {
        Some(end) => block[body_start..body_start + end].to_string(),
        None => String::new(),
    }
}

fn blocks<'a>(xml: &'a str, lower: &str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let close = format!("</{name}>");
    let mut at = 0;
    while let Some(start) = open_tag(lower, name, at) {
        let Some(end) = lower[start..].find(&close) else { break };
        let stop = start + end + close.len();
        out.push(&xml[start..stop]);
        at = stop;
    }
    out
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let i = lower.find(&format!("{name}="))?;
    let rest = &attrs[i + name.len() + 1..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let end = rest[1..].find(quote)?;
    Some(rest[1..1 + end].to_string())
}

fn atom_link(block: &str) -> String {
    let lower = block.to_ascii_lowercase();
    let mut links: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(start) = open_tag(&lower, "link", at) {
        let Some(gt) = lower[start..].find('>') else { break };
        links.push(&block[start + 5..start + gt]);
        at = start + gt;
    }
    let pick = links
        .iter()
        .find(|a| attr(a, "rel").as_deref() == Some("alternate"))
        .or_else(|| links.iter().find(|a| attr(a, "rel").is_none()))
        .or(links.first());
    pick.and_then(|a| attr(a, "href")).map(|h| strip_tags(&h)).unwrap_or_default()
}

pub fn parse_feed(xml: &str, feed_url: &str) -> Vec<FeedItem> {
    let lower = xml.to_ascii_lowercase();
    let head_end = [open_tag(&lower, "item", 0), open_tag(&lower, "entry", 0)].into_iter().flatten().min().unwrap_or(xml.len());
    let mut channel = strip_tags(&tag(&xml[..head_end], "title"));
    if channel.is_empty() {
        channel = host_name(feed_url);
    }
    let is_atom = open_tag(&lower, "feed", 0).is_some() && open_tag(&lower, "item", 0).is_none();
    let items = if is_atom { blocks(xml, &lower, "entry") } else { blocks(xml, &lower, "item") };
    items
        .into_iter()
        .map(|b| {
            let title = strip_tags(&tag(b, "title"));
            let raw_link = if is_atom {
                atom_link(b)
            } else {
                let l = strip_tags(&tag(b, "link"));
                if l.is_empty() {
                    strip_tags(&tag(b, "guid"))
                } else {
                    l
                }
            };
            let link = safe_link(&raw_link);
            let mut summary = tag(b, if is_atom { "summary" } else { "description" });
            if summary.is_empty() {
                summary = tag(b, "content");
            }
            let mut time = tag(b, if is_atom { "updated" } else { "pubdate" });
            for alt in ["published", "dc:date"] {
                if time.is_empty() {
                    time = tag(b, alt);
                }
            }
            let source_host = host_name(if link.is_empty() { feed_url } else { &link });
            FeedItem { title, summary: strip_tags(&summary), time: strip_tags(&time), source: channel.clone(), source_host, link }
        })
        .filter(|i| !i.title.is_empty() && !i.link.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rss() {
        let xml = r#"<?xml version="1.0"?><rss><channel><title>BBC News</title>
            <item><title><![CDATA[Quake hits Japan]]></title><link>https://www.bbc.co.uk/news/1</link>
            <description>&lt;p&gt;Strong shaking&lt;/p&gt;</description><pubDate>Tue, 15 Dec 2026 10:00:00 GMT</pubDate></item>
            <item><title>Bad link</title><link>javascript:alert(1)</link></item>
            </channel></rss>"#;
        let items = parse_feed(xml, "https://feeds.bbci.co.uk/news/world/rss.xml");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Quake hits Japan");
        assert_eq!(items[0].summary, "Strong shaking");
        assert_eq!(items[0].source, "BBC News");
        assert_eq!(items[0].source_host, "bbc.co.uk");
        assert_eq!(items[0].time, "Tue, 15 Dec 2026 10:00:00 GMT");
    }

    #[test]
    fn reads_atom() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Good News</title>
            <entry><title>Reef recovers</title><link rel="self" href="https://x.org/self"/>
            <link rel="alternate" href="https://x.org/reef"/><updated>2026-12-15T09:00:00Z</updated>
            <summary>Coral is back</summary></entry></feed>"#;
        let items = parse_feed(xml, "https://x.org/feed");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].link, "https://x.org/reef");
        assert_eq!(items[0].time, "2026-12-15T09:00:00Z");
        assert_eq!(items[0].source, "Good News");
    }
}
