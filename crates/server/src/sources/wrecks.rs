//! Shipwrecks with a known position: Wikidata (CC0) and EMODnet Human Activities (CC BY 4.0).
//!
//! Only a name, a year and a position are kept. EMODnet's rows also hold free text about how
//! a ship was lost, which can name people: that is not kept. Rows that cite wrecksite.eu, a
//! site with terms of its own, are left out whole.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, s, valid_lat_lon};
use globe_core::geo::distance_km;
use globe_core::hazmap::Wreck;
use globe_core::text::clip;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub const WD_TERMS: &str = "https://www.wikidata.org/wiki/Wikidata:Licensing";
pub const WD_API: &str = "https://query.wikidata.org/sparql";
/// Every shipwreck (Q852190, or a kind of one) with a place, its English name and the day of its
/// "shipwrecking" event (Q906512).
const WD_ASK: &str = "SELECT ?w ?name (SAMPLE(?c) AS ?at) (MIN(?d) AS ?when) WHERE { ?w wdt:P31/wdt:P279* wd:Q852190; wdt:P625 ?c. OPTIONAL { ?w rdfs:label ?name. FILTER(LANG(?name)=\"en\") } OPTIONAL { ?w p:P793 [ps:P793 wd:Q906512; pq:P585 ?d] } } GROUP BY ?w ?name";
pub const EU_MAIN: &str = "https://ows.emodnet-humanactivities.eu/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=emodnet:heritageshipwrecks&outputFormat=application/json&srsName=EPSG:4326";

const WAIT: Duration = Duration::from_secs(100);

/// Percent-encodes a query: everything but letters and digits.
fn encode(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The year of "1912-04-15T00:00:00Z" or "-0100-01-01T00:00:00Z".
fn year(t: &str) -> Option<i32> {
    let (sign, t) = t.strip_prefix('-').map_or((1, t), |t| (-1, t));
    let y: i32 = t.split('-').next()?.parse().ok()?;
    (1..=2100).contains(&y).then_some(sign * y)
}

pub fn parse_wikidata(v: &Value) -> Vec<Wreck> {
    let rows = v.get("results").map(|r| arr(r, "bindings")).unwrap_or(&[]);
    rows.iter()
        .filter_map(|b| {
            let val = |k: &str| b.get(k).map(|x| s(x, "value")).unwrap_or_default();
            let w = val("w");
            let id = w.rsplit('/').next()?;
            if !id.starts_with('Q') || id.len() > 15 || !id[1..].bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            // "Point(lon lat)"; a place on another world starts with its address instead.
            let at = val("at");
            let (lon, lat) = at.strip_prefix("Point(")?.strip_suffix(')')?.split_once(' ')?;
            let (lat, lon) = (lat.parse::<f64>().ok()?, lon.parse::<f64>().ok()?);
            let trim = |x: f64| (x * 10_000.0).round() / 10_000.0;
            valid_lat_lon(lat, lon).then(|| Wreck {
                id: id.into(),
                name: clip(&val("name"), 70),
                lat: trim(lat),
                lon: trim(lon),
                year: year(&val("when")),
                from: 0,
            })
        })
        .collect()
}

pub fn parse_emodnet(v: &Value) -> Vec<Wreck> {
    let mut n = 0;
    arr(v, "features")
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            if p.to_string().to_lowercase().contains("wrecksite") {
                return None;
            }
            let at = x.get("geometry")?.get("coordinates")?;
            let (lon, lat) = (at.get(0)?.as_f64()?, at.get(1)?.as_f64()?);
            let name = s(p, "name");
            let none = matches!(name.to_lowercase().as_str(), "" | "n/a" | "unknown" | "unnamed" | "none");
            let trim = |x: f64| (x * 10_000.0).round() / 10_000.0;
            let from = match s(p, "country").as_str() {
                "France" => 1,
                "Ireland" => 2,
                "United Kingdom" => 3,
                _ => 4,
            };
            valid_lat_lon(lat, lon).then(|| {
                n += 1;
                Wreck {
                    id: format!("e{n}"),
                    name: if none { String::new() } else { clip(&name, 70) },
                    lat: trim(lat),
                    lon: trim(lon),
                    year: s(p, "sink_yr").parse().ok().filter(|y| (1..=2100).contains(y)),
                    from,
                }
            })
        })
        .collect()
}

