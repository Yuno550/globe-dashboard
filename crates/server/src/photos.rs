//! Street-level photos from Panoramax, an open network of servers run by the
//! French mapping agency (IGN), OpenStreetMap France and others. No key.
//!
//! Nothing is asked until the person presses STREET PHOTOS for a place. Then one
//! small search goes to the shared catalogue (a second, wider one if the first
//! finds little), as its rules for programs ask: "meant for interactive, targeted
//! queries", a small limit, a User-Agent with a contact address, and waiting when
//! told to (https://explore.panoramax.fr/llms.txt).
//!
//! What is shown: only pictures whose own `license` field names one of the two
//! licenses Panoramax publishes under, with an author to credit, and only from the
//! two servers in HOSTS. Blurring faces and number plates is a setting of each server;
//! the terms of these two say it is done by default before publishing (quoted in
//! CREDITS.md), and the others are left out. This app does not look at what is in a
//! picture at all. An account named with an email address is credited without its domain.

use crate::http::Fetcher;
use crate::util;
use globe_core::geo::distance_km;
use globe_core::photos::{open_license, StreetPhoto};
use serde_json::Value;
use std::sync::Mutex;

const SEARCH: &str = "https://api.panoramax.xyz/api/search";
/// The project's own address, which the catalogue's rules ask programs to give.
const UA: &str = "northern-lights/0.3 (+https://github.com/Yuno550/globe-dashboard)";
/// Half the side of the searched square, in metres: near first, then wider.
const REACH_M: [f64; 2] = [60.0, 250.0];
const LIMIT: usize = 50;
const ENOUGH: usize = 4;
const MAX: usize = 12;
/// Pictures from one drive or walk are often a few metres apart; show a few of each.
const PER_DRIVE: usize = 3;
/// A reported picture is taken offline at the source, so answers are not kept long.
const KEEP_MS: f64 = 10.0 * 60_000.0;
const KEEP_PLACES: usize = 24;

/// The servers whose pictures are shown: name in the catalogue, name to credit,
/// and the only addresses their pictures may come from.
const HOSTS: &[(&str, &str, &[&str])] = &[
    ("osm-fr", "OpenStreetMap France", &["panoramax.openstreetmap.fr"]),
    ("ign", "IGN", &["panoramax.ign.fr", "panoramax-storage-public-fast.s3.gra.perf.cloud.ovh.net"]),
];

/// A photo with what only the server needs: where its small picture is, and which drive it is from.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub photo: StreetPhoto,
    pub thumb: String,
    drive: String,
}

#[derive(Default)]
struct Kept {
    /// Place asked for, when, and what was found.
    answers: Vec<(String, f64, Vec<Found>)>,
    /// The catalogue asked us to wait until then.
    hold_until: f64,
}

#[derive(Default)]
pub struct Photos {
    kept: Mutex<Kept>,
    /// One search at a time.
    gate: tokio::sync::Mutex<()>,
}

/// A picture's id is a UUID; anything else is refused.
pub fn good_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}

/// Host of an https link, exactly as written (no "www." taken off).
fn exact_host(url: &str) -> &str {
    url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("")
}

fn link<'a>(item: &'a Value, rel: &str) -> Option<&'a Value> {
    util::arr(item, "links").iter().find(|l| l["rel"] == rel)
}

/// A name with the domain of any email address (or name@server handle) in it hidden:
/// some accounts are named with one, and an address is never shown.
fn hide_email(name: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || "._%+-".contains(c);
    let mut out = String::new();
    let mut rest = name;
    while let Some(i) = rest.find(['@', '\u{ff20}']) {
        let (before, sign) = rest.split_at(i);
        let after = sign.trim_start_matches(['@', '\u{ff20}']);
        out.push_str(before);
        out.push('@');
        rest = after;
        if before.ends_with(word) && after.starts_with(word) {
            out.push('…');
            rest = after.trim_start_matches(word);
        }
    }
    out + rest
}

