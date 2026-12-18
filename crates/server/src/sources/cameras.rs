//! Public traffic and road-weather cameras, from the camera lists that road
//! agencies publish as open data. Each agency is its own feed, with its own
//! license and credit in Feed Health. A camera's still picture is never sent
//! to the page straight from the agency: the page asks this server for
//! /cam/<id>, and the server fetches it only from that agency's own image host.
//!
//! On by default: agencies whose camera data comes with a stated open license.
//! Spain's DGT and Singapore's LTA joined later, both with stated open licenses,
//! then Iowa DOT (CC BY 4.0), Illinois DOT (CC BY-SA 2.0), York Region and the
//! City of Surrey (each its own open government licence), and Newfoundland and
//! Labrador (Open Government Licence – Newfoundland and Labrador).
//! Round 1 added Luxembourg's CITA (CC0), the Canton of Geneva (opendata.swiss,
//! open use with source) and the Métropole de Lyon (Licence Ouverte 2.0), and
//! Nebraska DOT as opt-in; their parsers live in cameras2.rs.
//! Round 6 added GeoNet's volcano cameras in New Zealand (CC BY 3.0 NZ) and
//! USGS Ashcam's volcano and FAA weather cameras as opt-in; see cameras3.rs.
//! Opt-in: Caltrans, WSDOT, Austin, Nebraska and USGS Ashcam (public, but no data license stated;
//! CAMERAS_EXTRA=true) and NYC DOT (its feed needs a data-sharing agreement;
//! NYC_DOT_CAMERAS=true only if you have one).

use crate::http::{host, looks_like_html, Fetcher};
use crate::sources::{cameras2, cameras3, Id, Out};
use crate::util::{f, s, valid_lat_lon};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One camera. `img` stays on the server; the page gets the rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    /// "<feed key>-<the agency's own id>"
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// The still picture, always https on the agency's own image host.
    pub img: String,
}

/// Which .env switch turns a camera feed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// CAMERAS (on by default): a stated open license.
    Open,
    /// CAMERAS_EXTRA (off by default): public, but no data license stated.
    Extra,
    /// NYC_DOT_CAMERAS (off by default): needs NYC DOT's data-sharing agreement.
    Nyc,
}

/// The fixed facts about one agency's camera feed.
pub struct Feed {
    pub id: Id,
    pub key: &'static str,
    pub label: &'static str,
    /// Who to credit on the picture card.
    pub credit: &'static str,
    pub license: &'static str,
    pub license_url: &'static str,
    /// The camera list.
    pub list: &'static str,
    /// The only hosts a still picture may come from.
    pub hosts: &'static [&'static str],
    /// The agency's own camera page, linked from the card.
    pub page: &'static str,
    pub gate: Gate,
}

