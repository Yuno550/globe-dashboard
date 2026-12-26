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
    pub link: String,
    pub why: String,
    pub detail: String,
    pub value: Option<f64>,
    pub unit: String,
    pub icon: String,
    pub night: bool,
    pub home: bool,
    /// The words that made a headline good or bad, shown on its card.
    pub words: Vec<String>,
    /// Its feed is failing, so this is the last good copy.
    pub stale: bool,
    /// The item as the source sent it. Kept on the server for the Raw payload
    /// view and never sent with the globe data.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub raw: String,
}

/// A satellite with where it is over the next while: [time ms, lat, lon].
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Sat {
    pub id: u64,
    pub name: String,
    /// stations, brightest, weather, navigation, science, imaging
    pub group: String,
    pub alt_km: f64,
    pub source: String,
    pub fetched_at: f64,
    pub track: Vec<[f64; 3]>,
}

/// A plane as last reported (adsb.lol, or OpenSky when turned on).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Plane {
    /// Transponder code (ICAO hex), used for the Raw payload view.
    pub id: String,
    pub cs: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
    pub hdg: f64,
    pub alt_m: f64,
    pub speed_ms: f64,
    /// Transponder squawk code (four digits), when the plane sends one.
    pub sqk: String,
    /// Flagged as military in the open aircraft database.
    pub mil: bool,
    /// Aircraft type code as the feed sends it (ICAO designator, "B738"); picks the 3D model.
    pub typ: String,
    /// ADS-B emitter category as the feed sends it ("A3"); the model when the type is unknown.
    pub cat: String,
    /// Navigation accuracy the plane itself reports (ADS-B NACp, 0 to 11, 8 and up is good),
    /// for the GPS interference layer. None when it sent none or its position was not its own.
    pub nac_p: Option<u8>,
}

/// What an emergency squawk code means, for the three codes that have one.
pub fn squawk_meaning(sqk: &str) -> Option<&'static str> {
    match sqk {
        "7500" => Some("hijack code"),
        "7600" => Some("radio failure"),
        "7700" => Some("general emergency"),
        _ => None,
    }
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
    pub link: String,
    pub detail: String,
    /// Mood words for security headlines.
    pub words: Vec<String>,
    pub stale: bool,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub raw: String,
}

/// One feed's health, for the Sources list and the Feed Health panel.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct SourceStatus {
    pub label: String,
    /// loading, ok, stale, error, off
    pub status: String,
    pub updated_at: f64,
    pub note: String,
    /// world, sky, cyber, home
    pub group: String,
    pub license: String,
    pub license_url: String,
    /// The address the last good fetch came from (main or backup).
    pub url: String,
    pub backup: String,
    pub latency_ms: f64,
    /// Failures in a row, and the breaker's state: closed, open, half-open.
    pub fails: u32,
    pub breaker: String,
    /// When the next try is due.
    pub next_at: f64,
    pub ttl_s: f64,
    /// Data loaded from the disk cache at start-up, not fetched yet this run.
    pub cached: bool,
    /// Off by default; turned on in .env.
    pub optin: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Home {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Show distances in miles (UNITS is not "celsius").
    pub miles: bool,
}

impl Home {
    /// No home at all, as in a saved .globe file (they are made to be shared).
    pub fn is_unset(&self) -> bool {
        self.name.is_empty() && self.lat == 0.0 && self.lon == 0.0
    }
}

/// A ship's last AIS report (Fintraffic Digitraffic by default).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Ship {
    /// MMSI number.
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Speed over ground in knots, course and heading in degrees.
    pub sog: f64,
    pub cog: f64,
    pub hdg: f64,
    pub t: f64,
    /// cargo, tanker, passenger, fishing, tug, pleasure, other
    pub kind: String,
    pub dest: String,
    pub source: String,
}

/// A bus or train position (NYC subway, Boston buses; both opt-in).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Vehicle {
    pub id: String,
    pub system: String,
    pub route: String,
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    pub brg: f64,
    pub t: f64,
    pub status: String,
}

/// A place from OpenStreetMap (airport, power plant, hospital...).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Poi {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// An internet radio station with a known location (Radio Browser, opt-in).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Radio {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub country: String,
    pub tags: String,
    /// The station's own https page, when it has one.
    pub link: String,
}

/// A bike share station and what it held when it last reported. Thousands are sent at
/// once, so each travels as a plain list (`BikeRow`), a bit over half the size.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(from = "BikeRow", into = "BikeRow"))]
pub struct BikeStation {
    /// "<system key>-<the system's own station id>"
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub bikes: u32,
    /// Free places to park a bike, when the system says.
    pub docks: Option<u32>,
    /// False while the station is closed for renting.
    pub renting: bool,
    pub t: f64,
}

/// id, name, lat, lon, bikes, docks, renting, last report (whole seconds since 1970)
#[cfg(feature = "serde")]
type BikeRow = (String, String, f64, f64, u32, Option<u32>, bool, u64);

#[cfg(feature = "serde")]
impl From<BikeRow> for BikeStation {
    fn from((id, name, lat, lon, bikes, docks, renting, secs): BikeRow) -> Self {
        Self { id, name, lat, lon, bikes, docks, renting, t: secs as f64 * 1000.0 }
    }
}

