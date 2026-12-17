//! Weather right now in cities around the world, from Open-Meteo
//! (free, no key, non-commercial use). One request covers every city.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, now_ms};
use globe_core::model::{Event, Home};
use serde_json::Value;

pub const CITIES: &[(&str, f64, f64)] = &[
    ("Los Angeles", 34.05, -118.24),
    ("Chicago", 41.88, -87.63),
    ("Miami", 25.76, -80.19),
    ("Mexico City", 19.43, -99.13),
    ("Anchorage", 61.22, -149.9),
    ("Honolulu", 21.31, -157.86),
    ("Bogota", 4.71, -74.07),
    ("Sao Paulo", -23.55, -46.63),
    ("Buenos Aires", -34.6, -58.38),
    ("London", 51.51, -0.13),
    ("Paris", 48.86, 2.35),
    ("Reykjavik", 64.15, -21.94),
    ("Moscow", 55.76, 37.62),
    ("Cairo", 30.04, 31.24),
    ("Lagos", 6.52, 3.38),
    ("Nairobi", -1.29, 36.82),
    ("Cape Town", -33.92, 18.42),
    ("Dubai", 25.2, 55.27),
    ("Karachi", 24.86, 67.0),
    ("Delhi", 28.61, 77.21),
    ("Dhaka", 23.81, 90.41),
    ("Beijing", 39.9, 116.4),
    ("Tokyo", 35.68, 139.69),
    ("Jakarta", -6.21, 106.85),
    ("Sydney", -33.87, 151.21),
    ("Auckland", -36.85, 174.76),
];

pub fn describe(code: i64) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear", "sun"),
        1 | 2 => ("Partly cloudy", "cloud-sun"),
        3 => ("Cloudy", "cloud"),
        45 | 48 => ("Fog", "fog"),
        51..=57 => ("Drizzle", "rain"),
        61..=64 => ("Rain", "rain"),
        65..=67 => ("Heavy rain", "rain"),
        71..=74 => ("Snow", "snow"),
        75..=77 => ("Heavy snow", "snow"),
        80 | 81 => ("Showers", "rain"),
        82 => ("Violent showers", "rain"),
        85 | 86 => ("Snow showers", "snow"),
        95 => ("Thunderstorm", "storm"),
        96..=99 => ("Thunderstorm with hail", "storm"),
        _ => ("Mixed", "cloud"),
    }
}

/// Temps in °F, wind in mph. Level 3 is the only weather that pops on its own.
pub fn level(temp_f: f64, wind_mph: f64, code: i64) -> (u8, String) {
    if code >= 96 || temp_f >= 110.0 || temp_f <= -20.0 || wind_mph >= 60.0 {
        let why = if code >= 96 {
            "Thunderstorm with hail".to_string()
        } else if temp_f >= 110.0 {
            "Extreme heat".into()
        } else if temp_f <= -20.0 {
            "Extreme cold".into()
        } else {
            "Damaging wind".into()
        };
        return (3, why);
    }
    if code >= 95 || matches!(code, 65 | 75 | 82 | 86) || temp_f >= 100.0 || temp_f <= 0.0 || wind_mph >= 40.0 {
        let why = if code >= 95 {
            "Thunderstorm".to_string()
        } else if temp_f >= 100.0 {
            "Over 100°F".into()
        } else if temp_f <= 0.0 {
            "Below 0°F".into()
        } else if wind_mph >= 40.0 {
            format!("Wind {} mph", wind_mph.round())
        } else {
            describe(code).0.into()
        };
        return (2, why);
    }
    (if code >= 61 { 1 } else { 0 }, String::new())
}

pub fn url(cities: &[(String, f64, f64)], celsius: bool) -> String {
    let lat: Vec<String> = cities.iter().map(|c| format!("{:.4}", c.1)).collect();
    let lon: Vec<String> = cities.iter().map(|c| format!("{:.4}", c.2)).collect();
    let units = if celsius { "" } else { "&temperature_unit=fahrenheit&wind_speed_unit=mph" };
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day&timezone=auto{units}",
        lat.join(","),
        lon.join(",")
    )
}

