//! The JSON the server sends and the globe reads.
//! Times are milliseconds since 1970 (UTC) so the browser never parses dates.

use std::collections::BTreeMap;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// One pin on the globe.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Event {
    pub id: String,
    /// quake, hazard, storm, weather, news, alert
    pub kind: String,
    /// bad, good, neutral, weather
    pub mood: String,
    /// 0 quiet, 1 worth a look, 2 heads-up, 3 big
    pub level: u8,
    pub title: String,
    pub place: String,
    pub lat: f64,
    pub lon: f64,
    pub t: f64,
    /// Who the item came from, shown on every pin, alert and card (USGS, BBC...).
    pub source: String,
    /// When the server last fetched it from that source.
    pub fetched_at: f64,
    /// Made-up demo data, shown with a SAMPLE badge.
    pub sample: bool,
    pub link: String,
    pub why: String,
    pub detail: String,
    pub value: Option<f64>,
    pub unit: String,
    pub icon: String,
    pub night: bool,
    pub home: bool,
}

/// A satellite with where it is over the next while: [time ms, lat, lon].
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Sat {
    pub id: u64,
    pub name: String,
    pub alt_km: f64,
    pub source: String,
    pub fetched_at: f64,
    pub track: Vec<[f64; 3]>,
}

/// A plane from OpenSky, as last reported.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Plane {
    pub cs: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
    pub hdg: f64,
    pub alt_m: f64,
    pub speed_ms: f64,
}

/// A row in a side panel that has no place on the map (cyber bugs, home alerts).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct SideItem {
    pub id: String,
    pub kind: String,
    pub level: u8,
    pub title: String,
    pub sub: String,
    pub t: f64,
    pub source: String,
    pub fetched_at: f64,
    pub sample: bool,
    pub link: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct SourceStatus {
    pub label: String,
    /// loading, ok, stale, error, off
    pub status: String,
    pub updated_at: f64,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Home {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct GlobeData {
    pub generated_at: f64,
    pub demo: bool,
    pub home: Home,
    /// [lat, lon] of the point under the sun.
    pub sun: [f64; 2],
    pub events: Vec<Event>,
    pub sats: Vec<Sat>,
    pub planes: Vec<Plane>,
    pub planes_at: f64,
    pub side: Vec<SideItem>,
    pub counts: BTreeMap<String, u32>,
    /// The few ids that may pop when the page opens.
    pub alerts: Vec<String>,
    pub sources: BTreeMap<String, SourceStatus>,
    /// Earth pictures the server has saved: "day", "night".
    pub textures: Vec<String>,
}
