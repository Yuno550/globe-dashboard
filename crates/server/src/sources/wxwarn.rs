//! Official weather warnings from European national weather services, each
//! under an open license (in place of MeteoAlarm, whose terms don't allow
//! this use). All are on by default (EUROPE_ALERTS=true) and need no key:
//!
//! - Norway: MET Norway MetAlerts 2.0 GeoJSON (NLOD 2.0 and CC BY 4.0).
//! - Sweden: SMHI impact-based warnings JSON (CC BY 4.0).
//! - Finland: FMI CAP Atom feed (CC BY 4.0).
//! - Germany: DWD CAP files from the open data server (GeoNutzV: commercial
//!   and non-commercial use, source named).
//! - Austria: GeoSphere Austria warnings GeoJSON (CC BY 4.0), in Austria
//!   Lambert, turned into degrees here.
//! - Spain: AEMET CAP warnings (reuse allowed with AEMET named as the source).
//!
//! Every pin is kind "wxalert", like Canada's ECCC alerts, so they share the
//! Weather alerts layer and the alert list. Level: yellow 1, orange 2, red 3.

use crate::http::Fetcher;
use crate::sources::cap::{self, Scale, Sender};
use crate::sources::Out;
use crate::util::{arr, f, https_only, now_ms, parse_time, s, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, hash_id, strip_tags};
use serde_json::Value;

const MAX_PINS: usize = 300;
/// Largest archive or JSON answer read (DWD's zip is about 140 KB, AEMET's a few hundred).
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Most text unpacked from one archive.
const MAX_UNPACKED: usize = 40 * 1024 * 1024;

// ---------- Norway ----------

pub const NO_URL: &str = "https://api.met.no/weatherapi/metalerts/2.0/current.json?lang=en";
pub const NO_LICENSE: &str = "https://api.met.no/doc/License";
pub const NO_CREDIT: &str = "Data from MET Norway (NLOD 2.0 / CC BY 4.0).";
const NO_PAGE: &str = "https://api.met.no/weatherapi/metalerts/2.0/";

fn first_upper(t: &str) -> String {
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn colour_word(level: u8) -> &'static str {
    match level {
        3 => "red",
        2 => "orange",
        1 => "yellow",
        _ => "",
    }
}

fn why(kind: &str, level: u8) -> String {
    let k = first_upper(if kind.is_empty() { "warning" } else { kind });
    match colour_word(level) {
        "" => k,
        c => format!("{k}, {c} level"),
    }
}

fn warning_title(name: &str) -> String {
    let n = first_upper(name.trim());
    if n.is_empty() {
        "Weather warning".into()
    } else if n.to_ascii_lowercase().contains("warning") {
        n
    } else {
        format!("{n} warning")
    }
}

fn join(parts: &[&str]) -> String {
    parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn parse_norway(raw: &Value, now: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(raw, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            if !s(p, "status").is_empty() && !s(p, "status").eq_ignore_ascii_case("actual") {
                return None;
            }
            if s(p, "type").eq_ignore_ascii_case("cancel") {
                return None;
            }
            let interval = ft.get("when").map(|w| arr(w, "interval")).unwrap_or(&[]);
            let end = interval.get(1).and_then(Value::as_str).and_then(parse_time);
            if end.is_some_and(|e| e < now) {
                return None;
            }
            let (lat, lon) = crate::sources::eccc::centre(ft.get("geometry")?)?;
            let level = cap::colour_level(&s(p, "awareness_level"))
                .or_else(|| cap::colour_level(&s(p, "riskMatrixColor")))
                .or_else(|| cap::severity_level(&s(p, "severity"), Scale::MeteoAlarm))
                .unwrap_or(0);
            let name = s(p, "eventAwarenessName");
            let name = if name.is_empty() { s(p, "event") } else { name };
            let area = strip_tags(&s(p, "area"));
            let start = interval.first().and_then(Value::as_str).unwrap_or("");
            let mut when = String::new();
            if let (false, Some(e)) = (start.is_empty(), interval.get(1).and_then(Value::as_str)) {
                when = format!("From {start} until {e}.");
            }
            let detail = clip(
                &join(&[
                    &strip_tags(&s(p, "description")),
                    &strip_tags(&s(p, "consequences")),
                    &strip_tags(&s(p, "instruction")),
                    &when,
                    NO_CREDIT,
                ]),
                1100,
            );
            let web = https_only(&s(p, "web"));
            Some(Event {
                id: format!("no-wx-{}", hash_id(&[&s(p, "id"), &area])),
                raw: crate::util::raw_json(p),
                kind: "wxalert".into(),
                mood: "weather".into(),
                level,
                title: warning_title(&name),
                place: if area.is_empty() { "Norway".into() } else { format!("{}, Norway", clip(&area, 120)) },
                lat,
                lon,
                t: parse_time(start).unwrap_or(0.0),
                source: "MET Norway".into(),
                link: if web.is_empty() { NO_PAGE.into() } else { web },
                why: why(&name, level),
                detail,
                ..Default::default()
            })
        })
        .collect();
    cap::tidy(&mut out, MAX_PINS);
    out
}