/// One catalogue entry, or None when it may not be shown.
fn one(item: &Value, lat: f64, lon: f64) -> Option<Found> {
    let p = &item["properties"];
    let id = item["id"].as_str().filter(|i| good_id(i))?;
    let (license, license_url) = open_license(p["license"].as_str()?)?;
    if p["geovisio:status"] != "ready" || p["geovisio:visibility"].as_str().is_some_and(|v| v != "anyone") {
        return None;
    }
    // Copied in from another website: the license here may not be the photographer's.
    if util::arr(p, "semantics").iter().any(|s| s["key"] == "source:url") {
        return None;
    }
    let name = link(item, "via")?["instance_name"].as_str()?;
    let (_, host, places) = HOSTS.iter().find(|h| h.0 == name)?;
    let thumb = item["assets"]["thumb"]["href"].as_str().filter(|u| places.contains(&exact_host(u)))?;
    // Some servers name the account and the photographer: both are credited.
    let mut names: Vec<String> = Vec::new();
    let producers = util::arr(item, "providers").iter().filter(|x| util::arr(x, "roles").iter().any(|r| r == "producer"));
    for n in producers.filter_map(|x| x["name"].as_str()).chain(p["geovisio:producer"].as_str()).map(|n| hide_email(n.trim())) {
        if !n.is_empty() && !names.contains(&n) {
            names.push(n);
        }
    }
    if names.is_empty() {
        return None;
    }
    let at = &item["geometry"]["coordinates"];
    let (plon, plat) = (at[0].as_f64()?, at[1].as_f64()?);
    if !util::valid_lat_lon(plat, plon) {
        return None;
    }
    Some(Found {
        photo: StreetPhoto {
            id: id.to_string(),
            lat: plat,
            lon: plon,
            t: p["datetime"].as_str().and_then(util::parse_time).unwrap_or(0.0),
            author: names.join(", ").chars().take(120).collect(),
            license: license.into(),
            license_url: license_url.into(),
            host: (*host).into(),
            page: format!("https://api.panoramax.xyz/#focus=pic&pic={id}"),
            m: (distance_km(lat, lon, plat, plon) * 1000.0).round(),
        },
        thumb: thumb.to_string(),
        drive: item["collection"].as_str().unwrap_or(id).to_string(),
    })
}

/// The photos to show from a search answer, nearest first.
pub fn parse(v: &Value, lat: f64, lon: f64) -> Result<Vec<Found>, String> {
    let list = v["features"].as_array().ok_or("Panoramax sent no picture list")?;
    let mut all: Vec<Found> = list.iter().filter_map(|i| one(i, lat, lon)).collect();
    all.sort_by(|a, b| a.photo.m.total_cmp(&b.photo.m).then(b.photo.t.total_cmp(&a.photo.t)));
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        if out.len() < MAX && out.iter().filter(|o| o.drive == f.drive).count() < PER_DRIVE {
            out.push(f);
        }
    }
    Ok(out)
}

/// The search address for a square around a place.
fn search_url(lat: f64, lon: f64, reach_m: f64) -> String {
    let dlat = reach_m / 111_320.0;
    let dlon = dlat / lat.to_radians().cos().max(0.01);
    let (w, e) = ((lon - dlon).max(-180.0), (lon + dlon).min(180.0));
    format!("{SEARCH}?bbox={w:.5},{:.5},{e:.5},{:.5}&limit={LIMIT}", (lat - dlat).max(-90.0), (lat + dlat).min(90.0))
}

fn key(lat: f64, lon: f64) -> String {
    format!("{lat:.4},{lon:.4}")
}

impl Photos {
    fn kept(&self, k: &str, now: f64) -> Option<Vec<StreetPhoto>> {
        let s = self.kept.lock().ok()?;
        s.answers.iter().find(|a| a.0 == k && now - a.1 < KEEP_MS).map(|a| a.2.iter().map(|f| f.photo.clone()).collect())
    }

    /// Photos around a place, from the last ten minutes' answers or a new search.
    pub async fn near(&self, fx: &Fetcher, lat: f64, lon: f64) -> Result<Vec<StreetPhoto>, String> {
        let k = key(lat, lon);
        let _one = self.gate.lock().await;
        let now = util::now_ms();
        if let Some(p) = self.kept(&k, now) {
            return Ok(p);
        }
        if self.kept.lock().is_ok_and(|s| now < s.hold_until) {
            return Err("Panoramax asked this app to wait a little; try again in a few minutes".into());
        }
        let mut found = Vec::new();
        for reach in REACH_M {
            let v = match fx.json_or_wait(&search_url(lat, lon, reach), UA).await {
                Ok(v) => v,
                Err((why, wait_s)) => {
                    if let (Some(w), Ok(mut s)) = (wait_s, self.kept.lock()) {
                        s.hold_until = util::now_ms() + w as f64 * 1000.0;
                    }
                    return Err(why);
                }
            };
            found = parse(&v, lat, lon)?;
            if found.len() >= ENOUGH {
                break;
            }
        }
        let out = found.iter().map(|f| f.photo.clone()).collect();
        if let Ok(mut s) = self.kept.lock() {
            s.answers.retain(|a| now - a.1 < KEEP_MS && a.0 != k);
            if s.answers.len() >= KEEP_PLACES {
                s.answers.remove(0);
            }
            s.answers.push((k, now, found));
        }
        Ok(out)
    }

