//! Every live source: what it fetches, how often, and how it turns into pins.
//! Each parser is a plain function so the tests can feed it saved samples.

pub mod hazards;
pub mod kev;
pub mod news;
pub mod nws;
pub mod planes;
pub mod quakes;
pub mod sats;
pub mod storms;
pub mod weather;

use crate::config::Config;
use crate::http::Fetcher;
use globe_core::model::{Event, Plane, SideItem};

/// What one fetch of one source gives back.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub events: Vec<Event>,
    pub side: Vec<SideItem>,
    pub planes: Vec<Plane>,
    /// Satellite orbit data (CelesTrak JSON), turned into positions when the page asks.
    pub sat_json: Vec<String>,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Quakes,
    Hazards,
    Weather,
    News,
    Good,
    Storms,
    Nws,
    Kev,
    Sats,
    Planes,
}

pub const ALL: &[Id] = &[Id::Quakes, Id::Hazards, Id::Weather, Id::News, Id::Good, Id::Storms, Id::Nws, Id::Kev, Id::Sats, Id::Planes];

impl Id {
    pub fn key(self) -> &'static str {
        match self {
            Id::Quakes => "quakes",
            Id::Hazards => "hazards",
            Id::Weather => "weather",
            Id::News => "news",
            Id::Good => "good",
            Id::Storms => "storms",
            Id::Nws => "nws",
            Id::Kev => "kev",
            Id::Sats => "sats",
            Id::Planes => "planes",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Id::Quakes => "Earthquakes (USGS)",
            Id::Hazards => "Fires, storms, volcanoes (NASA EONET)",
            Id::Weather => "World weather (Open-Meteo)",
            Id::News => "World headlines",
            Id::Good => "Good news",
            Id::Storms => "Hurricanes (NOAA NHC)",
            Id::Nws => "Home weather alerts (NWS)",
            Id::Kev => "Exploited bugs (CISA KEV)",
            Id::Sats => "Satellites (CelesTrak)",
            Id::Planes => "Planes (OpenSky)",
        }
    }

    /// How long a fetch stays fresh. OpenSky gives anonymous users about
    /// 400 credits a day and the world view costs 4, so planes wait 20 minutes.
    pub fn ttl_minutes(self) -> u64 {
        match self {
            Id::Quakes => 10,
            Id::Hazards => 30,
            Id::Weather => 30,
            Id::News => 20,
            Id::Good => 60,
            Id::Storms => 30,
            Id::Nws => 15,
            Id::Kev => 360,
            Id::Sats => 360,
            Id::Planes => 20,
        }
    }

    pub fn enabled(self, c: &Config) -> bool {
        match self {
            Id::Planes => c.planes,
            Id::Sats => c.sats,
            _ => true,
        }
    }

    pub async fn fetch(self, f: &Fetcher, c: &Config) -> Result<Out, String> {
        match self {
            Id::Quakes => quakes::fetch(f, c).await,
            Id::Hazards => hazards::fetch(f).await,
            Id::Weather => weather::fetch(f, c).await,
            Id::News => news::fetch(f, &c.news_feeds, false).await,
            Id::Good => news::fetch(f, &c.good_feeds, true).await,
            Id::Storms => storms::fetch(f).await,
            Id::Nws => nws::fetch(f, c).await,
            Id::Kev => kev::fetch(f).await,
            Id::Sats => sats::fetch(f).await,
            Id::Planes => planes::fetch(f).await,
        }
    }
}
