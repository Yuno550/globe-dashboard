//! What lies inside a country, a US state or an area somebody drew.
//!
//! Borders come from web/data/regions.txt, made from Natural Earth (public domain) by
//! tools/data/regions.py. They are as Natural Earth draws them: who holds the land in
//! practice, along the coast (not out at sea), good to a kilometre or two.

use crate::geo::{dot, to_vec, Vec3};

/// Further than this from its own middle (radians), an area isn't clearly one side of the globe.
const PATCH_MAX: f64 = 1.4;

/// Whether a point lies inside an odd number of rings; the last corner joins the first.
fn odd(ring: impl Iterator<Item = (f64, f64)> + Clone, x: f64, y: f64) -> bool {
    let next = ring.clone().skip(1).chain(ring.clone().take(1));
    ring.zip(next).filter(|((ax, ay), (bx, by))| (*ay > y) != (*by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax).count() % 2 == 1
}

struct Ring {
    /// Longitude and latitude in hundredths of a degree.
    pts: Vec<(i32, i32)>,
    /// West, south, east, north.
    ext: [i32; 4],
}

/// A country or a US state.
pub struct Region {
    pub name: String,
    pub state: bool,
    names: Vec<String>,
    rings: Vec<Ring>,
}

impl Region {
    fn parse(line: &str) -> Option<Region> {
        let mut p = line.split('|');
        let (name, group, other, rings) = (p.next()?.trim(), p.next()?, p.next()?, p.next()?);
        let rings: Vec<Ring> = rings
            .split(';')
            .map(|r| {
                let n: Vec<i32> = r.split(' ').map(|x| x.parse().ok()).collect::<Option<_>>()?;
                let (mut x, mut y) = (0i32, 0i32);
                let mut ext = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                let mut pts = Vec::with_capacity(n.len() / 2);
                for s in n.chunks_exact(2) {
                    (x, y) = (x.checked_add(s[0])?, y.checked_add(s[1])?);
                    ext = [ext[0].min(x), ext[1].min(y), ext[2].max(x), ext[3].max(y)];
                    pts.push((x, y));
                }
                (pts.len() > 2 && n.len() % 2 == 0).then_some(Ring { pts, ext })
            })
            .collect::<Option<_>>()?;
        let mut names = vec![fold(name)];
        names.extend(other.split(';').filter(|n| !n.is_empty()).map(fold));
        (!name.is_empty() && !rings.is_empty()).then(|| Region { name: name.into(), state: group == "US", names, rings })
    }

    /// Whether a place is inside the borders.
    pub fn holds(&self, lat: f64, lon: f64) -> bool {
        // Outlines are cut at the date line, which is 180 and -180 both: here it is the west side's edge.
        let lon = if lon >= 180.0 { lon - 360.0 } else { lon };
        let (x, y) = (lon * 100.0, lat * 100.0);
        // Only rings that reach this latitude and lie at least partly to the east can be crossed.
        let near = |r: &&Ring| (r.ext[1] as f64) <= y && y <= r.ext[3] as f64 && x <= r.ext[2] as f64;
        self.rings.iter().filter(near).filter(|r| odd(r.pts.iter().map(|p| (p.0 as f64, p.1 as f64)), x, y)).count() % 2 == 1
    }

    /// The middle of its largest piece, and how far that reaches from there in radians.
    pub fn middle(&self) -> (f64, f64, f64) {
        let size = |r: &Ring| {
            let [w, s, e, n] = r.ext.map(|v| v as f64 / 100.0);
            let mid = (s + n) / 2.0;
            ((e - w) * mid.to_radians().cos(), n - s, mid, (w + e) / 2.0)
        };
        let all = self.rings.iter().map(size);
        let (w, h, lat, lon) = all.max_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1))).unwrap_or((1.0, 1.0, 0.0, 0.0));
        (lat, lon, (w.hypot(h) / 2.0).to_radians())
    }

    /// "Texas (US state)", "France".
    pub fn title(&self) -> String {
        if self.state {
            format!("{} (US state)", self.name)
        } else {
            self.name.clone()
        }
    }
}

