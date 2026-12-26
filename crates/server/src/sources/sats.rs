//! Satellites from CelesTrak (free, no key). Orbit data is fetched every few
//! hours; positions are worked out with SGP4 each time the page asks.

use crate::http::Fetcher;
use crate::sources::{Id, Out};
use crate::state::Store;
use globe_core::geo::{from_vec, gmst_rad, Vec3};
use globe_core::model::{Pass, Sat};
use globe_core::passes::{bright, scan, Spot, FAINT, YES};

/// CelesTrak group, our type name, label, and how many to keep from it.
pub const GROUPS: &[(&str, &str, &str, usize)] = &[
    ("stations", "stations", "Space stations", 40),
    ("visual", "brightest", "Brightest", 180),
    ("weather", "weather", "Weather", 60),
    ("gnss", "navigation", "GPS and navigation", 60),
    ("science", "science", "Science", 50),
    ("resource", "imaging", "Earth imaging", 60),
];
pub const MAX_SATS: usize = 450;

/// Our type name for the n-th group CelesTrak sent.
pub fn group_of(i: usize) -> &'static str {
    GROUPS.get(i).map(|g| g.1).unwrap_or("other")
}

pub fn url(group: &str) -> String {
    format!("https://celestrak.org/NORAD/elements/gp.php?GROUP={group}&FORMAT=json")
}

/// Earth-fixed position (km, x toward lon 90E, y north, z toward lon 0) from a TEME one.
fn teme_to_vec(p: [f64; 3], unix_ms: f64) -> Vec3 {
    let (sg, cg) = gmst_rad(unix_ms).sin_cos();
    // Turn by -GMST around the pole: TEME x,y -> Earth-fixed x,y.
    [-sg * p[0] + cg * p[1], p[2], cg * p[0] + sg * p[1]]
}

/// Earth-fixed lat/lon (degrees) and height (km) from a TEME position in km.
pub fn teme_to_geo(p: [f64; 3], unix_ms: f64) -> (f64, f64, f64) {
    let v = teme_to_vec(p, unix_ms);
    let r = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let (lat, lon) = from_vec(v.map(|x| x / r));
    (lat, lon, r - 6371.0)
}

/// Each stored group starts with "<type>\n" then CelesTrak's JSON; older caches have no type line.
pub fn split_group(text: &str, i: usize) -> (&str, &str) {
    match text.split_once('\n') {
        Some((g, rest)) if !g.trim_start().starts_with('[') => (g.trim(), rest),
        _ => (group_of(i), text),
    }
}

/// One group's orbit records. If one can't be read, the others still count.
fn records(json: &str) -> Vec<sgp4::Elements> {
    serde_json::from_str(json).unwrap_or_else(|_| {
        let list: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
        list.iter().filter_map(|v| serde_json::from_str(&v.to_string()).ok()).collect()
    })
}

/// Adds the last good copy of each group that didn't come this time (orbits hold for days), and
/// puts the groups back in their order. Returns the types that were filled in.
fn fill_missing(got: &mut Vec<String>, last: &[String]) -> Vec<&'static str> {
    let kind = |t: &str| t.split_once('\n').map_or(String::new(), |(k, _)| k.trim().to_string());
    let mut filled = Vec::new();
    for g in GROUPS {
        if got.iter().any(|t| kind(t) == g.1) {
            continue;
        }
        if let Some(t) = last.iter().find(|t| kind(t) == g.1) {
            got.push(t.clone());
            filled.push(g.1);
        }
    }
    got.sort_by_key(|t| GROUPS.iter().position(|g| kind(t) == g.1));
    filled
}

fn elements(json_groups: &[String]) -> Vec<(String, sgp4::Elements)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, text) in json_groups.iter().enumerate() {
        let (group, json) = split_group(text, i);
        let cap = GROUPS.iter().find(|g| g.1 == group).map(|g| g.3).unwrap_or(40);
        let mut n = 0;
        for el in records(json) {
            if n >= cap || out.len() >= MAX_SATS || !seen.insert(el.norad_id) {
                continue;
            }
            n += 1;
            out.push((group.to_string(), el));
        }
    }
    out
}

