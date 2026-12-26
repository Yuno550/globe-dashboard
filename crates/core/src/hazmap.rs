//! What the server sends for the conflict report, shipwreck, storm outlook and US alert
//! layers, and the plate boundaries that ship with the app (web/data/plates.txt).

use crate::geo::{to_vec, Vec3};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// The layers the server answers for at /api/hazmap/<key>.
pub const SERVED: [&str; 4] = ["conflict", "wrecks", "outlook", "usalerts"];

/// One layer's items and when they were read.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Listed<T> {
    /// When the server last read the source (ms); 0 when it never has.
    pub at: f64,
    /// The source has not answered yet: ask again soon.
    pub waiting: bool,
    pub items: Vec<T>,
}

impl<T> Default for Listed<T> {
    fn default() -> Self {
        Self { at: 0.0, waiting: false, items: vec![] }
    }
}

/// News articles of the last 24 hours that GDELT's software coded as fighting, bombing or
/// mass violence at one place. Never who: the source's names of people and groups are not read.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Report {
    pub id: String,
    pub place: String,
    pub lat: f64,
    pub lon: f64,
    /// Coded events, and the articles counted behind them.
    pub events: u32,
    pub articles: u32,
    /// CAMEO event codes, most frequent first.
    pub codes: Vec<String>,
    /// When GDELT last added one (ms).
    pub t: f64,
    /// An article behind it, https only; may be empty.
    pub link: String,
}

/// A shipwreck. Tens of thousands are sent at once, so each travels as a plain list (`WreckRow`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(from = "WreckRow", into = "WreckRow"))]
pub struct Wreck {
    /// "Q123" on Wikidata, "e123" from EMODnet.
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// The year it sank, when the source says.
    pub year: Option<i32>,
    /// Which of EMODnet's sources it is from (`wreck_source`); 0 for Wikidata.
    pub from: u8,
}

/// id, name, lat, lon, year, source
#[cfg(feature = "serde")]
type WreckRow = (String, String, f64, f64, Option<i32>, u8);

#[cfg(feature = "serde")]
impl From<WreckRow> for Wreck {
    fn from((id, name, lat, lon, year, from): WreckRow) -> Self {
        Self { id, name, lat, lon, year, from }
    }
}

#[cfg(feature = "serde")]
impl From<Wreck> for WreckRow {
    fn from(w: Wreck) -> Self {
        (w.id, w.name, w.lat, w.lon, w.year, w.from)
    }
}

/// Who gathered a wreck's record.
pub fn wreck_source(from: u8) -> &'static str {
    match from {
        1 => "Shom",
        2 => "the National Monuments Service of Ireland",
        3 => "Historic England",
        4 => "the Oxford Roman Economy Project",
        _ => "Wikidata",
    }
}

/// An area with a level: a storm outlook category or an alert.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Zone {
    pub id: String,
    /// Outlook: TSTM, MRGL, SLGT, ENH, MDT or HIGH. Alert: W warning, A watch, Y advisory, S statement...
    pub code: String,
    pub name: String,
    /// Who issued it.
    pub office: String,
    /// Higher is drawn on top and answers a click first.
    pub level: u8,
    pub from: f64,
    pub until: f64,
    /// [lat, lon] rings; holes run the other way round than outlines.
    pub rings: Vec<Vec<[f64; 2]>>,
}

/// Whether a point is inside rings (even-odd, so holes count as outside).
pub fn inside(rings: &[Vec<[f64; 2]>], lat: f64, lon: f64) -> bool {
    let mut odd = false;
    for r in rings {
        for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
            if (a[0] > lat) != (b[0] > lat) && lon < (b[1] - a[1]) * (lat - a[0]) / (b[0] - a[0]) + a[1] {
                odd = !odd;
            }
        }
    }
    odd
}

