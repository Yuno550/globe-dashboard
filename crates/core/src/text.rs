//! Text helpers for feeds. Ported from the World Dashboard (same author).

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" | "#39" | "rsquo" | "lsquo" => "'",
        "nbsp" => " ",
        "hellip" => "…",
        "mdash" | "ndash" => "-",
        "rdquo" | "ldquo" => "\"",
        _ => return None,
    })
}

/// Turns &amp;, &#8217; and friends back into characters.
pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').filter(|&e| e > 0 && e <= 10);
        let decoded = end.and_then(|e| {
            let name = &after[..e];
            let ch = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(String::from)
            } else if let Some(dec) = name.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32).map(String::from)
            } else {
                None
            };
            ch.or_else(|| named_entity(name).map(String::from)).map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push_str(&c);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn unwrap_cdata(s: &str) -> String {
    s.replace("<![CDATA[", "").replace("]]>", "")
}

fn drop_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = false;
    for ch in s.chars() {
        match ch {
            '<' => depth = true,
            '>' if depth => {
                depth = false;
                out.push(' ');
            }
            _ if !depth => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Plain text from a bit of HTML: tags out, entities decoded, spaces squeezed.
pub fn strip_tags(s: &str) -> String {
    // Some feeds escape their HTML, so tags show up again after decoding.
    let once = decode_entities(&drop_tags(&unwrap_cdata(s)));
    drop_tags(&once).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cuts text to about `n` characters at a word break, with an ellipsis.
pub fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_string();
    }
    let cut: String = s.chars().take(n).collect();
    let keep = match cut.rfind(' ') {
        Some(sp) if cut[..sp].chars().count() > n * 6 / 10 => &cut[..sp],
        _ => &cut[..],
    };
    format!("{}…", keep.trim_end())
}

/// "https://www.bbc.co.uk/news" -> "bbc.co.uk". Empty when it isn't a web link.
pub fn host_name(url: &str) -> String {
    let rest = match url.trim().strip_prefix("https://").or_else(|| url.trim().strip_prefix("http://")) {
        Some(r) => r,
        None => return String::new(),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') || host.is_empty() {
        return String::new();
    }
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    host.strip_prefix("feeds.").unwrap_or(host).to_string()
}

/// Keeps only plain http(s) links, so a feed can't sneak in javascript: or data: links.
pub fn safe_link(url: &str) -> String {
    let u = url.trim();
    let ok = (u.starts_with("https://") || u.starts_with("http://"))
        && !host_name(u).is_empty()
        && !u.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '<' || c == '>');
    if ok {
        u.to_string()
    } else {
        String::new()
    }
}

/// A short stable id (FNV-1a), written in base 36.
pub fn hash_id(parts: &[&str]) -> String {
    let mut h: u32 = 2_166_136_261;
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            h ^= '|' as u32;
            h = h.wrapping_mul(16_777_619);
        }
        for ch in p.chars() {
            h ^= ch as u32;
            h = h.wrapping_mul(16_777_619);
        }
    }
    to_base36(h as u64)
}

pub fn hash_num(parts: &[&str]) -> u64 {
    u64::from_str_radix(&hash_id(parts), 36).unwrap_or(0)
}

fn to_base36(mut n: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_strips() {
        assert_eq!(decode_entities("Tom &amp; Jerry &#8217;s &#x41; &bogus; & x"), "Tom & Jerry ’s A &bogus; & x");
        assert_eq!(strip_tags("<![CDATA[<p>Hello&nbsp; <b>world</b></p>]]>"), "Hello world");
        assert_eq!(strip_tags("&lt;b&gt;bold&lt;/b&gt; text"), "bold text");
    }

    #[test]
    fn clips_at_a_word() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("the quick brown fox jumps over", 18), "the quick brown…");
    }

    #[test]
    fn links_and_hosts() {
        assert_eq!(host_name("https://www.bbc.co.uk/news/x"), "bbc.co.uk");
        assert_eq!(host_name("https://feeds.npr.org:443/1004"), "npr.org");
        assert_eq!(host_name("https://user@evil.com/"), "");
        assert_eq!(safe_link("javascript:alert(1)"), "");
        assert_eq!(safe_link(" https://example.org/a "), "https://example.org/a");
        assert_eq!(safe_link("https://example.org/a b"), "");
    }

    #[test]
    fn ids_are_stable() {
        assert_eq!(hash_id(&["a", "b"]), hash_id(&["a", "b"]));
        assert_ne!(hash_id(&["a", "b"]), hash_id(&["ab"]));
    }
}
