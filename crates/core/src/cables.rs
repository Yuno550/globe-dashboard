//! Adds openly licensed cable lines from other maps to the OpenStreetMap copy, leaving out
//! what is drawn already. (EMODnet's lines are only compared with each other: see
//! crates/server/src/sources/cables.rs for why.) Two maps never place one cable on exactly the same spots, so a
//! stretch counts as drawn when a line that may be the same cable runs beside it for a while.

use crate::geo::{distance_km, great_circle, to_vec, wrap_lon, Vec3, EARTH_KM};
use crate::infra::{Cable, Carries};
use std::collections::HashMap;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// Two lines this close may be the same cable on two maps.
pub const NEAR_KM: f64 = 2.0;
/// The same beside a line whose own mappers call it a guess.
const NEAR_ROUGH_KM: f64 = 5.0;
/// The widest reach a group may ask for: a line on an ocean chart is a few km wide itself.
pub const NEAR_MOST_KM: f64 = 8.0;
/// Two lines of one map this close are one line sent twice (NOAA's charts hold some). Half of
/// STEP_KM and a little more, since the points compared may lie that far apart along the line.
const SAME_KM: f64 = 0.6;
/// Running beside a drawn line for less than this is only a crossing or a shared landing.
const BESIDE_KM: f64 = 15.0;
/// Joined pieces and left-over stretches shorter than this are left out, as in the
/// OpenStreetMap copy (tools/data/osm_infra.py).
pub const MIN_KM: f64 = 10.0;
/// Lines are compared at points this far apart.
const STEP_KM: f64 = 1.0;
/// Bends smaller than this many degrees (about 300 m) are straightened, as in the copy.
const BEND: f64 = 0.003;

/// One line as a source sent it, or what is left of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub id: String,
    pub carries: Carries,
    pub name: String,
    pub operator: String,
    /// (lat, lon)
    pub path: Vec<(f64, f64)>,
}

/// Lines from one map: how far off that map may place a cable, and what it shows.
#[derive(Clone, Debug, Default)]
pub struct Group {
    pub near_km: f64,
    pub lines: Vec<Line>,
}

impl Line {
    pub fn km(&self) -> f64 {
        km(&self.path)
    }
}

fn km(path: &[(f64, f64)]) -> f64 {
    path.windows(2).map(|w| distance_km(w[0].0, w[0].1, w[1].0, w[1].1)).sum()
}

/// The line with a point at least every STEP_KM, bent along the globe as it is drawn.
fn dense(path: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = path.first().copied().into_iter().collect();
    for w in path.windows(2) {
        let steps = (distance_km(w[0].0, w[0].1, w[1].0, w[1].1) / STEP_KM).ceil().max(1.0) as usize;
        out.extend(great_circle(w[0], w[1], steps).into_iter().skip(1));
    }
    out
}

fn same_kind(a: Carries, b: Carries) -> bool {
    a == b || a == Carries::Unsaid || b == Carries::Unsaid
}

/// The same for a line as a source sent it: straight in degrees, as its map shows it. Along
/// a parallel that is up to tens of km from the shortest way over the globe.
fn dense_as_sent(path: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = path.first().copied().into_iter().collect();
    for w in path.windows(2) {
        let (dla, dlo) = (w[1].0 - w[0].0, wrap_lon(w[1].1 - w[0].1));
        let steps = (distance_km(w[0].0, w[0].1, w[1].0, w[1].1) / STEP_KM).ceil().max(1.0) as usize;
        out.extend((1..steps).map(|i| i as f64 / steps as f64).map(|t| (w[0].0 + dla * t, wrap_lon(w[0].1 + dlo * t))));
        out.push(w[1]);
    }
    out
}

/// The lines drawn so far, as points in boxes of NEAR_MOST_KM.
#[derive(Default)]
pub struct Drawn {
    boxes: HashMap<[i32; 3], Vec<(Vec3, Carries, f64)>>,
}

