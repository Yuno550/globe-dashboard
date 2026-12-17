//! Ocean buoys and coastal stations from NOAA's National Data Buoy Center, part
//! of the National Weather Service (US public domain, no key): the latest
//! wind, waves, water and air temperature from about a thousand stations
//! around the world, most of them at sea. Some stations are run by partners
//! and relayed by NDBC.

use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::now_ms;
use globe_core::model::Event;
use globe_core::text::{clip, decode_entities};
use std::collections::HashMap;
use std::sync::Mutex;

pub const URL: &str = "https://www.ndbc.noaa.gov/data/latest_obs/latest_obs.txt";
/// Station names, read once a day.
pub const STATIONS: &str = "https://www.ndbc.noaa.gov/data/stations/station_table.txt";
/// Reports older than this are left off.
const MAX_AGE_MS: f64 = 3.0 * 3_600_000.0;
pub const MAX_BUOYS: usize = 400;

static NAMES: Mutex<(f64, Option<HashMap<String, String>>)> = Mutex::new((0.0, None));

/// One station's latest report.
#[derive(Debug, Default, PartialEq)]
pub struct Obs {
    pub id: String,
    pub lat: f64,
    pub lon: f64,
    pub t: f64,
    pub wdir: Option<f64>,
    pub wspd: Option<f64>,
    pub gust: Option<f64>,
    pub wvht: Option<f64>,
    pub dpd: Option<f64>,
    pub pres: Option<f64>,
    pub atmp: Option<f64>,
    pub wtmp: Option<f64>,
}

fn num(x: Option<&&str>) -> Option<f64> {
    let x = x?;
    if *x == "MM" {
        return None;
    }
    x.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Station ids are letters and digits ("41002", "BURL1").
fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 8 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The fixed-width latest_obs.txt table (missing values are "MM").
pub fn parse_table(text: &str) -> Vec<Obs> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() < 19 {
                return None;
            }
            let id = c[0].to_string();
            let (lat, lon) = (num(c.get(1))?, num(c.get(2))?);
            if !plain_id(&id) || !crate::util::valid_lat_lon(lat, lon) {
                return None;
            }
            let part = |i: usize| c.get(i).and_then(|v| v.parse::<u32>().ok());
            let t = chrono::NaiveDate::from_ymd_opt(part(3)? as i32, part(4)?, part(5)?)
                .and_then(|d| d.and_hms_opt(part(6)?, part(7)?, 0))
                .map(|d| d.and_utc().timestamp_millis() as f64)?;
            Some(Obs {
                id,
                lat,
                lon,
                t,
                wdir: num(c.get(8)),
                wspd: num(c.get(9)),
                gust: num(c.get(10)),
                wvht: num(c.get(11)),
                dpd: num(c.get(12)),
                pres: num(c.get(15)),
                atmp: num(c.get(17)),
                wtmp: num(c.get(18)),
            })
        })
        .collect()
}

/// Station id -> name from station_table.txt ("41002|NDBC|...|SOUTH HATTERAS - 225 NM South of Cape Hatteras|...").
pub fn parse_names(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let c: Vec<&str> = l.split('|').map(str::trim).collect();
            let (id, name) = (c.first()?.to_ascii_uppercase(), decode_entities(c.get(4)?).trim().to_string());
            (plain_id(&id) && !name.is_empty()).then_some((id, clip(&name, 80)))
        })
        .collect()
}

/// 0 calm, 1 gale or 4 m seas, 2 storm force or 7 m seas, 3 hurricane force or 12 m seas.
pub fn level(o: &Obs) -> u8 {
    let w = o.wspd.unwrap_or(0.0).max(o.gust.unwrap_or(0.0) * 0.8);
    let h = o.wvht.unwrap_or(0.0);
    if w >= 32.7 || h >= 12.0 {
        3
    } else if w >= 24.5 || h >= 7.0 {
        2
    } else if w >= 17.2 || h >= 4.0 {
        1
    } else {
        0
    }
}

pub fn to_events(obs: Vec<Obs>, names: &HashMap<String, String>, now: f64) -> Vec<Event> {
    let mut out: Vec<Event> = obs
        .into_iter()
        .filter(|o| now - o.t <= MAX_AGE_MS && o.t - now < 3_600_000.0)
        .filter(|o| o.wspd.is_some() || o.wvht.is_some() || o.wtmp.is_some())
        .map(|o| {
            let mut parts = Vec::new();
            if let Some(w) = o.wspd {
                let from = o.wdir.map(|d| format!(" from {d:.0}°")).unwrap_or_default();
                let gust = o.gust.map(|g| format!(", gusts {g:.1} m/s")).unwrap_or_default();
                parts.push(format!("Wind {w:.1} m/s{from}{gust}."));
            }
            if let Some(h) = o.wvht {
                let every = o.dpd.map(|p| format!(" every {p:.0} s")).unwrap_or_default();
                parts.push(format!("Waves {h:.1} m{every}."));
            }
            if let Some(t) = o.wtmp {
                parts.push(format!("Water {t:.1} °C."));
            }
            if let Some(t) = o.atmp {
                parts.push(format!("Air {t:.1} °C."));
            }
            if let Some(p) = o.pres {
                parts.push(format!("Pressure {p:.1} hPa."));
            }
            let lv = level(&o);
            let name = names.get(&o.id).cloned().unwrap_or_default();
            let headline = match (o.wvht, o.wspd) {
                (Some(h), _) => format!("{h:.1} m waves"),
                (None, Some(w)) => format!("wind {w:.0} m/s"),
                _ => o.wtmp.map(|t| format!("water {t:.1} °C")).unwrap_or_default(),
            };
            Event {
                id: format!("buoy-{}", o.id),
                raw: String::new(),
                kind: "buoy".into(),
                mood: "neutral".into(),
                level: lv,
                title: format!("Buoy {}: {headline}", o.id),
                place: name,
                lat: o.lat,
                lon: o.lon,
                t: o.t,
                source: "NOAA NDBC".into(),
                link: format!("https://www.ndbc.noaa.gov/station_page.php?station={}", o.id.to_ascii_lowercase()),
                why: match lv {
                    3 => "Hurricane-force wind or huge seas".into(),
                    2 => "Storm-force wind or very high seas".into(),
                    1 => "Gale or rough seas".into(),
                    _ => String::new(),
                },
                detail: parts.join(" "),
                value: o.wvht.or(o.wspd),
                unit: if o.wvht.is_some() { "m".into() } else { "m/s".into() },
                ..Default::default()
            }
        })
        .collect();
    // Rough seas first, then the stations with waves, then the newest.
    out.sort_by(|a, b| b.level.cmp(&a.level).then((b.unit == "m").cmp(&(a.unit == "m"))).then(b.t.total_cmp(&a.t)));
    out.truncate(MAX_BUOYS);
    out
}

