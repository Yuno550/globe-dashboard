//! The bundled place data from Natural Earth (public domain), read once.

use globe_core::geo::{to_vec, Vec3};

#[derive(Clone, Debug)]
pub struct Place {
    pub name: String,
    /// Country (for states and cities) and state (for cities).
    pub country: String,
    pub admin1: String,
    pub lat: f64,
    pub lon: f64,
    /// Lower is more important for countries and states; population for cities.
    pub rank: f64,
    pub v: Vec3,
}

fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn num(s: Option<&str>) -> Option<f64> {
    s?.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

/// countries.txt: name|lat|lon|labelrank
pub fn countries(t: &str) -> Vec<Place> {
    t.lines()
        .filter_map(|l| {
            let mut p = l.split('|');
            let name = clean(p.next()?);
            let (lat, lon, rank) = (num(p.next())?, num(p.next())?, num(p.next()).unwrap_or(5.0));
            Some(Place { name, country: String::new(), admin1: String::new(), lat, lon, rank, v: to_vec(lat, lon) })
        })
        .collect()
}

/// admin1.txt: name|country|lat|lon|rank
pub fn admin1(t: &str) -> Vec<Place> {
    t.lines()
        .filter_map(|l| {
            let mut p = l.split('|');
            let name = clean(p.next()?);
            let country = clean(p.next()?);
            let (lat, lon, rank) = (num(p.next())?, num(p.next())?, num(p.next()).unwrap_or(8.0));
            Some(Place { name, country, admin1: String::new(), lat, lon, rank, v: to_vec(lat, lon) })
        })
        .collect()
}

/// cities.txt: name|country|admin1|lat|lon|pop, biggest first.
pub fn cities(t: &str) -> Vec<Place> {
    t.lines()
        .filter_map(|l| {
            let mut p = l.split('|');
            let name = clean(p.next()?);
            let country = clean(p.next()?);
            let admin1 = clean(p.next()?);
            let (lat, lon, pop) = (num(p.next())?, num(p.next())?, num(p.next()).unwrap_or(0.0));
            Some(Place { name, country, admin1, lat, lon, rank: pop, v: to_vec(lat, lon) })
        })
        .collect()
}

/// land.txt: "lat,lon;" in tenths of a degree.
pub fn land(t: &str) -> Vec<Vec3> {
    t.split(';')
        .filter_map(|p| {
            let (a, b) = p.trim().split_once(',')?;
            let (lat, lon) = (a.parse::<f64>().ok()? / 10.0, b.parse::<f64>().ok()? / 10.0);
            Some(to_vec(lat, lon))
        })
        .collect()
}

/// borders.txt / states.txt: one line per border, "lon,lat lon,lat ...".
pub fn lines(t: &str) -> Vec<Vec<Vec3>> {
    t.lines()
        .map(|l| {
            l.split_whitespace()
                .filter_map(|p| {
                    let (a, b) = p.split_once(',')?;
                    let (lon, lat) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
                    Some(to_vec(lat, lon))
                })
                .collect::<Vec<_>>()
        })
        .filter(|v| v.len() > 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_file_kind() {
        assert_eq!(countries("Chile|-33.5|-70.6|3\nbad\n")[0].name, "Chile");
        assert_eq!(cities("Washington,  D.C.|US|DC|38.9|-77.0|1\n")[0].name, "Washington, D.C.");
        let a = admin1("Texas|United States of America|31.0|-99.0|2\n");
        assert_eq!((a[0].country.as_str(), a[0].lat), ("United States of America", 31.0));
        let c = cities("Tokyo|Japan|Tokyo|35.687|139.749|35676000\n");
        assert_eq!(c[0].rank, 35_676_000.0);
        assert_eq!(land("825,-343;10,20;").len(), 2);
        let l = lines("8.00,47.98 8.22,48.13\n1,2\n");
        assert_eq!(l.len(), 1);
        let (lat, lon) = globe_core::geo::from_vec(l[0][0]);
        assert!((lat - 47.98).abs() < 1e-9 && (lon - 8.0).abs() < 1e-9);
    }
}
