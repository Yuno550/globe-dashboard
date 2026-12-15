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
| Security news | BleepingComputer, Krebs on Security, The Hacker News RSS | Each publisher's terms; items link back | Yes |
| Headlines | Each publisher's RSS feed | Publisher's terms; items link back | Yes |

## Rust libraries

The program is built from open-source crates under MIT or Apache-2.0, including
axum, tokio, reqwest (rustls), serde, serde_json, chrono, sgp4, rust-embed (MIT),
wasm-bindgen, js-sys and web-sys.

## Planned for later phases

| What | Source | License or terms | On by default |
|---|---|---|---|
| Ships | Fintraffic Digitraffic | CC BY 4.0 | Yes |
| Ships, wider | Open Waters AIS, AISHub | Personal or account-based | No, opt-in plugin |
| 3D buildings | OpenFreeMap (OpenStreetMap data, OpenMapTiles schema) | MIT code; data ODbL | Yes |
| Speech to text | NVIDIA Parakeet | CC BY 4.0 | Yes |
| Sharper imagery | Esri, Google, Cesium | Their own terms | No, opt-in plugin |
