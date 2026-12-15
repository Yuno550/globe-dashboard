//! The feed registry: every live source, where it comes from (main and backup
//! address), how often, its license, and how it turns into pins.
//! Each parser is a plain function so the tests can feed it saved samples.

pub mod adsb;
pub mod epss;
pub mod hazards;
pub mod hibp;
pub mod kev;
pub mod news;
pub mod nvd;
pub mod nws;
pub mod opensky;
pub mod quakes;
pub mod sats;
pub mod secnews;
pub mod storms;
pub mod weather;

use crate::config::Config;
use crate::http::Fetcher;
use crate::state::Store;
use globe_core::model::{Event, Plane, SideItem};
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
}

const PD_US: &str = "US public domain";
const NASA_POLICY: &str = "https://www.earthdata.nasa.gov/learn/use-data/data-use-policy";
const NWS_TERMS: &str = "https://www.weather.gov/disclaimer";
const PUBLISHER: &str = "Publisher's own terms; headline and link only";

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
        };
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
            _ => true,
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
            Id::Sats => sats::fetch(f).await,
            Id::Planes => adsb::fetch(f, c).await,
            Id::OpenSky => opensky::fetch(f).await,
            Id::Kev => kev::fetch(f).await,
            Id::Epss => epss::fetch(f, &cx.store).await,
            Id::Nvd => nvd::fetch(f, c, &cx.store).await,
            Id::Hibp => hibp::fetch(f).await,
            Id::SecNews => secnews::fetch(f).await,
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
    }
}