fn naive(ms: f64) -> chrono::NaiveDateTime {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms as i64).unwrap_or_default().naive_utc()
}

/// The most satellites looked at for passes. The two groups hold about 200 together.
const MAX_LOOKED: usize = 260;

/// No satellite looked at for passes is up for longer than this.
const UP_MS: f64 = 45.0 * 60_000.0;

/// Passes over a place in the next `hours`, highest 10° or more, of the space stations and
/// CelesTrak's brightest, each with whether it can be seen from there.
pub fn passes(json_groups: &[String], place: (f64, f64), now_ms: f64, hours: f64) -> Vec<Pass> {
    let spot = Spot::new(place.0, place.1);
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, text) in json_groups.iter().enumerate() {
        let (group, json) = split_group(text, i);
        if group != "stations" && group != "brightest" {
            continue;
        }
        for el in records(json) {
            if seen.len() >= MAX_LOOKED || !seen.insert(el.norad_id) {
                continue;
            }
            let Ok(consts) = sgp4::Constants::from_elements(&el) else { continue };
            let epoch_ms = el.datetime.and_utc().timestamp_millis() as f64;
            let name = el.object_name.clone().unwrap_or_else(|| format!("NORAD {}", el.norad_id));
            let at = |t: f64| {
                let p = consts.propagate(sgp4::MinutesSinceEpoch((t - epoch_ms) / 60_000.0)).ok()?;
                Some(teme_to_vec(p.position, t))
            };
            // From a while back, so one that is up already has its true rise and highest point.
            for mut p in scan(&spot, now_ms - UP_MS, now_ms + hours * 3_600_000.0, at) {
                if p.set <= now_ms {
                    continue;
                }
                (p.sat, p.name, p.group) = (el.norad_id, name.clone(), group.to_string());
                if !bright(p.sat, group) {
                    p.see = FAINT.into();
                    (p.see_from, p.see_to, p.see_at, p.see_el, p.see_az) = (0.0, 0.0, 0.0, 0.0, 0.0);
                }
                out.push(p);
            }
        }
    }
    keep_next(out, MAX_PASSES)
}

/// The passes over any place on Earth for the page, one question at a time. The place goes no
/// further than this function: it is not logged, kept or sent on.
pub async fn passes_over(store: &Store, lat: f64, lon: f64) -> Result<Vec<Pass>, (u16, String)> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    if !crate::util::valid_lat_lon(lat, lon) {
        return Err((400, "That isn't a place on Earth.".into()));
    }
    let groups = store.with(Id::Sats, |s| s.out.sat_json.clone()).unwrap_or_default();
    if groups.is_empty() {
        return Err((503, "There is no orbit data yet. Try again in a minute.".into()));
    }
    let _one = ONE.lock().await;
    tokio::task::spawn_blocking(move || passes(&groups, (lat, lon), crate::util::now_ms(), 24.0))
        .await
        .map_err(|_| (500, "Working out the passes failed.".into()))
}

/// How many passes the list keeps before it leaves out later ones that can't be seen.
const MAX_PASSES: usize = 240;

/// The soonest passes, soonest first: every satellite's next pass, so the ISS's is
/// never cut by a crowd of brighter satellites, then every later one that can be seen
/// (the page counts them), then the rest up to `cap` in all.
/// Bounded: `cap`, or one per satellite (`MAX_LOOKED`) and those seen, a few a day each.
fn keep_next(mut all: Vec<Pass>, cap: usize) -> Vec<Pass> {
    all.sort_by(|a, b| a.rise.total_cmp(&b.rise));
    let mut seen = std::collections::HashSet::new();
    let (mut next, mut later): (Vec<Pass>, Vec<Pass>) = (Vec::new(), Vec::new());
    for p in all {
        if seen.insert(p.sat) {
            next.push(p);
        } else {
            later.push(p);
        }
    }
    // A stable sort, so each kind stays soonest first.
    later.sort_by_key(|p| p.see != YES);
    let seen = later.iter().filter(|p| p.see == YES).count();
    later.truncate(cap.saturating_sub(next.len()).max(seen));
    next.extend(later);
    next.sort_by(|a, b| a.rise.total_cmp(&b.rise));
    next
}

