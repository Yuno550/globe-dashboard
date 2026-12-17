//! A small reader for CAP 1.2 (Common Alerting Protocol) warnings, the format
//! national weather services publish: FMI (Finland), DWD (Germany) and AEMET
//! (Spain) here. No XML library: CAP is flat, so the few tags needed are read
//! by name, with or without a namespace prefix. Text comes out plain (entities
//! decoded, tags removed); links only if https.
//!
//! One pin per warned area, at the middle of the box around its polygons.

use crate::util::{https_only, parse_time, valid_lat_lon};
use globe_core::model::Event;
use globe_core::text::{clip, decode_entities, hash_id, strip_tags};

/// The inner text of every element named `name` (any prefix), in order.
/// Elements of the same name are not expected to nest (true for CAP).
pub fn blocks<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = xml[at..].find('<') {
        let start = at + i + 1;
        let rest = &xml[start..];
        let end_name = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(rest.len());
        let qname = &rest[..end_name];
        at = start;
        if qname.is_empty() || qname.starts_with(['/', '?', '!']) {
            continue;
        }
        let local = qname.rsplit(':').next().unwrap_or(qname);
        if local != name {
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        if rest[..gt].ends_with('/') {
            out.push("");
            at = start + gt + 1;
            continue;
        }
        let body = start + gt + 1;
        let close = format!("</{qname}>");
        match xml[body..].find(&close) {
            Some(e) => {
                out.push(&xml[body..body + e]);
                at = body + e + close.len();
            }
            None => break,
        }
    }
    out
}

/// The plain text of the first element named `name`, or "".
pub fn first(xml: &str, name: &str) -> String {
    blocks(xml, name).first().map(|b| plain(b)).unwrap_or_default()
}

/// Element text as plain words: CDATA unwrapped, entities decoded, tags removed.
pub fn plain(b: &str) -> String {
    let b = b.trim();
    let inner = b.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>"));
    let t = match inner {
        Some(x) => x.to_string(),
        None => decode_entities(b),
    };
    // Some services put HTML inside a description; it is shown as plain text.
    strip_tags(&t).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One CAP `<polygon>`: "lat,lon lat,lon ...". Returns its points (lat, lon).
pub fn polygon(text: &str) -> Vec<(f64, f64)> {
    text.split_whitespace()
        .filter_map(|p| {
            let (a, b) = p.split_once(',')?;
            let (lat, lon) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
            valid_lat_lon(lat, lon).then_some((lat, lon))
        })
        .collect()
}

/// The middle of the box around a set of points.
pub fn middle(pts: &[(f64, f64)]) -> Option<(f64, f64)> {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(lat, lon) in pts {
        b.0 = b.0.min(lat);
        b.1 = b.1.min(lon);
        b.2 = b.2.max(lat);
        b.3 = b.3.max(lon);
    }
    (b.0 <= b.2).then(|| ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0))
}

/// Level from a colour word (yellow 1, orange 2, red 3), as MeteoAlarm-style
/// services name it in `awareness_level` ("2; yellow; Moderate"), or None.
pub fn colour_level(t: &str) -> Option<u8> {
    let t = t.to_ascii_lowercase();
    if t.contains("red") || t.contains("rojo") {
        Some(3)
    } else if t.contains("orange") || t.contains("naranja") {
        Some(2)
    } else if t.contains("yellow") || t.contains("amarillo") {
        Some(1)
    } else if t.contains("green") || t.contains("verde") {
        Some(0)
    } else {
        None
    }
}

/// How a service maps CAP `<severity>` to its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// MeteoAlarm convention (FMI's CAP profile, MET Norway, AEMET):
    /// Minor green, Moderate yellow, Severe orange, Extreme red.
    MeteoAlarm,
    /// DWD: Minor = weather warning (yellow), Moderate = markante Warnung
    /// (orange), Severe = Unwetter (red), Extreme = extremes Unwetter.
    Dwd,
}