pub const FEEDS: &[Feed] = &[
    Feed {
        id: Id::CamTfl,
        key: "cam-tfl",
        label: "Cameras, London (TfL JamCams)",
        credit: "Powered by TfL Open Data. Contains OS data © Crown copyright and database rights",
        license: "TfL open data terms; credit \"Powered by TfL Open Data\"",
        license_url: "https://tfl.gov.uk/info-for/open-data-users/",
        list: "https://api.tfl.gov.uk/Place/Type/JamCam",
        hosts: &["s3-eu-west-1.amazonaws.com"],
        page: "https://tfl.gov.uk/traffic/status/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamFinland,
        key: "cam-fi",
        label: "Cameras, Finland roads (Fintraffic Digitraffic)",
        credit: "Fintraffic / digitraffic.fi, license CC BY 4.0",
        license: "CC BY 4.0, source: Fintraffic / digitraffic.fi",
        license_url: "https://www.digitraffic.fi/en/terms-of-service/",
        list: "https://tie.digitraffic.fi/api/weathercam/v1/stations",
        hosts: &["weathercam.digitraffic.fi"],
        page: "https://liikennetilanne.fintraffic.fi/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamDriveBc,
        key: "cam-bc",
        label: "Cameras, British Columbia highways (DriveBC)",
        credit: "DriveBC. Contains information licensed under the Open Government Licence – British Columbia",
        license: "Open Government Licence – British Columbia",
        license_url: "https://www2.gov.bc.ca/gov/content/data/open-data/open-government-licence-bc",
        list: "https://www.drivebc.ca/api/webcams/",
        hosts: &["www.drivebc.ca"],
        page: "https://www.drivebc.ca/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamNsw,
        key: "cam-nsw",
        label: "Cameras, New South Wales (Live Traffic NSW)",
        credit: "Live Traffic NSW, Transport for NSW (CC BY 4.0)",
        license: "CC BY 4.0, Transport for NSW",
        license_url: "https://opendata.transport.nsw.gov.au/dataset/live-traffic-cameras",
        list: "https://data.livetraffic.com/cameras/traffic-cam.json",
        hosts: &["webcams.transport.nsw.gov.au"],
        page: "https://www.livetraffic.com/traffic-cameras",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamCalgary,
        key: "cam-yyc",
        label: "Cameras, Calgary (Open Calgary)",
        credit: "Contains information licensed under the Open Government Licence – City of Calgary",
        license: "Open Government Licence – City of Calgary",
        license_url: "https://data.calgary.ca/stories/s/Open-Calgary-Terms-of-Use/u45n-7awa",
        list: "https://data.calgary.ca/resource/k7p9-kppz.json?$limit=1000",
        hosts: &["trafficcam.calgary.ca"],
        page: "https://www.calgary.ca/roads/traffic/cameras.html",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamToronto,
        key: "cam-yyz",
        label: "Cameras, Toronto streets (City of Toronto)",
        credit: "Contains information licensed under the Open Government Licence – Toronto",
        license: "Open Government Licence – Toronto",
        license_url: "https://www.toronto.ca/city-government/data-research-maps/open-data/open-data-licence/",
        list: "https://opendata.toronto.ca/transportation/tmc/rescucameraimages/Data/tmcearthcameras.json",
        hosts: &["opendata.toronto.ca"],
        page: "https://www.toronto.ca/services-payments/streets-parking-transportation/road-restrictions-closures/traffic-cameras/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamHongKong,
        key: "cam-hk",
        label: "Cameras, Hong Kong (Transport Department)",
        credit: "Hong Kong Transport Department / DATA.GOV.HK",
        license: "DATA.GOV.HK terms of use (free reuse with credit)",
        license_url: "https://data.gov.hk/en/terms-and-conditions",
        list: "https://static.data.gov.hk/td/traffic-snapshot-images/code/Traffic_Camera_Locations_En.xml",
        hosts: &["tdcctv.data.one.gov.hk"],
        page: "https://www.hkemobility.gov.hk/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamIceland,
        key: "cam-is",
        label: "Cameras, Iceland roads (Vegagerðin)",
        credit: "Icelandic Road and Coastal Administration (Vegagerðin), CC BY 4.0",
        license: "CC BY 4.0, Icelandic Road and Coastal Administration",
        license_url: "https://www.vegagerdin.is/vegagerdin/gagnasafn/vefthjonustur/terms-and-conditions",
        list: "https://gagnaveita.vegagerdin.is/api/vefmyndavelar2014_1",
        hosts: &["www.vegagerdin.is"],
        page: "https://umferdin.is/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamNorway,
        key: "cam-no",
        label: "Cameras, Norway roads (Statens vegvesen)",
        credit: "Contains data under the Norwegian licence for Open Government data (NLOD) distributed by Statens vegvesen",
        license: "NLOD 2.0, Statens vegvesen",
        license_url: "https://data.norge.no/nlod/en/2.0",
        list: "https://ogckart-sn1.atlas.vegvesen.no/ogc/features/v1/collections/datex_3_1:CctvSimple/items?f=application/geo%2Bjson&limit=5000",
        hosts: &["kamera.atlas.vegvesen.no"],
        page: "https://www.vegvesen.no/trafikk/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamSpain,
        key: "cam-es",
        label: "Cameras, Spain highways (DGT)",
        credit: "Dirección General de Tráfico (DGT), National Access Point nap.dgt.es (Creative Commons Attribution)",
        license: "Creative Commons Attribution, source: DGT National Access Point",
        license_url: "https://nap.dgt.es/en/dataset/camaras-dgt-datex2-v3-7",
        list: "https://nap.dgt.es/datex2/v3/dgt/DevicePublication/camaras_datex2_v37.xml",
        hosts: &["etraffic.dgt.es"],
        page: "https://etraffic.dgt.es/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamSingapore,
        key: "cam-sg",
        label: "Cameras, Singapore expressways (LTA)",
        credit: "Contains information from Traffic Images by the Land Transport Authority, accessed from data.gov.sg, made available under the Singapore Open Data Licence",
        license: "Singapore Open Data Licence",
        license_url: "https://data.gov.sg/open-data-licence",
        list: "https://api.data.gov.sg/v1/transport/traffic-images",
        hosts: &["images.data.gov.sg"],
        page: "https://data.gov.sg/datasets/d_6cdb6b405b25aaaacbaf7689bcc6fae0/view",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamCaltrans,
        key: "cam-ca",
        label: "Cameras, California highways (Caltrans, opt-in)",
        credit: "Caltrans, cwwp2.dot.ca.gov",
        license: "Public Caltrans data; no license stated, so opt-in (CAMERAS_EXTRA)",
        license_url: "https://cwwp2.dot.ca.gov/documentation/cctv/cctv.htm",
        list: "https://cwwp2.dot.ca.gov/data/d4/cctv/cctvStatusD04.json",
        hosts: &["cwwp2.dot.ca.gov"],
        page: "https://quickmap.dot.ca.gov/",
        gate: Gate::Extra,
    },
    Feed {
        id: Id::CamWsdot,
        key: "cam-wa",
        label: "Cameras, Washington highways (WSDOT, opt-in)",
        credit: "Washington State Department of Transportation",
        license: "WSDOT travel information disclaimer; no license stated, so opt-in (CAMERAS_EXTRA)",
        license_url: "https://wsdot.wa.gov/about/policies/travel-information-disclaimer",
        list: "https://data.wsdot.wa.gov/travelcenter/Cameras.json",
        hosts: &["images.wsdot.wa.gov"],
        page: "https://wsdot.com/travel/real-time/map/",
        gate: Gate::Extra,
    },
    Feed {
        id: Id::CamAustin,
        key: "cam-atx",
        label: "Cameras, Austin (City of Austin, opt-in)",
        credit: "City of Austin, TX, data.austintexas.gov",
        license: "City of Austin open data terms of use; not confirmed here, so opt-in (CAMERAS_EXTRA)",
        license_url: "https://data.austintexas.gov/",
        list: "https://data.austintexas.gov/resource/b4k4-adkb.json?$limit=2000",
        hosts: &["cctv.austinmobility.io"],
        page: "https://data.mobility.austin.gov/",
        gate: Gate::Extra,
    },
    Feed {
        id: Id::CamNyc,
        key: "cam-nyc",
        label: "Cameras, New York City (NYC DOT, opt-in)",
        credit: "NYC DOT Traffic Management Center",
        license: "NYC DOT requires a data-sharing agreement for this feed; on only with NYC_DOT_CAMERAS",
        license_url: "https://www.nyc.gov/html/dot/html/about/datafeeds.shtml",
        list: "https://webcams.nyctmc.org/api/cameras",
        hosts: &["webcams.nyctmc.org"],
        page: "https://webcams.nyctmc.org/",
        gate: Gate::Nyc,
    },
    Feed {
        id: Id::CamIowa,
        key: "cam-ia",
        label: "Cameras, Iowa highways (Iowa DOT)",
        credit: "Iowa Department of Transportation, CC BY 4.0",
        license: "CC BY 4.0, Iowa Department of Transportation (with Iowa DOT's GIS data terms)",
        license_url: "https://www.arcgis.com/home/item.html?id=c4063f200a7b4da5826e2ac86c677cf5",
        list: "https://services.arcgis.com/8lRhdTsQyJpO52F1/arcgis/rest/services/Traffic_Cameras_View/FeatureServer/0/query?where=1%3D1&outFields=COMMON_ID,Desc_,ImageURL&outSR=4326&f=json",
        hosts: &["atmsqf.iowadot.gov"],
        page: "https://511ia.org/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamIllinois,
        key: "cam-il",
        label: "Cameras, Illinois (IDOT, Travel Midwest)",
        credit: "Illinois Department of Transportation, Travel Midwest (CC BY-SA 2.0)",
        license: "CC BY-SA 2.0, Illinois Department of Transportation",
        license_url: "https://www.arcgis.com/home/item.html?id=8a885da23dfb46caaa1827ad920fb5b1",
        list: "https://services2.arcgis.com/aIrBD8yn1TDTEXoz/arcgis/rest/services/TrafficCamerasTM_Public/FeatureServer/0/query?where=1%3D1&outFields=CameraLocation,CameraDirection,SnapShot,TooOld&outSR=4326&f=json",
        hosts: &["cctv.travelmidwest.com"],
        page: "https://www.travelmidwest.com/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamYork,
        key: "cam-yrk",
        label: "Cameras, York Region, Ontario (York Region)",
        credit: "Contains public sector information made available under The Regional Municipality of York's Open Data Licence",
        license: "York Region Open Data Licence",
        license_url: "https://www.york.ca/york-region/statistics-and-data/open-data",
        list: "https://ww8.yorkmaps.ca/arcgis/rest/services/OpenData/Traffic/MapServer/0/query?where=1%3D1&outFields=FACILITYID,photo,cameralocation&outSR=4326&f=json",
        hosts: &["ww5.yorkmaps.ca"],
        page: "https://www.york.ca/york-region/statistics-and-data/open-data",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamSurrey,
        key: "cam-sry",
        label: "Cameras, Surrey, British Columbia (City of Surrey)",
        credit: "Contains information licensed under the Open Government Licence – Surrey",
        license: "Open Government Licence – Surrey",
        license_url: "https://www.surrey.ca/services-payments/online-services/open-data",
        list: "https://services5.arcgis.com/YRpe0VKTJytZSSIB/arcgis/rest/services/Traffic%20Cameras/FeatureServer/0/query?where=1%3D1&outFields=CAMERAID,LOCATION,IMAGE&outSR=4326&f=json",
        hosts: &["stcameleonprod.blob.core.windows.net"],
        page: "https://www.surrey.ca/services-payments/parking-streets-transportation/traffic-management-centre",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamNewfoundland,
        key: "cam-nfld",
        label: "Cameras, Newfoundland and Labrador highways (Transportation and Infrastructure)",
        credit: "Contains information licensed under the Open Government Licence - Newfoundland and Labrador",
        license: "Open Government Licence – Newfoundland and Labrador",
        license_url: "https://opendata.gov.nl.ca/public/opendata/page/?page-id=licence",
        list: "https://services8.arcgis.com/aCyQID5qQcyrJMm2/arcgis/rest/services/TI_HighwayCamera/FeatureServer/0/query?where=1%3D1&outFields=location,url&outSR=4326&f=json",
        hosts: &["www.gov.nl.ca"],
        page: "https://www.gov.nl.ca/ti/roads/home/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamLuxembourg,
        key: "cam-lu",
        label: "Cameras, Luxembourg motorways (CITA)",
        credit: "CITA, Luxembourg (CC0 1.0)",
        license: "CC0 1.0, CITA (data.public.lu)",
        license_url: "https://data.public.lu/en/datasets/cita-cameras-autoroute/",
        list: "https://www.cita.lu/kml/cameras.kml",
        hosts: &["www.cita.lu"],
        page: "https://www.cita.lu/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamGeneva,
        key: "cam-ge",
        label: "Cameras, Geneva (Canton of Geneva)",
        credit: "Source: Office cantonal des transports, République et canton de Genève (SITG, opendata.swiss)",
        license: "opendata.swiss: open use, must provide the source",
        license_url: "https://ckan.opendata.swiss/en/dataset/infomobilite-cameras-de-surveillance-du-trafic",
        list: "https://ge.ch/terags/rest/services/SITG/INFOMOB_CAMERA_TEMPS_REEL/MapServer/0/query?where=1%3D1&outFields=NOM,DIRECTION,LABEL1,IMAGE&outSR=4326&f=json",
        hosts: &["app2.ge.ch"],
        page: "https://ckan.opendata.swiss/en/dataset/infomobilite-cameras-de-surveillance-du-trafic",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamLyon,
        key: "cam-lyon",
        label: "Cameras, Lyon (Métropole de Lyon, Criter)",
        credit: "Métropole de Lyon, data.grandlyon.com (Licence Ouverte / Open Licence 2.0)",
        license: "Licence Ouverte / Open Licence 2.0, Métropole de Lyon",
        license_url: "https://www.data.gouv.fr/fr/datasets/cameras-web-criter-de-la-metropole-de-lyon/",
        list: "https://data.grandlyon.com/geoserver/metropole-de-lyon/ows?SERVICE=WFS&VERSION=2.0.0&request=GetFeature&typename=metropole-de-lyon:pvo_patrimoine_voirie.pvocameracriter&outputFormat=application/json&SRSNAME=EPSG:4326",
        hosts: &["download.data.grandlyon.com"],
        page: "https://data.grandlyon.com/",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamNebraska,
        key: "cam-ne",
        label: "Cameras, Nebraska highways (Nebraska DOT, opt-in)",
        credit: "Nebraska Department of Transportation",
        license: "Public NDOT service (NDOT asks to be acknowledged); no license stated, so opt-in (CAMERAS_EXTRA)",
        license_url: "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/info/iteminfo",
        list: "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer/0/query?where=1%3D1&outFields=IRISID,PhotoURL,Status,location&outSR=4326&f=json",
        hosts: &["dot511.nebraska.gov"],
        page: "https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer",
        gate: Gate::Extra,
    },
    Feed {
        id: Id::CamGeonet,
        key: "cam-nz-volc",
        label: "Cameras, New Zealand volcanoes (GeoNet)",
        credit: "GeoNet (Earth Sciences New Zealand), CC BY 3.0 NZ. We acknowledge the New Zealand GeoNet programme and its sponsors NHC, Earth Sciences NZ, LINZ, NEMA and MBIE for providing data used here. Webcam images doi:10.21420/VQ6S-W222.",
        license: "CC BY 3.0 NZ, GeoNet (Earth Sciences New Zealand)",
        license_url: "https://www.geonet.org.nz/data/types/camera",
        list: "https://images.geonet.org.nz/volcano/cameras/all.json",
        hosts: &["images.geonet.org.nz"],
        page: "https://www.geonet.org.nz/data/types/camera",
        gate: Gate::Open,
    },
    Feed {
        id: Id::CamUsgs,
        key: "cam-usgs",
        label: "Cameras, Alaska and US volcanoes (USGS Ashcam, opt-in)",
        credit: "U.S. Geological Survey Volcano Hazards Program (Ashcam); some cameras are FAA weather cameras",
        license: "USGS-made pictures are US public domain, but the list mixes in FAA and partner cameras with no stated license, so opt-in (CAMERAS_EXTRA)",
        license_url: "https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits",
        list: "https://avo-volcview.wr.usgs.gov/ashcam-api/webcamApi/webcams",
        hosts: &["avo-volcview.wr.usgs.gov"],
        page: "https://avo-volcview.wr.usgs.gov/ashcam-api/webcamApi",
        gate: Gate::Extra,
    },
];