    /// The small picture's address, only for a photo a recent search found.
    pub fn thumb(&self, id: &str) -> Option<String> {
        let s = self.kept.lock().ok()?;
        s.answers.iter().flat_map(|a| &a.2).find(|f| f.photo.id == id).map(|f| f.thumb.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the catalogue sent on December 24, 2026 for Paris, Lyon, Brussels and Madrid: one
    /// entry per server, printed by tools/ci/probe-panoramax.sh. Left out here: links to
    /// neighbouring pictures, larger sizes, tile lists and generated descriptions.
    fn sample() -> Value {
        serde_json::from_str(include_str!("samples/panoramax.json")).unwrap()
    }

    /// The sample's entry from one place, changed by `f`, and whether it is still shown.
    fn shown(id: &str, f: impl Fn(&mut Value)) -> bool {
        let mut v = sample();
        let list = v["features"].as_array_mut().unwrap();
        list.retain(|x| x["id"] == id);
        assert_eq!(list.len(), 1);
        f(&mut list[0]);
        !parse(&v, 48.857, 2.352).unwrap().is_empty()
    }

    const PARIS: &str = "69fe75b5-f795-49c0-b5c7-37e58df10e3f";

    #[test]
    fn reads_real_entries_with_their_credit() {
        let l = parse(&sample(), 45.7640, 4.8357).unwrap();
        assert!(l.iter().all(|f| f.photo.host == "OpenStreetMap France" || f.photo.host == "IGN"), "MapComplete's server is not used");
        assert_eq!(
            l.iter().map(|f| f.photo.author.as_str()).collect::<Vec<_>>(),
            ["ecartip", "nuxper_np", "Benoît C MdP", "tykayn"],
            "nearest first"
        );
        let ign = &l[0];
        assert_eq!((ign.photo.license.as_str(), ign.photo.host.as_str()), ("Licence Ouverte 2.0", "IGN"));
        assert_eq!(ign.photo.license_url, "https://alliance.numerique.gouv.fr/licence-ouverte-open-licence/");
        assert_eq!(exact_host(&ign.thumb), "panoramax-storage-public-fast.s3.gra.perf.cloud.ovh.net");
        assert_eq!(ign.photo.t, 1_772_531_822_000.0, "2026-03-03T09:57:02Z");
        assert!((4.0..=8.0).contains(&ign.photo.m), "{} m", ign.photo.m);
        assert_eq!((l[1].photo.license.as_str(), l[1].photo.host.as_str()), ("CC BY-SA 4.0", "OpenStreetMap France"));
        assert_eq!(l[1].photo.page, "https://api.panoramax.xyz/#focus=pic&pic=8cde6dc1-c6f7-4e6c-b0ce-00cd6d710c07");
    }

    #[test]
    fn leaves_out_what_may_not_be_shown() {
        assert!(shown(PARIS, |_| ()));
        assert!(!shown(PARIS, |x| x["properties"]["license"] = "CC-BY-NC-SA-4.0".into()), "a non-commercial license");
        assert!(!shown(PARIS, |x| x["properties"]["license"] = Value::Null), "no license");
        assert!(!shown(PARIS, |x| x["properties"]["geovisio:visibility"] = "owner-only".into()));
        assert!(!shown(PARIS, |x| x["properties"]["geovisio:status"] = "hidden".into()));
        assert!(!shown(PARIS, |x| x["id"] = "../../etc/passwd".into()));
        assert!(!shown(PARIS, |x| x["assets"]["thumb"]["href"] = "https://example.com/a.jpg".into()), "another host");
        assert!(!shown(PARIS, |x| x["assets"]["thumb"]["href"] = "http://panoramax.openstreetmap.fr/a.jpg".into()), "not https");
        assert!(!shown(PARIS, |x| x["assets"]["thumb"]["href"] = "https://panoramax.openstreetmap.fr@example.com/a.jpg".into()));
        let nobody = |x: &mut Value| {
            x["providers"] = Value::Array(vec![]);
            x["properties"]["geovisio:producer"] = Value::Null;
        };
        assert!(!shown(PARIS, nobody), "no one to credit");
        // As sent with a picture copied from a book-sharing site, placed in Paris though taken in Florida.
        let copied = serde_json::json!([{"key": "source:url", "value": "https://www.bookcorners.org/media/libraries/photos/2026/08/lfl-1-240c567aa5fb.jpg"}]);
        assert!(!shown(PARIS, |x| x["properties"]["semantics"] = copied.clone()));
        assert!(parse(&serde_json::json!({"message": "no"}), 0.0, 0.0).is_err());
    }

    #[test]
    fn credits_the_account_and_the_photographer() {
        let mut v = sample();
        // MapComplete's entry has both; here as if one of the shown servers had sent it.
        let x = v["features"].as_array_mut().unwrap().iter_mut().find(|x| x["id"] == "608dca83-929b-49d6-be52-537ee91a2aaa").unwrap();
        x["links"][1]["instance_name"] = "osm-fr".into();
        x["assets"]["thumb"]["href"] = "https://panoramax.openstreetmap.fr/a.jpg".into();
        let l = parse(&v, 40.4160, -3.7043).unwrap();
        assert_eq!(l[0].photo.author, "mapcomplete, Juan Romero B");
    }

    #[test]
    fn never_shows_an_email_address() {
        let mut v = sample();
        let list = v["features"].as_array_mut().unwrap();
        list.retain(|x| x["id"] == PARIS);
        // As one IGN account is named (made-up address here), in both places a name comes from.
        list[0]["providers"][0]["name"] = "someone@example.org".into();
        list[0]["properties"]["geovisio:producer"] = "someone@example.org".into();
        let l = parse(&v, 48.857, 2.352).unwrap();
        assert_eq!(l[0].photo.author, "someone@…", "credited once, without the domain");
        assert!(!serde_json::to_string(&l[0].photo).unwrap().contains("example"));
        assert_eq!(hide_email("Ann <ann.b+x@mail.example.org>, Bob"), "Ann <ann.b+x@…>, Bob");
        assert_eq!(hide_email("a@b.fr c@d.fr"), "a@… c@…");
        assert_eq!(hide_email("@ann@example.social"), "@ann@…");
        for same in ["Benoît C MdP", "@ann", "Ann @ IGN", "ann@", ""] {
            assert_eq!(hide_email(same), same);
        }
    }

    #[test]
    fn a_few_from_each_drive() {
        let mut v = sample();
        let one = v["features"].as_array().unwrap().iter().find(|x| x["id"] == PARIS).unwrap().clone();
        let many = (0..40).map(|i| {
            let mut x = one.clone();
            x["id"] = format!("69fe75b5-f795-49c0-b5c7-{i:012}").into();
            x["collection"] = format!("drive {}", i / 10).into();
            x
        });
        v["features"] = Value::Array(many.collect());
        assert_eq!(parse(&v, 48.857, 2.352).unwrap().len(), 12, "three from each of four drives");
        v["features"].as_array_mut().unwrap().truncate(10);
        assert_eq!(parse(&v, 48.857, 2.352).unwrap().len(), 3);
    }

    #[test]
    fn small_searches_around_the_place() {
        assert_eq!(search_url(48.8530, 2.3499, 60.0), format!("{SEARCH}?bbox=2.34908,48.85246,2.35072,48.85354&limit=50"));
        assert!(search_url(-16.5, 180.0, 250.0).contains(",180.00000,"), "stays on the map at the date line");
    }

    #[test]
    fn pictures_only_for_photos_that_were_found() {
        let p = Photos::default();
        let now = util::now_ms();
        let found = parse(&sample(), 45.7640, 4.8357).unwrap();
        p.kept.lock().unwrap().answers.push((key(45.7640, 4.8357), now, found));
        assert!(p.thumb(PARIS).unwrap().starts_with("https://panoramax.openstreetmap.fr/derivates/"));
        assert_eq!(p.thumb("12450672-e6cc-4301-b0c5-000000000000"), None);
        assert_eq!(p.kept(&key(45.7640, 4.8357), now).unwrap().len(), 4);
        assert_eq!(p.kept(&key(45.7640, 4.8357), now + KEEP_MS), None, "asked again after ten minutes");
        assert!(good_id(PARIS) && !good_id("69fe75b5") && !good_id("69fe75b5xf795-49c0-b5c7-37e58df10e3f"));
    }
}