#[cfg(feature = "serde")]
impl From<BikeStation> for BikeRow {
    fn from(b: BikeStation) -> Self {
        (b.id, b.name, b.lat, b.lon, b.bikes, b.docks, b.renting, (b.t / 1000.0) as u64)
    }
}

/// Who runs a set of bike share stations, and the license their feed names.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct BikeSystem {
    pub key: String,
    pub name: String,
    pub city: String,
    pub license: String,
    pub license_url: String,
    pub site: String,
}

/// A wild animal somebody recorded on iNaturalist under an open license.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Sighting {
    /// iNaturalist's number for the record.
    pub id: String,
    /// The common name; may be empty.
    pub name: String,
    /// The scientific name.
    pub species: String,
    /// Bird, Mammal, Insect...
    pub group: String,
    /// Rounded to about 1 km.
    pub lat: f64,
    pub lon: f64,
    /// "2026-12-24": the day only.
    pub day: String,
    /// Who to credit, where the license asks for it.
    pub credit: String,
    pub license: String,
    pub license_url: String,
}

/// A hurricane's forecast cone (outline) and track points.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Cone {
    pub storm: String,
    pub name: String,
    /// [lat, lon] around the cone.
    pub ring: Vec<[f64; 2]>,
}

/// The outline of a piece of airspace.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Area {
    /// prohibited or restricted
    pub kind: String,
    pub name: String,
    /// [lat, lon] around the area.
    pub ring: Vec<[f64; 2]>,
}

/// Surface wind on a coarse world grid. u is toward the east, v toward the north, m/s.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Wind {
    pub at: f64,
    pub lat0: f64,
    pub lon0: f64,
    pub step: f64,
    pub nlat: usize,
    pub nlon: usize,
    pub u: Vec<f32>,
    pub v: Vec<f32>,
}

/// One pass of a satellite over home.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Pass {
    pub sat: u64,
    pub name: String,
    pub group: String,
    pub rise: f64,
    pub peak: f64,
    pub set: f64,
    /// Highest point above the horizon in degrees, and compass bearings.
    pub max_el: f64,
    pub az_rise: f64,
    pub az_set: f64,
    /// Can it be seen: "yes", or why not: "day", "shadow", "faint" (passes.rs). Empty in older files.
    pub see: String,
    /// When it can be seen (ms), and where it stands at the best of those moments.
    pub see_from: f64,
    pub see_to: f64,
    pub see_at: f64,
    pub see_el: f64,
    pub see_az: f64,
}

/// One line of an incident dossier's timeline.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct DossierItem {
    pub t: f64,
    /// event, news, plane, ship, radio, quake...
    pub kind: String,
    pub text: String,
    /// Opens the item: "event:ID", "plane:ID", "ship:ID".
    pub open: String,
    pub km: f64,
}

/// Everything near a big incident, linked into one timeline.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct Dossier {
    pub id: String,
    pub title: String,
    pub lat: f64,
    pub lon: f64,
    pub km: f64,
    pub counts: BTreeMap<String, u32>,
    pub items: Vec<DossierItem>,
}

/// What the rain radar picture covers: west, south, east, north in degrees.
pub const RADAR_BOX: [f64; 4] = [-178.0, 10.0, -56.0, 71.0];

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize), serde(default))]
pub struct GlobeData {
    pub generated_at: f64,
    /// When this data was recorded from the live feeds, if it is a recording
    /// played back (PLAY_FROM); 0 when it is live.
    pub recorded_at: f64,
    /// True when the close-up 3D map (streets, buildings, terrain) can be served.
    pub city3d: bool,
    /// True when the server may ask for directions (DIRECTIONS, opt-in; route.rs).
    pub directions: bool,
    pub home: Home,
    /// [lat, lon] of the point under the sun.
    pub sun: [f64; 2],
    pub events: Vec<Event>,
    pub sats: Vec<Sat>,
    pub planes: Vec<Plane>,
    pub planes_at: f64,
    pub planes_source: String,
    pub side: Vec<SideItem>,
    pub counts: BTreeMap<String, u32>,
    /// The few ids that may pop when the page opens.
    pub alerts: Vec<String>,
    pub sources: BTreeMap<String, SourceStatus>,
    /// Earth pictures the server has saved: "day", "night".
    pub textures: Vec<String>,
    pub ships: Vec<Ship>,
    pub ships_at: f64,
    pub ships_source: String,
    /// Lightning flashes: [time ms, lat, lon].
    pub strikes: Vec<[f64; 3]>,
    pub strikes_at: f64,
    pub vehicles: Vec<Vehicle>,
    pub pois: Vec<Poi>,
    pub radios: Vec<Radio>,
    pub cones: Vec<Cone>,
    pub perimeters: Vec<Cone>,
    pub airspace: Vec<Area>,
    pub bikes: Vec<BikeStation>,
    pub bike_systems: Vec<BikeSystem>,
    pub sightings: Vec<Sighting>,
    pub wind: Option<Wind>,
    /// Next passes over home for space stations and the brightest satellites.
    pub passes: Vec<Pass>,
    pub dossiers: Vec<Dossier>,
    /// Times (ms) of the saved cloud pictures, oldest first; the picture is /tex/clouds-<ms>.
    pub clouds: Vec<f64>,
    /// Time (ms) of the saved rain radar picture, 0 when there is none; the picture is /tex/radar-<ms>.
    pub radar: f64,
}