impl Drawn {
    fn cell(p: Vec3) -> [i32; 3] {
        p.map(|x| (x * EARTH_KM / NEAR_MOST_KM).floor() as i32)
    }

    fn add(&mut self, path: &[(f64, f64)], carries: Carries, reach_km: f64) {
        self.add_points(dense_as_sent(path), carries, reach_km);
    }

    fn add_points(&mut self, points: Vec<(f64, f64)>, carries: Carries, reach_km: f64) {
        for (la, lo) in points {
            let p = to_vec(la, lo);
            self.boxes.entry(Self::cell(p)).or_default().push((p, carries, reach_km));
        }
    }

    /// The cables of the OpenStreetMap copy, as the globe draws them.
    pub fn from_cables(list: &[Cable]) -> Self {
        let mut d = Self::default();
        for c in list {
            let path: Vec<(f64, f64)> = c.path.iter().map(|v| crate::geo::from_vec(*v)).collect();
            d.add_points(dense(&path), c.carries, if c.rough { NEAR_ROUGH_KM } else { NEAR_KM });
        }
        d
    }

    fn beside(&self, at: (f64, f64), carries: Carries, near_km: f64) -> bool {
        let p = to_vec(at.0, at.1);
        let [x, y, z] = Self::cell(p);
        (-1..=1).any(|i| {
            (-1..=1).any(|j| {
                (-1..=1).any(|k| {
                    self.boxes.get(&[x + i, y + j, z + k]).is_some_and(|b| {
                        b.iter().any(|(q, c, reach)| {
                            let d2: f64 = (0..3).map(|a| (p[a] - q[a]).powi(2)).sum();
                            same_kind(*c, carries) && d2.sqrt() * EARTH_KM <= reach.max(near_km)
                        })
                    })
                })
            })
        })
    }

    /// The stretches of a line that nothing drawn runs beside.
    fn new_parts(&self, line: &Line, near_km: f64) -> Vec<Vec<(f64, f64)>> {
        let pts = dense_as_sent(&line.path);
        let mut near: Vec<bool> = pts.iter().map(|p| self.beside(*p, line.carries, near_km)).collect();
        // A short stretch beside another line stays, or every crossing would leave a gap.
        let (mut i, n) = (0, pts.len());
        while i < n {
            let mut j = i;
            while j + 1 < n && near[j + 1] == near[i] {
                j += 1;
            }
            if near[i] && !(i == 0 && j + 1 == n) && km(&pts[i..=j]) < BESIDE_KM {
                near[i..=j].fill(false);
            }
            i = j + 1;
        }
        let whole = near.iter().all(|x| !x);
        let mut out = vec![];
        for (run, at) in near.chunk_by(|a, b| a == b).scan(0, |at, run| {
            let from = *at;
            *at += run.len();
            Some((run, from))
        }) {
            let part = &pts[at..at + run.len()];
            if !run[0] && part.len() > 1 && (whole || km(part) >= MIN_KM) {
                out.push(thin(part));
            }
        }
        out
    }
}