/// Positions from 10 minutes ago to 100 minutes ahead, every 2 minutes.
pub fn tracks(json_groups: &[String], now_ms: f64, fetched_at: f64) -> Vec<Sat> {
    let mut out = Vec::new();
    let now = naive(now_ms);
    {
        for (group, el) in elements(json_groups) {
            let Ok(consts) = sgp4::Constants::from_elements(&el) else { continue };
            let base_min = (now - el.datetime).num_milliseconds() as f64 / 60_000.0;
            let mut track = Vec::new();
            let mut alt = 0.0;
            for step in -5..=50 {
                let dt = step as f64 * 2.0;
                let Ok(pred) = consts.propagate(sgp4::MinutesSinceEpoch(base_min + dt)) else { continue };
                let t = now_ms + dt * 60_000.0;
                let (lat, lon, h) = teme_to_geo(pred.position, t);
                if step == 0 {
                    alt = h;
                }
                track.push([t, (lat * 100.0).round() / 100.0, (lon * 100.0).round() / 100.0]);
            }
            if track.len() < 10 {
                continue;
            }
            out.push(Sat {
                id: el.norad_id,
                group: group.clone(),
                name: el.object_name.clone().unwrap_or_else(|| format!("NORAD {}", el.norad_id)),
                alt_km: alt.round(),
                source: "CelesTrak".into(),
                fetched_at,
                track,
            });
        }
    }
    out
}

/// What CelesTrak said instead of orbit data, as one short plain line, so the
/// status shows its own reason rather than a guess.
pub fn said(body: &str) -> String {
    let line = globe_core::text::strip_tags(body).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        out.push('…');
    }
    if out.is_empty() {
        "an empty answer".into()
    } else {
        format!("\"{out}\"")
    }
}