pub fn severity_level(sev: &str, scale: Scale) -> Option<u8> {
    let s = sev.trim().to_ascii_lowercase();
    match (scale, s.as_str()) {
        (Scale::MeteoAlarm, "minor") => Some(0),
        (Scale::MeteoAlarm, "moderate") => Some(1),
        (Scale::MeteoAlarm, "severe") => Some(2),
        (Scale::MeteoAlarm, "extreme") => Some(3),
        (Scale::Dwd, "minor") => Some(1),
        (Scale::Dwd, "moderate") => Some(2),
        (Scale::Dwd, "severe" | "extreme") => Some(3),
        _ => None,
    }
}

/// Who sent the warnings, for the pins.
pub struct Sender {
    /// Shown on each pin as its source.
    pub source: &'static str,
    /// The credit line the license asks for, added to each card.
    pub credit: &'static str,
    /// The service's own page, used when a warning has no https link.
    pub page: &'static str,
    /// Country added after the area name.
    pub country: &'static str,
    /// Start of the pin ids.
    pub prefix: &'static str,
    pub scale: Scale,
    /// Language tags to prefer, in order (the first info block is used if none match).
    pub langs: &'static [&'static str],
}

fn first_upper(t: &str) -> String {
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The value of the CAP `<parameter>` named `name` (case ignored).
fn parameter(info: &str, name: &str) -> String {
    named(info, "parameter", name)
}

/// The value of the first `<elem>` (parameter, eventCode) whose valueName is `name`.
fn named(info: &str, elem: &str, name: &str) -> String {
    blocks(info, elem).into_iter().find(|p| first(p, "valueName").eq_ignore_ascii_case(name)).map(|p| first(p, "value")).unwrap_or_default()
}

/// Pins from one CAP `<alert>`. Test, exercise and cancel messages, warnings
/// already over at `now`, and "green" (no warning) messages give none.
pub fn pins(alert: &str, who: &Sender, now: f64) -> Vec<Event> {
    let status = first(alert, "status");
    let msg_type = first(alert, "msgType");
    if !status.eq_ignore_ascii_case("actual") || msg_type.eq_ignore_ascii_case("cancel") {
        return Vec::new();
    }
    let infos = blocks(alert, "info");
    let info = who.langs.iter().find_map(|l| infos.iter().find(|i| first(i, "language").eq_ignore_ascii_case(l))).or(infos.first());
    let Some(info) = info else { return Vec::new() };
    if parse_time(&first(info, "expires")).is_some_and(|e| e < now) {
        return Vec::new();
    }
    let sev = first(info, "severity");
    // MeteoAlarm's awareness_level ("2; yellow; Moderate"), or FMI's own "color".
    // AEMET names its colour in "AEMET-Meteoalerta nivel" ("amarillo", "naranja", "rojo").
    let awareness = [parameter(info, "awareness_level"), parameter(info, "color"), parameter(info, "AEMET-Meteoalerta nivel")]
        .into_iter()
        .find(|x| !x.is_empty())
        .unwrap_or_default();
    let level = colour_level(&awareness).or_else(|| severity_level(&sev, who.scale)).unwrap_or(0);
    // MeteoAlarm-style "green" means no warning is in force.
    if who.scale == Scale::MeteoAlarm && (colour_level(&awareness) == Some(0) || (awareness.is_empty() && level == 0 && !sev.is_empty())) {
        return Vec::new();
    }
    let identifier = first(alert, "identifier");
    let event = first(info, "event");
    let headline = first(info, "headline");
    let title = clip(&first_upper(if headline.is_empty() { &event } else { &headline }), 140);
    let title = if title.is_empty() { "Weather warning".to_string() } else { title };
    let colour = match level {
        3 => "red",
        2 => "orange",
        1 => "yellow",
        _ => "",
    };
    let mut why = first_upper(if event.is_empty() { "warning" } else { event.as_str() });
    if !colour.is_empty() {
        why = format!("{why}, {colour} level");
    } else if !sev.is_empty() {
        why = format!("{why}, {} severity", sev.to_lowercase());
    }
    let onset = first(info, "onset");
    let expires = first(info, "expires");
    let mut when = String::new();
    if !onset.is_empty() || !expires.is_empty() {
        when = format!(
            "From {} until {}.",
            if onset.is_empty() { "now" } else { &onset },
            if expires.is_empty() { "further notice" } else { &expires }
        );
    }
    let desc = first(info, "description");
    let instr = first(info, "instruction");
    let impacts = parameter(info, "typicalImpacts");
    // DWD names the license of its area shapes in each warning (GeoNutzV asks
    // for every source note to stay visible), e.g. "© GeoBasis-DE / BKG 2021 (Daten modifiziert)".
    let shapes = named(info, "eventCode", "LICENSE");
    let shapes = if shapes.is_empty() { shapes } else { format!("Area shapes: {shapes}.") };
    // AEMET gives each warning a probability; left out, a warning would read as certain.
    let chance = parameter(info, "AEMET-Meteoalerta probabilidad");
    let chance = if chance.is_empty() { chance } else { format!("Probability: {chance}.") };
    // When the service issued it (AEMET's reuse terms ask for the date of the last update).
    let sent = first(alert, "sent");
    let issued = if sent.is_empty() { sent } else { format!("Issued {sent}.") };
    // The service's own words may be shortened; the time, credit and source notes never are.
    let detail = card_text(
        &[desc.as_str(), impacts.as_str(), instr.as_str()],
        &[chance.as_str(), when.as_str(), issued.as_str(), who.credit, shapes.as_str()],
    );
    let web = https_only(&first(info, "web"));
    let link = if web.is_empty() { who.page.to_string() } else { web };
    let t = parse_time(&first(alert, "sent")).or_else(|| parse_time(&first(info, "effective"))).unwrap_or(0.0);
    let mut out = Vec::new();
    for area in blocks(info, "area") {
        let pts: Vec<(f64, f64)> = blocks(area, "polygon").iter().flat_map(|p| polygon(&plain(p))).collect();
        let Some((lat, lon)) = middle(&pts) else { continue };
        let name = first(area, "areaDesc");
        let place = match (name.is_empty(), who.country.is_empty()) {
            (true, _) => who.country.to_string(),
            (false, true) => clip(&name, 120),
            (false, false) => format!("{}, {}", clip(&name, 120), who.country),
        };
        out.push(Event {
            id: format!("{}-{}", who.prefix, hash_id(&[&identifier, &name])),
            raw: crate::util::cap(alert, 16_000),
            kind: "wxalert".into(),
            mood: "weather".into(),
            level,
            title: title.clone(),
            place,
            lat,
            lon,
            t,
            source: who.source.into(),
            link: link.clone(),
            why: why.clone(),
            detail: detail.clone(),
            ..Default::default()
        });
    }
    out
}

/// Most characters of a service's own text on one card.
pub const TEXT_BUDGET: usize = 900;

/// A card's text: the service's own words (shortened past `TEXT_BUDGET`, with "…"),
/// then lines that are always kept whole (times, credit, source notes).
pub fn card_text(upstream: &[&str], kept: &[&str]) -> String {
    let words = upstream.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
    let mut parts = vec![clip(&words, TEXT_BUDGET)];
    parts.extend(kept.iter().map(|p| p.trim().to_string()));
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

/// Pins from many alerts: highest level first, then newest, no repeats, at most `max`.
pub fn collect<'a>(alerts: impl IntoIterator<Item = &'a str>, who: &Sender, now: f64, max: usize) -> Vec<Event> {
    let mut out: Vec<Event> = alerts.into_iter().flat_map(|a| pins(a, who, now)).collect();
    tidy(&mut out, max);
    out
}

/// Highest level first, then newest; drops repeated ids; keeps at most `max`.
pub fn tidy(out: &mut Vec<Event>, max: usize) {
    out.sort_by(|a, b| b.level.cmp(&a.level).then(b.t.partial_cmp(&a.t).unwrap_or(std::cmp::Ordering::Equal)));
    let mut seen = std::collections::HashSet::new();
    out.retain(|e| seen.insert(e.id.clone()));
    out.truncate(max);
}

/// The files in a plain (ustar) tar archive: (name, bytes). Stops at the end
/// marker or at the first broken header.
pub fn untar(data: &[u8]) -> Vec<(String, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 512 <= data.len() {
        let h = &data[at..at + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = h[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&h[..name_end]).into_owned();
        let size_txt: String = h[124..136].iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
        let Ok(size) = usize::from_str_radix(size_txt.trim(), 8) else { break };
        let body = at + 512;
        if body + size > data.len() {
            break;
        }
        // Type '0' or NUL is a regular file.
        if matches!(h[156], b'0' | 0) {
            out.push((name, &data[body..body + size]));
        }
        at = body + size.div_ceil(512) * 512;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values as FMI's CAP feed sent them (alerts.fmi.fi, wildfire warning for
    /// Uusimaa sent 24 May 2026; cut down to the tags read here, first three
    /// points of its polygon, closed). Status and expiry vary per test.
    fn fmi_alert(status: &str, expires: &str) -> String {
        format!(
            r#"<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
<identifier>urn:oid:2.49.0.1.246.0.0.2026.12387359.13806367608457632363869460815528782354</identifier>
<sent>2026-05-24T11:55:59+03:00</sent><status>{status}</status><msgType>Update</msgType>
<info><language>en-GB</language><event>Wildfire warning</event><severity>Moderate</severity>
<onset>2026-05-27T00:00:00+03:00</onset><expires>{expires}</expires>
<headline>Yellow wildfire warning: Uusimaa, Wed 0.00 - Thu 0.00</headline>
<description>A risk of wildfires is high on from the night between Tuesday and Wednesday to the night between Wednesday and Thursday</description>
<web>https://en.ilmatieteenlaitos.fi/warnings</web>
<parameter><valueName>color</valueName><value>yellow</value></parameter>
<parameter><valueName>typicalImpacts</valueName><value>Danger of wildfires is pronounced due to soil dryness. In case of windy weather wildfires spread quickly.</value></parameter>
<area><areaDesc>Uusimaa</areaDesc><polygon>59.651187,23.215335 59.635613,22.857419 59.621409,22.742512 59.651187,23.215335</polygon><geocode><valueName>ISO 3166-2</valueName><value>FI-18</value></geocode></area></info>
</alert>"#
        )
    }

    const FMI: Sender = Sender {
        source: "Finnish Meteorological Institute",
        credit: "Source: Finnish Meteorological Institute (CC BY 4.0).",
        page: "https://en.ilmatieteenlaitos.fi/warnings",
        country: "Finland",
        prefix: "fi-wx",
        scale: Scale::MeteoAlarm,
        langs: &["en-GB", "en"],
    };

    #[test]
    fn reads_cap_alert() {
        let now = parse_time("2026-05-27T08:00:00Z").unwrap();
        let a = fmi_alert("Actual", "2026-05-28T00:00:00+03:00");
        let ev = pins(&a, &FMI, now);
        assert_eq!(ev.len(), 1);
        let e = &ev[0];
        assert_eq!(e.title, "Yellow wildfire warning: Uusimaa, Wed 0.00 - Thu 0.00");
        assert_eq!(e.place, "Uusimaa, Finland");
        assert_eq!(e.level, 1);
        assert_eq!(e.why, "Wildfire warning, yellow level");
        assert!(e.detail.contains("risk of wildfires is high") && e.detail.contains("soil dryness") && e.detail.contains("CC BY 4.0"));
        assert!((e.lat - 59.636298).abs() < 1e-5 && (e.lon - 22.9789235).abs() < 1e-5);
        assert_eq!(e.kind, "wxalert");
        assert_eq!(e.link, "https://en.ilmatieteenlaitos.fi/warnings");
        // Tests, expired warnings and cancels give nothing.
        assert!(pins(&fmi_alert("Test", "2026-05-28T00:00:00+03:00"), &FMI, now).is_empty());
        assert!(pins(&fmi_alert("Actual", "2026-05-27T09:00:00+03:00"), &FMI, now).is_empty());
        let cancel = a.replace("<msgType>Update</msgType>", "<msgType>Cancel</msgType>");
        assert!(pins(&cancel, &FMI, now).is_empty());
        // A prefixed copy reads the same.
        let prefixed = a.replace("<", "<cap:").replace("<cap:/", "</cap:");
        assert_eq!(pins(&prefixed, &FMI, now).len(), 1);
    }

    #[test]
    fn reads_dwd_and_aemet() {
        // DWD's status zip (DISTRICT_DWD_STAT, English, 17 Dec 2026): one warning,
        // cut down, first four points of its polygon, closed.
        let dwd = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2.49.0.0.276.0.DWD.PVW.1797507420000.df4824fe-b5e5-4d07-be0d-ecfdeee18900.ENG</identifier>
  <sender>opendata@dwd.de</sender><sent>2026-12-17T12:37:00+01:00</sent><status>Actual</status><msgType>Alert</msgType>
  <info><language>en</language><category>Met</category><event>frost</event><severity>Minor</severity>
    <eventCode><valueName>LICENSE</valueName><value>© GeoBasis-DE / BKG 2021 (Daten modifiziert)</value></eventCode>
    <eventCode><valueName>GROUP</valueName><value>FROST</value></eventCode>
    <onset>2026-12-17T20:00:00+01:00</onset><expires>2026-12-18T08:00:00+01:00</expires>
    <headline>Official WARNING of FROST</headline>
    <description>There is a risk of frost (level 1 of 2).
Minimum temperature: -1 - -3 °C</description>
    <instruction>Hazard(s) to expect: possible frost damage.</instruction>
    <web>https://dwd.de/warnungen</web>
    <area><areaDesc>Kreis Freyung-Grafenau</areaDesc>
      <polygon>48.980707,13.366041 48.978338,13.389173 48.980009,13.417334 48.971826,13.433129 48.980707,13.366041</polygon></area>
  </info></alert>"#;
        let de = Sender {
            source: "Deutscher Wetterdienst",
            credit: "Source: Deutscher Wetterdienst (GeoNutzV).",
            page: "https://www.dwd.de/warnungen",
            country: "Germany",
            prefix: "de-wx",
            scale: Scale::Dwd,
            langs: &["en-GB", "en"],
        };
        let ev = pins(dwd, &de, parse_time("2026-12-17T21:00:00Z").unwrap());
        assert_eq!(ev.len(), 1);
        let e = &ev[0];
        assert_eq!((e.title.as_str(), e.place.as_str(), e.level), ("Official WARNING of FROST", "Kreis Freyung-Grafenau, Germany", 1));
        assert_eq!(e.why, "Frost, yellow level");
        assert!(e.detail.contains("level 1 of 2") && e.detail.contains("Area shapes: © GeoBasis-DE / BKG 2021 (Daten modifiziert)."));
        assert_eq!(e.link, "https://dwd.de/warnungen");
        assert!((e.lat - 48.976266).abs() < 1e-5 && (e.lon - 13.399585).abs() < 1e-5);
        // AEMET's archive (17 Dec 2026): Spanish block only here, so it is used.
        let es = r#"<alert xmlns = "urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2.49.0.0.724.0.ES.20261217105001.733004COCO18191797504601</identifier>
  <sent>2026-12-17T10:50:01-00:00</sent><status>Actual</status><msgType>Update</msgType>
  <info><language>es-ES</language><event>Aviso de costeros de nivel amarillo</event><severity>Moderate</severity>
    <onset>2026-12-18T10:00:00+01:00</onset><expires>2026-12-18T19:59:59+01:00</expires>
    <headline>Aviso de costeros de nivel amarillo. Costa - Valle del Guadalentín, Lorca y Águilas</headline>
    <description>Viento del suroeste de 50 a 60 km(h (fuerza 7) y olas de 2 a 3 m.</description>
    <web>https://www.aemet.es/es/eltiempo/prediccion/avisos</web>
    <parameter><valueName>AEMET-Meteoalerta nivel</valueName><value>amarillo</value></parameter>
    <parameter><valueName>AEMET-Meteoalerta probabilidad</valueName><value>40%-70%</value></parameter>
    <area><areaDesc>Costa - Valle del Guadalentín, Lorca y Águilas</areaDesc>
      <polygon>37.2,-1.14 37.2,-1.17 37.15,-1.24 37.11,-1.35 37.37,-1.63 37.4,-1.59 37.41,-1.55 37.43,-1.52 37.44,-1.48 37.48,-1.46 37.52,-1.4 37.2,-1.14</polygon></area>
  </info></alert>"#;
        let aemet = Sender {
            source: "AEMET",
            credit: "Fuente: AEMET.",
            page: "https://www.aemet.es/",
            country: "Spain",
            prefix: "es-wx",
            scale: Scale::MeteoAlarm,
            langs: &["en-GB"],
        };
        let ev = pins(es, &aemet, parse_time("2026-12-18T12:00:00Z").unwrap());
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].level, 1);
        assert_eq!(ev[0].place, "Costa - Valle del Guadalentín, Lorca y Águilas, Spain");
        assert!(ev[0].detail.contains("fuerza 7") && ev[0].detail.ends_with("Fuente: AEMET."));
        // AEMET's terms: meaning unchanged (its probability stays with the warning) and the date it was issued shown.
        assert!(ev[0].detail.contains("Probability: 40%-70%."), "{}", ev[0].detail);
        assert!(ev[0].detail.contains("Issued 2026-12-17T10:50:01-00:00."));
        // The colour comes from AEMET's own level when severity is missing.
        let no_sev = es.replace("<severity>Moderate</severity>", "");
        assert_eq!(pins(&no_sev, &aemet, parse_time("2026-12-18T12:00:00Z").unwrap())[0].level, 1);
        assert!((ev[0].lat - 37.315).abs() < 1e-9 && (ev[0].lon - (-1.385)).abs() < 1e-9);
    }

    #[test]
    fn long_text_keeps_credit_and_source_notes() {
        // FMI's wildfire text (see fmi_alert) many times over: only it is shortened.
        let long =
            "A risk of wildfires is high on from the night between Tuesday and Wednesday to the night between Wednesday and Thursday. "
                .repeat(20);
        let t = card_text(
            &[&long],
            &[
                "From now until further notice.",
                "Source: Deutscher Wetterdienst (GeoNutzV).",
                "Area shapes: © GeoBasis-DE / BKG 2021 (Daten modifiziert).",
            ],
        );
        assert!(t.contains('…'));
        assert!(t.ends_with("Source: Deutscher Wetterdienst (GeoNutzV). Area shapes: © GeoBasis-DE / BKG 2021 (Daten modifiziert)."));
        assert!(t.chars().count() < TEXT_BUDGET + 200);
        assert_eq!(card_text(&["", " "], &["", "Fuente: AEMET."]), "Fuente: AEMET.");
    }

    #[test]
    fn levels_and_text() {
        assert_eq!(colour_level("3; orange; Severe"), Some(2));
        assert_eq!(colour_level("4; red; Extreme"), Some(3));
        assert_eq!(severity_level("Minor", Scale::Dwd), Some(1));
        assert_eq!(severity_level("Minor", Scale::MeteoAlarm), Some(0));
        assert_eq!(severity_level("Severe", Scale::MeteoAlarm), Some(2));
        assert_eq!(plain("<![CDATA[<p>Heavy rain</p>]]>"), "Heavy rain");
        assert_eq!(polygon("47.0,8.0 bad 48.0,9.0 99,1"), vec![(47.0, 8.0), (48.0, 9.0)]);
        assert_eq!(blocks("<a/><a>x</a>", "a"), vec!["", "x"]);
    }

    #[test]
    fn reads_tar() {
        let mut t = vec![0u8; 512];
        t[..5].copy_from_slice(b"a.xml");
        t[124..135].copy_from_slice(b"00000000003");
        t[156] = b'0';
        t.extend_from_slice(b"abc");
        t.resize(1024, 0);
        t.resize(2048, 0);
        let files = untar(&t);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "a.xml");
        assert_eq!(files[0].1, b"abc");
    }
}