pub async fn fetch_norway(fx: &Fetcher) -> Result<Out, String> {
    let (raw, _) = fx.json_from(&[NO_URL], crate::http::has_list("features")).await?;
    let events = parse_norway(&raw, now_ms());
    // TEMP round-5 check; removed before hand-off.
    eprintln!("B1DEBUG norway features={} pins={}", crate::util::arr(&raw, "features").len(), events.len());
    Ok(Out { note: note(events.len(), "Norway", NO_CREDIT), events, ..Default::default() })
}

fn note(n: usize, country: &str, credit: &str) -> String {
    if n == 0 {
        format!("No weather warnings in {country} right now. {credit}")
    } else {
        format!("{n} areas with warnings. {credit}")
    }
}

// ---------- Sweden ----------

pub const SE_URL: &str = "https://opendata-download-warnings.smhi.se/ibww/api/version/1/warning.json";
pub const SE_LICENSE: &str = "https://www.smhi.se/en/services/open-data/conditions-of-use-1.33347";
pub const SE_CREDIT: &str = "Source: SMHI (CC BY 4.0).";
const SE_PAGE: &str = "https://www.smhi.se/";

/// The English text of a {"sv": ..., "en": ...} object, else the Swedish.
fn en(v: Option<&Value>) -> String {
    let Some(v) = v else { return String::new() };
    let e = s(v, "en");
    if e.is_empty() {
        s(v, "sv")
    } else {
        e
    }
}

pub fn se_level(code: &str) -> u8 {
    match code.to_ascii_uppercase().as_str() {
        "RED" => 3,
        "ORANGE" => 2,
        "YELLOW" => 1,
        _ => 0,
    }
}