pub fn city_list(home: &Home) -> Vec<(String, f64, f64)> {
    let mut v = vec![(home.name.clone(), home.lat, home.lon)];
    v.extend(CITIES.iter().map(|c| (c.0.to_string(), c.1, c.2)));
    v
}

pub fn parse(raw: &Value, cities: &[(String, f64, f64)], celsius: bool, now: f64) -> Vec<Event> {
    let rows: Vec<&Value> = match raw {
        Value::Array(a) => a.iter().collect(),
        other => vec![other],
    };
    rows.iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let city = cities.get(i)?;
            let cur = r.get("current")?;
            // "+ 0.0" turns a rounded -0.4 (-0) into 0, so a card never says "-0°F".
            let temp = f(cur, "temperature_2m")?.round() + 0.0;
            let wind = f(cur, "wind_speed_10m").unwrap_or(0.0).round() + 0.0;
            let code = f(cur, "weather_code").unwrap_or(0.0) as i64;
            let (temp_f, wind_mph) = if celsius { (temp * 1.8 + 32.0, wind / 1.609) } else { (temp, wind) };
            let (label, icon) = describe(code);
            let (lv, why) = level(temp_f, wind_mph, code);
            let unit = if celsius { "°C" } else { "°F" };
            let feels = f(cur, "apparent_temperature").map(|x| x.round() + 0.0).unwrap_or(temp);
            let slug: String = city.0.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
            Some(Event {
                id: format!("wx-{}", if i == 0 { "home".to_string() } else { slug }),
                raw: crate::util::raw_json(r),
                kind: "weather".into(),
                mood: "weather".into(),
                level: lv,
                title: format!("{temp}{unit} {} in {}", label.to_lowercase(), city.0),
                place: city.0.clone(),
                home: i == 0,
                lat: city.1,
                lon: city.2,
                t: now,
                source: "Open-Meteo".into(),
                value: Some(temp),
                unit: unit.into(),
                icon: icon.into(),
                night: f(cur, "is_day") == Some(0.0),
                why,
                detail: format!("Feels like {feels}{unit}. Wind {wind} {}.", if celsius { "km/h" } else { "mph" }),
                ..Default::default()
            })
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher, c: &Config) -> Result<Out, String> {
    let cities = city_list(&c.home);
    let raw = fx.json(&url(&cities, c.celsius)).await?;
    let events = parse(&raw, &cities, c.celsius, now_ms());
    if events.is_empty() {
        return Err("Open-Meteo's answer had no current weather".into());
    }
    Ok(Out { events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo() {
        let home = Home { name: "Queens, NYC".into(), lat: 40.68, lon: -73.84, ..Default::default() };
        let cities = city_list(&home);
        let raw = serde_json::json!([
            {"current": {"temperature_2m": 31.6, "apparent_temperature": 24.0, "weather_code": 71, "wind_speed_10m": 12.0, "is_day": 1}},
            {"current": {"temperature_2m": 112.0, "apparent_temperature": 115.0, "weather_code": 0, "wind_speed_10m": 5.0, "is_day": 0}}
        ]);
        let ev = parse(&raw, &cities, false, 5.0);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].title, "32°F snow in Queens, NYC");
        assert!(ev[0].home);
        assert_eq!(ev[0].id, "wx-home");
        assert_eq!(ev[1].level, 3);
        assert!(ev[1].night);
        assert!(url(&cities, false).contains("temperature_unit=fahrenheit"));
        let cold = serde_json::json!({"current": {"temperature_2m": -0.4, "apparent_temperature": -0.2, "weather_code": 3, "wind_speed_10m": 0.0}});
        let ev = parse(&cold, &cities, true, 5.0);
        assert_eq!(ev[0].title, "0°C cloudy in Queens, NYC", "never -0");
        assert!(ev[0].detail.starts_with("Feels like 0°C"), "{}", ev[0].detail);
    }
}
