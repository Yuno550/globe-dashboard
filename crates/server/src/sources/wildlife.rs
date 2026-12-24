//! Recent wildlife sightings from iNaturalist's public API, no key.
//!
//! Only records whose own license is CC0, CC BY or CC BY-SA. Most of iNaturalist is
//! CC BY-NC (its default); those and the no-derivatives ones are never asked for.
//!
//! These records are made by people, so what is kept is about the animal, not them:
//! one sighting per person, today's left out, places rounded to about 1 km, no time of
//! day, no place text (it can be a street address) and no photos (they carry their own
//! license). A name is kept only where the license asks for credit. Anything whose place
//! iNaturalist hides, by the person's choice or because the species is at risk, is left out.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{arr, f, now_ms, s, valid_lat_lon};
use globe_core::model::Sighting;
use globe_core::text::clip;
use serde_json::Value;
use std::collections::HashSet;

pub const API: &str = "https://api.inaturalist.org/v2/observations";
pub const TERMS: &str = "https://www.inaturalist.org/pages/terms";

/// Requests per refresh and the wait between them. iNaturalist asks for "about 1 per
/// second, and around 10k API requests a day"; this is at most 120 a day.
const PAGES: u32 = 5;
const GAP: std::time::Duration = std::time::Duration::from_secs(2);
const DAYS: i64 = 7;
const DAY_MS: f64 = 86_400_000.0;
/// A place known only to within this many metres says too little for a pin.
const MAX_ERROR_M: f64 = 10_000.0;
/// Homo sapiens: people are not wildlife.
const HUMAN: f64 = 43_584.0;

/// Only what is used here is asked for.
const FIELDS: &str = "(id:!t,observed_on:!t,license_code:!t,geojson:!t,obscured:!t,geoprivacy:!t,taxon_geoprivacy:!t,public_positional_accuracy:!t,quality_grade:!t,captive:!t,taxon:(id:!t,name:!t,preferred_common_name:!t,iconic_taxon_name:!t),user:(login:!t,name:!t))";

fn day(ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// First and last day shown. A record's day is the local one where it was made, so the last day is the
/// latest that has ended everywhere (12 hours behind UTC too): a pin isn't somebody's whereabouts now.
fn days(now: f64) -> (String, String) {
    (day(now - DAYS as f64 * DAY_MS), day(now - 1.5 * DAY_MS))
}

pub fn url(now: f64, page: u32) -> String {
    let (from, to) = days(now);
    format!(
        "{API}?license=cc0,cc-by,cc-by-sa&quality_grade=research&captive=false&geo=true\
         &iconic_taxa=Aves,Amphibia,Reptilia,Mammalia,Actinopterygii,Mollusca,Arachnida,Insecta,Animalia\
         &without_taxon_id=43584&d1={from}&d2={to}&order_by=created_at&order=desc&per_page=200&page={page}&fields={FIELDS}"
    )
}

/// The license's name and address, or None for one that isn't open.
fn license(code: &str) -> Option<(&'static str, &'static str)> {
    Some(match code {
        "cc0" => ("CC0 1.0", "https://creativecommons.org/publicdomain/zero/1.0/"),
        "cc-by" => ("CC BY 4.0", "https://creativecommons.org/licenses/by/4.0/"),
        "cc-by-sa" => ("CC BY-SA 4.0", "https://creativecommons.org/licenses/by-sa/4.0/"),
        _ => return None,
    })
}

fn group(iconic: &str) -> &'static str {
    match iconic {
        "Aves" => "Bird",
        "Mammalia" => "Mammal",
        "Reptilia" => "Reptile",
        "Amphibia" => "Amphibian",
        "Actinopterygii" => "Fish",
        "Insecta" => "Insect",
        "Arachnida" => "Arachnid",
        "Mollusca" => "Mollusc",
        _ => "Animal",
    }
}

/// True only when nobody, neither the person nor iNaturalist, hides the place.
fn place_is_open(o: &Value) -> bool {
    let open = |k: &str| matches!(o.get(k), None | Some(Value::Null)) || s(o, k) == "open";
    o.get("obscured").and_then(Value::as_bool) == Some(false) && open("geoprivacy") && open("taxon_geoprivacy")
}

