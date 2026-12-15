# Credits and licenses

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

This project is its own Rust code with its own name. "God's Eye View" is the
original author's name for their project; this project is not affiliated with it.
No images from the original project or its posts are included.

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
| Lightning | [NOAA GOES-19 and GOES-18 GLM](https://registry.opendata.aws/noaa-goes/) on the NOAA Open Data Dissemination program | US public domain; NOAA open data | Yes |
| Wind | [Open-Meteo](https://open-meteo.com/en/license) | CC BY 4.0 data; the free API is for non-commercial use. Labeled in the app. | Yes |
| Hurricane forecast cones | [NOAA NHC](https://www.nhc.noaa.gov/gis/) | [US public domain](https://www.weather.gov/disclaimer) | Yes |
| Airports, power plants, hospitals near home | [OpenStreetMap](https://www.openstreetmap.org/copyright) through the [Overpass API](https://wiki.openstreetmap.org/wiki/Overpass_API) | © OpenStreetMap contributors, [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). Asked once a week, cached. | Yes |
| NYC subway trains | [MTA GTFS-realtime](https://www.mta.info/developers/terms-and-conditions); stations from [data.ny.gov](https://data.ny.gov/) | MTA's own developer terms, not a standard license | No, opt-in (`NYC_SUBWAY=true`) |
| Boston buses | [MBTA V3 API](https://www.mbta.com/developers/v3-api) | MassDOT Developers License Agreement, not a standard license | No, opt-in (`BOSTON_BUSES=true`) |
| World radio stations | [Radio Browser](https://www.radio-browser.info/) | No data license stated | No, opt-in (`RADIO=true`) |
| Security news | BleepingComputer, Krebs on Security, The Hacker News RSS | Each publisher's terms; items link back | Yes |
| Headlines | Each publisher's RSS feed | Publisher's terms; items link back | Yes |
| Close-up 3D streets, land, water and buildings | [OpenFreeMap](https://openfreemap.org/) vector tiles, [OpenMapTiles](https://openmaptiles.org/) schema, [OpenStreetMap](https://www.openstreetmap.org/copyright) data | OSM data © OpenStreetMap contributors, [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). Credit shown on screen: "OpenFreeMap © OpenMapTiles Data from OpenStreetMap". No official backup address was found, so none is used. | Yes (`CITY_3D=true`) |
| Close-up 3D ground height | [Terrain Tiles on AWS](https://registry.opendata.aws/terrain-tiles/) (Mapzen / Tilezen Joerd), EU mirror as backup | Mixed open sources, see the terrain list below and [Tilezen's attribution page](https://github.com/tilezen/joerd/blob/master/docs/attribution.md) | Yes (`CITY_3D=true`) |
| Close-up 3D ground colour | [NASA GIBS](https://www.earthdata.nasa.gov/gibs) Blue Marble Next Generation (Web Mercator, up to level 8) | [NASA data use policy](https://www.earthdata.nasa.gov/learn/use-data/data-use-policy): no restrictions | Yes (`CITY_3D=true`) |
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

## Rust libraries

The program is built from open-source crates under MIT or Apache-2.0, including
axum, tokio, reqwest (rustls), serde, serde_json, chrono, sgp4, rust-embed (MIT),
zip, netcdf-reader (MIT or Apache-2.0),
wasm-bindgen, js-sys and web-sys.

## Planned for later phases

| What | Source | License or terms | On by default |
|---|---|---|---|
| Ships, wider | Open Waters AIS, AISHub | Personal or account-based | No, opt-in plugin (not built yet) |
| Speech to text | NVIDIA Parakeet | CC BY 4.0 | Yes |
| Sharper imagery | Esri, Google, Cesium | Their own terms | No, opt-in plugin |