pub fn parse_sweden(raw: &Value, now: f64) -> Vec<Event> {
    let mut out = Vec::new();
    for w in raw.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let event = en(w.get("event"));
        for a in arr(w, "warningAreas") {
            if parse_time(&s(a, "approximateEnd")).is_some_and(|e| e < now) {
                continue;
            }
            let Some((lat, lon)) = a.get("area").and_then(|ar| ar.get("geometry")).and_then(crate::sources::eccc::centre) else {
                continue;
            };
            let code = a.get("warningLevel").map(|l| s(l, "code")).unwrap_or_default();
            let level = se_level(&code);
            let what = en(a.get("eventDescription"));
            let areas: Vec<String> = arr(a, "affectedAreas").iter().map(|x| en(Some(x))).filter(|x| !x.is_empty()).collect();
            let area = if areas.is_empty() { en(a.get("areaName")) } else { areas.join(", ") };
            let texts: Vec<String> = arr(a, "descriptions")
                .iter()
                .chain(arr(w, "descriptions"))
                .map(|d| strip_tags(&en(d.get("text"))))
                .filter(|t| !t.is_empty())
                .collect();
            let start = s(a, "approximateStart");
            let end = s(a, "approximateEnd");
            let when = match (start.is_empty(), end.is_empty()) {
                (false, false) => format!("From {start} until {end}."),
                (false, true) => format!("From {start}."),
                _ => String::new(),
            };
            let mut why = why(&event, level);
            if level == 0 {
                why = format!("{}, message", first_upper(if event.is_empty() { "warning" } else { &event }));
            }
            out.push(Event {
                id: format!("se-wx-{}", hash_id(&[&s(w, "id"), &s(a, "id")])),
                raw: crate::util::raw_json(a),
                kind: "wxalert".into(),
                mood: "weather".into(),
                level,
                title: clip(&first_upper(if what.is_empty() { &event } else { &what }), 140),
                place: if area.is_empty() { "Sweden".into() } else { format!("{}, Sweden", clip(&area, 120)) },
                lat,
                lon,
                t: parse_time(&s(a, "published")).unwrap_or(0.0),
                source: "SMHI".into(),
                link: SE_PAGE.into(),
                why,
                detail: clip(&join(&[&texts.join(" "), &when, SE_CREDIT]), 1100),
                ..Default::default()
            });
        }
    }
    cap::tidy(&mut out, MAX_PINS);
    out
}

pub async fn fetch_sweden(fx: &Fetcher) -> Result<Out, String> {
    let raw = fx.json(SE_URL).await?;
    if !raw.is_array() {
        return Err("SMHI's answer was not a list of warnings".into());
    }
    let events = parse_sweden(&raw, now_ms());
    // TEMP round-5 check; removed before hand-off.
    eprintln!("B1DEBUG sweden warnings={} pins={}", raw.as_array().map(Vec::len).unwrap_or(0), events.len());
    Ok(Out { note: note(events.len(), "Sweden", SE_CREDIT), events, ..Default::default() })
}

// ---------- Finland ----------

pub const FI_URL: &str = "https://alerts.fmi.fi/cap/feed/atom_en-GB.xml";
pub const FI_LICENSE: &str = "https://en.ilmatieteenlaitos.fi/open-data-licence";
pub const FI: Sender = Sender {
    source: "Finnish Meteorological Institute",
    credit: "Source: Finnish Meteorological Institute (CC BY 4.0).",
    page: "https://en.ilmatieteenlaitos.fi/warnings",
    country: "Finland",
    prefix: "fi-wx",
    scale: Scale::MeteoAlarm,
    langs: &["en-GB", "en"],
};

/// The CAP alerts inside FMI's Atom feed (inline XML, or escaped as text).
pub fn parse_finland(feed: &str, now: f64) -> Vec<Event> {
    let inline = cap::blocks(feed, "alert");
    if !inline.is_empty() {
        return cap::collect(inline, &FI, now, MAX_PINS);
    }
    let decoded: Vec<String> = cap::blocks(feed, "content").iter().map(|c| globe_core::text::decode_entities(c)).collect();
    cap::collect(decoded.iter().flat_map(|d| cap::blocks(d, "alert")), &FI, now, MAX_PINS)
}

pub async fn fetch_finland(fx: &Fetcher) -> Result<Out, String> {
    let feed = fx.feed_text(FI_URL).await?;
    if !feed.contains("<feed") {
        return Err("FMI's answer was not an Atom feed".into());
    }
    let events = parse_finland(&feed, now_ms());
    // TEMP round-5 check; removed before hand-off.
    eprintln!(
        "B1DEBUG fmi alerts={} pins={} start={:?}",
        cap::blocks(&feed, "alert").len(),
        events.len(),
        feed.chars().take(1500).collect::<String>()
    );
    Ok(Out { note: note(events.len(), "Finland", FI.credit), events, ..Default::default() })
}

// ---------- Germany ----------

/// DWD's folder of CAP status files, one zip per update, English text.
pub const DE_DIR: &str = "https://opendata.dwd.de/weather/alerts/cap/DISTRICT_DWD_STAT/";
pub const DE_LATEST: &str =
    "https://opendata.dwd.de/weather/alerts/cap/DISTRICT_DWD_STAT/Z_CAP_C_EDZW_LATEST_PVW_STATUS_PREMIUMDWD_DISTRICT_EN.zip";
