//! Air quality in big cities around the world from Open-Meteo's Air Quality
//! API, which serves the Copernicus Atmosphere Monitoring Service (CAMS)
//! forecasts. Free, no key, non-commercial use, data CC BY 4.0 (labeled like
//! the weather layer). These are model values for the city's grid square,
//! not readings from a sensor, and every card says so.

use crate::config::Config;
use crate::http::Fetcher;
use crate::sources::Out;
use crate::util::{f, now_ms};
use globe_core::model::{Event, Home};
use serde_json::Value;

pub const URL: &str = "https://air-quality-api.open-meteo.com/v1/air-quality";
pub const CREDIT: &str = "Open-Meteo, from Copernicus Atmosphere Monitoring Service (CAMS) forecasts";

/// Cities with large populations or often bad air, on every continent.
pub const CITIES: &[(&str, f64, f64)] = &[
    ("Los Angeles", 34.05, -118.24),
    ("Mexico City", 19.43, -99.13),
    ("Chicago", 41.88, -87.63),
    ("Toronto", 43.65, -79.38),
    ("Bogota", 4.71, -74.07),
    ("Lima", -12.05, -77.04),
    ("Santiago", -33.45, -70.67),
    ("Sao Paulo", -23.55, -46.63),
    ("Buenos Aires", -34.6, -58.38),
    ("London", 51.51, -0.13),
    ("Paris", 48.86, 2.35),
    ("Madrid", 40.42, -3.7),
    ("Berlin", 52.52, 13.41),
    ("Warsaw", 52.23, 21.01),
    ("Rome", 41.9, 12.5),
    ("Istanbul", 41.01, 28.98),
    ("Moscow", 55.76, 37.62),
    ("Cairo", 30.04, 31.24),
    ("Lagos", 6.52, 3.38),
    ("Kinshasa", -4.44, 15.27),
    ("Nairobi", -1.29, 36.82),
    ("Johannesburg", -26.2, 28.05),
    ("Riyadh", 24.71, 46.68),
    ("Tehran", 35.69, 51.39),
    ("Dubai", 25.2, 55.27),
    ("Karachi", 24.86, 67.0),
    ("Lahore", 31.55, 74.34),
    ("Delhi", 28.61, 77.21),
    ("Mumbai", 19.08, 72.88),
    ("Kolkata", 22.57, 88.36),
    ("Dhaka", 23.81, 90.41),
    ("Kathmandu", 27.72, 85.32),
    ("Bangkok", 13.76, 100.5),
    ("Hanoi", 21.03, 105.85),
    ("Jakarta", -6.21, 106.85),
    ("Manila", 14.6, 120.98),
    ("Beijing", 39.9, 116.4),
    ("Shanghai", 31.23, 121.47),
    ("Seoul", 37.57, 126.98),
    ("Tokyo", 35.68, 139.69),
    ("Sydney", -33.87, 151.21),
    ("Auckland", -36.85, 174.76),
];

/// US AQI category words (EPA bands, as listed in Open-Meteo's docs).
pub fn category(aqi: f64) -> &'static str {
    match aqi {
        a if a <= 50.0 => "good",
        a if a <= 100.0 => "moderate",
        a if a <= 150.0 => "unhealthy for sensitive groups",
        a if a <= 200.0 => "unhealthy",
        a if a <= 300.0 => "very unhealthy",
        _ => "hazardous",
    }
}

/// Only hazardous air is loud enough to pop on its own.
pub fn level(aqi: f64) -> u8 {
    match aqi {
        a if a > 300.0 => 2,
        a if a > 150.0 => 1,
        _ => 0,
    }
}

pub fn city_list(home: &Home) -> Vec<(String, f64, f64)> {
    let mut v = vec![(home.name.clone(), home.lat, home.lon)];
    v.extend(CITIES.iter().map(|c| (c.0.to_string(), c.1, c.2)));
    v
}

pub fn url(cities: &[(String, f64, f64)]) -> String {
    let lat: Vec<String> = cities.iter().map(|c| format!("{:.2}", c.1)).collect();
    let lon: Vec<String> = cities.iter().map(|c| format!("{:.2}", c.2)).collect();
    format!("{URL}?latitude={}&longitude={}&current=us_aqi,pm2_5,pm10", lat.join(","), lon.join(","))
}

