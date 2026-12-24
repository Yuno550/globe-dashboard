//! Keyless search: coordinates, geo: links, and the bundled place names.

use crate::data::Place;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub sub: String,
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

fn coord(tok: &str) -> Option<f64> {
    let t = tok.trim().trim_end_matches('°');
    let (body, sign) = match t.chars().last()?.to_ascii_uppercase() {
        'N' | 'E' => (&t[..t.len() - 1], 1.0),
        'S' | 'W' => (&t[..t.len() - 1], -1.0),
        _ => (t, 1.0),
    };
    body.trim().trim_end_matches('°').parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| x * sign)
}

/// "40.7, -73.9", "40.7N 73.9W", "geo:40.7,-73.9?z=10".
pub fn parse_coords(q: &str) -> Option<(f64, f64)> {
    let q = q.trim();
    let q = q.strip_prefix("geo:").unwrap_or(q);
    let q = q.split(['?', ';']).next().unwrap_or(q);
    let parts: Vec<&str> = if q.contains(',') { q.split(',').collect() } else { q.split_whitespace().collect() };
    if parts.len() != 2 {
        return None;
    }
    let (lat, lon) = (coord(parts[0])?, coord(parts[1])?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// Lower case with accents taken off and dashes as spaces, so "sao paulo"
/// finds São Paulo, "zurich" Zürich and "osaka" Ōsaka, typed or spoken.
pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => out.push('c'),
            'ď' | 'đ' | 'ð' => out.push('d'),
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => out.push('g'),
            'ĥ' | 'ħ' => out.push('h'),
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => out.push('i'),
            'ĵ' => out.push('j'),
            'ķ' => out.push('k'),
            'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => out.push('l'),
            'ñ' | 'ń' | 'ņ' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => out.push('o'),
            'ŕ' | 'ŗ' | 'ř' => out.push('r'),
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ţ' | 'ť' | 'ŧ' | 'ț' => out.push('t'),
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ŵ' => out.push('w'),
            'ý' | 'ÿ' | 'ŷ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'þ' => out.push_str("th"),
            '-' | '‐' | '–' | '—' | '_' => out.push(' '),
            '’' | '‘' | '`' => out.push('\''),
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Up to `max` matches, best first.
pub fn find(q: &str, countries: &[Place], admin1: &[Place], cities: &[Place], max: usize) -> Vec<Hit> {
    if let Some((lat, lon)) = parse_coords(q) {
        return vec![Hit { name: globe_core::geo::format_lat_lon(lat, lon), sub: "Coordinates".into(), lat, lon, zoom: 8.0 }];
    }
    let q = norm(q);
    if q.len() < 2 {
        return vec![];
    }
    let mut scored: Vec<(u32, f64, Hit)> = Vec::new();
    let mut push = |p: &Place, kind_bonus: u32, zoom: f64, sub: String, tiebreak: f64| {
        let n = norm(&p.name);
        let score = if n == q {
            300
        } else if n.starts_with(&q) {
            200
        } else if n.contains(&q) {
            100
        } else {
            return;
        };
        scored.push((score + kind_bonus, tiebreak, Hit { name: p.name.clone(), sub, lat: p.lat, lon: p.lon, zoom }));
    };
    for c in countries {
        push(c, 30, 2.2, "Country".into(), -c.rank);
    }
    for a in admin1 {
        push(a, 10, 4.5, format!("State or province, {}", a.country), -a.rank);
    }
    for c in cities {
        let sub = if c.admin1.is_empty() { c.country.clone() } else { format!("{}, {}", c.admin1, c.country) };
        push(c, 20, 9.0, sub, c.rank.log10());
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)));
    scored.into_iter().take(max).map(|s| s.2).collect()
}

/// Typed text that reads as a street address: "350 5th ave" or "hauptstrasse 5, berlin".
pub fn looks_like_address(q: &str) -> bool {
    let words: Vec<&str> = q.split_whitespace().collect();
    let number = |w: &&str| w.starts_with(|c: char| c.is_ascii_digit());
    let word = |w: &&str| w.chars().filter(|c| c.is_alphabetic()).count() >= 2 && !number(w);
    words.iter().any(word) && (words.first().is_some_and(|w| number(w)) || (q.contains(',') && words.iter().any(number)))
}

