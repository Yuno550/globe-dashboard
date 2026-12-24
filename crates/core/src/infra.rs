//! Fixed infrastructure drawn on the globe: undersea cables and data centers from
//! OpenStreetMap (a dated copy that ships with the app, made by tools/data/osm_infra.py)
//! and large US dams from the National Inventory of Dams (asked for by the server).

use crate::geo::{distance_km, great_circle, to_vec, Vec3};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// A straight stretch longer than this is bent along the globe in steps.
const STEP_KM: f64 = 150.0;

/// What a mapped cable carries, as far as its OpenStreetMap tags say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carries {
    Telecom,
    Power,
    Unsaid,
}

/// One mapped piece of an undersea cable. A long cable is often several pieces.
#[derive(Clone, Debug, PartialEq)]
pub struct Cable {
    /// Its OpenStreetMap way.
    pub id: String,
    pub carries: Carries,
    /// The mappers say this route is a guess.
    pub rough: bool,
    pub name: String,
    pub operator: String,
    pub km: f64,
    pub path: Vec<Vec3>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DataCenter {
    /// n, w or r and the OpenStreetMap number.
    pub id: String,
    pub name: String,
    pub operator: String,
    pub lat: f64,
    pub lon: f64,
    pub v: Vec3,
}

/// A US dam from the National Inventory of Dams.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Dam {
    /// Its Federal ID in the inventory.
    pub id: String,
    pub name: String,
    pub river: String,
    pub state: String,
    pub lat: f64,
    pub lon: f64,
    /// Feet.
    pub height_ft: f64,
    /// Acre-feet, the inventory's NID storage; 0 when it gives none.
    pub storage_af: f64,
    /// 0 when the inventory gives none.
    pub year: u32,
}

/// The server's /api/dams answer.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct DamList {
    /// When the list was read (ms), 0 when there is none yet.
    pub at: f64,
    pub dams: Vec<Dam>,
}

/// The day the copy was made, from its "# as of" line.
pub fn as_of(text: &str) -> &str {
    text.lines().take_while(|l| l.starts_with('#')).find_map(|l| l.strip_prefix("# as of ")).unwrap_or("").trim()
}

fn place(lat: &str, lon: &str) -> Option<(f64, f64)> {
    let (la, lo) = (lat.trim().parse::<f64>().ok()?, lon.trim().parse::<f64>().ok()?);
    ((-90.0..=90.0).contains(&la) && (-180.0..=180.0).contains(&lo)).then_some((la, lo))
}

fn rows(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty())
}

/// cables.txt: kind|way|name|operator|lat,lon lat,lon ... ("~" after the kind: a guessed route).
pub fn cables(text: &str) -> Vec<Cable> {
    rows(text)
        .filter_map(|l| {
            let mut p = l.splitn(5, '|');
            let (kind, id, name, operator, line) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
            let pts: Vec<(f64, f64)> = line.split_whitespace().filter_map(|q| q.split_once(',').and_then(|(a, b)| place(a, b))).collect();
            if pts.len() < 2 {
                return None;
            }
            let mut km = 0.0;
            let mut path = vec![to_vec(pts[0].0, pts[0].1)];
            for w in pts.windows(2) {
                let d = distance_km(w[0].0, w[0].1, w[1].0, w[1].1);
                km += d;
                let steps = (d / STEP_KM).ceil().max(1.0) as usize;
                path.extend(great_circle(w[0], w[1], steps).iter().skip(1).map(|q| to_vec(q.0, q.1)));
            }
            Some(Cable {
                id: id.into(),
                carries: match kind.trim_end_matches('~') {
                    "t" => Carries::Telecom,
                    "p" => Carries::Power,
                    _ => Carries::Unsaid,
                },
                rough: kind.ends_with('~'),
                name: name.into(),
                operator: operator.into(),
                km,
                path,
            })
        })
        .collect()
}