pub fn feed(id: Id) -> Option<&'static Feed> {
    FEEDS.iter().find(|f| f.id == id)
}

/// The feed a camera id belongs to ("cam-tfl-00001.02151" → TfL).
pub fn feed_of(cam_id: &str) -> Option<&'static Feed> {
    FEEDS.iter().filter(|f| cam_id.starts_with(f.key) && cam_id[f.key.len()..].starts_with('-')).max_by_key(|f| f.key.len())
}

/// True when `url` is https on one of the feed's own image hosts.
pub fn allowed(feed: &Feed, url: &str) -> bool {
    let h = exact_host(url);
    url.starts_with("https://")
        && !url.contains('@')
        // No "..", plain or escaped, so the folder checks below can't be stepped out of.
        && !url.contains("..")
        && !url.to_ascii_lowercase().contains("%2e")
        && feed.hosts.iter().any(|x| h.eq_ignore_ascii_case(x))
        // TfL's pictures sit in a shared Amazon address: only TfL's own folder there.
        && (feed.id != Id::CamTfl || url[8 + h.len()..].starts_with("/jamcams.tfl.gov.uk/"))
        // Surrey's pictures sit in its camera vendor's shared Azure storage: only Surrey's folder there.
        && (feed.id != Id::CamSurrey || url[8 + h.len()..].starts_with("/prodcameleon-blob/"))
        // The province's main web host: only its highway camera folder there.
        && (feed.id != Id::CamNewfoundland || url[8 + h.len()..].starts_with("/ti/highway-cams/"))
        // Feeds added in round 1 name their image folder in cameras2.
        && cameras2::folder(feed.id).is_none_or(|d| url[8 + h.len()..].starts_with(d))
        // Feeds added in round 6 name theirs in cameras3.
        && cameras3::folder(feed.id).is_none_or(|d| url[8 + h.len()..].starts_with(d))
}

/// The host exactly as written (the shared helper drops "www.", which these lists keep).
fn exact_host(url: &str) -> &str {
    let rest = url.strip_prefix("https://").unwrap_or("");
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

pub(super) fn cam(feed: &Feed, id: &str, name: &str, lat: f64, lon: f64, img: String) -> Option<Camera> {
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(80).collect();
    if id.is_empty() || !valid_lat_lon(lat, lon) || (lat == 0.0 && lon == 0.0) || !allowed(feed, &img) {
        return None;
    }
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    Some(Camera { id: format!("{}-{id}", feed.key), name: if name.is_empty() { "Camera".into() } else { name }, lat, lon, img })
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

pub(super) fn features(v: &Value) -> &[Value] {
    v.get("features").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// [lon, lat] from a GeoJSON point.
pub(super) fn point(g: Option<&Value>) -> Option<(f64, f64)> {
    let c = g?.get("coordinates")?.as_array()?;
    Some((c.get(1)?.as_f64()?, c.first()?.as_f64()?))
}

pub(super) fn feed_for(id: Id) -> &'static Feed {
    feed(id).expect("a camera feed")
}

pub fn parse_tfl(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamTfl);
    list(v)
        .iter()
        .filter_map(|p| {
            let props = p.get("additionalProperties").and_then(Value::as_array)?;
            let prop = |k: &str| props.iter().find(|x| x.get("key").and_then(Value::as_str) == Some(k)).map(|x| s(x, "value"));
            if prop("available").as_deref() != Some("true") {
                return None;
            }
            let id = s(p, "id");
            cam(fd, id.trim_start_matches("JamCams_"), &s(p, "commonName"), f(p, "lat")?, f(p, "lon")?, prop("imageUrl")?)
        })
        .collect()
}

pub fn parse_finland(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamFinland);
    let mut out = Vec::new();
    for x in features(v) {
        let Some(p) = x.get("properties") else { continue };
        if !s(p, "collectionStatus").eq_ignore_ascii_case("GATHERING") {
            continue;
        }
        let Some((lat, lon)) = point(x.get("geometry")) else { continue };
        let name = s(p, "name");
        for pr in p.get("presets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            if pr.get("inCollection").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            let pid = s(pr, "id");
            if pid.is_empty() || !pid.chars().all(|c| c.is_ascii_alphanumeric()) {
                continue;
            }
            let img = format!("https://weathercam.digitraffic.fi/{pid}.jpg");
            out.extend(cam(fd, &pid, &name, lat, lon, img));
        }
    }
    out
}

pub fn parse_drivebc(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamDriveBc);
    list(v)
        .iter()
        .filter_map(|x| {
            if x.get("is_on").and_then(Value::as_bool) != Some(true) || x.get("should_appear").and_then(Value::as_bool) != Some(true) {
                return None;
            }
            let id = x.get("id").and_then(Value::as_u64).filter(|n| *n > 0)?;
            let (lat, lon) = point(x.get("location"))?;
            let caption = s(x, "caption");
            let name = if caption.is_empty() { s(x, "name") } else { format!("{}: {caption}", s(x, "name")) };
            cam(fd, &id.to_string(), &name, lat, lon, format!("https://www.drivebc.ca/images/{id}.jpg"))
        })
        .collect()
}