pub const DE_LICENSE: &str = "https://www.gesetze-im-internet.de/geonutzv/BJNR054700013.html";
pub const DE: Sender = Sender {
    source: "Deutscher Wetterdienst",
    credit: "Source: Deutscher Wetterdienst (GeoNutzV).",
    page: "https://www.dwd.de/warnungen",
    country: "Germany",
    prefix: "de-wx",
    scale: Scale::Dwd,
    langs: &["en-GB", "en", "de-DE", "de"],
};

/// The newest English status zip named in DWD's folder listing.
pub fn newest_zip(listing: &str) -> Option<String> {
    let mut names: Vec<&str> = listing
        .split('"')
        .filter(|x| x.starts_with("Z_CAP_C_EDZW_2") && x.ends_with("_PVW_STATUS_PREMIUMDWD_DISTRICT_EN.zip"))
        .filter(|x| x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .collect();
    names.sort_unstable();
    names.last().map(|n| format!("{DE_DIR}{n}"))
}

/// The XML files in a zip, as text, within the unpacked-size cap.
pub fn unzip_xml(bytes: &[u8]) -> Result<Vec<String>, String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "DWD's file wasn't a zip this app could read")?;
    let mut out = Vec::new();
    let mut total = 0usize;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|_| "DWD's zip was broken")?;
        if f.is_dir() || !f.name().to_ascii_lowercase().ends_with(".xml") {
            continue;
        }
        total += f.size() as usize;
        if total > MAX_UNPACKED {
            break;
        }
        let mut t = String::new();
        if f.read_to_string(&mut t).is_ok() {
            out.push(t);
        }
    }
    Ok(out)
}

pub fn parse_germany(files: &[String], now: f64) -> Vec<Event> {
    cap::collect(files.iter().flat_map(|f| cap::blocks(f, "alert")), &DE, now, MAX_PINS)
}

pub async fn fetch_germany(fx: &Fetcher) -> Result<Out, String> {
    let (bytes, url) = match fx.bytes(DE_LATEST, "application/zip", MAX_BYTES).await {
        Ok(b) => (b, DE_LATEST.to_string()),
        Err(first) => {
            let listing = fx.text(DE_DIR, "text/html").await.map_err(|e| format!("{first}; then {e}"))?;
            let url = newest_zip(&listing).ok_or_else(|| format!("{first}; DWD's folder listed no status zip"))?;
            (fx.bytes(&url, "application/zip", MAX_BYTES).await?, url)
        }
    };
    let files = unzip_xml(&bytes)?;
    let events = parse_germany(&files, now_ms());
    // TEMP round-5 check of DWD's live shape; removed before hand-off.
    eprintln!(
        "B1DEBUG dwd {url} files={} pins={} first={:?}",
        files.len(),
        events.len(),
        files.first().map(|x| x.chars().take(2500).collect::<String>())
    );
    let note = format!("{} files read. {}", files.len(), note(events.len(), "Germany", DE.credit));
    Ok(Out { note, url, events, ..Default::default() })
}

// ---------- Austria ----------

pub const AT_URL: &str = "https://warnungen.zamg.at/wsapp/api/getWarnstatus";
pub const AT_LICENSE: &str = "https://data.hub.geosphere.at/en/dataset/warnungen-v1";
pub const AT_CREDIT: &str = "Source: GeoSphere Austria (CC BY 4.0); positions converted from Austria Lambert by this app.";
const AT_PAGE: &str = "https://data.hub.geosphere.at/en/dataset/warnungen-v1";

/// GeoSphere's warning types (its Warn API, WarnType schema).
pub fn at_type(code: i64) -> &'static str {
    match code {
        1 => "storm",
        2 => "rain",
        3 => "snow",
        4 => "black ice",
        5 => "thunderstorm",
        6 => "heat",
        7 => "cold",
        _ => "weather",
    }
}

