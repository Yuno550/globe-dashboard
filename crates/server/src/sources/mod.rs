//! The feed registry: every live source, where it comes from (main and backup
//! address), how often, its license, and how it turns into pins.
//! Each parser is a plain function so the tests can feed it saved samples.

pub mod adsb;
pub mod air;
pub mod airspace;
pub mod ais;
pub mod aurora;
pub mod avwx;
pub mod bikes;
pub mod buoys;
pub mod cables;
pub mod cameras;
pub mod cameras2;
pub mod cameras3;
pub mod cap;
pub mod dams;
pub mod eccc;
pub mod epss;
pub mod floods;
pub mod gdelt;
pub mod geonet;
pub mod hazards;
pub mod hibp;
pub mod jtwc;
pub mod kev;
pub mod launches;
pub mod lightning;
pub mod lightning_eu;
pub mod ndov;
pub mod news;
pub mod nvd;
pub mod nws;
pub mod opensky;
pub mod osm;
pub mod perimeters;
pub mod quakes;
pub mod radar;
pub mod radio;
pub mod rivers;
pub mod sats;
pub mod secnews;
pub mod ships;
pub mod ships_no;
pub mod spc;
pub mod storms;
pub mod trains;
pub mod transit;
pub mod transit_open;
pub mod transit_world;
pub mod tsunami;
pub mod volcanoes;
pub mod weather;
pub mod wildlife;
pub mod wind;
pub mod wrecks;
pub mod wxwarn;