/// Douglas-Peucker in plain degrees, longitude scaled by latitude. Points also stay close enough
/// that the globe, which joins them by the shortest way, does not bow a line off its route.
fn thin(path: &[(f64, f64)]) -> Vec<(f64, f64)> {
    // Counted on past 180 degrees, so a line over the date line has no jump.
    let mut p: Vec<(f64, f64)> = path.to_vec();
    for i in 1..p.len() {
        p[i].1 = p[i - 1].1 + wrap_lon(p[i].1 - p[i - 1].1);
    }
    let mut keep = vec![false; p.len()];
    (keep[0], keep[p.len() - 1]) = (true, true);
    let mut todo = vec![(0, p.len() - 1)];
    while let Some((i, j)) = todo.pop() {
        let s = p[i].0.to_radians().cos();
        let (dx, dy) = ((p[j].1 - p[i].1) * s, p[j].0 - p[i].0);
        let n = dx * dx + dy * dy;
        let (mut far, mut at) = (0.0, i);
        for (k, q) in p.iter().enumerate().take(j).skip(i + 1) {
            let (x, y) = ((q.1 - p[i].1) * s, q.0 - p[i].0);
            let t = if n > 0.0 { ((x * dx + y * dy) / n).clamp(0.0, 1.0) } else { 0.0 };
            let d = (x - t * dx).hypot(y - t * dy);
            if d > far {
                (far, at) = (d, k);
            }
        }
        // How far the shortest way strays from the straight line between the two, in degrees.
        let bow = ((p[j].1 - p[i].1).to_radians().powi(2) / 8.0 * p[i].0.to_radians().sin() * s).abs().to_degrees();
        if far <= BEND && bow > BEND && j > i + 1 {
            (far, at) = (bow, (i + j) / 2);
        }
        if far > BEND {
            keep[at] = true;
            todo.extend([(i, at), (at, j)]);
        }
    }
    p.iter().zip(keep).filter(|(_, k)| *k).map(|(q, _)| (q.0, wrap_lon(q.1))).collect()
}

/// Drops lines that, joined end to end with the others of their group, stay under MIN_KM:
/// river and harbour crossings. Charts cut long cables at their edges, so length alone won't do.
fn long_enough(lines: Vec<Line>) -> Vec<Line> {
    let mut up: Vec<usize> = (0..lines.len()).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut ends: HashMap<(i64, i64), usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        for e in [l.path[0], l.path[l.path.len() - 1]] {
            let other = *ends.entry(((e.0 * 1000.0).round() as i64, (wrap_lon(e.1) * 1000.0).round() as i64)).or_insert(i);
            let (a, b) = (root(&mut up, i), root(&mut up, other));
            up[a] = b;
        }
    }
    let mut size = vec![0.0; lines.len()];
    for (i, l) in lines.iter().enumerate() {
        size[root(&mut up, i)] += km(&l.path);
    }
    let keep: Vec<bool> = (0..lines.len()).map(|i| size[root(&mut up, i)] >= MIN_KM).collect();
    lines.into_iter().zip(keep).filter(|(_, k)| *k).map(|(l, _)| l).collect()
}

/// What each group adds to what is drawn. Lines are compared with everything before their
/// group. Within it only a line sent twice is dropped, so two cables one chart shows side by
/// side both stay.
/// Put the most exact group first.
pub fn additions(drawn: &mut Drawn, groups: Vec<Group>) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    for Group { near_km, lines } in groups {
        let near_km = near_km.clamp(NEAR_KM, NEAR_MOST_KM);
        let from = out.len();
        let mut own = Drawn::default();
        let mut lines = long_enough(lines.into_iter().filter(|l| l.path.len() > 1).collect());
        // Of a line sent twice, the one that says more about itself stays.
        lines.sort_by_key(|l| (l.name.is_empty(), l.carries == Carries::Unsaid));
        for l in lines {
            let mut parts = vec![];
            for path in drawn.new_parts(&l, near_km) {
                let part = Line { path, ..l.clone() };
                parts.extend(own.new_parts(&part, SAME_KM));
            }
            for path in &parts {
                own.add(path, l.carries, SAME_KM);
            }
            for (n, path) in parts.into_iter().enumerate() {
                let id = if n == 0 { l.id.clone() } else { format!("{}-{n}", l.id) };
                out.push(Line { id, path, ..l.clone() });
            }
        }
        for l in &out[from..] {
            drawn.add(&l.path, l.carries, near_km);
        }
    }
    out
}

/// The server's /api/cables answer: what NOAA's and EMODnet's lines add to the copy.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct CableList {
    /// When NOAA's charts were read (ms), 0 when they were not.
    pub at_us: f64,
    /// When EMODnet's layers were read (ms), 0 when they were not.
    pub at_eu: f64,
    /// A source that is switched on has not answered yet: ask again later.
    pub waiting: bool,
    /// Rows in the form infra::cables reads.
    pub rows: Vec<String>,
}