pub fn parse_nsw(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamNsw);
    features(v)
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            let (lat, lon) = point(x.get("geometry"))?;
            let view = s(p, "view");
            let name = if view.is_empty() { s(p, "title") } else { format!("{}: {view}", s(p, "title")) };
            cam(fd, &s(x, "id"), &name, lat, lon, s(p, "href"))
        })
        .collect()
}

pub fn parse_calgary(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamCalgary);
    list(v)
        .iter()
        .filter_map(|x| {
            let u = x.get("camera_url")?;
            let img = s(u, "url").replacen("http://", "https://", 1);
            let file = img.rsplit('/').next().unwrap_or_default().trim_end_matches(".jpg").to_string();
            let (lat, lon) = point(x.get("point"))?;
            cam(fd, &file, &s(x, "camera_location"), lat, lon, img)
        })
        .collect()
}

/// Toronto's list is JSONP: jsonTMCEarthCamerasCallback({"Data":[...]}).
pub fn parse_toronto(body: &str) -> Vec<Camera> {
    let fd = feed_for(Id::CamToronto);
    let (Some(a), Some(b)) = (body.find('{'), body.rfind('}')) else { return vec![] };
    let Ok(v) = serde_json::from_str::<Value>(&body[a..=b]) else { return vec![] };
    v.get("Data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| {
            let n = s(x, "Number");
            if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let img = format!("https://opendata.toronto.ca/transportation/tmc/rescucameraimages/CameraImages/loc{n}.jpg");
            cam(fd, &n, &s(x, "Name"), f(x, "Latitude")?, f(x, "Longitude")?, img)
        })
        .collect()
}

/// The text inside the first <tag>…</tag> of `block`.
pub(super) fn tag<'a>(block: &'a str, name: &str) -> &'a str {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    block
        .find(&open)
        .and_then(|a| block[a + open.len()..].find(&close).map(|b| block[a + open.len()..a + open.len() + b].trim()))
        .unwrap_or("")
}

pub(super) fn unescape(t: &str) -> String {
    t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

pub fn parse_hk(xml: &str) -> Vec<Camera> {
    let fd = feed_for(Id::CamHongKong);
    xml.split("<image>")
        .skip(1)
        .filter_map(|b| {
            let key = tag(b, "key");
            if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            let lat = tag(b, "latitude").parse::<f64>().ok()?;
            let lon = tag(b, "longitude").parse::<f64>().ok()?;
            let name = unescape(tag(b, "description"));
            cam(fd, key, &name, lat, lon, format!("https://tdcctv.data.one.gov.hk/{key}.JPG"))
        })
        .collect()
}

/// Spain's DGT list (DATEX II 3.7): one <ns2:device id="…"> per camera, with a
/// point, the road and its picture on etraffic.dgt.es.
pub fn parse_spain(xml: &str) -> Vec<Camera> {
    let fd = feed_for(Id::CamSpain);
    xml.split("<ns2:device ")
        .skip(1)
        .filter_map(|b| {
            let b = b.split("</ns2:device>").next().unwrap_or("");
            let head = b.split('>').next().unwrap_or("");
            let id = head.split("id=\"").nth(1)?.split('"').next()?;
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let kind = tag(b, "ns2:typeOfDevice");
            if !kind.is_empty() && kind != "camera" {
                return None;
            }
            let lat = tag(b, "loc:latitude").parse::<f64>().ok()?;
            let lon = tag(b, "loc:longitude").parse::<f64>().ok()?;
            let road = unescape(tag(b, "loc:roadName"));
            let to = unescape(tag(b, "loc:roadDestination"));
            let km = tag(b, "lse:kilometerPoint");
            let mut name = road;
            if !km.is_empty() {
                name = format!("{name} km {km}");
            }
            if !to.is_empty() {
                name = format!("{name}, toward {to}");
            }
            cam(fd, id, name.trim_start_matches(", "), lat, lon, unescape(tag(b, "fse:deviceUrl")))
        })
        .collect()
}

/// Singapore's LTA cameras on data.gov.sg. Each list names that minute's
/// picture, so the server reads a fresh list when a picture is asked for.
pub fn parse_singapore(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamSingapore);
    let cams = v.pointer("/items/0/cameras").map(list).unwrap_or(&[]);
    cams.iter()
        .filter_map(|x| {
            let id = s(x, "camera_id");
            let loc = x.get("location")?;
            cam(fd, &id, &format!("LTA camera {id}"), f(loc, "latitude")?, f(loc, "longitude")?, s(x, "image"))
        })
        .collect()
}

/// For lists whose picture address changes every minute (Singapore), the
/// current address of one camera's picture; None for every other feed.
pub async fn fresh_img(feed: &Feed, cam_id: &str, fx: &Fetcher) -> Option<String> {
    if feed.id != Id::CamSingapore {
        return None;
    }
    let v = fx.json(feed.list).await.ok()?;
    parse_singapore(&v).into_iter().find(|c| c.id == cam_id).map(|c| c.img)
}

pub fn parse_iceland(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamIceland);
    list(v)
        .iter()
        .filter_map(|x| {
            let img = s(x, "Slod");
            let file = img.rsplit('/').next().unwrap_or_default().trim_end_matches(".jpg").to_string();
            let what = s(x, "Skyring");
            let name = if what.is_empty() { s(x, "Myndavel") } else { what };
            cam(fd, &file, &name, f(x, "Breidd")?, f(x, "Lengd")?, img)
        })
        .collect()
}

pub fn parse_norway(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamNorway);
    features(v)
        .iter()
        .filter_map(|x| {
            let p = x.get("properties")?;
            if s(p, "status.stillImageAvailability").starts_with("no") {
                return None;
            }
            let (lat, lon) = point(x.get("geometry"))?;
            let (place, toward) = (s(p, "description"), s(p, "orientationDescription"));
            let road = s(p, "roadNumber");
            let mut name = if toward.is_empty() { place } else { format!("{place}, toward {toward}") };
            if !road.is_empty() {
                name = format!("{road} {name}");
            }
            cam(fd, &s(p, "cameraId"), &name, lat, lon, s(p, "stillImageUrl"))
        })
        .collect()
}

/// One Caltrans district's list.
pub fn parse_caltrans(v: &Value, district: u32) -> Vec<Camera> {
    let fd = feed_for(Id::CamCaltrans);
    v.get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|r| {
            let c = r.get("cctv")?;
            if s(c, "inService") != "true" {
                return None;
            }
            let loc = c.get("location")?;
            let img = s(c.get("imageData")?.get("static")?, "currentImageURL");
            let full = s(loc, "locationName");
            let (code, place) = full.split_once("--").map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).unwrap_or_default();
            let near = s(loc, "nearbyPlace");
            let name = if near.is_empty() { place } else { format!("{place} ({near})") };
            let code = if code.is_empty() { s(c, "index") } else { code.to_ascii_lowercase() };
            cam(fd, &format!("d{district}-{code}"), &name, f(loc, "latitude")?, f(loc, "longitude")?, img)
        })
        .collect()
}

/// Web Mercator (EPSG:3857) metres to latitude and longitude.
fn from_mercator(x: f64, y: f64) -> (f64, f64) {
    const R: f64 = 6_378_137.0;
    let lon = (x / R).to_degrees();
    let lat = (2.0 * (y / R).exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees();
    (lat, lon)
}

pub fn parse_wsdot(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamWsdot);
    features(v)
        .iter()
        .filter_map(|x| {
            let a = x.get("attributes")?;
            let g = x.get("geometry")?;
            let (lat, lon) = from_mercator(f(g, "x")?, f(g, "y")?);
            // The list also carries Oregon's cameras; only WSDOT's own pictures are kept.
            cam(fd, &s(a, "CameraID"), &s(a, "CameraTitle"), lat, lon, s(a, "ImageURL"))
        })
        .collect()
}