/// EPSG:31287 (MGI / Austria Lambert: Lambert conformal conic, Bessel 1841,
/// standard parallels 49° and 46°, origin 47.5° N 13°20' E, false easting and
/// northing 400 km) to latitude and longitude. The MGI to WGS 84 datum shift
/// (about 100 m) is left out: it doesn't matter for a pin.
pub fn austria_lambert(x: f64, y: f64) -> Option<(f64, f64)> {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
    let a: f64 = 6_377_397.155;
    let fl: f64 = 1.0 / 299.152_812_8;
    let e = (2.0 * fl - fl * fl).sqrt();
    let rad = |d: f64| d.to_radians();
    let (p1, p2, p0, l0) = (rad(49.0), rad(46.0), rad(47.5), rad(13.0 + 20.0 / 60.0));
    let m = |p: f64| p.cos() / (1.0 - (e * p.sin()).powi(2)).sqrt();
    let t = |p: f64| (FRAC_PI_4 - p / 2.0).tan() / ((1.0 - e * p.sin()) / (1.0 + e * p.sin())).powf(e / 2.0);
    let n = (m(p1).ln() - m(p2).ln()) / (t(p1).ln() - t(p2).ln());
    let big_f = m(p1) / (n * t(p1).powf(n));
    let rho0 = a * big_f * t(p0).powf(n);
    let (dx, dy) = (x - 400_000.0, rho0 - (y - 400_000.0));
    let rho = (dx * dx + dy * dy).sqrt() * n.signum();
    let tt = (rho / (a * big_f)).powf(1.0 / n);
    let theta = dx.atan2(dy);
    let lon = theta / n + l0;
    let mut lat = FRAC_PI_2 - 2.0 * tt.atan();
    for _ in 0..10 {
        let es = e * lat.sin();
        lat = FRAC_PI_2 - 2.0 * (tt * ((1.0 - es) / (1.0 + es)).powf(e / 2.0)).atan();
    }
    let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
    valid_lat_lon(lat, lon).then_some((lat, lon))
}

/// The middle of the box around every point of a Polygon or MultiPolygon in Austria Lambert.
fn at_centre(geom: &Value) -> Option<(f64, f64)> {
    let mut pts = Vec::new();
    fn walk(v: &Value, pts: &mut Vec<(f64, f64)>) {
        let Some(a) = v.as_array() else { return };
        if a.len() >= 2 && a[0].is_number() && a[1].is_number() {
            if let Some(p) = austria_lambert(a[0].as_f64().unwrap_or(f64::NAN), a[1].as_f64().unwrap_or(f64::NAN)) {
                pts.push(p);
            }
            return;
        }
        for x in a {
            walk(x, pts);
        }
    }
    walk(geom.get("coordinates")?, &mut pts);
    cap::middle(&pts)
}

fn utc(secs: f64) -> String {
    chrono::DateTime::from_timestamp(secs as i64, 0).map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
}

pub fn parse_austria(raw: &Value, now: f64) -> Vec<Event> {
    let mut out: Vec<Event> = arr(raw, "features")
        .iter()
        .filter_map(|ft| {
            let p = ft.get("properties")?;
            let end = f(p, "end").map(|x| x * 1000.0);
            if end.is_some_and(|e| e < now) {
                return None;
            }
            let (lat, lon) = at_centre(ft.get("geometry")?)?;
            let kind = at_type(f(p, "wtype").unwrap_or(0.0) as i64);
            let level = match f(p, "wlevel").unwrap_or(0.0) as i64 {
                3 => 3,
                2 => 2,
                1 => 1,
                _ => 0,
            };
            let towns = arr(p, "gemeinden").len();
            let start = f(p, "start").unwrap_or(0.0);
            let mut what = format!("GeoSphere Austria warns of {kind}");
            if !colour_word(level).is_empty() {
                what = format!("{what} ({} level)", colour_word(level));
            }
            if towns > 0 {
                what = format!("{what} for {towns} municipalities");
            }
            if start > 0.0 && end.is_some() {
                what = format!("{what}, from {} until {}", utc(start), utc(end.unwrap_or(0.0) / 1000.0));
            }
            Some(Event {
                id: format!("at-wx-{}", hash_id(&[&s(p, "warnid")])),
                raw: crate::util::raw_json(p),
                kind: "wxalert".into(),
                mood: "weather".into(),
                level,
                title: warning_title(kind),
                place: if towns > 0 { format!("Austria, {towns} municipalities") } else { "Austria".into() },
                lat,
                lon,
                t: start * 1000.0,
                source: "GeoSphere Austria".into(),
                link: AT_PAGE.into(),
                why: why(kind, level),
                detail: format!("{what}. {AT_CREDIT}"),
                ..Default::default()
            })
        })
        .collect();
    cap::tidy(&mut out, MAX_PINS);
    out
}