/// Who published a cable that is not from OpenStreetMap, by the start of its id:
/// (their name and license, their page).
pub fn publisher(id: &str) -> Option<(&'static str, &'static str)> {
    const TELECOM: &str = "https://emodnet.ec.europa.eu/geonetwork/emodnet/api/records/39ebe289-410b-4a5d-88a4-51bfcde538de";
    const POWER: &str = "https://emodnet.ec.europa.eu/geonetwork/srv/api/records/41b339f8-b29c-4550-b787-3d68f08fdbcc";
    Some(match id.split_once('-')?.0 {
        "noaa" => (
            "NOAA Office of Coast Survey charts (US public domain), new stretches picked against © OpenStreetMap (ODbL)",
            "https://nauticalcharts.noaa.gov/learn/encdirect/",
        ),
        "shom" => ("EMODnet Human Activities, data from Shom, France (CC BY 4.0)", TELECOM),
        "shomp" => ("EMODnet Human Activities, data from Shom, France (CC BY 4.0)", POWER),
        "sig" => ("EMODnet Human Activities, data from SIGCables, Orange (CC BY 4.0)", TELECOM),
        "bsh" => ("EMODnet Human Activities, data from BSH, Germany (CC BY 4.0)", TELECOM),
        "cica" => ("EMODnet Human Activities, data from CICA, Spain (CC BY 4.0)", TELECOM),
        "malta" => ("EMODnet Human Activities, data from the University of Malta (CC BY 4.0)", TELECOM),
        "oga" => ("EMODnet Human Activities, data from the Oil and Gas Authority, UK (CC BY 4.0)", TELECOM),
        "nve" => ("EMODnet Human Activities, data from NVE, Norway (CC BY 4.0)", POWER),
        _ => return None,
    })
}