pub fn parse(raw: &Value, cities: &[(String, f64, f64)], now: f64) -> Vec<Event> {
    let rows: Vec<&Value> = match raw {
        Value::Array(a) => a.iter().collect(),
        other => vec![other],
    };
    rows.iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let city = cities.get(i)?;
            let cur = r.get("current")?;
            let aqi = f(cur, "us_aqi")?.round();
            let word = category(aqi);
            let mut parts = Vec::new();
            if let Some(p) = f(cur, "pm2_5") {
                parts.push(format!("PM2.5 {p:.1} µg/m³"));
            }
            if let Some(p) = f(cur, "pm10") {
                parts.push(format!("PM10 {p:.1} µg/m³"));
            }
            let slug: String = city.0.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
            Some(Event {
                id: format!("air-{}", if i == 0 { "home".to_string() } else { slug }),
                raw: crate::util::raw_json(r),
                kind: "air".into(),
                mood: "weather".into(),
                level: level(aqi),
                title: format!("Air quality {word} in {} (US AQI {aqi})", city.0),
                place: city.0.clone(),
                home: i == 0,
                lat: city.1,
                lon: city.2,
                t: now,
                source: "Open-Meteo (CAMS)".into(),
                link: "https://open-meteo.com/en/docs/air-quality-api".into(),
                value: Some(aqi),
                unit: "AQI".into(),
                why: if level(aqi) > 0 { format!("Air quality {word}") } else { String::new() },
                detail: format!(
                    "US AQI {aqi}, {word}. {} Modelled for this area by CAMS, not a ground sensor reading. {CREDIT}.",
                    if parts.is_empty() { String::new() } else { format!("{}.", parts.join(", ")) }
                ),
                ..Default::default()
            })
        })
        .collect()
}

pub async fn fetch(fx: &Fetcher, c: &Config) -> Result<Out, String> {
    let cities = city_list(&c.home);
    let raw = fx.json(&url(&cities)).await?;
    let events = parse(&raw, &cities, now_ms());
    if events.is_empty() {
        return Err("Open-Meteo's air quality answer had no current values".into());
    }
    Ok(Out { events, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_air_quality() {
        let home = Home { name: "Queens, NYC".into(), lat: 40.68, lon: -73.84, ..Default::default() };
        let cities = city_list(&home);
        // Two real answers from the API (Washington, 1 Nov 2026; Kathmandu, 17 Aug 2026).
        let raw = serde_json::json!([
            {"latitude":38.90001,"longitude":-77.0,"generationtime_ms":0.30875205993652344,"utc_offset_seconds":-18000,"timezone":"America/New_York","timezone_abbreviation":"GMT-5","elevation":20.0,"current_units":{"time":"iso8601","interval":"seconds","us_aqi":"USAQI","pm2_5":"μg/m³","ozone":"μg/m³"},"current":{"time":"2026-11-01T12:00","interval":3600,"us_aqi":87,"pm2_5":6.1,"ozone":74.0}},
            {"latitude":27.700005,"longitude":85.30002,"generationtime_ms":0.22327899932861328,"utc_offset_seconds":20700,"timezone":"Asia/Kathmandu","timezone_abbreviation":"GMT+5:45","elevation":1301.0,"current_units":{"time":"iso8601","interval":"seconds","us_aqi":"USAQI","pm2_5":"μg/m³","pm10":"μg/m³"},"current":{"time":"2026-08-17T09:45","interval":3600,"us_aqi":90,"pm2_5":20.7,"pm10":22.0}}
        ]);
        let ev = parse(&raw, &cities, 5.0);
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].title, "Air quality moderate in Queens, NYC (US AQI 87)");
        assert!(ev[0].home && ev[0].id == "air-home");
        assert_eq!(ev[1].id, "air-los-angeles");
        assert!(ev[1].detail.contains("PM2.5 20.7 µg/m³, PM10 22.0 µg/m³") && ev[1].detail.contains("not a ground sensor"));
        assert_eq!(ev[1].kind, "air");
        assert_eq!(level(320.0), 2);
        assert_eq!(category(151.0), "unhealthy");
        assert!(url(&cities).starts_with("https://air-quality-api.open-meteo.com/v1/air-quality?latitude=40.68,34.05"));
    }
}