pub async fn fetch_austria(fx: &Fetcher) -> Result<Out, String> {
    let (raw, _) = fx.json_from(&[AT_URL], crate::http::has_list("features")).await?;
    let events = parse_austria(&raw, now_ms());
    // TEMP round-5 check; removed before hand-off.
    eprintln!("B1DEBUG austria features={} pins={}", crate::util::arr(&raw, "features").len(), events.len());
    Ok(Out { note: note(events.len(), "Austria", AT_CREDIT), events, ..Default::default() })
}

// ---------- Spain ----------

/// AEMET's RSS channel for all of Spain; its first item is a tar.gz of every CAP warning in force.
pub const ES_URL: &str = "https://www.aemet.es/documentos_d/eltiempo/prediccion/avisos/rss/CAP_AFAE_RSS.xml";
pub const ES_LICENSE: &str = "https://www.aemet.es/es/nota_legal";
pub const ES: Sender = Sender {
    source: "AEMET",
    credit: "Fuente: AEMET (Agencia Estatal de Meteorología).",
    page: "https://www.aemet.es/es/rss_info/avisos/esp",
    country: "Spain",
    prefix: "es-wx",
    scale: Scale::MeteoAlarm,
    langs: &["en-GB", "en", "es-ES", "es"],
};

/// The archive of all warnings named in AEMET's RSS channel (an https link on aemet.es).
pub fn es_archive(rss: &str) -> Option<String> {
    cap::blocks(rss, "link").into_iter().map(cap::plain).find(|l| l.starts_with("https://www.aemet.es/") && l.ends_with(".tar.gz"))
}

/// The CAP files in AEMET's archive: gzip-packed tar (or plain tar if the
/// download already came unpacked).
pub fn es_files(bytes: &[u8]) -> Result<Vec<String>, String> {
    use std::io::Read;
    let tar = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_UNPACKED as u64)
            .read_to_end(&mut out)
            .map_err(|_| "AEMET's archive wasn't gzip this app could read")?;
        out
    } else {
        bytes.to_vec()
    };
    let files: Vec<String> = cap::untar(&tar)
        .into_iter()
        .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".xml"))
        .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
        .collect();
    if files.is_empty() && !tar.is_empty() && cap::untar(&tar).is_empty() {
        return Err("AEMET's archive held no files this app could read".into());
    }
    Ok(files)
}

pub fn parse_spain(files: &[String], now: f64) -> Vec<Event> {
    cap::collect(files.iter().flat_map(|f| cap::blocks(f, "alert")), &ES, now, MAX_PINS)
}