/// One row in the form infra::cables reads.
pub fn row(l: &Line) -> String {
    let word = |s: &str| s.replace('|', "/").split_whitespace().collect::<Vec<_>>().join(" ");
    let kind = match l.carries {
        Carries::Telecom => "t",
        Carries::Power => "p",
        Carries::Unsaid => "u",
    };
    let path: Vec<String> = l.path.iter().map(|p| format!("{:.3},{:.3}", p.0, p.1)).collect();
    format!("{kind}|{}|{}|{}|{}", word(&l.id), word(&l.name), word(&l.operator), path.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::cables;

    fn line(id: &str, carries: Carries, path: &[(f64, f64)]) -> Line {
        Line { id: id.into(), carries, name: String::new(), operator: String::new(), path: path.to_vec() }
    }

    fn group(lines: Vec<Line>) -> Group {
        Group { near_km: NEAR_KM, lines }
    }

    fn one(lines: Vec<Line>) -> Vec<Group> {
        vec![group(lines)]
    }

    fn ids(l: &[Line]) -> Vec<&str> {
        l.iter().map(|l| l.id.as_str()).collect()
    }

    #[test]
    fn a_cable_drawn_already_is_not_drawn_twice() {
        // Drawn: 40 N from 30 W to 28 W, and a guessed line at 45 N.
        let drawn = || Drawn::from_cables(&cables("t|1|A||40.0,-30.0 40.0,-28.0\nt~|2|B||45.0,-30.0 45.0,-28.0\n"));
        let add = |l: Line| additions(&mut drawn(), one(vec![l]));
        // One kilometre beside it, the other way round and with other bends.
        assert!(add(line("x", Carries::Telecom, &[(40.01, -28.1), (40.005, -29.0), (40.012, -29.9)])).is_empty());
        assert!(add(line("x", Carries::Unsaid, &[(40.01, -28.1), (40.01, -29.9)])).is_empty(), "it may well be the same");
        assert_eq!(add(line("x", Carries::Power, &[(40.01, -28.1), (40.01, -29.9)])).len(), 1, "a power cable is another one");
        assert_eq!(add(line("x", Carries::Telecom, &[(40.05, -28.1), (40.05, -29.9)])).len(), 1, "5 km off is another one");
        assert!(add(line("x", Carries::Telecom, &[(45.035, -28.1), (45.035, -29.9)])).is_empty(), "4 km off a guess is the same");
    }

    #[test]
    fn only_the_new_stretch_is_added() {
        let mut d = Drawn::from_cables(&cables("t|1|A||40.0,-30.0 40.0,-28.0\n"));
        // Beside the drawn cable for a degree, then a degree further on.
        let got = additions(&mut d, one(vec![line("x", Carries::Telecom, &[(40.005, -29.0), (40.005, -27.0)])]));
        assert_eq!(ids(&got), ["x"]);
        let (a, b) = (got[0].path[0], got[0].path[got[0].path.len() - 1]);
        assert!((-28.0..-27.95).contains(&a.1) && (b.1 + 27.0).abs() < 1e-6, "{a:?} {b:?}");
        // A crossing leaves no gap.
        let got = additions(&mut d, one(vec![line("y", Carries::Telecom, &[(39.0, -29.5), (41.0, -29.5)])]));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].path, [(39.0, -29.5), (41.0, -29.5)]);
        // New on both sides of a long shared stretch: two parts with their own ids.
        let got = additions(
            &mut d,
            one(vec![line("z", Carries::Telecom, &[(40.005, -30.5), (40.005, -30.0), (40.005, -28.0), (40.005, -27.0), (40.005, -26.0)])]),
        );
        assert_eq!(ids(&got), ["z", "z-1"], "the second starts where x ends");
    }

    #[test]
    fn groups_see_the_ones_before_them_but_not_themselves() {
        let two = |a: &str, b: &str| {
            vec![line(a, Carries::Unsaid, &[(30.0, -70.0), (30.0, -69.0)]), line(b, Carries::Unsaid, &[(30.01, -70.0), (30.01, -69.0)])]
        };
        // The harbour chart shows two cables side by side; the ocean chart shows them again.
        let got = additions(&mut Drawn::default(), vec![group(two("near1", "near2")), group(two("far1", "far2"))]);
        assert_eq!(ids(&got), ["near1", "near2"]);
        // The same line twice, once the other way round, and a second one that ends further on.
        let sent = vec![
            line("a", Carries::Unsaid, &[(30.0, -70.0), (30.1, -69.0)]),
            line("a2", Carries::Unsaid, &[(30.1, -69.0), (30.0, -70.0)]),
            line("b", Carries::Telecom, &[(30.0, -70.0), (30.1, -69.0), (31.0, -69.0)]),
        ];
        let got = additions(&mut Drawn::default(), one(sent));
        assert_eq!(ids(&got), ["b"], "a is a part of it");
        assert_eq!(got[0].carries, Carries::Telecom, "the one that says what it carries stays");
        // A longer line adds only its new end.
        let sent = vec![
            line("long", Carries::Unsaid, &[(30.0, -70.0), (30.1, -69.0), (31.0, -69.0)]),
            line("said", Carries::Telecom, &[(30.0, -70.0), (30.1, -69.0)]),
        ];
        let got = additions(&mut Drawn::default(), one(sent));
        assert_eq!(ids(&got), ["said", "long"]);
        assert!((95.0..101.0).contains(&got[1].km()), "{}", got[1].km());
        // An ocean chart may be 7 km off; a harbour chart is not.
        let off = |near_km| {
            vec![group(two("a", "b")), Group { near_km, lines: vec![line("c", Carries::Unsaid, &[(30.07, -70.0), (30.07, -69.0)])] }]
        };
        assert_eq!(additions(&mut Drawn::default(), off(8.0)).len(), 2);
        assert_eq!(additions(&mut Drawn::default(), off(2.0)).len(), 3);
    }

    #[test]
    fn short_crossings_go_and_cut_cables_stay() {
        let cut = vec![
            line("a", Carries::Unsaid, &[(30.0, -70.0), (30.0, -69.93)]),
            line("b", Carries::Unsaid, &[(30.0, -69.93), (30.0, -69.86)]),
            line("river", Carries::Unsaid, &[(35.0, -70.0), (35.0, -69.98)]),
            line("dot", Carries::Unsaid, &[(36.0, -70.0)]),
        ];
        assert_eq!(ids(&additions(&mut Drawn::default(), one(cut))), ["a", "b"]);
    }

    #[test]
    fn every_added_cable_names_its_publisher() {
        assert!(publisher("noaa-h12-1").unwrap().0.contains("NOAA"));
        assert!(publisher("sig-3").unwrap().0.contains("CC BY 4.0"));
        assert!(publisher("78444071").is_none() && publisher("other-1").is_none());
    }

    #[test]
    fn over_the_date_line_and_back_to_text() {
        let mut l = line("n1", Carries::Telecom, &[(10.0, 179.0), (10.0, -179.0)]);
        (l.name, l.operator) = ("One | Two\n".into(), "Op".into());
        let got = additions(&mut Drawn::default(), one(vec![l]));
        let text = row(&got[0]);
        assert!(text.starts_with("t|n1|One / Two|Op|10.000,179.000 "), "{text}");
        let back = cables(&text);
        assert!((200.0..240.0).contains(&back[0].km), "{}", back[0].km);
        assert_eq!((back[0].name.as_str(), back[0].carries), ("One / Two", Carries::Telecom));
    }

    #[test]
    fn a_long_straight_line_stays_on_its_parallel() {
        // Two points 20 degrees apart: the shortest way between them runs about 85 km north of 60 N.
        let got = additions(&mut Drawn::default(), one(vec![line("x", Carries::Telecom, &[(60.0, 170.0), (60.0, -170.0)])]));
        let drawn = &cables(&row(&got[0]))[0];
        let off = drawn.path.iter().map(|v| (crate::geo::from_vec(*v).0 - 60.0).abs() * 111.2).fold(0.0, f64::max);
        assert!(off < 0.5, "{off} km off");
        // The same cable from another map, with a point every degree, is known as the same.
        let many: Vec<(f64, f64)> = (0..=20).map(|i| (60.005, wrap_lon(170.0 + f64::from(i)))).collect();
        let both = vec![
            group(vec![line("many", Carries::Telecom, &many)]),
            group(vec![line("two", Carries::Telecom, &[(60.0, 170.0), (60.0, -170.0)])]),
        ];
        assert_eq!(ids(&additions(&mut Drawn::default(), both)), ["many"]);
        // Near the pole too, where a degree of longitude is short.
        let far = |lat: f64| line("n", Carries::Telecom, &[(lat, 10.0), (lat, 40.0)]);
        assert!(additions(&mut Drawn::default(), vec![group(vec![far(80.0)]), group(vec![far(80.01)])]).len() == 1);
    }

    #[test]
    fn pieces_cut_at_the_date_line_are_joined() {
        // Each about 7 km, one ending at 180 and the other at -180.
        let cut = vec![
            line("a", Carries::Unsaid, &[(50.0, 179.9), (50.0, 180.0)]),
            line("b", Carries::Unsaid, &[(50.0, -180.0), (50.0, -179.9)]),
        ];
        assert_eq!(ids(&additions(&mut Drawn::default(), one(cut))), ["a", "b"]);
    }

    #[test]
    fn the_shipped_copy_adds_nothing_to_itself() {
        let copy = cables(include_str!("../../../web/data/cables.txt"));
        let again =
            copy.iter().map(|c| line(&c.id, c.carries, &c.path.iter().map(|v| crate::geo::from_vec(*v)).collect::<Vec<_>>())).collect();
        assert!(additions(&mut Drawn::from_cables(&copy), one(again)).is_empty());
    }
}
