//! Decides whether a headline reads as good, bad or neutral news.
//! Plain word lists, no AI: the page shows the words that decided it.

const BAD: &[(u8, &[&str])] = &[
    (
        3,
        &[
            "killed",
            "kills",
            "dead",
            "deaths",
            "death toll",
            "massacre",
            "bombing",
            "airstrike",
            "air strike",
            "shelling",
            "genocide",
            "famine",
            "war",
            "invasion",
            "earthquake",
            "tsunami",
            "terror",
            "shooting",
            "hostage",
            "executed",
        ],
    ),
    (
        2,
        &[
            "attack",
            "attacks",
            "strike",
            "strikes",
            "missile",
            "drone",
            "clashes",
            "flood",
            "floods",
            "flooding",
            "wildfire",
            "wildfires",
            "hurricane",
            "typhoon",
            "cyclone",
            "outbreak",
            "epidemic",
            "crash",
            "collapse",
            "explosion",
            "injured",
            "wounded",
            "arrested",
            "crackdown",
            "coup",
            "riot",
            "riots",
            "refugees",
            "displaced",
            "evacuate",
            "evacuated",
            "starvation",
            "hunger",
            "drought",
            "landslide",
            "eruption",
            "cyberattack",
            "ransomware",
            "breach",
            "hack",
        ],
    ),
    (
        1,
        &[
            "crisis",
            "protest",
            "protests",
            "sanctions",
            "tariffs",
            "warns",
            "warning",
            "threat",
            "threatens",
            "fears",
            "fear",
            "conflict",
            "violence",
            "fraud",
            "scandal",
            "corruption",
            "recession",
            "layoffs",
            "inflation",
            "shortage",
            "blackout",
            "outage",
            "missing",
            "jailed",
            "banned",
            "storm",
            "heatwave",
            "pollution",
            "decline",
            "slump",
            "plunge",
            "fails",
            "failed",
            "loss",
        ],
    ),
];

const GOOD: &[(u8, &[&str])] = &[
    (
        3,
        &[
            "ceasefire",
            "peace deal",
            "peace agreement",
            "rescued",
            "rescue",
            "cure",
            "cured",
            "breakthrough",
            "freed",
            "released hostages",
            "eradicated",
            "saved",
        ],
    ),
    (
        2,
        &[
            "recovery",
            "recovers",
            "reopens",
            "record high",
            "wins",
            "won",
            "victory",
            "celebrates",
            "celebration",
            "milestone",
            "discovery",
            "discovered",
            "vaccine",
            "approved",
            "restored",
            "reunited",
            "donates",
            "donated",
            "volunteers",
            "protected",
            "conservation",
            "renewable",
            "solar",
            "clean energy",
            "first ever",
            "returns home",
            "agreement",
            "deal reached",
            "aid arrives",
            "aid reaches",
        ],
    ),
    (
        1,
        &[
            "hope",
            "helps",
            "boost",
            "growth",
            "improves",
            "improved",
            "launches",
            "opens",
            "new species",
            "award",
            "honoured",
            "honored",
            "thrives",
            "bounce back",
            "rebounds",
            "gains",
            "surge in support",
            "talks progress",
        ],
    ),
];

/// "No deaths", "averted" and the like soften the bad words.
const SOFTENERS: &[&str] =
    &["no deaths", "no one killed", "no injuries", "averted", "survived", "survivors found", "all safe", "contained"];

#[derive(Debug, Clone, PartialEq)]
pub struct Mood {
    /// bad, good or neutral
    pub mood: &'static str,
    /// Positive for good news, negative for bad.
    pub score: f64,
    pub words: Vec<String>,
}

fn normalise(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whole-word match: no letter right before, no letter or apostrophe right after.
pub fn has_word(text: &str, word: &str) -> bool {
    let mut from = 0;
    while let Some(i) = text[from..].find(word) {
        let start = from + i;
        let end = start + word.len();
        let before_ok = text[..start].chars().next_back().map_or(true, |c| !c.is_ascii_lowercase());
        let after_ok = text[end..].chars().next().map_or(true, |c| !(c.is_ascii_lowercase() || c == '\'' || c == '’'));
        if before_ok && after_ok {
            return true;
        }
        from = start + word.chars().next().map_or(1, |c| c.len_utf8());
    }
    false
}

pub fn classify(title: &str, summary: &str, lean: f64) -> Mood {
    let mut score = lean;
    let mut words: Vec<String> = Vec::new();
    for (text, weight) in [(normalise(title), 1.0), (normalise(summary), 0.4)] {
        for (w, list) in BAD {
            for word in *list {
                if has_word(&text, word) {
                    score -= *w as f64 * weight;
                    words.push(word.to_string());
                }
            }
        }
        for (w, list) in GOOD {
            for word in *list {
                if has_word(&text, word) {
                    score += *w as f64 * weight;
                    words.push(word.to_string());
                }
            }
        }
        for soft in SOFTENERS {
            if text.contains(soft) {
                score += 2.0 * weight;
                words.push(soft.to_string());
            }
        }
    }
    let mut uniq: Vec<String> = Vec::new();
    for w in words {
        if !uniq.contains(&w) {
            uniq.push(w);
        }
    }
    uniq.truncate(4);
    let mood = if score <= -1.5 {
        "bad"
    } else if score >= 1.5 {
        "good"
    } else {
        "neutral"
    };
    Mood { mood, score: (score * 10.0).round() / 10.0, words: uniq }
}

/// 0 quiet, 1 worth a look, 2 heads-up, 3 big.
pub fn news_level(score: f64, outlets: usize) -> u8 {
    let a = score.abs();
    if a >= 5.0 || (a >= 3.0 && outlets >= 3) {
        3
    } else if a >= 3.0 || outlets >= 3 {
        2
    } else if a >= 1.5 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_good_and_neutral() {
        let m = classify("Airstrike kills 12 in Gaza", "", 0.0);
        assert_eq!(m.mood, "bad");
        assert!(m.words.contains(&"airstrike".to_string()));
        assert_eq!(classify("Ceasefire agreed as hostages freed", "", 0.0).mood, "good");
        assert_eq!(classify("Parliament debates new budget", "", 0.0).mood, "neutral");
    }

    #[test]
    fn whole_words_only() {
        assert!(!has_word("the warden spoke", "war"));
        assert!(!has_word("they won't stop", "won"));
        assert!(has_word("team won the cup", "won"));
        assert!(has_word("a peace deal now", "peace deal"));
    }

    #[test]
    fn softeners_and_levels() {
        let soft = classify("Earthquake strikes, no deaths reported", "", 0.0);
        let hard = classify("Earthquake strikes, deaths reported", "", 0.0);
        assert!(soft.score > hard.score);
        assert_eq!(news_level(-6.0, 1), 3);
        assert_eq!(news_level(-3.0, 1), 2);
        assert_eq!(news_level(1.6, 1), 1);
        assert_eq!(news_level(0.0, 1), 0);
    }

    #[test]
    fn lean_makes_good_feeds_green() {
        assert_eq!(classify("Town opens a library", "", 1.5).mood, "good");
    }
}