/// The matches in an answer from /api/places (the server has checked and trimmed them).
pub fn online_hits(v: &serde_json::Value) -> Vec<Hit> {
    let list = v.get("hits").and_then(|h| h.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    list.iter()
        .filter_map(|h| {
            let t = |k: &str| h.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let n = |k: &str| h.get(k).and_then(|x| x.as_f64());
            Some(Hit { name: t("name"), sub: t("sub"), lat: n("lat")?, lon: n("lon")?, zoom: n("zoom")? })
        })
        .filter(|h| !h.name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data;

    #[test]
    fn coordinates() {
        assert_eq!(parse_coords("40.7, -73.9"), Some((40.7, -73.9)));
        assert_eq!(parse_coords("40.7N 73.9W"), Some((40.7, -73.9)));
        assert_eq!(parse_coords("geo:-33.9,151.2?z=10"), Some((-33.9, 151.2)));
        assert_eq!(parse_coords("95, 10"), None);
        assert_eq!(parse_coords("Paris"), None);
    }

    #[test]
    fn names_rank_exact_and_big_first() {
        let co = data::countries("Georgia|42.0|43.5|5\n");
        let ad = data::admin1("Georgia|United States of America|32.6|-83.4|2\n");
        let ci = data::cities("Paris|France|Ile-de-France|48.86|2.35|11000000\nParis|United States of America|Texas|33.66|-95.55|25000\n");
        let h = find("paris", &co, &ad, &ci, 5);
        assert_eq!(h[0].sub, "Ile-de-France, France");
        let g = find("georgia", &co, &ad, &ci, 5);
        assert_eq!(g[0].sub, "Country");
        assert_eq!(g.len(), 2);
        assert!(find("x", &co, &ad, &ci, 5).is_empty());
    }

    #[test]
    fn addresses_are_told_from_other_words() {
        for q in ["350 5th ave", "350 5th ave, new york", "hauptstrasse 5, berlin", "10 downing street"] {
            assert!(looks_like_address(q), "{q}");
        }
        for q in ["blorp", "brooklyn bridge", "paris, texas", "zoom 3", "42", "40.7, -73.9", "350 5"] {
            assert!(!looks_like_address(q), "{q}");
        }
    }

    #[test]
    fn online_matches_are_read_and_broken_ones_skipped() {
        let v = serde_json::json!({"hits": [
            {"name": "Empire State Building", "sub": "350 5th Avenue, Manhattan", "lat": 40.7484421, "lon": -73.9856589, "zoom": 9000.0},
            {"name": "No spot", "lat": 1.0},
            {"name": "", "lat": 1.0, "lon": 1.0, "zoom": 3.0}
        ]});
        let h = online_hits(&v);
        assert_eq!(h.len(), 1);
        assert_eq!((h[0].name.as_str(), h[0].lat, h[0].zoom), ("Empire State Building", 40.7484421, 9000.0));
        assert!(online_hits(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn accents_and_dashes_dont_matter() {
        // Lines as they are in web/data/cities.txt (Natural Earth).
        let ci = data::cities(
            "São Paulo|Brazil|São Paulo|-23.557|-46.627|18845000\nŌsaka|Japan|Osaka|34.691|135.504|11294000\nZürich|Switzerland|Zürich|47.382|8.548|1108000\nMontréal|Canada|Québec|45.502|-73.585|3678000\nWinston-Salem|United States of America|North Carolina|36.1|-80.24|300000\n",
        );
        for (q, want) in [
            ("sao paulo", "São Paulo"),
            ("osaka", "Ōsaka"),
            ("ZURICH", "Zürich"),
            ("montreal", "Montréal"),
            ("winston salem", "Winston-Salem"),
        ] {
            let h = find(q, &[], &[], &ci, 3);
            assert_eq!(h.first().map(|h| h.name.as_str()), Some(want), "{q}");
        }
        assert_eq!(find("são", &[], &[], &ci, 3).len(), 1, "accents typed still match");
        assert_eq!(norm("  Île-de-France "), "ile de france");
    }
}