pub async fn fetch(fx: &Fetcher) -> Result<Out, String> {
    let now = now_ms();
    let stale = NAMES.lock().map(|m| m.1.is_none() || now - m.0 > 86_400_000.0).unwrap_or(true);
    if stale {
        if let Ok(t) = fx.text(STATIONS, "text/plain").await {
            let m = parse_names(&t);
            if !m.is_empty() {
                if let Ok(mut g) = NAMES.lock() {
                    *g = (now, Some(m));
                }
            }
        }
    }
    let text = fx.text(URL, "text/plain").await?;
    if crate::http::looks_like_html(text.as_bytes()) {
        return Err("NDBC sent a web page instead of the table".into());
    }
    let names = NAMES.lock().ok().and_then(|m| m.1.clone()).unwrap_or_default();
    let obs = parse_table(&text);
    if obs.is_empty() {
        return Err("NDBC's table had no stations".into());
    }
    let events = to_events(obs, &names, now);
    Ok(Out { note: format!("{} buoys and stations reporting", events.len()), events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The head of latest_obs.txt as NDBC sent it on 15 Dec 2026, and a line of station_table.txt.
    const SAMPLE: &str =
        "#STN       LAT      LON  YYYY MM DD hh mm WDIR WSPD   GST WVHT  DPD APD MWD   PRES  PTDY  ATMP  WTMP  DEWP  VIS   TIDE
#text      deg      deg   yr mo day hr mn degT  m/s   m/s   m   sec sec degT   hPa   hPa  degC  degC  degC  nmi     ft
14049   -12.000   65.000 2026 12 15 19 00  MM    MM    MM   MM  MM   MM  MM     MM    MM    MM  29.6    MM   MM     MM
15001   -10.000  -10.000 2026 12 15 19 00 136   5.8   6.7   MM  MM   MM  MM 1013.6    MM  24.5  25.6    MM   MM     MM
15006    -6.000  -10.000 2026 12 15 19 00 139   7.3   8.7   MM  MM   MM  MM 1012.7    MM  25.9  26.7    MM   MM     MM
15009     0.000   -3.051 2026 12 15 18 00 192   6.0    MM   MM  MM   MM  MM 1010.8    MM  28.2  28.9    MM   MM     MM
";

    #[test]
    fn reads_the_table() {
        let o = parse_table(SAMPLE);
        assert_eq!(o.len(), 4);
        assert_eq!(o[1].id, "15001");
        assert_eq!((o[1].wdir, o[1].wspd, o[1].gust, o[1].wvht), (Some(136.0), Some(5.8), Some(6.7), None));
        assert_eq!((o[1].pres, o[1].atmp, o[1].wtmp), (Some(1013.6), Some(24.5), Some(25.6)));
        assert_eq!(o[0].wtmp, Some(29.6));
        let now = o[1].t + 30.0 * 60_000.0;
        let names = parse_names("# STATION_ID | OWNER | TTYPE | HULL | NAME | PAYLOAD | LOCATION | TIMEZONE | FORECAST | NOTE\n#\n15001|PR|Atlas Buoy|PM-597|Gavotte||10.000 S 10.000 W (10&#176;0'0\" S 10&#176;0'0\" W)|| |\n");
        let e = to_events(o, &names, now);
        assert_eq!(e.len(), 4);
        let b = e.iter().find(|e| e.id == "buoy-15001").unwrap();
        assert_eq!(b.title, "Buoy 15001: wind 6 m/s");
        assert_eq!(b.place, "Gavotte");
        assert_eq!(b.link, "https://www.ndbc.noaa.gov/station_page.php?station=15001");
        assert!(b.detail.starts_with("Wind 5.8 m/s from 136°, gusts 6.7 m/s."));
        assert_eq!(b.level, 0);
        let late = to_events(parse_table(SAMPLE), &names, now + 4.0 * 3_600_000.0);
        assert!(late.is_empty(), "reports older than three hours are left off");
    }

    #[test]
    fn rough_seas() {
        let o = |wspd: f64, wvht: f64| Obs { wspd: Some(wspd), wvht: Some(wvht), ..Default::default() };
        assert_eq!(level(&o(5.0, 1.0)), 0);
        assert_eq!(level(&o(18.0, 1.0)), 1);
        assert_eq!(level(&o(5.0, 7.5)), 2);
        assert_eq!(level(&o(35.0, 2.0)), 3);
    }
}