/// The plain words for a CAMEO event code this layer keeps.
pub fn code_words(code: &str) -> &'static str {
    match code {
        "1831" => "suicide bombing",
        "1832" => "vehicle bombing",
        "1833" => "roadside bombing",
        "1834" => "location bombing",
        "191" => "blockade",
        "192" => "occupation of territory",
        "193" => "small arms fire",
        "194" => "artillery or tanks",
        "1951" => "guided aerial weapons",
        "1952" => "drones",
        "196" => "ceasefire violation",
        "201" => "mass expulsion",
        "202" => "mass killings",
        "203" => "ethnic cleansing",
        c if c.starts_with("183") => "bombing",
        c if c.starts_with("195") => "aerial weapons",
        c if c.starts_with("19") => "military force",
        c if c.starts_with("204") => "weapons of mass destruction",
        _ => "mass violence",
    }
}

/// How two plates meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meet {
    Subduction,
    Convergent,
    Spreading,
    Transform,
}

/// One stretch of a plate boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct Boundary {
    pub meet: Meet,
    /// The two plates' names.
    pub plates: (String, String),
    pub path: Vec<Vec3>,
}

/// Reads web/data/plates.txt: "@code|name" rows, then "kind|code|code|lat,lon lat,lon ...".
/// Rows that make no sense are skipped.
pub fn plates(text: &str) -> Vec<Boundary> {
    let names: std::collections::HashMap<&str, &str> = text.lines().filter_map(|l| l.strip_prefix('@')?.split_once('|')).collect();
    let name = |c: &str| names.get(c).copied().unwrap_or(c).to_string();
    text.lines()
        .filter(|l| !l.starts_with(['#', '@']))
        .filter_map(|l| {
            let mut p = l.splitn(4, '|');
            let meet = match p.next()? {
                "s" => Meet::Subduction,
                "c" => Meet::Convergent,
                "r" => Meet::Spreading,
                "t" => Meet::Transform,
                _ => return None,
            };
            let plates = (name(p.next()?), name(p.next()?));
            let path: Vec<Vec3> = p
                .next()?
                .split(' ')
                .filter_map(|q| {
                    let (a, b) = q.split_once(',')?;
                    Some(to_vec(a.parse().ok()?, b.parse().ok()?))
                })
                .collect();
            (path.len() > 1).then_some(Boundary { meet, plates, path })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::{distance_km, from_vec};

    #[test]
    fn a_hole_is_outside() {
        let sq = |a: f64, b: f64| vec![[a, a], [a, b], [b, b], [b, a]];
        let rings = vec![sq(0.0, 10.0), sq(4.0, 6.0)];
        assert!(inside(&rings, 2.0, 2.0) && !inside(&rings, 5.0, 5.0) && !inside(&rings, 11.0, 5.0));
        assert!(!inside(&[], 0.0, 0.0));
    }

    #[test]
    fn codes_in_words() {
        assert_eq!(code_words("193"), "small arms fire");
        assert_eq!(code_words("190"), "military force");
        assert_eq!(code_words("1834"), "location bombing");
        assert_eq!(code_words("183"), "bombing");
        assert_eq!(code_words("200"), "mass violence");
    }

    #[test]
    fn the_shipped_plates_read() {
        let all = plates(include_str!("../../../web/data/plates.txt"));
        assert!(all.len() > 200, "{} stretches", all.len());
        for m in [Meet::Subduction, Meet::Convergent, Meet::Spreading, Meet::Transform] {
            assert!(all.iter().any(|b| b.meet == m), "no {m:?}");
        }
        // Every plate code has a name.
        assert!(all.iter().all(|b| b.plates.0.len() > 2 && b.plates.1.len() > 2));
        let near = |lat: f64, lon: f64, meet: Meet| {
            all.iter()
                .filter(|b| b.meet == meet)
                .flat_map(|b| &b.path)
                .map(|v| {
                    let p = from_vec(*v);
                    distance_km(lat, lon, p.0, p.1)
                })
                .fold(f64::MAX, f64::min)
        };
        // The San Andreas Fault north of Los Angeles, the Japan Trench and the ridge through Iceland.
        assert!(near(35.0, -119.0, Meet::Transform) < 80.0);
        assert!(near(39.0, 144.0, Meet::Subduction) < 120.0);
        assert!(near(64.0, -21.0, Meet::Spreading) < 120.0);
        assert!(plates("x|A|B|1,1 2,2\ns|A|B|1,1\njunk").is_empty());
    }
}