pub async fn fetch(fx: &Fetcher, store: &Store) -> Result<Out, String> {
    let mut sat_json = Vec::new();
    let mut failed: Vec<(&str, &str)> = Vec::new();
    let mut why = String::new();
    for (g, kind, label, _) in GROUPS {
        match fx.text(&url(g), "application/json").await {
            Ok(t) if t.trim_start().starts_with('[') => sat_json.push(format!("{kind}\n{t}")),
            Ok(t) => {
                failed.push((*kind, *label));
                why = format!("CelesTrak answered {} for {label}", said(&t));
            }
            Err(e) => {
                // CelesTrak's usage policy: stop at the first error, don't keep asking.
                why = e;
                failed.extend(GROUPS.iter().skip_while(|x| x.0 != *g).map(|x| (x.1, x.2)));
                break;
            }
        }
    }
    if sat_json.is_empty() {
        return Err(format!("CelesTrak didn't send orbit data ({why})"));
    }
    // The last good copy of what's missing stays; replacing it with nothing would take those
    // satellites off the globe until the next fetch, six hours on.
    let last = store.with(Id::Sats, |s| s.out.sat_json.clone()).unwrap_or_default();
    let filled = if failed.is_empty() { vec![] } else { fill_missing(&mut sat_json, &last) };
    let names =
        |old: bool| failed.iter().filter(|(k, _)| filled.contains(k) == old).map(|(_, label)| *label).collect::<Vec<_>>().join(", ");
    let mut note = String::new();
    for (what, list) in [("Missing", names(false)), ("Older orbit data kept for", names(true))] {
        if !list.is_empty() {
            note.push_str(&format!("{what}: {list} ({why}). "));
        }
    }
    let note = note.trim_end().to_string();
    Ok(Out { sat_json, note, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_celestrak_said_instead_of_data() {
        let long = "word ".repeat(40);
        let got = said(&long);
        assert_eq!(got.chars().count(), 2 + 120 + 1, "quoted, cut at 120 characters with an ellipsis");
        assert!(got.ends_with("…\""));
        assert_eq!(said("  \n "), "an empty answer");
        assert_eq!(said("<p>Two\n  lines</p>"), "\"Two lines\"");
    }

    #[test]
    fn teme_on_the_equator() {
        // With GMST 0 at this instant? Not exactly; check the height and that the
        // pole stays the pole whatever the Earth's turn.
        let (lat, _lon, h) = teme_to_geo([0.0, 0.0, 6771.0], 0.0);
        assert!((lat - 90.0).abs() < 1e-9);
        assert!((h - 400.0).abs() < 1e-9);
    }

    #[test]
    fn iss_track_from_sample() {
        // A real-format CelesTrak record (values from an old public ISS element set).
        let json = r#"[{"OBJECT_NAME":"ISS (ZARYA)","OBJECT_ID":"1998-067A","EPOCH":"2026-12-14T12:00:00.000000","MEAN_MOTION":15.5,"ECCENTRICITY":0.0005,"INCLINATION":51.64,"RA_OF_ASC_NODE":200.0,"ARG_OF_PERICENTER":60.0,"MEAN_ANOMALY":300.0,"EPHEMERIS_TYPE":0,"CLASSIFICATION_TYPE":"U","NORAD_CAT_ID":25544,"ELEMENT_SET_NO":999,"REV_AT_EPOCH":50000,"BSTAR":0.0002,"MEAN_MOTION_DOT":0.0001,"MEAN_MOTION_DDOT":0}]"#;
        let now = crate::util::parse_time("2026-12-15T00:00:00Z").unwrap();
        let sats = tracks(&[json.to_string()], now, now);
        assert_eq!(sats.len(), 1, "SGP4 should accept the sample");
        let s = &sats[0];
        assert_eq!(s.id, 25544);
        assert!(s.alt_km > 300.0 && s.alt_km < 500.0, "alt {}", s.alt_km);
        assert!(s.track.iter().all(|p| p[1].abs() <= 52.0), "ISS stays under 52°");
        assert_eq!(s.group, "stations");
        // Typed copies (what fetch stores) read the same, with their type.
        let typed = format!("brightest\n{json}");
        assert_eq!(tracks(std::slice::from_ref(&typed), now, now)[0].group, "brightest");
        let p = passes(&[typed], (40.7, -74.0), now, 24.0);
        assert!(!p.is_empty(), "the ISS passes over New York at least once a day");
        assert!(p.iter().all(|x| x.max_el >= 10.0 && x.set >= x.rise && x.peak >= x.rise));
        assert!(p.iter().all(|x| ["yes", "day", "shadow"].contains(&x.see.as_str())), "every pass has its answer");
        // Asked for halfway through a pass, it still says when that one rose.
        let first = p[0].clone();
        let again = passes(&[format!("stations\n{json}")], (40.7, -74.0), (first.rise + first.set) / 2.0, 24.0);
        assert!((again[0].rise - first.rise).abs() <= 30_000.0 && again[0].max_el >= first.max_el - 1.0, "{:?} {first:?}", again[0]);
        // Over any place: never near the pole, which the ISS's sky doesn't reach.
        let stations = [format!("stations\n{json}")];
        assert!(!passes(&stations, (-33.9, 151.2), now, 24.0).is_empty());
        assert!(passes(&stations, (89.0, 0.0), now, 24.0).is_empty());
        // Any other of the stations group is too small to see, and says so.
        let small = [stations[0].replace("25544", "60000")];
        let p = passes(&small, (40.7, -74.0), now, 24.0);
        assert!(!p.is_empty() && p.iter().all(|x| x.see == "faint" && x.see_at == 0.0));
    }

    #[test]
    fn a_group_that_didnt_come_keeps_its_last_copy() {
        let last = vec!["stations\n[1]".to_string(), "weather\n[2]".into(), "science\n[3]".into()];
        let mut got = vec!["brightest\n[5]".to_string(), "stations\n[4]".into()];
        assert_eq!(fill_missing(&mut got, &last), ["weather", "science"]);
        assert_eq!(got, ["stations\n[4]", "brightest\n[5]", "weather\n[2]", "science\n[3]"], "new first, in the usual order");
    }

    #[test]
    fn one_unreadable_record_doesnt_empty_its_group() {
        let good = r#"{"OBJECT_NAME":"ISS (ZARYA)","OBJECT_ID":"1998-067A","EPOCH":"2026-12-14T12:00:00.000000","MEAN_MOTION":15.5,"ECCENTRICITY":0.0005,"INCLINATION":51.64,"RA_OF_ASC_NODE":200.0,"ARG_OF_PERICENTER":60.0,"MEAN_ANOMALY":300.0,"EPHEMERIS_TYPE":0,"CLASSIFICATION_TYPE":"U","NORAD_CAT_ID":25544,"ELEMENT_SET_NO":999,"REV_AT_EPOCH":50000,"BSTAR":0.0002,"MEAN_MOTION_DOT":0.0001,"MEAN_MOTION_DDOT":0}"#;
        let bad = good.replace("\"MEAN_MOTION\":15.5", "\"MEAN_MOTION\":null").replace("25544", "11111");
        let list = records(&format!("[{bad},{good}]"));
        assert_eq!(list.iter().map(|e| e.norad_id).collect::<Vec<_>>(), [25544]);
        assert!(records("not json").is_empty());
    }

    #[test]
    fn keeps_each_satellites_next_pass() {
        // Selection only: 50 early passes of one satellite must not push out the ISS's
        // first pass, which comes last; the list stays within the cap otherwise.
        let pass = |sat: u64, rise: f64| Pass { sat, rise, ..Default::default() };
        let mut all: Vec<Pass> = (0..50).map(|i| pass(44_444, i as f64)).collect();
        all.push(pass(25544, 1000.0));
        all.push(pass(25544, 2000.0));
        let kept = keep_next(all, 40);
        assert_eq!(kept.len(), 40);
        assert!(kept.iter().any(|p| p.sat == 25544 && p.rise == 1000.0), "the ISS's next pass is kept");
        assert!(!kept.iter().any(|p| p.rise == 2000.0), "its later pass is not");
        assert!(kept.windows(2).all(|w| w[0].rise <= w[1].rise), "soonest first");
        // More satellites than the cap: one pass each, nothing more.
        let many: Vec<Pass> = (0..60).flat_map(|s| [pass(s, s as f64), pass(s, 100.0 + s as f64)]).collect();
        let kept = keep_next(many, 40);
        assert_eq!(kept.len(), 60);
        assert!(kept.iter().all(|p| p.rise < 100.0));
    }

    #[test]
    fn a_pass_that_can_be_seen_is_kept_before_later_ones_that_cannot() {
        let pass = |rise: f64, see: &str| Pass { sat: 1, rise, see: see.into(), ..Default::default() };
        let all = vec![pass(0.0, "day"), pass(1.0, "day"), pass(2.0, "shadow"), pass(3.0, "yes"), pass(4.0, "day")];
        let kept: Vec<f64> = keep_next(all, 3).iter().map(|p| p.rise).collect();
        assert_eq!(kept, [0.0, 1.0, 3.0]);
        // The page says how many can be seen, so none of those is left out, cap or not.
        let all = (0..9).map(|i| pass(f64::from(i), if i % 2 == 0 { "yes" } else { "day" })).collect();
        let kept: Vec<f64> = keep_next(all, 3).iter().map(|p| p.rise).collect();
        assert_eq!(kept, [0.0, 2.0, 4.0, 6.0, 8.0]);
    }

    #[tokio::test]
    async fn passes_over_a_place_need_a_place_and_orbit_data() {
        let store = Store::default();
        assert_eq!(passes_over(&store, 91.0, 0.0).await.unwrap_err().0, 400);
        assert_eq!(passes_over(&store, f64::NAN, 0.0).await.unwrap_err().0, 400);
        assert_eq!(passes_over(&store, 10.0, 0.0).await.unwrap_err().0, 503);
    }
}