use crate::config::Config;
use crate::http::Fetcher;
use crate::state::Store;
use globe_core::model::{Area, BikeStation, BikeSystem, Cone, Event, Plane, Poi, Radio, Ship, SideItem, Sighting, Vehicle, Wind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What one fetch of one source gives back.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Out {
    pub events: Vec<Event>,
    pub side: Vec<SideItem>,
    pub planes: Vec<Plane>,
    /// Satellite orbit data (CelesTrak JSON), turned into positions when the page asks.
    pub sat_json: Vec<String>,
    /// Extra facts keyed by id (EPSS and CVSS scores keyed by CVE).
    pub tags: BTreeMap<String, String>,
    /// Raw items keyed by pin id, for the Raw payload view.
    pub raw: BTreeMap<String, String>,
    pub note: String,
    /// The address the data came from, when a feed has more than one.
    pub url: String,
    pub ships: Vec<Ship>,
    /// Lightning flashes: [time ms, lat, lon].
    pub strikes: Vec<[f64; 3]>,
    pub vehicles: Vec<Vehicle>,
    pub pois: Vec<Poi>,
    pub radios: Vec<Radio>,
    /// Public road cameras; their pictures go through /cam/<id>.
    pub cameras: Vec<cameras::Camera>,
    pub cones: Vec<Cone>,
    /// Wildfire outlines.
    pub perimeters: Vec<Cone>,
    /// Prohibited and restricted airspace.
    pub airspace: Vec<Area>,
    pub bikes: Vec<BikeStation>,
    pub bike_systems: Vec<BikeSystem>,
    /// Large US dams, sent by /api/dams and not with the globe's data.
    pub dams: Vec<globe_core::infra::Dam>,
    /// Undersea cables beside the shipped copy, as its rows; sent by /api/cables.
    pub cables: Vec<String>,
    pub sightings: Vec<Sighting>,
    /// Airport weather and flight hazard areas, sent by /api/avwx.
    pub metars: Vec<globe_core::avwx::Metar>,
    pub air_hazards: Vec<globe_core::avwx::AirHazard>,
    /// The lists of the layers in hazmap.rs, sent by /api/hazmap/<key>.
    pub reports: Vec<globe_core::hazmap::Report>,
    /// What the reports are made of, and the files it was read from (gdelt.rs).
    pub coded: Vec<gdelt::Coded>,
    pub coded_files: Vec<i64>,
    pub wrecks: Vec<globe_core::hazmap::Wreck>,
    pub zones: Vec<globe_core::hazmap::Zone>,
    pub wind: Option<Wind>,
    /// Time (ms) of the saved rain radar picture; 0 for every other feed.
    pub radar: f64,
}

/// Everything a fetch may need.
#[derive(Clone)]
pub struct Ctx {
    pub fx: Fetcher,
    pub cfg: Config,
    pub store: Arc<Store>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Id {
    Quakes,
    Hazards,
    Weather,
    Nws,
    Storms,
    News,
    Good,
    Sats,
    Planes,
    OpenSky,
    Kev,
    Epss,
    Nvd,
    Hibp,
    SecNews,
    Ships,
    Lightning,
    Wind,
    Osm,
    Subway,
    Buses,
    Radio,
    Floods,
    CanadaAlerts,
    Typhoons,
    Tsunami,
    Air,
    ShipsNorway,
    TrainsFinland,
    TransitNl,
    CamTfl,
    CamFinland,
    CamDriveBc,
    CamNsw,
    CamCalgary,
    CamToronto,
    CamHongKong,
    CamIceland,
    CamNorway,
    CamSpain,
    CamSingapore,
    CamCaltrans,
    CamWsdot,
    CamAustin,
    CamNyc,
    CamIowa,
    CamIllinois,
    CamYork,
    CamSurrey,
    CamNewfoundland,
    Aurora,
    Buoys,
    VolcanoesUs,
    VolcanoesNz,
    QuakesNz,
    RiversUs,
    FloodsUk,
    TransitSeq,
    TransitNorway,
    TransitHelsinki,
    TransitAdelaide,
    TransitCalgary,
    TransitHalifax,
    TransitNdov,
    CamLuxembourg,
    CamGeneva,
    CamLyon,
    CamNebraska,
    AlertsNorway,
    AlertsSweden,
    AlertsFinland,
    AlertsGermany,
    AlertsAustria,
    AlertsSpain,
    LightningFmi,
    LightningDmi,
    CamGeonet,
    CamUsgs,
    FirePerimeters,
    Radar,
    Airspace,
    Launches,
    Bikes,
    Dams,
    CablesUs,
    CablesEu,
    Wildlife,
    Metars,
    AirHazards,
    Conflict,
    WrecksWikidata,
    WrecksEmodnet,
    StormOutlook,
    AlertsUs,
}

pub const ALL: &[Id] = &[
    Id::Quakes,
    Id::Hazards,
    Id::Weather,
    Id::Nws,
    Id::Storms,
    Id::News,
    Id::Good,
    Id::Sats,
    Id::Planes,
    Id::OpenSky,
    Id::Kev,
    Id::Epss,
    Id::Nvd,
    Id::Hibp,
    Id::SecNews,
    Id::Ships,
    Id::Lightning,
    Id::Wind,
    Id::Osm,
    Id::Subway,
    Id::Buses,
    Id::Radio,
    Id::Floods,
    Id::CanadaAlerts,
    Id::Typhoons,
    Id::Tsunami,
    Id::Air,
    Id::ShipsNorway,
    Id::TrainsFinland,
    Id::TransitNl,
    Id::CamTfl,
    Id::CamFinland,
    Id::CamDriveBc,
    Id::CamNsw,
    Id::CamCalgary,
    Id::CamToronto,
    Id::CamHongKong,
    Id::CamIceland,
    Id::CamNorway,
    Id::CamSpain,
    Id::CamSingapore,
    Id::CamCaltrans,
    Id::CamWsdot,
    Id::CamAustin,
    Id::CamNyc,
    Id::CamIowa,
    Id::CamIllinois,
    Id::CamYork,
    Id::CamSurrey,
    Id::CamNewfoundland,
    Id::Aurora,
    Id::Buoys,
    Id::VolcanoesUs,
    Id::VolcanoesNz,
    Id::QuakesNz,
    Id::RiversUs,
    Id::FloodsUk,
    Id::TransitSeq,
    Id::TransitNorway,
    Id::TransitHelsinki,
    Id::TransitAdelaide,
    Id::TransitCalgary,
    Id::TransitHalifax,
    Id::TransitNdov,
    Id::CamLuxembourg,
    Id::CamGeneva,
    Id::CamLyon,
    Id::CamNebraska,
    Id::AlertsNorway,
    Id::AlertsSweden,
    Id::AlertsFinland,
    Id::AlertsGermany,
    Id::AlertsAustria,
    Id::AlertsSpain,
    Id::LightningFmi,
    Id::LightningDmi,
    Id::CamGeonet,
    Id::CamUsgs,
    Id::FirePerimeters,
    Id::Radar,
    Id::Airspace,
    Id::Launches,
    Id::Bikes,
    Id::Dams,
    Id::CablesUs,
    Id::CablesEu,
    Id::Wildlife,
    Id::Metars,
    Id::AirHazards,
    Id::Conflict,
    Id::WrecksWikidata,
    Id::WrecksEmodnet,
    Id::StormOutlook,
    Id::AlertsUs,
];

/// The registry row for one feed.
pub struct Info {
    pub key: &'static str,
    pub label: &'static str,
    /// world, sky, cyber, home
    pub group: &'static str,
    /// How long a good fetch stays fresh.
    pub ttl_s: u64,
    /// First wait after a failure, and the longest wait.
    pub retry_s: u64,
    pub max_retry_s: u64,
    /// Failures in a row before the breaker rests the feed.
    pub open_after: u32,
    pub license: &'static str,
    pub license_url: &'static str,
    /// Shown in Feed Health; feeds with several addresses show the first.
    pub main: &'static str,
    pub backup: &'static str,
    /// Off unless turned on in .env.
    pub optin: bool,
    /// A manual refresh also fetches this feed now.
    pub refreshable: bool,
    /// Heavy feeds only fetch while a page has asked for data in the last 15 minutes.
    pub watched_only: bool,
}

const PD_US: &str = "US public domain";
const NASA_POLICY: &str = "https://www.earthdata.nasa.gov/learn/use-data/data-use-policy";
const NWS_TERMS: &str = "https://www.weather.gov/disclaimer";
const PUBLISHER: &str = "Publisher's own terms; headline and link only";
/// Kystverket's open AIS stream did not answer from CI, so it waits for SHIPS_NORWAY=true.
const SHIPS_NORWAY_OPTIN: bool = true;
/// The NDOV KV6 stream answers from outside the Netherlands and GOVI names CC0 for ND-OV
/// data, but no license line sits on the best-effort stream itself and GOVI's FAQ says its
/// data streams come after signing up and signing its user agreement, so it waits for
/// TRANSIT_NDOV=true.
const NDOV_OPTIN: bool = true;

impl Id {
    pub fn info(self) -> Info {
        let base = Info {
            key: "",
            label: "",
            group: "world",
            ttl_s: 1800,
            retry_s: 60,
            max_retry_s: 1800,
            open_after: 3,
            license: "",
            license_url: "",
            main: "",
            backup: "",
            optin: false,
            refreshable: true,
            watched_only: false,
        };
        if let Some(c) = cameras::feed(self) {
            return Info {
                key: c.key,
                label: c.label,
                group: "cameras",
                ttl_s: 10_800,
                retry_s: 900,
                max_retry_s: 21_600,
                license: c.license,
                license_url: c.license_url,
                main: c.list,
                optin: c.gate != cameras::Gate::Open,
                refreshable: false,
                ..base
            };
        }
        if let Some(t) = transit_world::feed(self) {
            return Info {
                key: t.key,
                label: t.label,
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: t.license,
                license_url: t.terms,
                main: t.url,
                watched_only: true,
                ..base
            };
        }
        match self {
            Id::Quakes => Info {
                key: "quakes",
                label: "Earthquakes (USGS)",
                ttl_s: 600,
                license: PD_US,
                license_url: "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits",
                main: quakes::URL,
                ..base
            },
            Id::Hazards => Info {
                key: "hazards",
                label: "Fires, storms, volcanoes (NASA EONET)",
                license: "NASA open data, no restrictions",
                license_url: NASA_POLICY,
                main: hazards::URL,
                ..base
            },
            Id::Weather => Info {
                key: "weather",
                label: "World weather (Open-Meteo)",
                license: "CC BY 4.0 data; free API is for non-commercial use",
                license_url: "https://open-meteo.com/en/license",
                main: "https://api.open-meteo.com/v1/forecast",
                ..base
            },
            Id::Nws => Info {
                key: "nws",
                label: "Home weather alerts (NWS)",
                group: "home",
                ttl_s: 900,
                license: PD_US,
                license_url: NWS_TERMS,
                main: "https://api.weather.gov/alerts/active",
                ..base
            },
            Id::Storms => {
                Info { key: "storms", label: "Hurricanes (NOAA NHC)", license: PD_US, license_url: NWS_TERMS, main: storms::URL, ..base }
            }
            Id::News => Info {
                key: "news",
                label: "World headlines (BBC, NPR, Al Jazeera, Guardian)",
                ttl_s: 1200,
                license: PUBLISHER,
                main: "https://feeds.bbci.co.uk/news/world/rss.xml",
                ..base
            },
            Id::Good => Info {
                key: "good",
                label: "Good news (Good News Network, Positive News)",
                ttl_s: 3600,
                license: PUBLISHER,
                main: "https://www.goodnewsnetwork.org/feed/",
                ..base
            },
            Id::Sats => Info {
                key: "sats",
                label: "Satellites (CelesTrak)",
                group: "sky",
                ttl_s: 21_600,
                // CelesTrak asks callers to stop at the first error and wait at least 15 minutes.
                retry_s: 1800,
                max_retry_s: 21_600,
                open_after: 1,
                license: "Free to use; follow the CelesTrak usage policy",
                license_url: "https://celestrak.org/usage-policy.php",
                main: "https://celestrak.org/NORAD/elements/gp.php",
                refreshable: false,
                ..base
            },
            Id::Planes => Info {
                key: "planes",
                label: "Planes (adsb.lol)",
                group: "sky",
                ttl_s: 120,
                retry_s: 120,
                license: "ODbL 1.0",
                license_url: "https://opendatacommons.org/licenses/odbl/1-0/",
                main: "https://api.adsb.lol/v2/point",
                ..base
            },
            Id::OpenSky => Info {
                key: "opensky",
                label: "Planes, worldwide (OpenSky, opt-in)",
                group: "sky",
                ttl_s: 1200,
                retry_s: 600,
                license: "Non-commercial use only; OpenSky terms",
                license_url: "https://opensky-network.org/about/terms-of-use",
                main: opensky::URL,
                optin: true,
                ..base
            },
            Id::Kev => Info {
                key: "kev",
                label: "Exploited bugs (CISA KEV)",
                group: "cyber",
                ttl_s: 86_400,
                retry_s: 900,
                max_retry_s: 21_600,
                license: "US public domain (GitHub mirror: CC0)",
                license_url: "https://github.com/cisagov/kev-data",
                main: kev::URL,
                backup: kev::MIRROR,
                // Once a day is plenty; a manual refresh never refetches it.
                refreshable: false,
                ..base
            },
            Id::Epss => Info {
                key: "epss",
                label: "Exploit chance (FIRST EPSS)",
                group: "cyber",
                ttl_s: 43_200,
                retry_s: 900,
                license: "Free public use; FIRST asks for credit",
                license_url: "https://www.first.org/epss/",
                main: epss::URL,
                refreshable: false,
                ..base
            },
            Id::Nvd => Info {
                key: "nvd",
                label: "Bug severity (NIST NVD)",
                group: "cyber",
                ttl_s: 600,
                retry_s: 300,
                license: "US government; uses the NVD API but is not endorsed or certified by the NVD",
                license_url: "https://nvd.nist.gov/developers/terms-of-use",
                main: nvd::URL,
                refreshable: false,
                ..base
            },
            Id::Hibp => Info {
                key: "hibp",
                label: "Latest data breach (Have I Been Pwned)",
                group: "cyber",
                ttl_s: 3600,
                retry_s: 600,
                license: "CC BY 4.0, with a visible link to haveibeenpwned.com",
                license_url: "https://haveibeenpwned.com/API/v3",
                main: hibp::URL,
                ..base
            },
            Id::SecNews => Info {
                key: "secnews",
                label: "Security news (BleepingComputer, Krebs, The Hacker News)",
                group: "cyber",
                ttl_s: 1800,
                license: PUBLISHER,
                main: secnews::FEEDS[0].1,
                ..base
            },
            Id::Ships => Info {
                key: "ships",
                label: "Ships, Baltic Sea (Fintraffic Digitraffic)",
                group: "sky",
                ttl_s: 180,
                retry_s: 120,
                license: "CC BY 4.0, source: Fintraffic / digitraffic.fi",
                license_url: "https://www.digitraffic.fi/en/terms-of-service/",
                main: ships::URL,
                backup: ships::VESSELS,
                watched_only: true,
                ..base
            },
            Id::Lightning => Info {
                key: "lightning",
                label: "Lightning, Americas (NOAA GOES GLM)",
                group: "sky",
                ttl_s: 300,
                retry_s: 300,
                license: PD_US,
                license_url: "https://registry.opendata.aws/noaa-goes/",
                main: lightning::URL,
                backup: "https://noaa-goes18.s3.amazonaws.com/",
                watched_only: true,
                ..base
            },
            Id::LightningFmi => Info {
                key: "lightning-fmi",
                label: "Lightning, Northern Europe (FMI)",
                group: "sky",
                ttl_s: 300,
                retry_s: 300,
                license: "CC BY 4.0, source: Finnish Meteorological Institute (FMI) open data",
                license_url: lightning_eu::FMI_LICENSE,
                main: lightning_eu::FMI_WFS,
                watched_only: true,
                ..base
            },
            Id::LightningDmi => Info {
                key: "lightning-dmi",
                label: "Lightning, Denmark and nearby seas (DMI)",
                group: "sky",
                ttl_s: 300,
                retry_s: 300,
                license: "CC BY 4.0, source: Danish Meteorological Institute (DMI) open data",
                license_url: lightning_eu::DMI_LICENSE,
                main: lightning_eu::DMI_API,
                watched_only: true,
                ..base
            },
            Id::Wind => Info {
                key: "wind",
                label: "Wind (Open-Meteo)",
                ttl_s: 10_800,
                retry_s: 600,
                license: "CC BY 4.0 data; free API is for non-commercial use",
                license_url: "https://open-meteo.com/en/license",
                main: wind::URL,
                ..base
            },
            Id::FirePerimeters => Info {
                key: "fire-perimeters",
                label: "US wildfire outlines (NIFC, opt-in)",
                ttl_s: 1800,
                retry_s: 600,
                max_retry_s: 21_600,
                license: "US interagency data; the layer states no license, so opt-in",
                license_url: perimeters::TERMS,
                main: perimeters::URL,
                optin: true,
                watched_only: true,
                ..base
            },
            Id::Radar => Info {
                key: "radar",
                label: "Rain radar, US (NOAA NWS, MRMS)",
                group: "sky",
                ttl_s: 600,
                retry_s: 120,
                license: PD_US,
                license_url: NWS_TERMS,
                main: radar::SERVICE,
                watched_only: true,
                ..base
            },
            Id::Airspace => Info {
                key: "airspace",
                label: "Prohibited and restricted airspace, US (FAA)",
                ttl_s: 86_400,
                retry_s: 300,
                max_retry_s: 21_600,
                license: "FAA: \"The data provided is for public use.\"",
                license_url: airspace::TERMS,
                main: airspace::URL,
                refreshable: false,
                ..base
            },
            Id::Launches => Info {
                key: "launches",
                label: "Upcoming rocket launches (Launch Library 2)",
                // 15 requests an hour without a key, shared by everyone on this address.
                ttl_s: 14_400,
                retry_s: 1800,
                max_retry_s: 21_600,
                license: "The Space Devs: free to use \"in any way, shape, or form\"",
                license_url: launches::TERMS,
                main: launches::URL,
                refreshable: false,
                ..base
            },
            Id::Bikes => Info {
                key: "bikes",
                label: "Bike share stations (GBFS, openly licensed systems)",
                ttl_s: 300,
                retry_s: 300,
                license: "Open license named in each system's own feed: ODbL 1.0, CC BY 4.0, CC0 1.0 or Licence Ouverte",
                license_url: bikes::TERMS,
                main: bikes::MAIN,
                watched_only: true,
                ..base
            },
            Id::Dams => Info {
                key: "dams",
                label: "Large dams, US (National Inventory of Dams)",
                // The inventory changes a few times a year.
                ttl_s: 604_800,
                retry_s: 600,
                max_retry_s: 86_400,
                license: "US public domain; USDOT BTS: \"This work is available for unrestricted public use.\"",
                license_url: dams::TERMS,
                main: dams::URL,
                refreshable: false,
                ..base
            },
            Id::CablesUs => Info {
                key: "cables_us",
                label: "Undersea cables on US charts (NOAA)",
                // Charts change weekly, cables rarely.
                ttl_s: 604_800,
                retry_s: 300,
                max_retry_s: 86_400,
                license: "US public domain; NOAA: \"You may download, use, and redistribute them without restriction\"",
                license_url: cables::US_TERMS,
                main: cables::US_MAIN,
                refreshable: false,
                ..base
            },
            Id::CablesEu => Info {
                key: "cables_eu",
                label: "Undersea cables, Europe (EMODnet Human Activities)",
                // Updated once a year.
                ttl_s: 604_800,
                retry_s: 300,
                max_retry_s: 86_400,
                license: "CC BY 4.0; opt-in, because it is unclear whether it may be mixed with OpenStreetMap's cables (ODbL)",
                license_url: cables::EU_TERMS,
                main: cables::EU_MAIN,
                optin: true,
                refreshable: false,
                ..base
            },
            Id::Wildlife => Info {
                key: "wildlife",
                label: "Wildlife sightings (iNaturalist, openly licensed records)",
                // Five requests per refresh, 2 seconds apart.
                ttl_s: 3600,
                retry_s: 1800,
                max_retry_s: 21_600,
                license: "Each record's own license: CC0 1.0, CC BY 4.0 or CC BY-SA 4.0",
                license_url: wildlife::TERMS,
                main: wildlife::API,
                refreshable: false,
                watched_only: true,
                ..base
            },
            Id::Metars => Info {
                key: "metar",
                label: "Airport weather reports, worldwide (NOAA Aviation Weather Center)",
                // The file is made anew every minute; most airports report once an hour.
                ttl_s: 600,
                retry_s: 120,
                license: PD_US,
                license_url: avwx::TERMS,
                main: avwx::METARS,
                watched_only: true,
                ..base
            },
            Id::AirHazards => Info {
                key: "avhaz",
                label: "Flight hazard areas: SIGMET, G-AIRMET (NOAA Aviation Weather Center)",
                ttl_s: 600,
                retry_s: 120,
                license: PD_US,
                license_url: avwx::TERMS,
                main: avwx::SIGMETS,
                watched_only: true,
                ..base
            },
            Id::Conflict => Info {
                key: "conflict",
                label: "Conflict reports, machine-coded (GDELT)",
                // A new file every 15 minutes, about 30 KB.
                ttl_s: 900,
                retry_s: 300,
                max_retry_s: 21_600,
                license: "GDELT: \"available for unlimited and unrestricted use\", with a citation and a link",
                license_url: gdelt::TERMS,
                main: gdelt::LATEST,
                watched_only: true,
                ..base
            },
            Id::WrecksWikidata => Info {
                key: "wrecks",
                label: "Shipwrecks (Wikidata)",
                // One question of about 13 MB, once a week.
                ttl_s: 604_800,
                retry_s: 1800,
                max_retry_s: 86_400,
                license: "CC0 1.0",
                license_url: wrecks::WD_TERMS,
                main: wrecks::WD_API,
                refreshable: false,
                ..base
            },
            Id::WrecksEmodnet => Info {
                key: "wrecks_eu",
                label: "Shipwrecks, Europe (EMODnet Human Activities)",
                ttl_s: 604_800,
                retry_s: 600,
                max_retry_s: 86_400,
                license: "CC BY 4.0",
                license_url: "https://creativecommons.org/licenses/by/4.0/",
                main: wrecks::EU_MAIN,
                refreshable: false,
                ..base
            },
            Id::StormOutlook => Info {
                key: "storm_outlook",
                label: "Storm outlook, US (NOAA SPC)",
                ttl_s: 1800,
                retry_s: 300,
                license: PD_US,
                license_url: NWS_TERMS,
                main: spc::URL,
                watched_only: true,
                ..base
            },
            Id::AlertsUs => Info {
                key: "alerts_us",
                label: "Weather alert areas, US (NOAA NWS)",
                ttl_s: 300,
                retry_s: 300,
                license: PD_US,
                license_url: NWS_TERMS,
                main: nws::US_URL,
                watched_only: true,
                ..base
            },
            Id::Osm => Info {
                key: "osm",
                label: "Places near home (OpenStreetMap via Overpass)",
                group: "home",
                ttl_s: 604_800,
                retry_s: 3600,
                max_retry_s: 86_400,
                license: "ODbL 1.0, © OpenStreetMap contributors",
                license_url: "https://www.openstreetmap.org/copyright",
                main: osm::URL,
                refreshable: false,
                ..base
            },
            Id::Subway => Info {
                key: "subway",
                label: "NYC subway (MTA, opt-in)",
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: "MTA's own terms (free); not an open license, so opt-in",
                license_url: transit::MTA_TERMS,
                main: "https://api-endpoint.mta.info/",
                backup: transit::MTA_STATIONS,
                optin: true,
                watched_only: true,
                ..base
            },
            Id::Buses => Info {
                key: "buses",
                label: "Boston buses (MBTA, opt-in)",
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: "MassDOT developer license (free); not an open license, so opt-in",
                license_url: transit::MBTA_TERMS,
                main: transit::MBTA_URL,
                optin: true,
                watched_only: true,
                ..base
            },
            Id::Radio => Info {
                key: "radio",
                label: "World radio (Radio Browser, opt-in)",
                ttl_s: 86_400,
                retry_s: 1800,
                license: "No data license stated, so opt-in; links to each station's own page",
                license_url: radio::ABOUT,
                main: radio::SERVERS[0],
                backup: radio::SERVERS[1],
                optin: true,
                refreshable: false,
                ..base
            },
            Id::Floods => Info {
                key: "floods",
                label: "Flood maps (Copernicus EMS)",
                ttl_s: 3600,
                retry_s: 900,
                license: "Copernicus data policy: free reuse with the source named",
                license_url: "https://mapping.emergency.copernicus.eu/terms-and-conditions/",
                main: floods::URL,
                ..base
            },
            Id::CanadaAlerts => Info {
                key: "canada_alerts",
                label: "Weather alerts, Canada (ECCC)",
                ttl_s: 900,
                retry_s: 300,
                license: "ECCC Data Services End-use Licence; Data Source: Environment and Climate Change Canada",
                license_url: eccc::LICENCE,
                main: eccc::URL,
                ..base
            },
            Id::Typhoons => Info {
                key: "typhoons",
                label: "Typhoons and cyclones, Pacific and Indian Ocean (JTWC)",
                ttl_s: 1800,
                retry_s: 600,
                license: "US government work, public domain (17 U.S.C. 105)",
                license_url: "https://www.copyright.gov/title17/92chap1.html#105",
                main: jtwc::URL,
                ..base
            },
            Id::Tsunami => Info {
                key: "tsunami",
                label: "Tsunami messages (NOAA PTWC and NTWC)",
                ttl_s: 300,
                retry_s: 300,
                license: PD_US,
                license_url: NWS_TERMS,
                main: tsunami::PTWC,
                backup: tsunami::NTWC,
                ..base
            },
            Id::Air => Info {
                key: "air",
                label: "Air quality, world cities (Open-Meteo, CAMS)",
                ttl_s: 3600,
                retry_s: 600,
                license: "CC BY 4.0 data (CAMS via Open-Meteo); free API is for non-commercial use",
                license_url: "https://open-meteo.com/en/license",
                main: air::URL,
                ..base
            },
            Id::ShipsNorway => Info {
                key: "ships-no",
                label: "Ships off Norway (Kystverket AIS)",
                group: "sky",
                ttl_s: 120,
                retry_s: 300,
                license: "NLOD 2.0, Norwegian Coastal Administration (Kystverket)",
                license_url: ships_no::LICENSE_URL,
                main: ships_no::PAGE,
                optin: SHIPS_NORWAY_OPTIN,
                watched_only: true,
                ..base
            },
            Id::TrainsFinland => Info {
                key: "trains-fi",
                label: "Trains, Finland (Fintraffic Digitraffic)",
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: "CC BY 4.0, source: Fintraffic / digitraffic.fi",
                license_url: trains::FI_TERMS,
                main: trains::FI_URL,
                backup: trains::FI_TRAINS,
                watched_only: true,
                ..base
            },
            Id::TransitNl => Info {
                key: "transit-nl",
                label: "Buses and trains, Netherlands (OVapi, opt-in)",
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: "OVapi: \"free to use\", best effort; no standard license named, so opt-in",
                license_url: trains::NL_TERMS,
                main: trains::NL_URL,
                optin: true,
                watched_only: true,
                ..base
            },
            Id::Aurora => Info {
                key: "aurora",
                label: "Aurora forecast and Kp (NOAA SWPC)",
                group: "sky",
                ttl_s: 900,
                retry_s: 600,
                license: PD_US,
                license_url: aurora::LICENSE_URL,
                main: aurora::OVATION,
                backup: aurora::KP,
                watched_only: true,
                ..base
            },
            Id::Buoys => Info {
                key: "buoys",
                label: "Ocean buoys (NOAA NDBC)",
                ttl_s: 1800,
                retry_s: 600,
                license: "US public domain (NOAA NWS); some stations are run by partners",
                license_url: NWS_TERMS,
                main: buoys::URL,
                backup: buoys::STATIONS,
                watched_only: true,
                ..base
            },
            Id::VolcanoesUs => Info {
                key: "volcanoes-us",
                label: "Volcano alerts, US (USGS)",
                ttl_s: 1800,
                retry_s: 600,
                license: PD_US,
                license_url: "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits",
                main: volcanoes::URL,
                ..base
            },
            Id::VolcanoesNz => Info {
                key: "volcanoes-nz",
                label: "Volcano alert levels, New Zealand (GeoNet)",
                ttl_s: 1800,
                retry_s: 600,
                license: "CC BY 3.0 NZ, GeoNet (Earth Sciences New Zealand)",
                license_url: geonet::POLICY,
                main: geonet::VOLCANOES,
                ..base
            },
            Id::QuakesNz => Info {
                key: "quakes-nz",
                label: "Felt earthquakes, New Zealand (GeoNet)",
                ttl_s: 600,
                retry_s: 300,
                license: "CC BY 3.0 NZ, GeoNet (Earth Sciences New Zealand)",
                license_url: geonet::POLICY,
                main: geonet::QUAKES,
                ..base
            },
            Id::RiversUs => Info {
                key: "rivers-us",
                label: "Rivers in flood, US (NOAA NWS gauges)",
                ttl_s: 1800,
                retry_s: 600,
                license: PD_US,
                license_url: NWS_TERMS,
                main: rivers::US_URL,
                ..base
            },
            Id::FloodsUk => Info {
                key: "floods-uk",
                label: "Flood warnings, England (Environment Agency)",
                ttl_s: 900,
                retry_s: 300,
                license:
                    "Open Government Licence v3.0; uses Environment Agency flood and river level data from the real-time data API (Beta)",
                license_url: rivers::OGL,
                main: rivers::UK_URL,
                ..base
            },
            Id::TransitSeq => Info {
                key: "transit-seq",
                label: "Buses, trains and ferries, South East Queensland (Translink)",
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: "CC BY 4.0, Translink (Queensland Government)",
                license_url: transit_open::SEQ_TERMS,
                main: transit_open::SEQ_URL,
                watched_only: true,
                ..base
            },
            Id::TransitNorway => Info {
                key: "transit-no",
                label: "Buses, trains and boats, Norway (Entur)",
                group: "home",
                ttl_s: 60,
                retry_s: 120,
                license: "NLOD; Data made available by Entur",
                license_url: transit_open::NO_TERMS,
                main: transit_open::NO_URL,
                watched_only: true,
                ..base
            },
            Id::TransitNdov => Info {
                key: "transit-nl-ndov",
                label: "Buses, trams and metros, Netherlands (NDOV KV6, CC0, opt-in)",
                group: "home",
                ttl_s: 90,
                retry_s: 300,
                license: "CC0, ND-OV open data (NDOV loket, best effort)",
                license_url: ndov::LICENSE_URL,
                main: ndov::PAGE,
                optin: NDOV_OPTIN,
                watched_only: true,
                ..base
            },
            Id::AlertsNorway => Info {
                key: "alerts_no",
                label: "Weather warnings, Norway (MET Norway)",
                ttl_s: 900,
                // MET Norway's terms: no more than one MetAlerts poll every 10 minutes. Retries
                // wait at least 750 s less 20% jitter (600 s), and the refresh button doesn't skip that.
                retry_s: 750,
                refreshable: false,
                license: "NLOD 2.0 and CC BY 4.0; Data from MET Norway",
                license_url: wxwarn::NO_LICENSE,
                main: wxwarn::NO_URL,
                ..base
            },
            Id::AlertsSweden => Info {
                key: "alerts_se",
                label: "Weather warnings, Sweden (SMHI)",
                ttl_s: 900,
                retry_s: 300,
                license: "CC BY 4.0; Source: SMHI",
                license_url: wxwarn::SE_LICENSE,
                main: wxwarn::SE_URL,
                ..base
            },
            Id::AlertsFinland => Info {
                key: "alerts_fi",
                label: "Weather warnings, Finland (FMI)",
                ttl_s: 900,
                retry_s: 300,
                license: "CC BY 4.0; Source: Finnish Meteorological Institute",
                license_url: wxwarn::FI_LICENSE,
                main: wxwarn::FI_URL,
                ..base
            },
            Id::AlertsGermany => Info {
                key: "alerts_de",
                label: "Weather warnings, Germany (DWD)",
                ttl_s: 900,
                retry_s: 300,
                license: "GeoNutzV (commercial and non-commercial use, source named); Source: Deutscher Wetterdienst",
                license_url: wxwarn::DE_LICENSE,
                main: wxwarn::DE_LATEST,
                backup: wxwarn::DE_DIR,
                ..base
            },
            Id::AlertsAustria => Info {
                key: "alerts_at",
                label: "Weather warnings, Austria (GeoSphere Austria)",
                ttl_s: 900,
                retry_s: 300,
                license: "CC BY 4.0; Source: GeoSphere Austria",
                license_url: wxwarn::AT_LICENSE,
                main: wxwarn::AT_URL,
                ..base
            },
            Id::AlertsSpain => Info {
                key: "alerts_es",
                label: "Weather warnings, Spain (AEMET)",
                ttl_s: 900,
                retry_s: 300,
                license: "AEMET reuse terms (commercial and non-commercial, AEMET named); Fuente: AEMET",
                license_url: wxwarn::ES_LICENSE,
                main: wxwarn::ES_URL,
                ..base
            },
            // Camera feeds return above.
            _ => base,
        }
    }

    pub fn key(self) -> &'static str {
        self.info().key
    }

    pub fn label(self) -> &'static str {
        self.info().label
    }

    pub fn enabled(self, c: &Config) -> bool {
        match self {
            Id::Planes => c.planes,
            Id::OpenSky => c.opensky,
            Id::Sats => c.sats,
            Id::Kev | Id::Epss | Id::Nvd | Id::Hibp | Id::SecNews => c.cyber,
            Id::Ships => c.ships,
            Id::Lightning | Id::LightningFmi | Id::LightningDmi => c.lightning,
            Id::Wind => c.wind,
            Id::Osm => c.osm,
            Id::FirePerimeters => c.fire_perimeters,
            Id::Radar => c.radar,
            Id::Airspace => c.airspace,
            Id::Launches => c.launches,
            Id::Bikes => c.bikes,
            Id::Dams => c.dams,
            Id::CablesUs => c.cables_us,
            Id::CablesEu => c.cables_eu,
            Id::Wildlife => c.wildlife,
            Id::Metars | Id::AirHazards => c.aviation_weather,
            Id::Conflict => c.conflict,
            Id::WrecksWikidata | Id::WrecksEmodnet => c.wrecks,
            Id::StormOutlook => c.storm_outlook,
            Id::AlertsUs => c.us_alerts,
            Id::Subway => c.subway,
            Id::Buses => c.buses,
            Id::Radio => c.radio,
            Id::Floods => c.floods,
            Id::CanadaAlerts => c.canada_alerts,
            Id::Typhoons => c.typhoons,
            Id::Tsunami => c.tsunami,
            Id::Air => c.air,
            Id::ShipsNorway => c.ships_norway,
            Id::TrainsFinland => c.trains,
            Id::TransitNl => c.nl_transit,
            Id::Aurora => c.aurora,
            Id::Buoys => c.buoys,
            Id::VolcanoesUs | Id::VolcanoesNz => c.volcanoes,
            Id::QuakesNz => c.nz_quakes,
            Id::RiversUs | Id::FloodsUk => c.rivers,
            Id::TransitSeq => c.transit_qld,
            Id::TransitNorway => c.transit_norway,
            Id::TransitHelsinki | Id::TransitAdelaide | Id::TransitCalgary | Id::TransitHalifax => c.transit_world,
            Id::TransitNdov => c.transit_ndov,
            Id::AlertsNorway | Id::AlertsSweden | Id::AlertsFinland | Id::AlertsGermany | Id::AlertsAustria | Id::AlertsSpain => {
                c.europe_alerts
            }
            id => match cameras::feed(id).map(|f| f.gate) {
                Some(cameras::Gate::Open) => c.cameras,
                Some(cameras::Gate::Extra) => c.cameras_extra,
                Some(cameras::Gate::Nyc) => c.nyc_cameras,
                None => true,
            },
        }
    }

    pub async fn fetch(self, cx: &Ctx) -> Result<Out, String> {
        let (f, c) = (&cx.fx, &cx.cfg);
        match self {
            Id::Quakes => quakes::fetch(f, c).await,
            Id::Hazards => hazards::fetch(f).await,
            Id::Weather => weather::fetch(f, c).await,
            Id::News => news::fetch(f, &c.news_feeds, false).await,
            Id::Good => news::fetch(f, &c.good_feeds, true).await,
            Id::Storms => storms::fetch(f).await,
            Id::Nws => nws::fetch(f, c).await,
            Id::Sats => sats::fetch(f, &cx.store).await,
            Id::FirePerimeters => perimeters::fetch(f).await,
            Id::Radar => radar::fetch(f, c).await,
            Id::Airspace => airspace::fetch(f).await,
            Id::Launches => launches::fetch(f).await,
            Id::Bikes => bikes::fetch(f).await,
            Id::Dams => dams::fetch(f).await,
            Id::CablesUs => cables::fetch_us(f).await,
            Id::CablesEu => cables::fetch_eu(f).await,
            Id::Wildlife => wildlife::fetch(f).await,
            Id::Metars => avwx::fetch_metars(f).await,
            Id::AirHazards => avwx::fetch_hazards(f).await,
            Id::Conflict => gdelt::fetch(f, &cx.store).await,
            Id::WrecksWikidata => wrecks::fetch_wikidata(f).await,
            Id::WrecksEmodnet => wrecks::fetch_emodnet(f).await,
            Id::StormOutlook => spc::fetch(f).await,
            Id::AlertsUs => nws::fetch_us(f).await,
            Id::Planes => adsb::fetch(f, c).await,
            Id::OpenSky => opensky::fetch(f).await,
            Id::Kev => kev::fetch(f).await,
            Id::Epss => epss::fetch(f, &cx.store).await,
            Id::Nvd => nvd::fetch(f, c, &cx.store).await,
            Id::Hibp => hibp::fetch(f).await,
            Id::SecNews => secnews::fetch(f).await,
            Id::Ships => ships::fetch(f).await,
            Id::Lightning => lightning::fetch(f).await,
            Id::LightningFmi => lightning_eu::fetch_fmi(f).await,
            Id::LightningDmi => lightning_eu::fetch_dmi(f).await,
            Id::Wind => wind::fetch(f).await,
            Id::Osm => osm::fetch(f, c).await,
            Id::Subway => transit::fetch_nyc(f).await,
            Id::Buses => transit::fetch_mbta(f).await,
            Id::Radio => radio::fetch(f).await,
            Id::Floods => floods::fetch(f).await,
            Id::CanadaAlerts => eccc::fetch(f).await,
            Id::Typhoons => jtwc::fetch(f).await,
            Id::Tsunami => tsunami::fetch(f).await,
            Id::Air => air::fetch(f, c).await,
            Id::ShipsNorway => ships_no::fetch().await,
            Id::TrainsFinland => trains::fetch_fi(f).await,
            Id::TransitNl => trains::fetch_nl(f).await,
            Id::Aurora => aurora::fetch(f).await,
            Id::Buoys => buoys::fetch(f).await,
            Id::VolcanoesUs => volcanoes::fetch(f).await,
            Id::VolcanoesNz => geonet::fetch_volcanoes(f).await,
            Id::QuakesNz => geonet::fetch_quakes(f, c.quake_min).await,
            Id::RiversUs => rivers::fetch_us(f).await,
            Id::FloodsUk => rivers::fetch_uk(f).await,
            Id::TransitSeq => transit_open::fetch_seq(f).await,
            Id::TransitNorway => transit_open::fetch_norway(f).await,
            Id::TransitNdov => ndov::fetch().await,
            id if transit_world::feed(id).is_some() => transit_world::fetch(id, f).await,
            Id::AlertsNorway => wxwarn::fetch_norway(f).await,
            Id::AlertsSweden => wxwarn::fetch_sweden(f).await,
            Id::AlertsFinland => wxwarn::fetch_finland(f).await,
            Id::AlertsGermany => wxwarn::fetch_germany(f).await,
            Id::AlertsAustria => wxwarn::fetch_austria(f).await,
            Id::AlertsSpain => wxwarn::fetch_spain(f).await,
            id => cameras::fetch(id, f).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feed_is_complete() {
        let mut keys = std::collections::HashSet::new();
        for id in ALL {
            let i = id.info();
            assert!(keys.insert(i.key), "duplicate key {}", i.key);
            assert!(!i.label.is_empty() && !i.license.is_empty(), "{} needs a label and license", i.key);
            assert!(i.main.starts_with("https://"), "{} main must be https", i.key);
            assert!(i.backup.is_empty() || i.backup.starts_with("https://"));
            assert!(i.license_url.is_empty() || i.license_url.starts_with("https://"));
            assert!(i.ttl_s >= 60);
        }
        assert!(!Id::Kev.info().refreshable, "KEV never refetches on a manual refresh");
        assert!(Id::OpenSky.info().optin);
        for id in [Id::Subway, Id::Buses, Id::Radio] {
            assert!(id.info().optin, "{} has its own terms, so it's opt-in", id.key());
        }
        assert!(!Id::Ships.info().optin && !Id::Lightning.info().optin);
        for id in [Id::LightningFmi, Id::LightningDmi] {
            assert!(ALL.contains(&id) && !id.info().optin, "{} is CC BY 4.0 with no key, so on by default", id.key());
        }
        for f in cameras::FEEDS {
            assert!(ALL.contains(&f.id), "{} is in the list", f.key);
            assert_eq!(f.id.info().optin, f.gate != cameras::Gate::Open);
        }
        assert!(Id::CamNyc.info().optin, "NYC DOT needs its own agreement");
        assert!(!Id::CamGeonet.info().optin, "GeoNet's cameras are CC BY 3.0 NZ");
        assert!(Id::CamUsgs.info().optin, "Ashcam mixes in cameras with no stated license");
        for id in [
            Id::CanadaAlerts,
            Id::Typhoons,
            Id::Tsunami,
            Id::Air,
            Id::AlertsNorway,
            Id::AlertsSweden,
            Id::AlertsFinland,
            Id::AlertsGermany,
            Id::AlertsAustria,
            Id::AlertsSpain,
        ] {
            assert!(ALL.contains(&id), "{} is listed", id.key());
            assert!(!id.info().optin, "{} is open data, on by default", id.key());
        }
        assert!(Id::TransitNl.info().optin, "OVapi names no standard license");
        assert!(ALL.contains(&Id::FirePerimeters) && Id::FirePerimeters.info().optin, "the NIFC layer states no license");
        assert!(ALL.contains(&Id::Radar) && !Id::Radar.info().optin, "NWS data is in the public domain, on by default");
        assert!(ALL.contains(&Id::Bikes) && !Id::Bikes.info().optin, "every bike system listed names an open license");
        assert!(ALL.contains(&Id::Dams) && !Id::Dams.info().optin, "the dam layer is for unrestricted public use");
        assert!(ALL.contains(&Id::CablesUs) && !Id::CablesUs.info().optin, "NOAA's charts are in the public domain, on by default");
        assert!(ALL.contains(&Id::CablesEu) && Id::CablesEu.info().optin, "CC BY 4.0 beside ODbL cables on one map is unsettled");
        assert!(ALL.contains(&Id::Wildlife) && !Id::Wildlife.info().optin, "only records with an open license are kept");
        for id in [Id::Metars, Id::AirHazards] {
            assert!(ALL.contains(&id) && !id.info().optin, "the Aviation Weather Center is part of the NWS: public domain");
        }
        for id in [Id::Conflict, Id::WrecksWikidata, Id::WrecksEmodnet, Id::StormOutlook, Id::AlertsUs] {
            assert!(ALL.contains(&id) && !id.info().optin, "{} states an open license", id.key());
        }
        assert!(Id::TransitNdov.info().optin, "GOVI asks for a sign-up and a signed agreement");
        assert!(!Id::TrainsFinland.info().optin);
        for id in [
            Id::Aurora,
            Id::Buoys,
            Id::VolcanoesUs,
            Id::VolcanoesNz,
            Id::QuakesNz,
            Id::RiversUs,
            Id::FloodsUk,
            Id::TransitSeq,
            Id::TransitNorway,
        ] {
            assert!(ALL.contains(&id) && !id.info().optin, "{} is open data, listed and on by default", id.key());
        }
        for t in transit_world::FEEDS {
            assert!(ALL.contains(&t.id) && !t.id.info().optin, "{} is open data, listed and on by default", t.key);
            assert_eq!(t.id.key(), t.key);
        }
    }
}