pub fn parse_austin(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamAustin);
    list(v)
        .iter()
        .filter_map(|x| {
            if s(x, "camera_status") != "TURNED_ON" {
                return None;
            }
            let (lat, lon) = point(x.get("location"))?;
            cam(fd, &s(x, "camera_id"), &s(x, "location_name"), lat, lon, s(x, "screenshot_address"))
        })
        .collect()
}

pub fn parse_nyc(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamNyc);
    list(v)
        .iter()
        .filter_map(|x| {
            if s(x, "isOnline") != "true" {
                return None;
            }
            let area = s(x, "area");
            let name = if area.is_empty() { s(x, "name") } else { format!("{} ({area})", s(x, "name")) };
            cam(fd, &s(x, "id"), &name, f(x, "latitude")?, f(x, "longitude")?, s(x, "imageUrl"))
        })
        .collect()
}

/// Esri feature query results (f=json, outSR=4326): each record's fields and its point.
pub(super) fn esri(v: &Value) -> impl Iterator<Item = (&Value, f64, f64)> {
    features(v).iter().filter_map(|x| {
        let a = x.get("attributes")?;
        let g = x.get("geometry")?;
        Some((a, f(g, "y")?, f(g, "x")?))
    })
}

/// The file name of a picture address, without its extension ("…/crtv57hd.jpeg" → "crtv57hd").
pub(super) fn stem(url: &str) -> String {
    let file = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
    file.rsplit_once('.').map(|(a, _)| a).unwrap_or(file).to_string()
}

pub fn parse_iowa(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamIowa);
    esri(v)
        .filter_map(|(a, lat, lon)| {
            let img = s(a, "ImageURL");
            let mut id = s(a, "COMMON_ID");
            if id.is_empty() {
                id = stem(&img);
            }
            cam(fd, &id, &s(a, "Desc_"), lat, lon, img)
        })
        .collect()
}

pub fn parse_illinois(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamIllinois);
    esri(v)
        .filter_map(|(a, lat, lon)| {
            // A picture the agency marks as too old is left off.
            if s(a, "TooOld").eq_ignore_ascii_case("true") {
                return None;
            }
            let img = s(a, "SnapShot");
            let dir = s(a, "CameraDirection");
            let place = s(a, "CameraLocation");
            let name = if dir.is_empty() { place } else { format!("{place}, looking {dir}") };
            cam(fd, &stem(&img), &name, lat, lon, img)
        })
        .collect()
}

pub fn parse_york(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamYork);
    esri(v).filter_map(|(a, lat, lon)| cam(fd, &s(a, "FACILITYID"), &s(a, "cameralocation"), lat, lon, s(a, "photo"))).collect()
}

pub fn parse_surrey(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamSurrey);
    esri(v)
        .filter_map(|(a, lat, lon)| {
            let img = s(a, "IMAGE");
            cam(fd, &stem(&img), &s(a, "LOCATION"), lat, lon, img)
        })
        .collect()
}

/// Pictures sit at "…/cameras/sites/<site>/current.jpg": the site's folder is the id.
pub fn parse_newfoundland(v: &Value) -> Vec<Camera> {
    let fd = feed_for(Id::CamNewfoundland);
    esri(v)
        .filter_map(|(a, lat, lon)| {
            let img = s(a, "url");
            let site = img.split("/sites/").nth(1).and_then(|r| r.split('/').next()).unwrap_or("").to_string();
            cam(fd, &site, &s(a, "location"), lat, lon, img)
        })
        .collect()
}

/// Every record of an Esri feature query, a page at a time (at most 10 pages).
pub(super) async fn esri_all(fx: &Fetcher, url: &str) -> Result<Value, String> {
    let mut all: Vec<Value> = Vec::new();
    for page in 0..10 {
        let u = if page == 0 { url.to_string() } else { format!("{url}&resultOffset={}", all.len()) };
        let v = loose_json(&text(fx, &u).await?, url)?;
        if let Some(e) = v.get("error") {
            return Err(format!("{} said: {}", host(url), s(e, "message")));
        }
        let got = features(&v).len();
        all.extend(features(&v).iter().cloned());
        let more = v.get("exceededTransferLimit").and_then(Value::as_bool) == Some(true);
        if !more || got == 0 {
            break;
        }
    }
    Ok(serde_json::json!({ "features": all }))
}

fn done(cams: Vec<Camera>, url: &str) -> Result<Out, String> {
    if cams.is_empty() {
        return Err("the camera list had no cameras this app can show".into());
    }
    Ok(Out { note: format!("{} cameras", cams.len()), cameras: cams, url: url.into(), ..Default::default() })
}

/// JSON read leniently (a byte-order mark or a wrapper around it), saying what came back when it isn't.
pub(super) fn loose_json(t: &str, url: &str) -> Result<Value, String> {
    let t = t.trim_start_matches('\u{feff}').trim();
    let (Some(a), Some(b)) = (t.find(['{', '[']), t.rfind(['}', ']'])) else {
        return Err(format!("{} sent no JSON (starting \"{}\")", host(url), t.chars().take(40).collect::<String>()));
    };
    // Esri services write a missing number as NaN, which JSON doesn't allow.
    let body = t[a..=b].replace(": NaN", ": null").replace(":NaN", ":null");
    serde_json::from_str(&body).map_err(|e| {
        format!("{} sent JSON this app couldn't read ({e}; starting \"{}\")", host(url), t.chars().take(40).collect::<String>())
    })
}

pub(super) async fn text(fx: &Fetcher, url: &str) -> Result<String, String> {
    let b = fx.bytes(url, "application/json, application/xml, text/xml, text/plain, */*", 24 * 1024 * 1024).await?;
    if looks_like_html(&b) {
        return Err(format!("{} sent a web page instead of a camera list", host(url)));
    }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

pub async fn fetch(id: Id, fx: &Fetcher) -> Result<Out, String> {
    let fd = feed_for(id);
    let url = fd.list;
    let cams = match id {
        Id::CamTfl => parse_tfl(&fx.json(url).await?),
        Id::CamFinland => parse_finland(&fx.json(url).await?),
        Id::CamDriveBc => parse_drivebc(&fx.json(url).await?),
        Id::CamNsw => parse_nsw(&fx.json(url).await?),
        Id::CamCalgary => parse_calgary(&fx.json(url).await?),
        Id::CamToronto => parse_toronto(&text(fx, url).await?),
        Id::CamHongKong => parse_hk(&text(fx, url).await?),
        Id::CamIceland => parse_iceland(&fx.json(url).await?),
        Id::CamNorway => parse_norway(&fx.json(url).await?),
        Id::CamSpain => parse_spain(&text(fx, url).await?),
        Id::CamSingapore => parse_singapore(&fx.json(url).await?),
        Id::CamWsdot => parse_wsdot(&loose_json(&text(fx, url).await?, url)?),
        Id::CamAustin => parse_austin(&fx.json(url).await?),
        Id::CamNyc => parse_nyc(&fx.json(url).await?),
        Id::CamIowa => parse_iowa(&esri_all(fx, url).await?),
        Id::CamIllinois => parse_illinois(&esri_all(fx, url).await?),
        Id::CamYork => parse_york(&esri_all(fx, url).await?),
        Id::CamSurrey => parse_surrey(&esri_all(fx, url).await?),
        Id::CamNewfoundland => parse_newfoundland(&esri_all(fx, url).await?),
        Id::CamLuxembourg => cameras2::parse_luxembourg(&text(fx, url).await?),
        Id::CamGeneva => cameras2::parse_geneva(&esri_all(fx, url).await?),
        Id::CamLyon => cameras2::parse_lyon(&loose_json(&text(fx, url).await?, url)?),
        Id::CamNebraska => cameras2::parse_nebraska(&esri_all(fx, url).await?),
        Id::CamGeonet => cameras3::parse_geonet(&loose_json(&text(fx, url).await?, url)?),
        Id::CamUsgs => cameras3::parse_usgs(&loose_json(&text(fx, url).await?, url)?, chrono::Utc::now().timestamp()),
        Id::CamCaltrans => {
            // One list per district; a district that fails doesn't darken the rest.
            let (mut all, mut errs) = (Vec::new(), Vec::new());
            for d in 1..=12u32 {
                let u = format!("https://cwwp2.dot.ca.gov/data/d{d}/cctv/cctvStatusD{d:02}.json");
                match fx.json(&u).await {
                    Ok(v) => all.extend(parse_caltrans(&v, d)),
                    Err(e) => errs.push(format!("district {d}: {e}")),
                }
            }
            if all.is_empty() {
                return Err(errs.join("; "));
            }
            let n = all.len();
            let mut out = done(all, url)?;
            out.note = if errs.is_empty() { format!("{n} cameras, 12 districts") } else { format!("{n} cameras; {}", errs.join("; ")) };
            return Ok(out);
        }
        _ => return Err("not a camera feed".into()),
    };
    if checks_pictures(id) {
        return checked(fx, cams, url).await;
    }
    done(cams, url)
}

/// Feeds whose lists name pictures that are sometimes gone. Live Traffic NSW's
/// picture links (the only ones its open list gives; its other API needs a key)
/// answer with a "temporarily unavailable" web page from here, and some of
/// Surrey's answer "not found"; USGS Ashcam's list names cameras whose
/// picture can be missing. Their pictures are checked each time the list is
/// read, and cameras without a working picture are left off the globe.
pub fn checks_pictures(id: Id) -> bool {
    matches!(id, Id::CamNsw | Id::CamSurrey | Id::CamUsgs)
}

/// What a HEAD check of one picture link said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pic {
    Works,
    Gone,
    /// No answer, HEAD not allowed, a server error: the camera stays.
    Unknown,
}

