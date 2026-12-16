//! Which place names to draw at this zoom, without overlaps.
//! Countries always come first, then states, then cities biggest first.

use crate::data::Place;
use crate::view::View;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Country,
    State,
    City,
}

#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub kind: Kind,
    /// 0..1, lower near the edge of the globe.
    pub alpha: f64,
}

pub fn font_px(kind: Kind) -> f64 {
    match kind {
        Kind::Country => 11.0,
        Kind::State => 10.0,
        Kind::City => 11.0,
    }
}

/// Rough width of mono uppercase text with letter spacing.
pub fn text_w(text: &str, kind: Kind) -> f64 {
    let n = text.chars().count() as f64;
    let px = font_px(kind);
    let spacing = if kind == Kind::Country { 0.18 } else { 0.06 };
    n * px * (0.62 + spacing)
}

struct Placer {
    cell: f64,
    grid: HashMap<(i32, i32), Vec<[f64; 4]>>,
}

impl Placer {
    fn new() -> Self {
        Placer { cell: 80.0, grid: HashMap::new() }
    }

    fn cells(&self, r: [f64; 4]) -> impl Iterator<Item = (i32, i32)> {
        let c = self.cell;
        let (x0, y0, x1, y1) = ((r[0] / c).floor() as i32, (r[1] / c).floor() as i32, (r[2] / c).floor() as i32, (r[3] / c).floor() as i32);
        (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
    }

    fn place(&mut self, r: [f64; 4]) -> bool {
        let hit = self
            .cells(r)
            .any(|k| self.grid.get(&k).is_some_and(|v| v.iter().any(|o| r[0] < o[2] && r[2] > o[0] && r[1] < o[3] && r[3] > o[1])));
        if hit {
            return false;
        }
        let keys: Vec<_> = self.cells(r).collect();
        for k in keys {
            self.grid.entry(k).or_default().push(r);
        }
        true
    }
}

pub fn max_country_rank(zoom: f64) -> f64 {
    if zoom < 1.3 {
        3.0
    } else if zoom < 2.0 {
        4.0
    } else if zoom < 3.0 {
        6.0
    } else {
        10.0
    }
}

pub fn max_state_rank(zoom: f64) -> f64 {
    if zoom < 2.6 {
        -1.0
    } else {
        (2.0 + (zoom - 2.6) * 1.5).min(9.0)
    }
}

pub fn min_city_pop(zoom: f64) -> f64 {
    if zoom < 1.6 {
        f64::INFINITY
    } else if zoom < 2.5 {
        5_000_000.0
    } else if zoom < 4.0 {
        1_500_000.0
    } else if zoom < 7.0 {
        500_000.0
    } else {
        0.0
    }
}

/// `reserved` are boxes already taken (pins, the selected card).
pub fn plan(view: &View, countries: &[Place], states: &[Place], cities: &[Place], reserved: &[[f64; 4]], max: usize) -> Vec<Label> {
    let mut placer = Placer::new();
    for r in reserved {
        placer.place(*r);
    }
    let mut out = Vec::new();
    let mut try_add = |p: &Place, kind: Kind, out: &mut Vec<Label>| {
        if out.len() >= max {
            return;
        }
        let (x, y, z) = view.project(p.v);
        if z < 0.15 || x < 0.0 || y < 0.0 || x > view.w || y > view.h {
            return;
        }
        let text = if kind == Kind::Country { p.name.to_uppercase() } else { p.name.clone() };
        let w = text_w(&text, kind);
        let h = font_px(kind) + 4.0;
        // Cities sit to the right of their dot; the rest are centred.
        let r = if kind == Kind::City {
            [x - 4.0, y - h / 2.0, x + 8.0 + w, y + h / 2.0]
        } else {
            [x - w / 2.0 - 3.0, y - h / 2.0, x + w / 2.0 + 3.0, y + h / 2.0]
        };
        if placer.place(r) {
            out.push(Label { text, x, y, kind, alpha: ((z - 0.15) / 0.35).clamp(0.0, 1.0) });
        }
    };
    let cr = max_country_rank(view.zoom);
    if view.zoom < 12.0 {
        let mut cs: Vec<&Place> = countries.iter().filter(|c| c.rank <= cr).collect();
        cs.sort_by(|a, b| a.rank.partial_cmp(&b.rank).unwrap_or(std::cmp::Ordering::Equal));
        for c in cs {
            try_add(c, Kind::Country, &mut out);
        }
    }
    let pop = min_city_pop(view.zoom);
    // Big cities before states, so a capital beats a province name.
    for c in cities.iter().filter(|c| c.rank >= pop && c.rank >= 3_000_000.0) {
        try_add(c, Kind::City, &mut out);
    }
    let sr = max_state_rank(view.zoom);
    if sr >= 0.0 {
        for s in states.iter().filter(|s| s.rank <= sr) {
            try_add(s, Kind::State, &mut out);
        }
    }
    for c in cities.iter().filter(|c| c.rank >= pop && c.rank < 3_000_000.0) {
        try_add(c, Kind::City, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data;

    #[test]
    fn zoom_unlocks_states_and_cities_without_overlap() {
        let co = data::countries("United States of America|39.5|-98.5|2\nCanada|58.0|-100.0|2\n");
        let st = data::admin1("New York|United States of America|42.9|-75.5|2\nNew Jersey|United States of America|40.1|-74.6|3\n");
        let ci = data::cities("New York|United States of America|New York|40.72|-74.0|19040000\nNewark|United States of America|New Jersey|40.73|-74.17|1700000\n");
        let mut v = View::new(40.0, -80.0, 1.0);
        v.resize(1200.0, 800.0);
        let far = plan(&v, &co, &st, &ci, &[], 200);
        assert!(far.iter().all(|l| l.kind == Kind::Country));
        assert!(far.iter().any(|l| l.text == "UNITED STATES OF AMERICA"));
        v.set(41.0, -75.0, 6.0);
        let near = plan(&v, &co, &st, &ci, &[], 200);
        assert!(near.iter().any(|l| l.kind == Kind::State));
        assert!(near.iter().any(|l| l.text == "New York" && l.kind == Kind::City));
        // No two labels share space.
        for (i, a) in near.iter().enumerate() {
            for b in &near[i + 1..] {
                assert!((a.x - b.x).abs() > 1.0 || (a.y - b.y).abs() > 1.0);
            }
        }
    }
}
