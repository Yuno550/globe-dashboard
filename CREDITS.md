# Credits and licenses

Northern Lights' own code is under the MIT License in `LICENSE`. Everything below
keeps its own license.

## Inspiration

The look and feature ideas are inspired by **God's Eye View** by Bilawal Sidhu
(https://github.com/bilawalsidhu/gods-eye-view), released under the MIT License:

> MIT License
>
> Copyright (c) 2026 Bilawal Sidhu
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

This project, Northern Lights (formerly Globe Dashboard), is its own Rust code with its own
name. "God's Eye View" is the
original author's name for their project; this project is not affiliated with it.
No pictures from the original project's posts are included. Its 3D fleet models
and two strips of its plane and ship view sprites (rendered by that project from
its own fleet models) are included (see below), under the same MIT License.

## Data and assets

Each copy of the app fetches data straight from these sources for the person
running it. Nothing is resold or passed on. Each license below was checked on
the linked official page.

| What | Source | License or terms | On by default |
|---|---|---|---|
| Earth day and night pictures | [NASA GIBS](https://www.earthdata.nasa.gov/gibs) (Blue Marble, Black Marble); backup NASA Visible Earth | [NASA data use policy](https://www.earthdata.nasa.gov/learn/use-data/data-use-policy): no restrictions. We acknowledge the use of imagery provided by services from NASA's Global Imagery Browse Services (GIBS), part of NASA's Earth Science Data and Information System (ESDIS). | Yes |
| Borders, states, cities, land | [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) | Public domain | Yes (bundled) |
| Earthquakes | [USGS](https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits) | US public domain | Yes |
| Fires, storms, volcanoes | [NASA EONET](https://eonet.gsfc.nasa.gov/) | [NASA data use policy](https://www.earthdata.nasa.gov/learn/use-data/data-use-policy) | Yes |
| Hurricanes | [NOAA NHC](https://www.nhc.noaa.gov/) | [US public domain](https://www.weather.gov/disclaimer) | Yes |
| Home weather alerts | [NOAA NWS](https://www.weather.gov/documentation/services-web-api) | [US public domain](https://www.weather.gov/disclaimer) | Yes |
| Weather alerts across Canada | [Environment and Climate Change Canada](https://eccc-msc.github.io/open-data/msc-data/alerts/readme_alerts_en/), MSC GeoMet OGC API `weather-alerts` collection (api.weather.gc.ca) | [Environment and Climate Change Canada Data Services End-use Licence](https://eccc-msc.github.io/open-data/licence/readme_en) (commercial use allowed). Credit shown on every card and in Feed Health: "Data Source: Environment and Climate Change Canada". | Yes (`CANADA_ALERTS=true`) |
| Weather warnings, Norway | [MET Norway](https://api.met.no/weatherapi/metalerts/2.0/) MetAlerts 2.0 GeoJSON (`current.json?lang=en`) | [NLOD 2.0 and CC BY 4.0](https://api.met.no/doc/License) (commercial use allowed; [terms of service](https://api.met.no/doc/TermsOfService): identifying User-Agent, polled no more than every 15 minutes). Credit on every card: "Data from MET Norway", with a note that it is shown as one pin per warned area and long text is shortened. Polled no more than every 10 minutes, retries included. | Yes (`EUROPE_ALERTS=true`) |
| Weather warnings, Sweden | [SMHI](https://opendata.smhi.se/apidocs/IBWwarnings/index.html) impact-based warnings (`ibww/api/version/1/warning.json`) | [Creative Commons Attribution 4.0](https://www.smhi.se/en/services/open-data/conditions-of-use-1.33347) (commercial use allowed). Credit on every card: "Source: SMHI", with the change note SMHI asks for (shown as one pin per warned area, long text shortened). | Yes (`EUROPE_ALERTS=true`) |
| Weather warnings, Finland | [Finnish Meteorological Institute](https://en.ilmatieteenlaitos.fi/open-data-sets-available) CAP warnings, Atom feed alerts.fmi.fi/cap/feed/atom_en-GB.xml | [CC BY 4.0](https://en.ilmatieteenlaitos.fi/open-data-licence). Credit on every card: "Source: Finnish Meteorological Institute", with a change note (one pin per warned area, long text shortened). | Yes (`EUROPE_ALERTS=true`) |
| Weather warnings, Germany | [Deutscher Wetterdienst](https://opendata.dwd.de/weather/alerts/cap/) open data server, CAP status files per district (`DISTRICT_DWD_STAT`, English) | [GeoNutzV](https://www.gesetze-im-internet.de/geonutzv/BJNR054700013.html), named as the use terms in DWD's own metadata record for its warnings ([GDI-DE catalogue](https://gdk.gdi-de.org/geonetwork/srv/api/records/de.dwd.vorhersage.warnungen.geoportal/formatters/xml)): commercial and non-commercial use, source notes kept. Credit on every card: "Source: Deutscher Wetterdienst (GeoNutzV); changed by this app: one pin per warned area, long text shortened" (the Veränderungshinweis GeoNutzV §3 asks for), plus the area-shape note each warning carries ("© GeoBasis-DE / BKG ... (Daten modifiziert)"). | Yes (`EUROPE_ALERTS=true`) |
| Weather warnings, Austria | [GeoSphere Austria](https://data.hub.geosphere.at/en/dataset/warnungen-v1) Warn API (`warnungen.zamg.at/wsapp/api/getWarnstatus`) | [CC BY 4.0](https://data.hub.geosphere.at/en/dataset/warnungen-v1). Positions are converted from Austria Lambert (EPSG:31287) by this app. Credit on every card: "Source: GeoSphere Austria". | Yes (`EUROPE_ALERTS=true`) |
| Weather warnings, Spain | [AEMET](https://www.aemet.es/es/rss_info/avisos/esp) CAP warnings, the national RSS channel's archive of all warnings in force | [AEMET legal notice](https://www.aemet.es/es/nota_legal): reuse for commercial and non-commercial purposes under Ley 37/2007, with AEMET named as the source, the meaning not changed, and no suggestion that AEMET endorses the use. Credit on every card: "Fuente: AEMET", with a change note; each card keeps AEMET's probability and the time AEMET issued the warning (the terms ask for the date of the last update), and only AEMET's own text past 900 characters is shortened, never the times, probability or credit. | Yes (`EUROPE_ALERTS=true`) |
| Typhoons and tropical cyclones (western Pacific, Indian Ocean, Southern Hemisphere) | [Joint Typhoon Warning Center](https://www.metoc.navy.mil/jtwc/rss/jtwc.rss) (US Navy and US Air Force) RSS feed and warning texts | US government work, so public domain in the US ([17 U.S.C. 105](https://www.copyright.gov/title17/92chap1.html#105)). The NHC still covers the Atlantic and eastern Pacific. | Yes (`TYPHOONS=true`) |
| Tsunami messages | NOAA [tsunami.gov](https://www.tsunami.gov/) Atom feeds of the Pacific Tsunami Warning Center (PTWC) and the National Tsunami Warning Center (NTWC) | [US public domain](https://www.weather.gov/disclaimer). Only messages from the last two days are pinned. | Yes (`TSUNAMI=true`) |
| Air quality in world cities | [Open-Meteo Air Quality API](https://open-meteo.com/en/docs/air-quality-api), from Copernicus Atmosphere Monitoring Service (CAMS) forecasts | CC BY 4.0 data; the free API is for non-commercial use. Labeled in the app like the weather layer. Values are CAMS model values for each city's area, not sensor readings, and each card says so. | Yes (`AIR_QUALITY=true`) |
| World weather | [Open-Meteo](https://open-meteo.com/en/license) | CC BY 4.0 data; the free API is for non-commercial use. Labeled in the app. | Yes |
| Satellites | [CelesTrak](https://celestrak.org/usage-policy.php) | No license stated; the app follows its usage policy (one download per 2-hour update, stops on errors) | Yes |
| Planes | [adsb.lol](https://www.adsb.lol/) | [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/) | Yes |
| Planes, wider | [OpenSky Network](https://opensky-network.org/about/terms-of-use) | Non-commercial use only | No, opt-in (`OPENSKY=true`) |
| Exploited bugs | [CISA KEV](https://www.cisa.gov/known-exploited-vulnerabilities-catalog); backup [cisagov/kev-data](https://github.com/cisagov/kev-data) | US public domain; the GitHub mirror is CC0 | Yes |
| Attack chance | [EPSS by FIRST](https://www.first.org/epss/) | Free to use; FIRST asks for credit. FIRST's own terms, not one of the standard licenses above. | Yes |
| Bug scores | [NVD](https://nvd.nist.gov/developers/terms-of-use) | This product uses the NVD API but is not endorsed or certified by the NVD. | Yes |
| Latest breach | [Have I Been Pwned](https://haveibeenpwned.com/) | [CC BY 4.0](https://haveibeenpwned.com/API/v3), with a visible link in the Cyber panel | Yes |
| Clouds over time | GOES-East, GOES-West and Himawari infrared (Band 13) through [NASA GIBS](https://www.earthdata.nasa.gov/gibs) | [NASA data use policy](https://www.earthdata.nasa.gov/learn/use-data/data-use-policy); NOAA and JMA imagery served by GIBS with no restrictions on use | Yes |
| Ships (Baltic) | [Fintraffic Digitraffic](https://www.digitraffic.fi/en/terms-of-service/) marine AIS | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/): "Source: Fintraffic / digitraffic.fi, license CC 4.0 BY" | Yes |
| Ships off Norway | [Norwegian Coastal Administration (Kystverket)](https://www.kystverket.no/en/sea-transport-and-ports/ais/access-to-ais-data/) open AIS stream (raw AIS over TCP, 153.44.253.27:5631, no registration). Fishing boats under 15 m and leisure craft under 45 m are left out by Kystverket. | [NLOD 2.0](https://data.norge.no/nlod/en/2.0), as stated on Kystverket's AIS access page | No, opt-in (`SHIPS_NORWAY=true`): the stream did not answer from GitHub's servers when checked |
| Trains in Finland | [Fintraffic Digitraffic](https://www.digitraffic.fi/en/railway-traffic/) rail API (train GPS positions and the live train list) | [CC BY 4.0](https://www.digitraffic.fi/en/terms-of-service/): "Source: Fintraffic / digitraffic.fi, license CC 4.0 BY" | Yes (`TRAINS=true`) |
| Buses, trams and trains in the Netherlands | [OVapi](https://gtfs.ovapi.nl/README) GTFS-realtime vehicle positions, by Stichting OpenGeo from the operators' NDOV open data | OVapi's README: "You are free to use this data, but there is no service level agreement (best-effort) nor are you allowed to say you represent or impersonate any of the transit agencies listed here." No standard license is named. | No, opt-in (`NL_TRANSIT=true`) |
| Aurora forecast and Kp | NOAA [Space Weather Prediction Center](https://www.swpc.noaa.gov/products/aurora-30-minute-forecast): OVATION aurora forecast (`ovation_aurora_latest.json`) and planetary K-index (`planetary_k_index_1m.json`) on services.swpc.noaa.gov | US public domain; NOAA states on its [open data registry](https://registry.opendata.aws/noaa-space-weather/) that its space weather data "are open to the public and can be used as desired". One pin per 15 degrees of longitude in each hemisphere. | Yes (`AURORA=true`) |
| Ocean buoys | NOAA [National Data Buoy Center](https://www.ndbc.noaa.gov/) latest observations (`latest_obs.txt`) and station names (`station_table.txt`) | US public domain ([NWS disclaimer](https://www.weather.gov/disclaimer); NDBC is part of the National Weather Service). Some stations belong to partners and are relayed by NDBC. Up to 400 stations, reports from the last three hours. | Yes (`BUOYS=true`) |
| Volcano alerts, US | [USGS Volcano Hazards Program](https://volcanoes.usgs.gov/vsc/api/volcanoApi) volcano API, elevated volcanoes | [US public domain](https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits) | Yes (`VOLCANOES=true`) |
| Volcano alert levels and felt earthquakes, New Zealand | [GeoNet](https://api.geonet.org.nz/) (Earth Sciences New Zealand): `volcano/val` and `quake?MMI=3`. Quakes at or above `QUAKE_MIN_MAG` are left to USGS so none show twice. | [CC BY 3.0 NZ](https://geonet.org.nz/policy). "We acknowledge the New Zealand GeoNet programme and its sponsors NHC, Earth Sciences NZ, LINZ, NEMA and MBIE for providing data used here." | Yes (`VOLCANOES=true`, `NZ_QUAKES=true`) |
| Rivers in flood, US | NOAA NWS [National Water Prediction Service](https://water.noaa.gov/) river gauge map service (`riv_gauges` layer 0, gauges at minor, moderate or major flood stage) | [US public domain](https://www.weather.gov/disclaimer) | Yes (`RIVERS=true`) |
| Flood warnings and alerts, England | [Environment Agency real-time flood-monitoring API](https://environment.data.gov.uk/flood-monitoring/doc/reference) (`/id/floods`, each area placed once from `/id/floodAreas`) | [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/). "This uses Environment Agency flood and river level data from the real-time data API (Beta)." | Yes (`RIVERS=true`) |
| Buses, trains, trams and ferries in South East Queensland | [Translink](https://translink.com.au/about-translink/open-data/gtfs-rt) GTFS-realtime vehicle positions (Queensland Government), no key | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | Yes (`TRANSIT_QLD=true`) |
| Buses, trains, trams and boats in Norway | [Entur](https://developer.entur.no/open-data/realtime) GTFS-realtime vehicle positions, every operator in Norway; the app names itself in the `ET-Client-Name` header as Entur asks | [NLOD](https://developer.entur.org/pages-intro-setup-and-access): "Data made available by Entur" (text credit; the app shows no logos) | Yes (`TRANSIT_NORWAY=true`) |
| Lightning | [NOAA GOES-19 and GOES-18 GLM](https://registry.opendata.aws/noaa-goes/) on the NOAA Open Data Dissemination program | US public domain; NOAA open data | Yes |
| Wind | [Open-Meteo](https://open-meteo.com/en/license) | CC BY 4.0 data; the free API is for non-commercial use. Labeled in the app. | Yes |
| Hurricane forecast cones | [NOAA NHC](https://www.nhc.noaa.gov/gis/) | [US public domain](https://www.weather.gov/disclaimer) | Yes |
| Airports, power plants, hospitals near home | [OpenStreetMap](https://www.openstreetmap.org/copyright) through the [Overpass API](https://wiki.openstreetmap.org/wiki/Overpass_API) | © OpenStreetMap contributors, [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). Asked once a week, cached. | Yes |
| NYC subway trains | [MTA GTFS-realtime](https://www.mta.info/developers/terms-and-conditions); stations from [data.ny.gov](https://data.ny.gov/) | MTA's own developer terms, not a standard license | No, opt-in (`NYC_SUBWAY=true`) |
| Boston buses | [MBTA V3 API](https://www.mbta.com/developers/v3-api) | MassDOT Developers License Agreement, not a standard license | No, opt-in (`BOSTON_BUSES=true`) |
| World radio stations | [Radio Browser](https://www.radio-browser.info/) | No data license stated | No, opt-in (`RADIO=true`) |
| Shortwave receiver links on radio cards | [ReceiverBook](https://www.receiverbook.de/map) (OpenWebRX) and the [rx-tx.info receiver map](https://rx-tx.info/map-sdr-points) (KiwiSDR, WebSDR, OpenWebRX; kiwisdr.com itself only serves plain http) | Links only; the app loads nothing from them | No, with radio |
| Security news | BleepingComputer, Krebs on Security, The Hacker News RSS | Each publisher's terms; items link back | Yes |
| Headlines | Each publisher's RSS feed | Publisher's terms; items link back | Yes |
| Close-up 3D streets, land, water and buildings | [OpenFreeMap](https://openfreemap.org/) vector tiles, [OpenMapTiles](https://openmaptiles.org/) schema, [OpenStreetMap](https://www.openstreetmap.org/copyright) data | OSM data © OpenStreetMap contributors, [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). Credit shown on screen: "OpenFreeMap © OpenMapTiles Data from OpenStreetMap". No official backup address was found, so none is used. | Yes (`CITY_3D=true`) |
| Close-up 3D ground height | [Terrain Tiles on AWS](https://registry.opendata.aws/terrain-tiles/) (Mapzen / Tilezen Joerd), EU mirror as backup | Mixed open sources, see the terrain list below and [Tilezen's attribution page](https://github.com/tilezen/joerd/blob/master/docs/attribution.md) | Yes (`CITY_3D=true`) |
| Close-up aerial photos in the US (zoom 11 to 16, inside the 50 states, Puerto Rico and the US Virgin Islands) | [USGS The National Map, USGS Imagery Only](https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer) tile cache (USDA NAIP orthoimagery, 1 m or finer) | US government work. The service's [data.gov record](https://catalog.data.gov/dataset/usgs-imagery-only-base-map-service-from-the-national-map) lists "Access Constraints: None" and "Use Constraints: None" and asks for acknowledgement; the app shows "Aerial photos: USDA, USGS The National Map" on screen while they are drawn, from the service's own copyright text. Tiles are asked for only while the close-up view looks at them, and kept on disk. | Yes (`US_IMAGERY=true`, needs `CITY_3D=true`) |
| Globe relief and sea-floor shading | [Terrain Tiles on AWS](https://registry.opendata.aws/terrain-tiles/), the 64 zoom-3 tiles (about 20 km a pixel), fetched once through the same tile cache as the close-up | Same terrain sources as above; ocean depths come from NOAA's ETOPO1 (public domain). See [Tilezen's attribution page](https://github.com/tilezen/joerd/blob/master/docs/attribution.md). Skipped when effects are turned down. | Yes (`CITY_3D=true`) |
| Close-up 3D ground colour | [NASA GIBS](https://www.earthdata.nasa.gov/gibs) Blue Marble Next Generation (Web Mercator, up to level 8) | [NASA data use policy](https://www.earthdata.nasa.gov/learn/use-data/data-use-policy): no restrictions | Yes (`CITY_3D=true`) |
| Real 3D buildings in Japanese cities (Tokyo, Osaka, Yokohama and the other cities that publish them) | [PLATEAU](https://www.mlit.go.jp/plateau/) 3D city models (CityGML, LoD1 and LoD2) from Japan's Ministry of Land, Infrastructure, Transport and Tourism, found through the PLATEAU data catalog API (api.plateauview.mlit.go.jp) | Public Data License 1.0 (公共データ利用規約 第1.0版, PDL1.0, compatible with CC BY 4.0), per the [PLATEAU site policy](https://www.mlit.go.jp/plateau/site-policy/). Credit shown on screen and in Feed Health: "出典：国土交通省 PLATEAU". The app converts the models into simple 3D meshes, so this is modified data: it was not made or checked by MLIT. Copyright in each model stays with the city that made it. Converted squares are saved on your computer. Where no model exists, the OpenStreetMap buildings above are drawn instead. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Real 3D buildings in North Rhine-Westphalia, Germany (Cologne, Düsseldorf, Dortmund, Essen and the rest of the state) | [3D-Gebäudemodelle LoD2](https://www.opengeodata.nrw.de/produkte/geobasis/3dg/) from Bezirksregierung Köln, Geobasis NRW, read through their [OGC API](https://ogc-api.nrw.de/3dg/v1/) as CityJSON | [Datenlizenz Deutschland – Zero – Version 2.0](https://www.govdata.de/dl-de/zero-2-0) (dl-de/zero-2-0), stated in the API's own description. No credit is required, but the app shows "Geobasis NRW" anyway. The app converts the models into simple 3D meshes, so this is modified data. Converted squares are saved on your computer. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Real 3D buildings in the Netherlands | [3DBAG](https://3dbag.nl/) by 3DGI and the 3D geoinformation research group at TU Delft, built from the Dutch BAG building register and AHN height data, read through the [3DBAG API](https://api.3dbag.nl/) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), as linked from the API's collection metadata. Credit shown on screen and in Feed Health. Converted into simple 3D meshes by this app, so this is modified data. A Dutch square can be tens of MB to download the first time; after that it is read from disk. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Real 3D buildings in Berlin | [3D-Gebäudemodelle im Level of Detail 2 (LoD 2)](https://gdi.berlin.de/geonetwork/srv/api/records/3c7c49af-00a4-3bcd-bc00-20e7f0f1b7bf) from the Geoportal Berlin (Senatsverwaltung für Stadtentwicklung, Bauen und Wohnen), 1 km CityGML tiles listed in its [ATOM download feed](https://gdi.berlin.de/data/a_lod2/atom/0.atom) | [Datenlizenz Deutschland – Zero – Version 2.0](https://www.govdata.de/dl-de/zero-2-0) (dl-de/zero-2-0), as stated in the dataset's metadata and the feed's rights line. No credit is required, but the app shows "Geoportal Berlin" anyway. Converted into simple 3D meshes by this app, so this is modified data. Downloaded tiles and converted squares are saved on your computer. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Real 3D buildings in Bavaria, Germany (Munich, Nuremberg, Augsburg and the rest of the state) | [3D-Gebäudemodelle (LoD2)](https://geodaten.bayern.de/opengeodata/OpenDataDetail.html?pn=lod2) from the Bayerische Vermessungsverwaltung (OpenData Bayern), 2 km CityGML tiles named in the state's own Metalink files and served from download1.bayernwolke.de | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), per the OpenData [terms of use](https://www.geodaten.bayern.de/odd/m/3/html/nutzungsbedingungen.html), with the source line "Bayerische Vermessungsverwaltung – www.geodaten.bayern.de", shown on screen, in Credits and in Feed Health. Converted into simple 3D meshes by this app, so the data was changed. A central Munich tile is over 100 MB the first time; after that the tile and the converted squares are read from disk. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Real 3D buildings in Brandenburg, Germany (Potsdam, Cottbus, Frankfurt (Oder), Brandenburg an der Havel and the rest of the state) | [3D-Gebäudemodelle LoD2](https://data.geobasis-bb.de/geobasis/daten/3d_gebaeude/lod2_gml/) from the Landesvermessung und Geobasisinformation Brandenburg (LGB), 1 km zipped CityGML tiles in UTM 33 | [Datenlizenz Deutschland – Namensnennung – Version 2.0](https://www.govdata.de/dl-de/by-2-0) (dl-de/by-2-0), as stated in the access constraints of LGB's own [LoD2 WFS](https://isk.geobasis-bb.de/ows/gebaeudelod2_wfs?SERVICE=WFS&REQUEST=GetCapabilities) and on the download folder. Credit shown on screen, in Credits and in Feed Health: "© GeoBasis-DE/LGB, dl-de/by-2-0 (Daten geändert)". Converted into simple 3D meshes by this app, so the data was changed. Tiles are small (mostly under 3 MB); downloaded tiles and converted squares are saved on your computer. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Real 3D buildings in Mecklenburg-Vorpommern, Germany (Rostock, Schwerin, Stralsund, Greifswald, Wismar and the rest of the state) | LoD2 building models from the Landesamt für innere Verwaltung M-V (LAiV), 2 km zipped CityGML tiles in UTM 33 named in its [INSPIRE ATOM download feed](https://www.geodaten-mv.de/dienste/gebaeude_atom) ([service description](https://www.laiv-mv.de/static/LAIV/Geoinformation/Dateien/Kurzbeschreibungen/Kurzbeschreibung_ATOM_3DGbm.pdf)) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0), as stated in the feed's rights line and the service description, with the credit "© GeoBasis-DE/M-V" and the year of the last data delivery. The app shows "© GeoBasis-DE/M-V" with the newest year found in the tiles' own creation dates, on screen, in Credits and in Feed Health. Converted into simple 3D meshes by this app, so the data was changed. Downloaded tiles and converted squares are saved on your computer. | Yes (`CITY_MODELS=true`, needs `CITY_3D=true`) |
| Public road cameras, London | TfL JamCams through the [TfL Unified API](https://api.tfl.gov.uk/) | [TfL open data terms](https://tfl.gov.uk/info-for/open-data-users/): "Powered by TfL Open Data. Contains OS data © Crown copyright and database rights". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Finland roads | [Fintraffic Digitraffic](https://www.digitraffic.fi/en/) weather cameras | [CC BY 4.0](https://www.digitraffic.fi/en/terms-of-service/), "Fintraffic / digitraffic.fi". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, British Columbia | [DriveBC](https://www.drivebc.ca/) webcams | [Open Government Licence – British Columbia](https://www2.gov.bc.ca/gov/content/data/open-data/open-government-licence-bc). Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, New South Wales | [Live Traffic NSW](https://www.livetraffic.com/), Transport for NSW | [CC BY 4.0](https://opendata.transport.nsw.gov.au/dataset/live-traffic-cameras). Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Calgary | [Open Calgary](https://data.calgary.ca/) traffic cameras | [Open Government Licence – City of Calgary](https://data.calgary.ca/stories/s/Open-Calgary-Terms-of-Use/u45n-7awa). Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Toronto | [City of Toronto open data](https://open.toronto.ca/) traffic cameras | [Open Government Licence – Toronto](https://www.toronto.ca/city-government/data-research-maps/open-data/open-data-licence/). Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Hong Kong | Transport Department through [DATA.GOV.HK](https://data.gov.hk/) | [DATA.GOV.HK terms of use](https://data.gov.hk/en/terms-and-conditions). Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Iceland roads | Icelandic Road and Coastal Administration ([Vegagerðin](https://www.vegagerdin.is/)) | [CC BY 4.0](https://www.vegagerdin.is/vegagerdin/gagnasafn/vefthjonustur/terms-and-conditions). Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Norway roads | [Statens vegvesen](https://www.vegvesen.no/) DATEX camera list | [NLOD 2.0](https://data.norge.no/nlod/en/2.0): "Contains data under the Norwegian licence for Open Government data (NLOD) distributed by Statens vegvesen". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Spain highways | [DGT National Access Point](https://nap.dgt.es/en/dataset/camaras-dgt-datex2-v3-7), DATEX II camera list, pictures from etraffic.dgt.es. Covers Spain except the Basque Country and Catalonia, which run their own roads. | Creative Commons Attribution, as stated on the dataset page: "Dirección General de Tráfico (DGT)". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Singapore expressways | Land Transport Authority [Traffic Images](https://data.gov.sg/datasets/d_6cdb6b405b25aaaacbaf7689bcc6fae0/view) on data.gov.sg | [Singapore Open Data Licence](https://data.gov.sg/open-data-licence): "Contains information from Traffic Images by the Land Transport Authority, accessed from data.gov.sg". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Iowa | [Iowa DOT](https://511ia.org/) traffic cameras ([ArcGIS Online item](https://www.arcgis.com/home/item.html?id=c4063f200a7b4da5826e2ac86c677cf5)) | CC BY 4.0, as stated on Iowa DOT's own item page; credited to the Iowa Department of Transportation. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Illinois | Illinois DOT through [Travel Midwest](https://www.travelmidwest.com/) ([ArcGIS Online item](https://www.arcgis.com/home/item.html?id=8a885da23dfb46caaa1827ad920fb5b1)) | CC BY-SA 2.0, as stated on IDOT's own item page; credited to the Illinois Department of Transportation, Travel Midwest. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, York Region (Ontario) | [York Region open data](https://www.york.ca/york-region/statistics-and-data/open-data) traffic cameras | York Region Open Data Licence: "Contains public sector information made available under The Regional Municipality of York's Open Data Licence". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Surrey (British Columbia) | [City of Surrey open data](https://www.surrey.ca/services-payments/online-services/open-data) traffic cameras | Open Government Licence – Surrey: "Contains information licensed under the Open Government Licence – Surrey". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Newfoundland and Labrador | [Transportation and Infrastructure](https://www.gov.nl.ca/ti/roads/home/) highway cameras | [Open Government Licence – Newfoundland and Labrador](https://opendata.gov.nl.ca/public/opendata/page/?page-id=licence): "Contains information licensed under the Open Government Licence - Newfoundland and Labrador". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Luxembourg motorways | [CITA](https://www.cita.lu/) camera list ([data.public.lu dataset](https://data.public.lu/en/datasets/cita-cameras-autoroute/)) | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/), as stated on the dataset page; credited to CITA as a courtesy. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Geneva | Canton of Geneva, Office cantonal des transports, through SITG ([opendata.swiss dataset](https://ckan.opendata.swiss/en/dataset/infomobilite-cameras-de-surveillance-du-trafic)) | opendata.swiss "Open use. Must provide the source." (commercial use allowed): "Source: Office cantonal des transports, République et canton de Genève". Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Lyon | Métropole de Lyon Criter web cameras on [data.grandlyon.com](https://data.grandlyon.com/) ([data.gouv.fr dataset](https://www.data.gouv.fr/fr/datasets/cameras-web-criter-de-la-metropole-de-lyon/)) | [Licence Ouverte / Open Licence 2.0](https://www.data.gouv.fr/fr/datasets/cameras-web-criter-de-la-metropole-de-lyon/), credited to the Métropole de Lyon. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | Yes (`CAMERAS=true`) |
| Public road cameras, Caltrans (California highways) | [Caltrans CWWP2](https://cwwp2.dot.ca.gov/) CCTV lists | Public, but no data license stated. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | No, opt-in (`CAMERAS_EXTRA=true`) |
| Public road cameras, WSDOT (Washington State) | [WSDOT](https://wsdot.wa.gov/) traffic cameras | Public, but no data license stated. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | No, opt-in (`CAMERAS_EXTRA=true`) |
| Public road cameras, Austin | [City of Austin open data](https://data.austintexas.gov/) traffic cameras | Public, but no data license stated. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | No, opt-in (`CAMERAS_EXTRA=true`) |
| Public road cameras, Nebraska | [Nebraska DOT](https://giscat.ne.gov/dot/rest/services/HighwayCamerasDOT/MapServer) highway camera layer | Public, but no data license stated (NDOT asks to be acknowledged); credited to the Nebraska Department of Transportation. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | No, opt-in (`CAMERAS_EXTRA=true`) |
| Public road cameras, New York City | [NYC DOT](https://www.nyc.gov/html/dot/html/about/datafeeds.shtml) traffic cameras | NYC DOT asks for a data-sharing agreement. Pictures are fetched by your own server, only from the agency's own image host, and are never stored. | No, opt-in (`NYC_DOT_CAMERAS=true`, only with an agreement) |
| 3D planes, ships, trains and buses in the close-up view | The fleet models from [God's Eye View](https://github.com/bilawalsidhu/gods-eye-view) (commit 8b12d48), unpacked into plain `.gmesh` files in `web/models` by `tools/convert_models.mjs` | [MIT](https://github.com/bilawalsidhu/gods-eye-view/blob/main/LICENSE), Copyright (c) 2026 Bilawal Sidhu; a copy is in `web/models/LICENSE-GEV.txt`. The ISS and Tiangong models from the same fleet are drawn at their live positions (worked out from CelesTrak orbit data) in the station view. The table that picks a model and its life-size length from a plane's type code (as adsb.lol publishes it) or ADS-B category is copied from the same project's `types.json` (MIT). Other satellites use a small satellite shape built in this app's own code. | Yes |
| Shaded plane and ship symbols on the globe, and the extra looks, scopes and keys added in round 2 | Plane and ship sprites: the straight-down cells of `public/sprites/aircraft-views.webp` and `vessel-views.webp` from [God's Eye View](https://github.com/bilawalsidhu/gods-eye-view) (commit 27a4f9c), cut into `web/models/plane-sprites.png` and `ship-sprites.png` by `tools/gev_sprites.py` (see `web/models/SPRITES.md`). Ported in this app's own Rust and JavaScript from the same project's ideas and code: the Noir and Anime sensor looks (its film-noir and anime styles), the satellite footprint and sensor cone (`satelliteSensorVolume`), the sun and moon ring (`celestialRing`), the heading-up radar scope round a locked plane or ship (`cockpitRadar`), the cursor point and P to copy it (`hudCursor`), north lock (Shift+N), orbit (O), the frame-rate readout (`) and split-flap status text (`splitFlap`) | [MIT](https://github.com/bilawalsidhu/gods-eye-view/blob/main/LICENSE), Copyright (c) 2026 Bilawal Sidhu; the sprites' own README in that repository (`public/sprites/README.md`) says they contain no third-party artwork and fall under the same MIT license. A copy of the license is in `web/models/LICENSE-GEV.txt`. | Yes |
| Flood maps | [Copernicus Emergency Management Service, Rapid Mapping](https://rapidmapping.emergency.copernicus.eu/) | [Copernicus EMS terms](https://mapping.emergency.copernicus.eu/terms-and-conditions/): free reuse with the source named. Its own terms, not one of the standard licenses above. | Yes (`FLOODS=true`) |

### Terrain sources (from Tilezen's attribution list)

Ground height in the close-up 3D view comes from these, as listed by Tilezen:

- Mapzen (hosted terrain tiles)
- SRTM, GMTED2010 and 3DEP data courtesy of the U.S. Geological Survey (public domain)
- Global ETOPO1 terrain data, U.S. National Oceanic and Atmospheric Administration (public domain in the US)
- EU-DEM: produced using Copernicus data and information funded by the European Union
- © Commonwealth of Australia (Geoscience Australia) 2017, CC BY 4.0
- © offene Daten Österreichs, Digitales Geländemodell (DGM) Österreich, CC BY 3.0 AT
- Contains information licensed under the Open Government Licence, Canada
- Source: INEGI, Continental relief, 2016 (INEGI free use license)
- Crown copyright (c) Land Information New Zealand and the New Zealand Government, CC BY 3.0 NZ
- © Kartverket, CC BY 4.0
- © Environment Agency copyright and/or database right 2015, Open Government Licence v3
- ArcticDEM: DEMs created from DigitalGlobe, Inc., imagery and funded under National Science Foundation awards 1043681, 1559691 and 1542736

## Voice and the Ask box (Phase 5, in the full download only)

None of these come with the program. Each one downloads only when you press
DOWNLOAD in the Voice and Ask panel, from the exact file version listed, and
is checked against its SHA-256 fingerprint before use. DELETE removes it.

| What | Source | License | On by default |
|---|---|---|---|
| Speech to text (default) | [NVIDIA Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), ONNX int8 copy by [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | Download on request |
| Speech to text, English on low memory | [Moonshine base](https://huggingface.co/moonshine-ai/moonshine) by Moonshine AI (formerly Useful Sensors) | [MIT](https://huggingface.co/moonshine-ai/moonshine) | Download on request |
| Browser speech fallback | Your browser's own speech service | Your browser's terms. Chrome sends audio to Google and Safari to Apple; the app asks before using it. | Only after you agree |
| Speech to text, about 100 languages | [Whisper base](https://github.com/openai/whisper) by OpenAI, ggml copy from [whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) by Georgi Gerganov, run by the separate `northern-lights-whisper` helper program (whisper-rs + whisper.cpp) | [MIT](https://github.com/ggml-org/whisper.cpp/blob/master/LICENSE) | Download on request |
| Read-aloud voice (offline) | [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) by hexgrad, ONNX copy by [onnx-community](https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX), voice af_heart | [Apache-2.0](https://huggingface.co/hexgrad/Kokoro-82M) | Download on request |
| **GPL-3.0 part:** words into sounds for Kokoro | [eSpeak NG](https://github.com/espeak-ng/espeak-ng) rules and English data, through the Rust [espeak-ng crate](https://crates.io/crates/espeak-ng) | [GPL-3.0-or-later](https://github.com/espeak-ng/espeak-ng/blob/master/COPYING) | Built into the full download |
| Read-aloud answers (fallback) | Your browser's own voices (speechSynthesis) | Built into the browser | Yes, when Kokoro isn't downloaded |
| Ask box model | [Qwen3 1.7B GGUF](https://huggingface.co/Qwen/Qwen3-1.7B-GGUF) by the Qwen team, Alibaba Cloud | [Apache-2.0](https://huggingface.co/Qwen/Qwen3-1.7B-GGUF) | No. Ask box is off until you turn it on, and the model downloads only on request |
| Country facts for the Ask box | [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) admin-0 countries (population, GDP estimate, capital, continent, with the year the figure is from) | Public domain | Yes (bundled) |
| Unusual activity flags | Counted on your computer from the feeds above (30-day baselines) | Nothing new | Yes |

**License note for the full download.** The Kokoro voice turns words into sounds with
eSpeak NG, which is GPL-3.0. Because it is built into the program, any build made with the
`kokoro` feature (the full download) is GPL-3.0 as a whole. The light download (no voice
features) doesn't include eSpeak NG and keeps the MIT/Apache-2.0 terms of the rest of the
code. See [Debian's copyright record](https://metadata.ftp-master.debian.org/changelogs/main/e/espeak-ng/stable_copyright)
and the [Kokoro author's note](https://huggingface.co/hexgrad/Kokoro-82M/discussions/50).

**Whisper runs in its own program.** whisper.cpp and llama.cpp (used by the Ask model)
each carry their own copy of the ggml library and can't be linked into one program, so
the full download ships a second small program, `northern-lights-whisper`, that the main program
starts only when Whisper is the chosen speech model.

## Rust libraries

The program is built from open-source crates under MIT or Apache-2.0, including
axum, tokio, reqwest (rustls), serde, serde_json, chrono, sgp4, rust-embed (MIT),
zip, netcdf-reader (MIT or Apache-2.0), sha2,
wasm-bindgen, js-sys and web-sys. The full download adds
[transcribe-rs](https://crates.io/crates/transcribe-rs) (MIT), which runs the
speech models through ONNX Runtime (MIT),
[llama-cpp-2](https://crates.io/crates/llama-cpp-2) (MIT or Apache-2.0) around
llama.cpp (MIT), and sysinfo (MIT) for the memory check.
On Windows, [winresource](https://crates.io/crates/winresource) (MIT) puts the icon and
version details into the programs at build time.

## Installer and updates

The Windows installers are made with [Inno Setup](https://jrsoftware.org/isinfo.php)
by Jordan Russell and Martijn Laan (Inno Setup License, a permissive license:
https://jrsoftware.org/files/is/license.txt); the setup program contains Inno Setup's
own code. The app icon is drawn in code by `tools/release/make_icon.py` (no outside
artwork). The update check reads this repo's public releases through the GitHub REST
API (https://docs.github.com/en/rest/releases/releases).

The assistant adds [keyring](https://crates.io/crates/keyring) (MIT or Apache-2.0),
which keeps API keys in the computer's own credential store, and uses
[ring](https://crates.io/crates/ring) (Apache-2.0 style ISC/OpenSSL terms, already in the
build through rustls) for the ChatGPT sign-in's signature check. Cloud models are the
user's own accounts with Anthropic, OpenAI or Google, under those providers' terms.

## Planned for later phases

| What | Source | License or terms | On by default |
|---|---|---|---|
| Ships, wider | Open Waters AIS, AISHub | Personal or account-based | No, opt-in plugin (not built yet) |
| Sharper imagery | Esri, Google, Cesium | Their own terms | No, opt-in plugin |