/// A picture works when it answers 2xx with an image type. "Not found", or a web
/// page or XML error in its place, means it's gone. Anything else is unknown.
pub fn judge(status: u16, content_type: &str) -> Pic {
    let kind = content_type.trim().to_ascii_lowercase();
    match status {
        200..=299 if kind.starts_with("image/") => Pic::Works,
        200..=299 if kind.starts_with("text/html") || kind.starts_with("application/xml") || kind.starts_with("text/xml") => Pic::Gone,
        404 | 410 => Pic::Gone,
        _ => Pic::Unknown,
    }
}

/// The cameras to keep, and how many were left off because their picture is gone.
pub fn keep(cams: Vec<Camera>, verdicts: &[Pic]) -> (Vec<Camera>, usize) {
    let gone = verdicts.iter().filter(|v| **v == Pic::Gone).count();
    let kept = cams.into_iter().enumerate().filter(|(i, _)| verdicts.get(*i) != Some(&Pic::Gone)).map(|(_, c)| c).collect();
    (kept, gone)
}

/// Checks at most this many pictures at once, and stops starting new checks
/// after this long (the unchecked ones stay), well inside the feed's time limit.
const PIC_CHECKS_AT_ONCE: usize = 8;
const PIC_CHECK_BUDGET: std::time::Duration = std::time::Duration::from_secs(150);

async fn checked(fx: &Fetcher, cams: Vec<Camera>, url: &str) -> Result<Out, String> {
    if cams.is_empty() {
        return done(cams, url);
    }
    let n = cams.len();
    let t0 = std::time::Instant::now();
    let mut verdicts = vec![Pic::Unknown; n];
    let mut set = tokio::task::JoinSet::new();
    let mut next = 0;
    loop {
        while set.len() < PIC_CHECKS_AT_ONCE && next < n && t0.elapsed() < PIC_CHECK_BUDGET {
            let (i, link, fx) = (next, cams[next].img.clone(), fx.clone());
            set.spawn(async move {
                let v = match fx.head(&link, "image/jpeg, image/png, image/gif, image/webp").await {
                    Ok((status, kind)) => judge(status, &kind),
                    Err(_) => Pic::Unknown,
                };
                (i, v)
            });
            next += 1;
        }
        match set.join_next().await {
            Some(Ok((i, v))) => verdicts[i] = v,
            Some(Err(_)) => {}
            None => break,
        }
    }
    let (kept, gone) = keep(cams, &verdicts);
    if kept.is_empty() {
        return Ok(Out {
            note: format!(
                "none of the {n} cameras' pictures load right now (the picture host sent a web page or \"not found\"), so they're hidden until the pictures come back"
            ),
            url: url.into(),
            ..Default::default()
        });
    }
    let mut out = done(kept, url)?;
    if gone > 0 {
        out.note = format!("{} cameras ({gone} more hidden: their picture is gone)", out.cameras.len());
    }
    Ok(out)
}