/// Both lists as one: a wreck of the same name within 5 km is the same wreck.
pub fn merge(mut a: Vec<Wreck>, b: Vec<Wreck>) -> Vec<Wreck> {
    let plain = |n: &str| n.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let mut named: HashMap<String, Vec<(f64, f64)>> = HashMap::new();
    for w in &a {
        named.entry(plain(&w.name)).or_default().push((w.lat, w.lon));
    }
    a.extend(b.into_iter().filter(|w| {
        let k = plain(&w.name);
        k.is_empty() || !named.get(&k).is_some_and(|l| l.iter().any(|p| distance_km(p.0, p.1, w.lat, w.lon) < 5.0))
    }));
    a
}

fn done(wrecks: Vec<Wreck>, who: &str) -> Result<Out, String> {
    if wrecks.is_empty() {
        return Err(format!("{who} sent no shipwrecks"));
    }
    Ok(Out { note: format!("{} shipwrecks", wrecks.len()), wrecks, ..Default::default() })
}

pub async fn fetch_wikidata(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json_slow(&format!("{WD_API}?format=json&query={}", encode(WD_ASK)), WAIT).await?;
    done(parse_wikidata(&raw), "Wikidata")
}

pub async fn fetch_emodnet(fx: &Fetcher) -> Result<Out, String> {
    done(parse_emodnet(&fx.json_slow(EU_MAIN, WAIT).await?), "EMODnet")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rows as Wikidata sent them on 26 Dec 2026.
    fn wikidata() -> Vec<Wreck> {
        parse_wikidata(&serde_json::json!({"results": {"bindings": [
            {"w": {"type": "uri", "value": "http://www.wikidata.org/entity/Q933821"}, "name": {"xml:lang": "en", "type": "literal", "value": "Príncipe de Asturias"},
             "at": {"type": "literal", "value": "Point(-45.227667 -23.945333)"}, "when": {"type": "literal", "value": "1916-03-05T00:00:00Z"}},
            {"w": {"type": "uri", "value": "http://www.wikidata.org/entity/Q941405"}, "name": {"type": "literal", "value": "HMS Neptune"}, "at": {"type": "literal", "value": "Point(13.5 33.25)"}},
            {"w": {"type": "uri", "value": "http://www.wikidata.org/entity/Q5"}, "at": {"type": "literal", "value": "<http://www.wikidata.org/entity/Q405> Point(1 1)"}}
        ]}}))
    }

    #[test]
    fn wikidata_rows() {
        let w = wikidata();
        assert_eq!(w.len(), 2, "not one on the Moon");
        assert_eq!((w[0].id.as_str(), w[0].name.as_str(), w[0].year), ("Q933821", "Príncipe de Asturias", Some(1916)));
        assert_eq!((w[0].lat, w[0].lon, w[1].year), (-23.9453, -45.2277, None));
        assert_eq!((year("-0100-01-01T00:00:00Z"), year("t123"), year("")), (Some(-100), None, None));
        assert_eq!(encode("a ?w"), "a%20%3Fw");
    }

    /// EMODnet's fields, with made-up free text that must not get through.
    #[test]
    fn emodnet_rows_lose_their_free_text() {
        let row = |name: &str, country: &str, lon: f64, site: &str| {
            serde_json::json!({"type": "Feature", "geometry": {"type": "Point", "coordinates": [lon, 48.5]},
                "properties": {"name": name, "country": country, "sink_yr": "1917", "sink_context": "SECRET TEXT", "website1": site}})
        };
        let v = serde_json::json!({"features": [
            row("n/a", "France", -5.0, "n/a"),
            row("Lusitania", "Ireland", -8.5, "https://www.wrecksite.eu/wreck.aspx?1"),
            row("HMS NEPTUNE", "United Kingdom", 13.5, ""),
            row("Dramont A", "Italy", 7.0, "")
        ]});
        let w = parse_emodnet(&v);
        assert_eq!(
            w.iter().map(|w| (w.id.as_str(), w.name.as_str(), w.from)).collect::<Vec<_>>(),
            [("e1", "", 1), ("e2", "HMS NEPTUNE", 3), ("e3", "Dramont A", 4)]
        );
        assert_eq!(w[0].year, Some(1917));
        assert!(!serde_json::to_string(&w).unwrap().contains("SECRET"));
        // The other Neptune is far off, so both stay; one beside it goes.
        assert_eq!(merge(wikidata(), w.clone()).len(), 5);
        let twin = Wreck { name: "Hms Neptune".into(), lat: 33.26, lon: 13.51, id: "e9".into(), ..Default::default() };
        assert_eq!(merge(wikidata(), vec![twin]).len(), 2);
    }
}