fn fold(s: &str) -> String {
    let s = s.to_lowercase().replace(['-', '’'], " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_end_matches('.');
    s.strip_prefix("the ").unwrap_or(s).to_string()
}

pub struct Regions(Vec<Region>);

impl Regions {
    /// Reads regions.txt: name|group|other names|ring;ring;... (see tools/data/regions.py).
    pub fn parse(t: &str) -> Regions {
        Regions(t.lines().filter_map(Region::parse).collect())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A country or a US state by its name. A name that is both (Georgia) is the country, unless
    /// the words say otherwise: "Georgia, US", "state of Georgia".
    pub fn find(&self, q: &str) -> Option<&Region> {
        let q = fold(q);
        let state =
            q.strip_prefix("state of ").or_else(|| [", us", ", usa", ", united states", " state"].iter().find_map(|t| q.strip_suffix(t)));
        let by = |q: &str, state: Option<bool>| {
            let q = q.trim();
            self.0.iter().find(|r| state.is_none_or(|s| s == r.state) && r.names.iter().any(|n| n == q))
        };
        by(&q, None).or_else(|| by(state?, Some(true)))
    }
}

/// An area drawn on the globe, laid flat from the Earth's middle: there the shortest way
/// between two corners is a straight line, so what is inside comes out exact.
pub struct Patch {
    mid: Vec3,
    east: Vec3,
    north: Vec3,
    ring: Vec<(f64, f64)>,
}

impl Patch {
    /// None when there are too few corners or they reach too far round the globe.
    pub fn new(pts: &[(f64, f64)]) -> Option<Patch> {
        let v: Vec<Vec3> = pts.iter().map(|p| to_vec(p.0, p.1)).collect();
        let sum = v.iter().fold([0.0; 3], |m, p| [m[0] + p[0], m[1] + p[1], m[2] + p[2]]);
        let len = dot(sum, sum).sqrt();
        if v.len() < 3 || len < 1e-9 {
            return None;
        }
        let mid = sum.map(|c| c / len);
        if v.iter().any(|p| dot(*p, mid) < PATCH_MAX.cos()) {
            return None;
        }
        // Any two directions square to the middle and to each other will do.
        let flat = (mid[0] * mid[0] + mid[2] * mid[2]).sqrt();
        let east = if flat > 1e-9 { [mid[2] / flat, 0.0, -mid[0] / flat] } else { [1.0, 0.0, 0.0] };
        let north = [mid[1] * east[2] - mid[2] * east[1], mid[2] * east[0] - mid[0] * east[2], mid[0] * east[1] - mid[1] * east[0]];
        let mut p = Patch { mid, east, north, ring: vec![] };
        p.ring = v.iter().filter_map(|v| p.flat(*v)).collect();
        Some(p)
    }

    fn flat(&self, v: Vec3) -> Option<(f64, f64)> {
        let d = dot(v, self.mid);
        (d > 1e-6).then(|| (dot(v, self.east) / d, dot(v, self.north) / d))
    }

    pub fn holds(&self, lat: f64, lon: f64) -> bool {
        self.flat(to_vec(lat, lon)).is_some_and(|(x, y)| odd(self.ring.iter().copied(), x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real() -> Regions {
        Regions::parse(include_str!("../../../web/data/regions.txt"))
    }

    #[test]
    fn every_line_of_the_file_is_read() {
        let r = real();
        assert_eq!(r.len(), include_str!("../../../web/data/regions.txt").lines().count());
        assert_eq!(r.0.iter().filter(|x| x.state).count(), 51, "50 states and the District of Columbia");
        for x in &r.0 {
            let (lat, lon, reach) = x.middle();
            assert!((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) && reach > 0.0, "{}", x.name);
        }
        assert!(Regions::parse("x\nA|||1 2 3\nB|||1 2 3 4 5 6 7\nC|||a b\n|||0 0 1 0 0 1\n").is_empty());
    }

    #[test]
    fn places_are_in_the_right_country_and_state() {
        let r = real();
        for (lat, lon, country, state) in [
            (39.74, -104.99, "United States of America", Some("Colorado")),
            (21.31, -157.86, "United States of America", Some("Hawaii")),
            (38.9, -77.03, "United States of America", Some("District of Columbia")),
            (48.86, 2.35, "France", None),
            // Lesotho is a hole in South Africa; Russia goes on past the date line.
            (-29.6, 28.2, "Lesotho", None),
            (-26.2, 28.05, "South Africa", None),
            (66.5, -175.0, "Russia", None),
            // The two sides of the 49th parallel, which is no great circle.
            (49.2, -110.0, "Canada", None),
            (48.8, -110.0, "United States of America", Some("Montana")),
        ] {
            let got: Vec<&str> = r.0.iter().filter(|x| x.holds(lat, lon)).map(|x| x.name.as_str()).collect();
            let want: Vec<&str> = [Some(country), state].into_iter().flatten().collect();
            assert_eq!(got, want, "{lat} {lon}");
        }
        assert!(!r.0.iter().any(|x| x.holds(30.0, -40.0)), "the open Atlantic");
        // The date line is one line, whichever way it is written, and the south pole is on land.
        for (lat, lon, want) in [(66.5, 180.0, "Russia"), (66.5, -180.0, "Russia"), (66.5, 179.99, "Russia"), (-16.8, 180.0, "Fiji")] {
            assert!(r.find(want).unwrap().holds(lat, lon), "{want} {lat} {lon}");
        }
        for lon in [-180.0, 0.0, 77.0, 180.0] {
            assert!(r.find("antarctica").unwrap().holds(-90.0, lon) && !r.0.iter().any(|x| x.holds(90.0, lon)), "{lon}");
        }
    }

    #[test]
    fn names_people_use_are_found() {
        let r = real();
        let name = |q: &str| r.find(q).map(Region::title);
        for (q, want) in [
            ("france", "France"),
            ("the uk", "United Kingdom"),
            ("us", "United States of America"),
            ("The Netherlands", "Netherlands"),
            ("texas", "Texas (US state)"),
            ("new york", "New York (US state)"),
            ("georgia", "Georgia"),
            ("georgia, us", "Georgia (US state)"),
            ("the state of washington", "Washington (US state)"),
            ("washington state", "Washington (US state)"),
        ] {
            assert_eq!(name(q).as_deref(), Some(want), "{q}");
        }
        assert_eq!((name("oslo"), name(""), name("nyc")), (None, None, None));
    }

    #[test]
    fn a_drawn_area_holds_what_is_inside_it() {
        let box_ = Patch::new(&[(37.0, -109.05), (37.0, -102.05), (41.0, -102.05), (41.0, -109.05)]).unwrap();
        assert!(box_.holds(39.74, -104.99) && !box_.holds(36.9, -105.0) && !box_.holds(-39.74, 75.01), "nor the far side of the Earth");
        // Its long edges are the shortest way, which bends north of the parallel.
        assert!(box_.holds(41.05, -105.5) && !box_.holds(41.05, -102.1));
        // Over the date line, over the pole, and with a dent.
        let line = Patch::new(&[(-5.0, 175.0), (-5.0, -175.0), (5.0, -175.0), (5.0, 175.0)]).unwrap();
        assert!(line.holds(0.0, 180.0) && line.holds(0.0, -178.0) && !line.holds(0.0, 170.0));
        let pole = Patch::new(&[(80.0, 0.0), (80.0, 90.0), (80.0, 180.0), (80.0, -90.0)]).unwrap();
        assert!(pole.holds(90.0, 0.0) && pole.holds(85.0, 45.0) && !pole.holds(70.0, 45.0));
        let dent = Patch::new(&[(0.0, 0.0), (0.0, 4.0), (4.0, 4.0), (1.0, 2.0), (4.0, 0.0)]).unwrap();
        assert!(dent.holds(0.5, 2.0) && !dent.holds(3.0, 2.0) && dent.holds(3.0, 3.8));
        assert!(Patch::new(&[(0.0, 0.0), (1.0, 1.0)]).is_none());
        assert!(Patch::new(&[(0.0, 0.0), (0.0, 120.0), (0.0, -120.0)]).is_none(), "right round the globe");
    }
}