/// What a still picture is, from its first bytes. Anything else is refused.
pub fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pictures_that_are_gone_are_left_off() {
        // What the hosts really answered from GitHub's servers on 2026-12-17:
        // Live Traffic NSW's picture link gave a 307-byte "temporarily unavailable"
        // page with 200 and text/html; Surrey's storage gave 404 with application/xml
        // for enc_83A_140_cam1.jpg and 200 image/jpeg for enc_fraser_184_quadN.jpg.
        assert_eq!(judge(200, "text/html"), Pic::Gone);
        assert_eq!(judge(404, "application/xml"), Pic::Gone);
        assert_eq!(judge(200, "image/jpeg"), Pic::Works);
        assert_eq!(judge(200, " Image/PNG "), Pic::Works);
        assert_eq!(judge(410, ""), Pic::Gone);
        for (st, k) in [(405, ""), (503, "text/html"), (200, ""), (200, "application/octet-stream"), (403, "application/xml")] {
            assert_eq!(judge(st, k), Pic::Unknown, "{st} {k}: the camera stays");
        }
        let sry = json!({"features":[
            {"attributes":{"LOCATION":"83A Ave & 140 St","IMAGE":"https://stcameleonprod.blob.core.windows.net/prodcameleon-blob/TMCNVR02/enc_83A_140_cam1.jpg"},"geometry":{"x":-122.83,"y":49.16}},
            {"attributes":{"LOCATION":"Fraser Hwy & 184 St","IMAGE":"https://stcameleonprod.blob.core.windows.net/prodcameleon-blob/TMCNVR02/enc_fraser_184_quadN.jpg"},"geometry":{"x":-122.71,"y":49.12}}]});
        let cams = parse_surrey(&sry);
        assert_eq!(cams.len(), 2);
        let (kept, gone) = keep(cams.clone(), &[Pic::Gone, Pic::Works]);
        assert_eq!((kept.len(), gone), (1, 1));
        assert_eq!(kept[0].id, "cam-sry-enc_fraser_184_quadN");
        let (kept, gone) = keep(cams, &[Pic::Unknown, Pic::Unknown]);
        assert_eq!((kept.len(), gone), (2, 0), "no answer keeps the camera");
        assert!(checks_pictures(Id::CamNsw) && checks_pictures(Id::CamSurrey) && !checks_pictures(Id::CamTfl));
    }

    #[test]
    fn every_feed_has_safe_hosts() {
        for fd in FEEDS {
            assert!(fd.list.starts_with("https://") && fd.page.starts_with("https://") && fd.license_url.starts_with("https://"));
            assert!(fd.key.starts_with("cam-") && !fd.hosts.is_empty());
            assert_eq!(feed(fd.id).map(|x| x.key), Some(fd.key));
        }
        let tfl = feed(Id::CamTfl).unwrap();
        assert!(allowed(tfl, "https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/00002.00865.jpg"));
        assert!(!allowed(tfl, "http://s3-eu-west-1.amazonaws.com/x.jpg"), "https only");
        assert!(!allowed(tfl, "https://evil.example/x.jpg"));
        assert!(!allowed(tfl, "https://s3-eu-west-1.amazonaws.com@evil.example/x.jpg"));
        assert!(!allowed(tfl, "https://s3-eu-west-1.amazonaws.com/someone-else/x.jpg"), "only TfL's folder");
        assert!(!allowed(tfl, "https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/../someone-else/x.jpg"), "no stepping out");
        assert!(!allowed(tfl, "https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/%2E%2E/someone-else/x.jpg"));
        let sry = feed(Id::CamSurrey).unwrap();
        assert!(!allowed(sry, "https://stcameleonprod.blob.core.windows.net/prodcameleon-blob/../other/x.jpg"));
        let bc = feed(Id::CamDriveBc).unwrap();
        assert!(allowed(bc, "https://www.drivebc.ca/images/160.jpg"), "www. is part of the host here");
        assert!(!allowed(bc, "https://drivebc.ca.evil.example/images/160.jpg"));
        assert_eq!(feed_of("cam-tfl-00001.02151").map(|f| f.key), Some("cam-tfl"));
        assert_eq!(feed_of("cam-nyc-abc").map(|f| f.key), Some("cam-nyc"));
        assert!(feed_of("cam-tflx").is_none());
    }

    #[test]
    fn tfl() {
        let v = json!([
            {"id":"JamCams_00002.00865","commonName":"A406 Billet Upass E","lat":51.60067,"lon":-0.01594,
             "additionalProperties":[{"key":"available","value":"true"},{"key":"imageUrl","value":"https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/00002.00865.jpg"}]},
            {"id":"JamCams_9","commonName":"Off","lat":51.5,"lon":0.0,
             "additionalProperties":[{"key":"available","value":"false"},{"key":"imageUrl","value":"https://s3-eu-west-1.amazonaws.com/jamcams.tfl.gov.uk/9.jpg"}]},
            {"id":"JamCams_8","commonName":"Elsewhere","lat":51.5,"lon":0.1,
             "additionalProperties":[{"key":"available","value":"true"},{"key":"imageUrl","value":"https://evil.example/8.jpg"}]}
        ]);
        let c = parse_tfl(&v);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].id, "cam-tfl-00002.00865");
        assert_eq!(c[0].name, "A406 Billet Upass E");
    }

    #[test]
    fn finland() {
        let v = json!({"features":[
            {"geometry":{"coordinates":[24.87,60.22,10.0]},"properties":{"id":"C01502","name":"vt1_Espoo","collectionStatus":"GATHERING",
             "presets":[{"id":"C0150201","inCollection":true},{"id":"C0150202","inCollection":false}]}},
            {"geometry":{"coordinates":[25.0,61.0]},"properties":{"id":"C9","name":"x","collectionStatus":"REMOVED_TEMPORARILY","presets":[{"id":"C9","inCollection":true}]}}
        ]});
        let c = parse_finland(&v);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].img, "https://weathercam.digitraffic.fi/C0150201.jpg");
        assert!((c[0].lat - 60.22).abs() < 1e-9);
    }

    #[test]
    fn drivebc() {
        let v = json!([
            {"id":160,"name":"Rossland southound","caption":"Highway 3B at Highway 22","location":{"type":"Point","coordinates":[-117.815844,49.078292]},"is_on":true,"should_appear":true},
            {"id":161,"name":"Off","location":{"type":"Point","coordinates":[-117.0,49.0]},"is_on":false,"should_appear":true}
        ]);
        let c = parse_drivebc(&v);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].img, "https://www.drivebc.ca/images/160.jpg");
        assert_eq!(c[0].name, "Rossland southound: Highway 3B at Highway 22");
    }

    #[test]
    fn nsw_calgary_norway_austin_nyc() {
        let nsw = json!({"features":[{"id":"023651ee-389c","geometry":{"coordinates":[151.10533,-34.02977]},
            "properties":{"title":"5 Ways (Miranda)","view":"Looking west.","href":"https://webcams.transport.nsw.gov.au/livetraffic-webcams/cameras/5_ways_miranda.jpeg"}}]});
        assert_eq!(parse_nsw(&nsw)[0].id, "cam-nsw-023651ee-389c");
        let yyc = json!([{"camera_url":{"url":"https://trafficcam.calgary.ca/loc0.jpg"},"camera_location":"Glenmore Trail / Macleod Trail S",
            "point":{"type":"Point","coordinates":[-114.0715855,50.993989]}}]);
        let c = parse_calgary(&yyc);
        assert_eq!((c[0].id.as_str(), c[0].img.as_str()), ("cam-yyc-loc0", "https://trafficcam.calgary.ca/loc0.jpg"));
        let no = json!({"features":[{"geometry":{"coordinates":[7.1049676,60.861065]},"properties":{"stillImageUrl":"https://kamera.atlas.vegvesen.no/api/images/1429020_1",
            "cameraId":"1429020_1","roadNumber":"E16","orientationDescription":"Aurland","description":"Flåm","status.stillImageAvailability":"videoOrImagesAvailable"}}]});
        let c = parse_norway(&no);
        assert_eq!(c[0].name, "E16 Flåm, toward Aurland");
        let atx = json!([{"camera_id":"229","location_name":" BEN WHITE BLVD SVRD / LAMAR BLVD SVRD","camera_status":"TURNED_ON",
            "screenshot_address":"https://cctv.austinmobility.io/image/229.jpg","location":{"type":"Point","coordinates":[-97.796661,30.233683]}}]);
        assert_eq!(parse_austin(&atx)[0].name, "BEN WHITE BLVD SVRD / LAMAR BLVD SVRD");
        let nyc = json!([{"id":"0039e6bf","name":"Atlantic Ave @ 111 St","latitude":40.692157,"longitude":-73.834927,"area":"Brooklyn","isOnline":"true",
            "imageUrl":"https://webcams.nyctmc.org/api/cameras/0039e6bf/image"}]);
        assert_eq!(parse_nyc(&nyc)[0].name, "Atlantic Ave @ 111 St (Brooklyn)");
    }

    #[test]
    fn spain_and_singapore() {
        let xml = r#"<d2:payload><ns2:device xsi:type="fse:ExtendedDevice" id="176130" version="2">
        <ns2:typeOfDevice>camera</ns2:typeOfDevice>
        <loc:roadDestination>BURGOS</loc:roadDestination><loc:roadName>A-62</loc:roadName>
        <loc:latitude>42.2624</loc:latitude><loc:longitude>-3.9403</loc:longitude>
        <lse:kilometerPoint>25.3</lse:kilometerPoint>
        <fse:deviceUrl>https://etraffic.dgt.es/camarasEtraffic/176130.jpg</fse:deviceUrl></ns2:device>
        <ns2:device xsi:type="fse:ExtendedDevice" id="9" version="2"><ns2:typeOfDevice>camera</ns2:typeOfDevice>
        <loc:latitude>40.0</loc:latitude><loc:longitude>-3.0</loc:longitude>
        <fse:deviceUrl>https://evil.example/9.jpg</fse:deviceUrl></ns2:device>
        <ns2:device id="x1"><loc:latitude>40.0</loc:latitude><loc:longitude>-3.0</loc:longitude>
        <fse:deviceUrl>https://etraffic.dgt.es/camarasEtraffic/x1.jpg</fse:deviceUrl></ns2:device></d2:payload>"#;
        let c = parse_spain(xml);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].id, "cam-es-176130");
        assert_eq!(c[0].name, "A-62 km 25.3, toward BURGOS");
        assert_eq!(c[0].img, "https://etraffic.dgt.es/camarasEtraffic/176130.jpg");
        let sg = json!({"items":[{"timestamp":"2026-12-16T23:49:00+08:00","cameras":[
            {"timestamp":"2026-12-16T23:48:30+08:00","image":"https://images.data.gov.sg/api/traffic-images/2026/12/abc/2701.jpg",
             "location":{"latitude":1.323957439,"longitude":103.8728576},"camera_id":"2701","image_metadata":{"height":1080,"width":1920}},
            {"image":"http://images.data.gov.sg/x.jpg","location":{"latitude":1.3,"longitude":103.8},"camera_id":"2702"}]}]});
        let c = parse_singapore(&sg);
        assert_eq!(c.len(), 1, "https only");
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-sg-2701", "LTA camera 2701"));
        assert_eq!(feed_of("cam-sg-2701").map(|f| f.key), Some("cam-sg"));
    }

    #[test]
    fn toronto_hk_iceland() {
        let t = "jsonTMCEarthCamerasCallback({\"Data\":[\n{\"Number\":\"8001\",\"Name\":\"YORK ST & BREMNER BLVD\",\"Latitude\":\"43.643120\",\"Longitude\":\"-79.381386\"},\n{\"Number\":\"x1\",\"Name\":\"bad\",\"Latitude\":\"43.6\",\"Longitude\":\"-79.3\"}]});";
        let c = parse_toronto(t);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].img, "https://opendata.toronto.ca/transportation/tmc/rescucameraimages/CameraImages/loc8001.jpg");
        let x = "<image-list>\n<image>\n<key>H429F</key>\n<description>Aberdeen Praya Road near Fish Market [H429F]</description>\n<latitude>22.24845</latitude>\n<longitude>114.1505</longitude>\n<url>https://tdcctv.data.one.gov.hk/H429F.JPG</url>\n</image>\n</image-list>";
        let c = parse_hk(x);
        assert_eq!((c[0].id.as_str(), c[0].img.as_str()), ("cam-hk-H429F", "https://tdcctv.data.one.gov.hk/H429F.JPG"));
        let is = json!([{"Myndavel":"Hellisheiði","Skyring":"Hellisheiði séð til vesturs","Slod":"https://www.vegagerdin.is/vgdata/vefmyndavelar/hellisheidi_1.jpg","Breidd":64.018296,"Lengd":-21.342636}]);
        assert_eq!(parse_iceland(&is)[0].id, "cam-is-hellisheidi_1");
    }

    #[test]
    fn lenient_json() {
        assert_eq!(loose_json("\u{feff}{\"a\":1}", "https://x.example/").unwrap()["a"].as_i64(), Some(1));
        assert!(loose_json("<xml/>", "https://x.example/").unwrap_err().contains("no JSON"));
        let v = loose_json(r#"{"features":[{"geometry":{"x": NaN, "y":NaN}}]}"#, "https://x.example/").unwrap();
        assert!(v["features"][0]["geometry"]["x"].is_null());
    }

    #[test]
    fn caltrans_and_wsdot() {
        let v = json!({"data":[{"cctv":{"index":"1","inService":"true",
            "location":{"locationName":"TV102 -- I-580 : West of SR-24","nearbyPlace":"Oakland","longitude":"-122.27291","latitude":"37.82539"},
            "imageData":{"static":{"currentImageURL":"https://cwwp2.dot.ca.gov/data/d4/cctv/image/tv102i580westofsr24/tv102i580westofsr24.jpg"}}}}]});
        let c = parse_caltrans(&v, 4);
        assert_eq!(c[0].id, "cam-ca-d4-tv102");
        assert_eq!(c[0].name, "I-580 : West of SR-24 (Oakland)");
        let w = json!({"features":[
            {"attributes":{"CameraID":1003,"CameraTitle":"I-5 at MP 3.2: Main St","ImageURL":"https://images.wsdot.wa.gov/sw/005vc00320.jpg"},"geometry":{"x":-13655105.3,"y":5725939.28}},
            {"attributes":{"CameraID":1001,"CameraTitle":"Oregon","ImageURL":"https://www.tripcheck.com/RoadCams/cams/x.jpg"},"geometry":{"x":-13656007.1,"y":5719738.5}}]});
        let c = parse_wsdot(&w);
        assert_eq!(c.len(), 1, "only WSDOT's own pictures");
        assert!((c[0].lat - 45.64).abs() < 0.05 && (c[0].lon + 122.67).abs() < 0.05, "{:?}", (c[0].lat, c[0].lon));
    }

    #[test]
    fn iowa_illinois_york_surrey() {
        let ia = json!({"features":[{"attributes":{"COMMON_ID":"CRTV57","Desc_":"CR - IA 100 @ MM 4.1 (Covington Rd)",
            "ImageURL":"https://atmsqf.iowadot.gov/SNAPSHOTS/PUBLIC/Metro/crtv57hd.jpeg"},"geometry":{"x":-91.76693,"y":42.012635}}],"exceededTransferLimit":true});
        let c = parse_iowa(&ia);
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-ia-CRTV57", "CR - IA 100 @ MM 4.1 (Covington Rd)"));
        assert!((c[0].lat - 42.012635).abs() < 1e-9 && (c[0].lon + 91.76693).abs() < 1e-9);
        let il = json!({"features":[
            {"attributes":{"CameraLocation":"I-294 at Golf Road","CameraDirection":"N","TooOld":"false",
             "SnapShot":"https://cctv.travelmidwest.com/snapshots/IL-ISTHA_1_Cook_NB_I-294_4205560_-8786770_1_N.jpg"},"geometry":{"x":-87.86770450712838,"y":42.05560708327364}},
            {"attributes":{"CameraLocation":"Old","CameraDirection":"S","TooOld":"true",
             "SnapShot":"https://cctv.travelmidwest.com/snapshots/old_S.jpg"},"geometry":{"x":-87.8,"y":42.0}}]});
        let c = parse_illinois(&il);
        assert_eq!(c.len(), 1, "a picture marked too old is left off");
        assert_eq!(c[0].id, "cam-il-IL-ISTHA_1_Cook_NB_I-294_4205560_-8786770_1_N");
        assert_eq!(c[0].name, "I-294 at Golf Road, looking N");
        let yrk = json!({"features":[{"attributes":{"FACILITYID":"21","photo":"https://ww5.yorkmaps.ca/webtrafficimages/loc21.jpg",
            "cameralocation":"Highway 7 and Leslie Street"},"geometry":{"x":-79.38230940047303,"y":43.84438561894178}}]});
        assert_eq!(parse_york(&yrk)[0].id, "cam-yrk-21");
        let sry = json!({"features":[
            {"attributes":{"CAMERAID":null,"LOCATION":null,"IMAGE":null},"geometry":{"x":-122.68234236655442,"y":49.1769859290026}},
            {"attributes":{"CAMERAID":null,"LOCATION":"83A Ave & 140 St","IMAGE":"https://stcameleonprod.blob.core.windows.net/prodcameleon-blob/TMCNVR02/enc_83A_140_cam1.jpg"},
             "geometry":{"x":-122.83443996879859,"y":49.154528432473406}},
            {"attributes":{"LOCATION":"Elsewhere","IMAGE":"https://stcameleonprod.blob.core.windows.net/someone-else/x.jpg"},"geometry":{"x":-122.8,"y":49.1}}]});
        let c = parse_surrey(&sry);
        assert_eq!(c.len(), 1, "no picture, or a picture outside Surrey's folder, is left off");
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-sry-enc_83A_140_cam1", "83A Ave & 140 St"));
        assert_eq!(feed_of("cam-sry-enc_83A_140_cam1").map(|f| f.key), Some("cam-sry"));
        assert_eq!(feed_of("cam-is-hellisheidi_1").map(|f| f.key), Some("cam-is"), "Iceland and Iowa stay apart");
    }

    #[test]
    fn newfoundland() {
        let v = json!({"features":[
            {"attributes":{"objectid":10,"globalid":"2c9117a7-18c5-487e-8f4d-5c523f465810","location":"Heart's Content Barrens",
             "url":"https://www.gov.nl.ca/ti/highway-cams/cameras/sites/heartscontent_amec/current.jpg","CamType":"CAM"},
             "geometry":{"x":-53.29388300039257,"y":47.83224999995166}},
            {"attributes":{"location":"Elsewhere on the site","url":"https://www.gov.nl.ca/other/sites/x/current.jpg"},"geometry":{"x":-53.0,"y":47.0}}]});
        let c = parse_newfoundland(&v);
        assert_eq!(c.len(), 1, "only the highway camera folder");
        assert_eq!((c[0].id.as_str(), c[0].name.as_str()), ("cam-nfld-heartscontent_amec", "Heart's Content Barrens"));
        assert!((c[0].lat - 47.83225).abs() < 1e-6 && (c[0].lon + 53.293883).abs() < 1e-6);
        assert_eq!(feed_of("cam-nfld-heartscontent_amec").map(|f| f.key), Some("cam-nfld"));
    }

    #[test]
    fn pictures() {
        assert_eq!(image_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(image_type(b"<html>"), None);
    }
}