/// datacenters.txt: id|name|operator|lat|lon
pub fn data_centers(text: &str) -> Vec<DataCenter> {
    rows(text)
        .filter_map(|l| {
            let p: Vec<&str> = l.split('|').collect();
            let [id, name, operator, lat, lon] = p[..] else { return None };
            let (lat, lon) = place(lat, lon)?;
            Some(DataCenter { id: id.into(), name: name.into(), operator: operator.into(), lat, lon, v: to_vec(lat, lon) })
        })
        .collect()
}

/// The OpenStreetMap page of a "n123", "w123" or "r123" id.
pub fn osm_page(id: &str) -> Option<String> {
    let kind = match id.chars().next()? {
        'n' => "node",
        'w' => "way",
        'r' => "relation",
        _ => return None,
    };
    let num = &id[1..];
    (!num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())).then(|| format!("https://www.openstreetmap.org/{kind}/{num}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CABLES: &str = include_str!("../../../web/data/cables.txt");
    const CENTERS: &str = include_str!("../../../web/data/datacenters.txt");

    #[test]
    fn the_shipped_cables_read_whole() {
        let all = cables(CABLES);
        assert_eq!(all.len(), rows(CABLES).count(), "every row is a cable");
        assert!(all.len() > 1500, "{}", all.len());
        for copy in [CABLES, CENTERS] {
            let first = copy.lines().next().unwrap();
            assert!(first.starts_with("# © OpenStreetMap contributors, ODbL 1.0"), "the copy carries its license");
            assert!(first.contains("https://opendatacommons.org/licenses/odbl/1-0/"), "and the license's own address");
            assert!(as_of(copy).starts_with("20") && as_of(copy).len() == 10, "and its day");
        }
        // Real entries: the Tata Atlantic cable, whose mappers call its route speculative.
        let tata = all.iter().find(|c| c.id == "78444071").expect("Tata Atlantic South");
        assert_eq!((tata.name.as_str(), tata.operator.as_str()), ("Tata Atlantic South", "Tata Telecoms"));
        assert!(tata.rough && tata.carries == Carries::Telecom);
        assert!((4500.0..6500.0).contains(&tata.km), "{}", tata.km);
        // A cable out of use (TAT 11) is left out.
        assert!(!all.iter().any(|c| c.id == "761228536"));
        for want in [Carries::Telecom, Carries::Power, Carries::Unsaid] {
            assert!(all.iter().filter(|c| c.carries == want).count() > 100, "{want:?}");
        }
    }

    #[test]
    fn long_stretches_follow_the_globe() {
        // One straight stretch across the Atlantic, and one over the date line.
        let c = &cables("t~|1|A|B|50.0,-5.0 40.0,-74.0\nt|2|||10.0,179.0 10.0,-179.0\n")[..];
        assert!(c[0].path.len() > 30);
        assert!(c[0].path.windows(2).all(|w| crate::geo::dot(w[0], w[1]) > 0.999), "no long chords left");
        assert!((200.0..240.0).contains(&c[1].km), "the short way over the date line: {}", c[1].km);
        assert!(cables("t|3|||10.0,20.0\nbroken\nt|4|||95.0,1.0 96.0,1.0").is_empty());
    }

    #[test]
    fn the_shipped_data_centers_read_whole() {
        let all = data_centers(CENTERS);
        assert_eq!(all.len(), rows(CENTERS).count());
        assert!(all.len() > 4000, "{}", all.len());
        let am7 = all.iter().find(|d| d.id == "n717740190").expect("Equinix AM7");
        assert_eq!((am7.name.as_str(), am7.operator.as_str()), ("Equinix AM7", "Equinix"));
        assert!((am7.lat - 52.3031).abs() < 1e-6 && (am7.lon - 4.9379).abs() < 1e-6);
        assert!(all.iter().all(|d| osm_page(&d.id).is_some()));
        assert_eq!(osm_page("w12").as_deref(), Some("https://www.openstreetmap.org/way/12"));
        assert!(osm_page("w1/../x").is_none() && osm_page("").is_none() && osm_page("w").is_none());
    }
}