pub async fn fetch_spain(fx: &Fetcher) -> Result<Out, String> {
    let rss = fx.feed_text(ES_URL).await?;
    let url = es_archive(&rss).ok_or("AEMET's channel named no archive of warnings")?;
    let bytes = fx.bytes(&url, "application/gzip, application/x-gzip, application/x-tar, */*", MAX_BYTES).await?;
    let files = es_files(&bytes)?;
    let events = parse_spain(&files, now_ms());
    // TEMP round-5 check of AEMET's live shape; removed before hand-off.
    eprintln!(
        "B1DEBUG aemet {url} bytes={} files={} pins={} first={:?}",
        bytes.len(),
        files.len(),
        events.len(),
        files.first().map(|x| x.chars().take(2500).collect::<String>())
    );
    let note = format!("{} files read. {}", files.len(), note(events.len(), "Spain", ES.credit));
    Ok(Out { note, url, events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_met_norway() {
        // Values as MET Norway sent them (metalerts 2.0 current.json?lang=en,
        // 16 Dec 2026; one feature cut down, first three points of its polygon, closed).
        let raw = serde_json::json!({"type": "FeatureCollection", "lang": "en", "features": [
            {"type": "Feature",
             "geometry": {"type": "Polygon", "coordinates": [[[4.452344, 61.303733], [4.452336, 61.303539], [4.452389, 61.297115], [4.452344, 61.303733]]]},
             "when": {"interval": ["2026-12-17T10:00:00+00:00", "2026-12-17T21:00:00+00:00"]},
             "properties": {"area": "Bulandet - Maaloey", "awareness_level": "2; yellow; Moderate", "awareness_type": "1; Wind",
                "certainty": "Likely", "consequences": "Sea heaps up, with moderate airborne spray",
                "description": "Gale force 7 from the south, starting late Thursday forenoon", "event": "gale",
                "eventAwarenessName": "Gale", "id": "2.49.0.1.578.0.20261216192533.098", "riskMatrixColor": "Yellow",
                "severity": "Moderate", "status": "Actual", "type": "Alert",
                "web": "https://www.met.no/vaer-og-klima/ekstremvaervarsler-og-andre-farevarsler/vaerfenomener-som-kan-gi-farevarsel-fra-met/kuling-stormvarsel-for-kyst-og-naere-fiskebanker"}}
        ]});
        let ev = parse_norway(&raw, parse_time("2026-12-17T12:00:00Z").unwrap());
        assert_eq!(ev.len(), 1);
        let e = &ev[0];
        assert_eq!(e.title, "Gale warning");
        assert_eq!(e.place, "Bulandet - Maaloey, Norway");
        assert_eq!(e.level, 1);
        assert_eq!(e.why, "Gale, yellow level");
        assert!(e.detail.contains("Gale force 7") && e.detail.contains("airborne spray") && e.detail.contains("MET Norway"));
        assert!(e.link.starts_with("https://www.met.no/"));
        assert!((e.lat - 61.300424).abs() < 1e-5);
        assert_eq!(e.kind, "wxalert");
        // Over once its interval ends.
        assert!(parse_norway(&raw, parse_time("2026-12-17T22:00:00Z").unwrap()).is_empty());
    }

    #[test]
    fn parses_smhi() {
        // Values as SMHI sent them (ibww warning.json, 16 Dec 2026; first
        // warning cut down, first two points of its area, closed).
        let raw = serde_json::json!([{"id": 3122, "normalProbability": true,
            "event": {"sv": "Risk för vattenbrist", "en": "Risk for water shortage", "code": "WATER_SHORTAGE"},
            "descriptions": [],
            "warningAreas": [{"id": 9873, "approximateStart": "2026-04-20T22:00:00.000Z", "published": "2026-12-01T13:37:28.650Z",
                "areaName": {"sv": "Skåne län"},
                "warningLevel": {"sv": "Meddelande", "en": "Message", "code": "MESSAGE"},
                "eventDescription": {"en": "Risk for water shortage - Groundwater and watercourses", "code": "WATERCOURSES_GROUNDWATER_MAJOR"},
                "affectedAreas": [{"id": 12, "sv": "Skåne län", "en": "Skåne County"}],
                "descriptions": [{"title": {"en": "Description of incident", "code": "INCIDENT"}, "text": {"en": "Low groundwater levels. Low flows in rivers Rönne å."}}],
                "area": {"type": "Feature", "geometry": {"type": "Polygon", "coordinates": [[[14.19253, 55.73408], [14.20246, 55.71391], [14.19253, 55.73408]]]}}}]}]);
        let ev = parse_sweden(&raw, parse_time("2026-12-17T00:00:00Z").unwrap());
        assert_eq!(ev.len(), 1);
        let e = &ev[0];
        assert_eq!(e.title, "Risk for water shortage - Groundwater and watercourses");
        assert_eq!(e.place, "Skåne County, Sweden");
        assert_eq!(e.level, 0);
        assert_eq!(e.why, "Risk for water shortage, message");
        assert!(e.detail.contains("Rönne å") && e.detail.contains("SMHI"));
        assert_eq!(se_level("orange"), 2);
        assert_eq!(se_level("RED"), 3);
    }

    #[test]
    fn parses_geosphere_austria() {
        // Lambert origin is 47.5 N, 13°20' E.
        let (lat, lon) = austria_lambert(400_000.0, 400_000.0).unwrap();
        assert!((lat - 47.5).abs() < 1e-6 && (lon - (13.0 + 20.0 / 60.0)).abs() < 1e-6);
        // First two points of the warning GeoSphere sent on 17 Dec 2026 (warnid
        // w4898c1v1, wtype 1, wlevel 1), in eastern Austria.
        let raw = serde_json::json!({"type": "FeatureCollection", "features": [{"type": "Feature",
            "geometry": {"type": "MultiPolygon", "coordinates": [[[[672029, 427811], [668547, 427091], [672029, 427811]]]]},
            "properties": {"warnid": "w4898c1v1", "wtype": 1, "wlevel": 1, "start": 1797591600, "end": 1797634800, "gemeinden": ["10101", "32338"]}}]});
        let ev = parse_austria(&raw, 1_797_600_000_000.0);
        assert_eq!(ev.len(), 1);
        let e = &ev[0];
        assert!(e.lat > 47.0 && e.lat < 48.5 && e.lon > 16.0 && e.lon < 17.5, "{} {}", e.lat, e.lon);
        assert_eq!(e.title, "Storm warning");
        assert_eq!(e.why, "Storm, yellow level");
        assert_eq!(e.place, "Austria, 2 municipalities");
        assert!(e.detail.contains("CC BY 4.0"));
        assert!(parse_austria(&raw, 1_797_634_801_000.0).is_empty(), "over after its end");
        assert_eq!(at_type(7), "cold");
    }

    #[test]
    fn finds_dwd_and_aemet_archives() {
        let listing = r#"<a href="Z_CAP_C_EDZW_20261216115120_PVW_STATUS_PREMIUMDWD_DISTRICT_EN.zip">x</a>
<a href="Z_CAP_C_EDZW_20261216120120_PVW_STATUS_PREMIUMDWD_DISTRICT_EN.zip">x</a>
<a href="Z_CAP_C_EDZW_20261216120120_PVW_STATUS_PREMIUMDWD_DISTRICT_DE.zip">x</a>"#;
        assert_eq!(
            newest_zip(listing).unwrap(),
            "https://opendata.dwd.de/weather/alerts/cap/DISTRICT_DWD_STAT/Z_CAP_C_EDZW_20261216120120_PVW_STATUS_PREMIUMDWD_DISTRICT_EN.zip"
        );
        let rss = "<rss><channel><link>https://www.aemet.es/</link><item><link>https://www.aemet.es/documentos_d/eltiempo/prediccion/avisos/cap/Z_CAP_C_LEMM_20261217105001_AFAE.tar.gz</link></item>\
<item><link>https://www.aemet.es/documentos_d/eltiempo/prediccion/avisos/cap/Z_CAP_C_LEMM_20261217105001_AFAZ733004COCO1819.xml</link></item></channel></rss>";
        assert_eq!(
            es_archive(rss).unwrap(),
            "https://www.aemet.es/documentos_d/eltiempo/prediccion/avisos/cap/Z_CAP_C_LEMM_20261217105001_AFAE.tar.gz"
        );
        assert!(es_files(b"").unwrap().is_empty());
    }
}