/// Every rule is checked again here, whatever the server was asked for.
/// `seen` holds the people already shown, only while one refresh runs.
pub fn parse(v: &Value, now: f64, seen: &mut HashSet<String>) -> Vec<Sighting> {
    let (from, to) = days(now);
    let mut out = Vec::new();
    for o in arr(v, "results") {
        let Some((license, license_url)) = license(&s(o, "license_code")) else { continue };
        let on = s(o, "observed_on");
        if !place_is_open(o)
            || s(o, "quality_grade") != "research"
            || o.get("captive").and_then(Value::as_bool) != Some(false)
            || on < from
            || on > to
            || f(o, "public_positional_accuracy").is_some_and(|m| m > MAX_ERROR_M)
        {
            continue;
        }
        let null = Value::Null;
        let (taxon, user) = (o.get("taxon").unwrap_or(&null), o.get("user").unwrap_or(&null));
        let (species, login) = (clip(&s(taxon, "name"), 80), s(user, "login"));
        let Some(id) = f(o, "id").filter(|n| *n >= 1.0) else { continue };
        if species.is_empty() || login.is_empty() || f(taxon, "id") == Some(HUMAN) {
            continue;
        }
        let at = o.get("geojson").and_then(|g| g.get("coordinates"));
        let (Some(lon), Some(lat)) = (at.and_then(|c| c.get(0)?.as_f64()), at.and_then(|c| c.get(1)?.as_f64())) else { continue };
        if !valid_lat_lon(lat, lon) || !seen.insert(login.clone()) {
            continue;
        }
        let real = s(user, "name");
        out.push(Sighting {
            id: format!("{id:.0}"),
            name: clip(&s(taxon, "preferred_common_name"), 80),
            species,
            group: group(&s(taxon, "iconic_taxon_name")).into(),
            lat: (lat * 100.0).round() / 100.0,
            lon: (lon * 100.0).round() / 100.0,
            day: on,
            // CC0 asks for no credit, so no name is passed on.
            credit: if license.starts_with("CC0") { String::new() } else { clip(if real.is_empty() { &login } else { &real }, 60) },
            license: license.into(),
            license_url: license_url.into(),
        });
    }
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let (now, mut seen, mut out) = (now_ms(), HashSet::new(), Out::default());
    let mut short = "";
    for page in 1..=PAGES {
        if page > 1 {
            tokio::time::sleep(GAP).await;
        }
        match fx.json_from(&[&url(now, page)], crate::http::has_list("results")).await {
            Ok((v, _)) => {
                out.sightings.extend(parse(&v, now, &mut seen));
                if arr(&v, "results").len() < 200 {
                    break;
                }
            }
            // Keep what came, and ask nothing more until the next refresh.
            Err(_) if !out.sightings.is_empty() => {
                short = "; iNaturalist stopped answering partway";
                break;
            }
            Err(e) => return Err(e),
        }
    }
    out.note = format!("{} sightings, one per person, from the last {DAYS} days before today{short}", out.sightings.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Noon UTC, 25 December 2026.
    const NOW: f64 = 1_798_200_000_000.0;

    /// Records as api.inaturalist.org sent them on 24 December 2026. The people's names are
    /// replaced, and the first place is cut to three decimals.
    fn sample() -> Value {
        json!({"total_results": 22934, "page": 1, "per_page": 200, "results": [
            {"uuid": "33d02345-5954-4dcb-85c5-908eb5c7d8e2", "id": 421612431, "observed_on": "2026-12-24", "license_code": "cc-by",
             "geojson": {"coordinates": [0.178, 50.821], "type": "Point"}, "obscured": false, "geoprivacy": null,
             "taxon_geoprivacy": "open", "public_positional_accuracy": 3, "quality_grade": "research", "captive": false,
             "taxon": {"id": 46017, "name": "Sciurus carolinensis", "preferred_common_name": "Eastern Gray Squirrel", "iconic_taxon_name": "Mammalia", "rank": "species"},
             "user": {"id": 1, "login": "person_one", "name": "Person One"}},
            {"uuid": "d8e432e0-e74d-4179-8df9-ddc5752ce149", "id": 421612415, "observed_on": "2026-12-24", "license_code": "cc0",
             "geojson": {"coordinates": [88.0704392743, 53.6893295252], "type": "Point"}, "obscured": false, "geoprivacy": null,
             "taxon_geoprivacy": "open", "public_positional_accuracy": 2, "quality_grade": "research", "captive": false,
             "taxon": {"id": 9771, "name": "Pinicola enucleator", "preferred_common_name": "Pine Grosbeak", "iconic_taxon_name": "Aves", "rank": "species"},
             "user": {"id": 2, "login": "person_two", "name": "Person Two"}},
            {"uuid": "8756bd84-82ca-4035-b254-2d805c8afcdc", "id": 421612414, "observed_on": "2026-12-24", "license_code": "cc0",
             "geojson": {"coordinates": [88.0704862129, 53.6893014134], "type": "Point"}, "obscured": false, "geoprivacy": null,
             "taxon_geoprivacy": "open", "public_positional_accuracy": 4, "quality_grade": "research", "captive": false,
             "taxon": {"id": 9771, "name": "Pinicola enucleator", "preferred_common_name": "Pine Grosbeak", "iconic_taxon_name": "Aves", "rank": "species"},
             "user": {"id": 2, "login": "person_two", "name": "Person Two"}},
            {"uuid": "f44f9dc1-3df4-444c-847a-c7b0b12f7111", "id": 421611720, "observed_on": "2026-12-24", "license_code": "cc-by",
             "geojson": {"coordinates": [80.1260869107, 12.7564952893], "type": "Point"}, "obscured": true, "geoprivacy": "obscured",
             "taxon_geoprivacy": "open", "public_positional_accuracy": 31069, "quality_grade": "research", "captive": false,
             "taxon": {"id": 107974, "name": "Orthetrum sabina", "preferred_common_name": "Slender Skimmer", "iconic_taxon_name": "Insecta", "rank": "species"},
             "user": {"id": 3, "login": "person_three", "name": "Person Three"}}
        ]})
    }

    fn read(v: &Value) -> Vec<Sighting> {
        parse(v, NOW, &mut HashSet::new())
    }

    /// The first record with one field changed.
    fn with(path: &str, val: Value) -> Vec<Sighting> {
        let mut o = sample()["results"][0].clone();
        *o.pointer_mut(path).expect("the field is in the sample") = val;
        read(&json!({"results": [o]}))
    }

    #[test]
    fn reads_a_real_page() {
        let l = read(&sample());
        // The second grosbeak is by the same person; the skimmer's place is hidden.
        assert_eq!(l.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["421612431", "421612415"]);
        assert_eq!(
            (l[0].name.as_str(), l[0].species.as_str(), l[0].group.as_str()),
            ("Eastern Gray Squirrel", "Sciurus carolinensis", "Mammal")
        );
        assert_eq!((l[0].credit.as_str(), l[0].license.as_str(), l[0].day.as_str()), ("Person One", "CC BY 4.0", "2026-12-24"));
        assert_eq!((l[1].lat, l[1].lon), (53.69, 88.07), "rounded to about 1 km");
        assert_eq!((l[1].credit.as_str(), l[1].license.as_str()), ("", "CC0 1.0"), "no name where none is asked for");
    }

    #[test]
    fn a_person_shows_once_across_pages() {
        let mut seen = HashSet::new();
        assert_eq!(parse(&sample(), NOW, &mut seen).len(), 2);
        assert!(parse(&sample(), NOW, &mut seen).is_empty());
    }

    #[test]
    fn only_open_licenses() {
        for code in ["cc-by-nc", "cc-by-nc-sa", "cc-by-nc-nd", "cc-by-nd", "", "gfdl"] {
            assert!(with("/license_code", json!(code)).is_empty(), "{code} is not open");
        }
        assert!(with("/license_code", Value::Null).is_empty(), "all rights reserved");
        assert_eq!(with("/license_code", json!("cc-by-sa"))[0].license, "CC BY-SA 4.0");
    }

    #[test]
    fn hidden_places_are_left_out() {
        assert_eq!(with("/geoprivacy", json!("open")).len(), 1);
        assert_eq!(with("/taxon_geoprivacy", Value::Null).len(), 1);
        for hide in ["obscured", "private"] {
            assert!(with("/geoprivacy", json!(hide)).is_empty());
            assert!(with("/taxon_geoprivacy", json!(hide)).is_empty());
        }
        assert!(with("/obscured", json!(true)).is_empty());
        assert!(with("/obscured", Value::Null).is_empty(), "not said to be open");
        assert!(with("/public_positional_accuracy", json!(31069)).is_empty());
        assert!(with("/geojson", Value::Null).is_empty());
    }

    #[test]
    fn todays_old_captive_unsure_and_human_records_are_left_out() {
        assert!(with("/observed_on", json!("2026-12-25")).is_empty(), "today");
        assert!(with("/observed_on", json!("2026-12-17")).is_empty(), "too old");
        assert_eq!(with("/observed_on", json!("2026-12-18")).len(), 1);
        assert!(with("/observed_on", Value::Null).is_empty());
        assert!(with("/captive", json!(true)).is_empty());
        assert!(with("/quality_grade", json!("needs_id")).is_empty());
        assert!(with("/taxon/id", json!(43584)).is_empty());
    }

    #[test]
    fn the_last_day_has_ended_everywhere() {
        // 11:59 UTC on 25 December is still the 24th at UTC-12; from noon it no longer is.
        assert_eq!(days(NOW - 60_000.0).1, "2026-12-23");
        assert_eq!(days(NOW).1, "2026-12-24");
        // 03:00 UTC is the evening of the 24th in the Americas.
        assert!(parse(&sample(), NOW - 9.0 * 3_600_000.0, &mut HashSet::new()).is_empty());
    }

    #[test]
    fn asks_for_open_licenses_and_no_more_than_it_uses() {
        let u = url(NOW, 2);
        assert!(u.contains("license=cc0,cc-by,cc-by-sa&") && u.contains("&d1=2026-12-18&d2=2026-12-24&") && u.contains("&page=2&"), "{u}");
        assert!(!u.contains(' ') && !u.contains("place_guess") && !u.contains("photo"));
        assert!(PAGES * 24 <= 1000 && GAP.as_secs() >= 1);
    }
}
