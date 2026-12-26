# Hand-off: Northern Lights (Rust; formerly Globe Dashboard v2)

Build notes, round by round. Some entries describe how things stood when written.
The code is on `main` (public, MIT). No release is published yet.

## How to run it

1. In GitHub Actions, open the latest green CI run on `main`, then Artifacts.
2. Download `northern-lights-windows-full` (everything) or `northern-lights-windows`
   (no voice or Ask, smaller). Unzip it.
3. Double-click `northern-lights.exe`. The browser opens http://127.0.0.1:8788.
   Windows may warn because the program isn't signed: "More info", then "Run anyway".
4. Optional: copy `.env.example` to `.env` next to the exe to set your home place and
   turn opt-in plugins on. `--no-browser` skips the tab. `RECORD_TO` and `PLAY_FROM`
   record the live feeds to a file and play it back (see the README).

Nothing else is installed: no Node, Python, LM Studio, Ollama or Pinokio. Voice and Ask
models download inside the app only when you press their button.

## What was added (Phases 1 to 5)

- One Rust program (axum and tokio) with the whole page built in (rust-embed). The page is
  Rust compiled to WebAssembly and draws the Earth with WebGL.
- Phase 1: feed registry with backoff and on-disk last-good copies, Feed Health panel with
  each feed's license and source, RAW PAYLOAD as plain text, Cyber panel (CISA KEV, EPSS,
  NVD, Have I Been Pwned, security news), planes from adsb.lol, NASA GIBS Earth pictures.
- Phase 2: tilt and heading, sunlit atmosphere and city lights, click-to-track with smooth
  trails, detection boxes, Inspect cards, Nearby radius, shareable view links.
- Phase 3: ships (Baltic AIS), lightning, wind, clouds through time, hurricane cones,
  airports, power plants and hospitals near home, satellite types and passes, place
  dossiers, "while you were away" replay, `.globe` export files.
- Phase 4: close-up 3D view with terrain, OpenFreeMap streets and buildings, NASA ground
  colour, chase and cockpit cameras, Copernicus flood maps.
- Phase 5: command bar, mic button, Ask box with country facts, optional local speech
  (Parakeet default, Moonshine) and an optional local Ask model (Qwen3 1.7B),
  model files checked against pinned SHA-256 fingerprints, read-only local MCP endpoint,
  director scenes, alert tuning (only ever quieter), 30-day Unusual activity flags,
  a weekly Feed Doctor issue in GitHub, and saved 3D tiles as the backup when a tile
  server is down.
- God's Eye View's 125 fleet models (planes, ships, trains, buses) drawn life size in
  the close-up view, unpacked by a CI job into plain files, with MIT credit.
- Security: listens on 127.0.0.1 by default; any other HOST refuses to start without a
  DASH_TOKEN of 16+ characters, and every request then needs it. Upstream text and AI
  answers are shown as plain text. Only https links. No keys in the repo.

## What was removed or left out, and why

- LM Studio: removed from every plan, per the spec (zero installs).
- Sample data and demo mode: removed on 2026-12-17. The made-up pins, planes, ships,
  cameras and the plane emergency (SMP711), the `--demo` flag and `DEMO` setting, the
  "(demo: sample data only)" line, the SAMPLE badges and rings, and the fallback that
  showed sample pins when every feed failed are all gone. With no internet the globe
  stays empty and says "No live data yet: check your connection"; Feed Health shows
  each feed's error. Tests and the static preview use a recording of the live feeds
  instead (`RECORD_TO`, `PLAY_FROM`), marked with the time it was made.
- Nothing else from the earlier left-out list. On Dec 16 these four were added:
  - Kokoro read-aloud voice (download on request in Voice and Ask). It uses eSpeak NG,
    which is GPL-3.0, so the full download is GPL-3.0 as a whole. Labeled in CREDITS.md
    and in the Credits panel. The browser's voices are the fallback.
  - Whisper speech to text, run by a separate helper program (northern-lights-whisper) next to the
    main program, so whisper.cpp and llama.cpp never link into one binary.
  - The helper runs on any x86-64 PC with AVX2 since round 10. Before, whisper.cpp was built for
    the exact processor of the computer that built it (its build script ignores the GGML_NATIVE
    variable CI set), so a build made on an AVX-512 server crashed on a PC without it
    ("signal: 4 (SIGILL)"). `.cargo/config.toml` now hands CMake `tools/build/portable.cmake`,
    and CI checks that the helper holds no AVX-512 instruction.
  - ISS and Tiangong 3D models, drawn at their live CelesTrak orbit positions. Select the
    station and press STATION VIEW, or say "show me the ISS" or "Tiangong up close".
  - Shortwave receiver link on radio cards: the rx-tx.info receiver map (it lists KiwiSDR
    receivers). kiwisdr.com itself only serves plain http, so it isn't linked.
- OpenFreeMap backup server: there is no official one, so tiles you've seen are saved on
  disk and used when it's down. The home area is saved at start.
- Nepal flood scene: skipped, as asked.
- The Node v1 globe: kept as is, separate, in `globe-dashboard/` of the project files.
  The World Dashboard was not touched.
- More countries (Dec 17). Added: Spain's DGT cameras (about 2,000, Creative Commons
  Attribution), Singapore's LTA cameras (Singapore Open Data Licence; the list had 8 cameras
  when checked), and real buildings for North Rhine-Westphalia (dl-de/zero-2-0) and the
  Netherlands (3DBAG, CC BY 4.0). Left out:
  - Madrid city cameras: the list is open, but the pictures refuse outside requests (403).
  - Québec (Québec 511): CC BY 4.0 list, but it only links a web page behind a bot check,
    with no still picture.
  - New Zealand (NZTA): terms limit use to non-commercial.
  - Queensland, Sweden (Trafikverket), Ontario 511, Alberta 511: need a key, or the
    license couldn't be confirmed.
  - Taiwan, Estonia and Germany's Autobahn API: no license confirmed from an official page.
  - Catalonia: pictures only over plain http.
- World alerts and air (Dec 17). Added: weather alerts across Canada (ECCC), typhoons and
  cyclones from the Joint Typhoon Warning Center, tsunami messages from NOAA's PTWC and
  NTWC, and air quality in about 40 world cities from Open-Meteo (CAMS). Left out:
  - Europe's MeteoAlarm warnings: EUMETNET's general terms allow only private, research and
    educational use unless EUMETNET agrees in writing, and forbid automated extraction.
    No open license was found, so it isn't fetched, not even as an opt-in.
  - GDACS: its terms name no license.
  - Dutch PDOK 3D tiles and Swiss swissBUILDINGS3D: only packed tile formats (zip or 3D
    Tiles), and the Swiss terms weren't checked. 3DBAG covers the Netherlands instead.
- European weather warnings (round 5, alerts builder). In place of MeteoAlarm, six national
  weather services' own warnings, each under an open license confirmed on its own page, all
  on by default (`EUROPE_ALERTS=true`) and pinned as "wxalert" like Canada's (one pin per
  warned area; yellow 1, orange 2, red 3): MET Norway MetAlerts (NLOD 2.0 / CC BY 4.0),
  SMHI Sweden (CC BY 4.0), FMI Finland CAP feed (CC BY 4.0), DWD Germany CAP files from
  opendata.dwd.de (GeoNutzV), GeoSphere Austria Warn API (CC BY 4.0, Austria Lambert turned
  into degrees in `wxwarn::austria_lambert`) and AEMET Spain CAP archive (reuse with AEMET
  named). The CAP reader is `sources/cap.rs`; the feeds are in `sources/wxwarn.rs`. Left out:
  - Met Éireann (Ireland): CC BY 4.0 plus "don't alter, keep up to date", but its JSON and
    CAP name areas only by code (EI01, EMMA_ID), with no polygons, so there is nowhere to pin.
  - UK Met Office (NSWWS): its open licence allows reuse, but the warnings API needs a key
    from a request form.
  - Australia (BoM): no open license stated for warnings, and its copyright page forbids
    scraping or automated extraction.
  - Hong Kong Observatory: the HKO site's terms forbid commercial use without written
    permission; the DATA.GOV.HK terms for the same data weren't confirmed here.
  - MetService New Zealand: no open license found for its CAP warnings.
  - Japan (JMA): the warning JSON names areas by code only, with no shapes in the feed.
  - KNMI, Météo-France Vigilance, AEMET OpenData API: need a key or account (AEMET's
    key-free CAP channel is used instead).
  - DMI, MeteoSwiss, Iceland, Brazil (INMET): no open warnings feed with a license
    confirmed from an official page this round.
  - DWD's GeoServer WFS (maps.dwd.de): its robots rules refuse automated reading, so the
    open data file server is used instead.
- Moving things and more cameras (Dec 17). Added: every train in Finland from Fintraffic
  Digitraffic (CC BY 4.0, on), and public road cameras from Iowa DOT (CC BY 4.0), Illinois
  DOT through Travel Midwest (CC BY-SA 2.0), York Region (York Region Open Data Licence),
  the City of Surrey (Open Government Licence – Surrey) and Newfoundland and Labrador (Open
  Government Licence – Newfoundland and Labrador), all on. Ships off Norway (Kystverket)
  and Dutch transit (OVapi) are opt-in; see below.
- Round 1 cameras (Dec 17). Added, on: Luxembourg's CITA motorway cameras (CC0 1.0, about
  90), the Canton of Geneva (opendata.swiss open use with source, 18) and the Métropole de
  Lyon's Criter web cameras (Licence Ouverte 2.0, 15). Opt-in (`CAMERAS_EXTRA`): Nebraska DOT
  (about 550 in service with a picture; public, no license stated). `tools/ci/probe-cams2.sh` checks them live.
  Left out:
  - Málaga: CC BY-SA 4.0 list, but its picture host did not resolve from outside.
  - Utah UDOT's open CCTV layer: last updated 2020 and marked informational only; UDOT's
    current list needs a developer key.
  - Missouri MoDOT and Maryland CHART: video streams only, no still pictures.
  - Ontario MTO: OGL-Ontario list, but its server did not answer from outside.
  - Ontario 511, Alberta 511, New Brunswick 511, Yukon 511, Wisconsin 511, Ottawa, NCDOT,
    Queensland and Sweden (Trafikverket): a developer key or registration (and for
    Trafikverket a POST API), so not fetched.
  - Kentucky, Idaho, Oregon (through a third party), Dublin/Fingal, Bellevue (written
    permission for commercial use), Taiwan county CCTV (streams): no open license confirmed,
    or no https still pictures.
  - Sioux Falls, Seattle, DC DDOT, Sheffield, Leeds, Durham: open camera lists without
    picture addresses.
- Real buildings for Berlin and Bavaria (Dec 17). Berlin: Geoportal Berlin LoD2, 1 km zipped
  CityGML tiles in UTM 33 (dl-de/zero-2-0). Bavaria: Bayerische Vermessungsverwaltung LoD2,
  2 km CityGML tiles in UTM 32 (CC BY 4.0, per the portal's own product list), fetched in pieces
  from both official hosts because a central Munich tile is 120-160 MB. Downloaded tiles are
  kept on disk (newest 4) so the squares that share a tile download it once. Left out:
  - New York City: the only official 3D buildings (OTI's "3-D Building Model" on NYC Open
    Data, 2014, marked historical) come as one citywide 916 MB zip, in State Plane feet, with
    no per-area download. The TU Munich CityGML version is not an official source.
  - Other US cities: none found with official open LoD2 in per-area CityGML or CityJSON.
    Washington, DC publishes a 3D buildings scene layer (ArcGIS I3S) that could be a later
    candidate; its format and terms weren't checked.
- Real buildings for Brandenburg and Mecklenburg-Vorpommern (round 1, cities helper).
  Brandenburg: LGB LoD2, 1 km zipped CityGML tiles in UTM 33 named `lod2_33EEE-NNNN.zip`
  in the open folder on data.geobasis-bb.de (dl-de/by-2-0, "© GeoBasis-DE/LGB"). M-V: LAiV
  LoD2, 2 km zipped CityGML tiles in UTM 33 named `lod2_33_EEE_NNNN_2_gml.zip` in its ATOM
  feed (CC BY 4.0, "© GeoBasis-DE/M-V" plus the year, read from the tiles' creation dates).
  Both reuse the Berlin tile code. Real model roofs now get one of three colours and a
  pitched or flat look, and walls darken near the ground. `tools/ci/probe-cities2.sh` checks
  one tile of each. Left out this round (no per-area tiles, or license or download not
  confirmable from an official page here): Hamburg, Hesse, Saxony, Thuringia, Lower Saxony,
  Saxony-Anhalt, Switzerland (CityGML tiles about 120 MB, terms page not read), Helsinki,
  Montreal (tiles per borough with no grid index), Vienna, New York.
- Real buildings for New York City and San Francisco (round 5, cities builder). New York:
  NYC Open Data "BUILDING" footprints (5zhs-2jue, NYC OTI), which carry each building's roof
  height and ground elevation in feet; read per square through the Socrata API with a
  `within_box` query (no 916 MB zip), and stood up as blocks (footprints.rs). Terms: NYC Admin.
  Code § 23-502(d), public data sets "without any restrictions on their use"; the City may ask
  for the source, version and changes to be named, so the map credit names all three (the
  version is the day the square was fetched). The dataset page itself names no license.
  San Francisco: DataSF "Building Footprints" (ynuv-fyni, ODC PDDL 1.0) with LiDAR ground and
  median heights. Both on, in Feed Health and Credits. `tools/ci/probe-b2-cities.sh` checks one
  square of each (not wired into ci.yml yet). Left out this round:
  - Washington, DC: the CC BY 4.0 "3D Buildings 2024" layer serves its shapes only as binary
    multipatch, and the footprint layer has no heights.
  - Philadelphia: footprints carry heights, but the City's terms forbid commercial use without
    written permission.
  - Melbourne (2023 Building Footprints, CC BY 4.0, per-part heights in AHD): a strong candidate,
    but its API answer and docs couldn't be read from the builder's sandbox, so the address and
    format weren't confirmed; the probe script prints what it answers.
  - Hamburg (one 2019 citywide GML download), Saxony (download portal only, no tile addresses
    found), Thuringia and Lower Saxony (no tile addresses confirmable; Lower Saxony's catalogue
    was down for maintenance), Helsinki (3D buildings only as KMZ/SketchUp), Vienna (city site
    unreachable for checking), Switzerland, Montreal: as before.
  - Known limits (checker): blocks use one height per footprint. San Francisco's is the LiDAR
    median height, except (round 10) a tower with a median of 50 m or more whose highest LiDAR
    point agrees within a tenth with the dataset's separate 2010 model: that one stands at its
    highest point (156 of the 204 such towers on Dec 24, 2026; the Transamerica Pyramid,
    201006.0000687, went from 68 m to 258 m). It is still a plain block, so a pyramid shows as a
    slab of the right height. Towers on a wide low podium (median under 50 m, like
    201006.0000534) and towers built after 2010 keep the median. New York's 23 "cantilevered
    building" footprints (feature code 1006) are stood up from the ground like the rest. Both
    cities' APIs are used without an app token, so Socrata throttles by IP address (HTTP 429); a
    throttled square shows the map's buildings and is asked again later.

- Real buildings from more official footprints with heights (round 6, b5-cities), all on under
  `CITY_MODELS`, stood up as blocks like New York (`crates/server/src/footprints_world.rs`), in
  Feed Health and Credits; live check `tools/ci/probe-b5-cities.sh` (one landmark square each,
  the app's own addresses, plus each catalogue's license):
  - France, mainland, Corsica and five overseas regions: IGN BD TOPO `batiment` from the
    Géoplateforme WFS (data.geopf.fr, no key, 5000 per page, sorted by `cleabs`). Ground is
    `altitude_minimale_sol`; top is `altitude_maximale_toit` where IGN records it, otherwise ground
    plus `hauteur` (IGN's height is to the gutter, so pitched roofs come out a little low).
    Licence Ouverte 2.0 (data.gouv.fr record by IGN); the licence asks for the date of the data's
    last update, so the credit names IGN, BD TOPO and the newest `date_modification` (or
    `date_creation`) among the square's buildings (checker change; the fetch day only when none). Squares over Belgium, Switzerland, Italy, Spain and
    Germany inside the boxes find nothing and are not asked again for two weeks.
  - Melbourne: City of Melbourne 2023 Building Footprints (CC BY 4.0, Opendatasoft export, one
    answer per square). Parts are stacked; each stands from the building's lowest ground to its
    own top, so towers sit on podiums. Bridges left out.
  - Boston: City of Boston "Boston Buildings with Roof Breaks" (PDDL 1.0 on Analyze Boston, which
    lists the ArcGIS feature service gis.bostonplans.org .../Boston_Building_Roofprints/FeatureServer/15).
    Ground and roof elevations in feet, per roof part. Note: the older gis.boston.gov
    OPEN_DATA/MapServer/1 "Buildings" layer answered "Service not found".
  - Edmonton: City of Edmonton "Rooflines (as of 2019)" (Socrata, metres). Terms: City of Edmonton
    Open Data Terms of Use 2.1 (any lawful purpose, commercial included, credit optional, no
    implied endorsement; whoever redistributes the data must pass the terms on; also an
    indemnity clause). Its own terms; on by default as "similar terms that allow reuse".
    The lead may prefer to make it opt-in. The answer has no row id, so a hash of all corners and
    the rooftop names each roofline (two roof parts can start at the same corner).
  - Checker notes (round 6): paging goes by what each service says (ArcGIS `exceededTransferLimit`,
    the WFS's `numberMatched`, a full Socrata page) and the next page starts after the features
    already read: Boston's first page for the City Hall square held 1986 features with the flag
    set, which the first version took as the last page. The on-screen credit names IGN, the City
    of Melbourne, Boston and Edmonton (it fell back to PLATEAU's). A square keeps footprint parts
    that share a centre and ground but not a top (a tower centred on its podium). Edmonton's
    terms were read again (v2.1, Jan 2016): use, modify and distribute for any lawful purpose,
    commercial included; kept on by default under "similar terms that allow reuse with credit".
  Left out this round:
  - Vancouver: Building Footprints 2015 (OGL-Vancouver) has no heights.
  - Toronto: 3D Massing (OGL-Toronto) only as citywide shapefile and multipatch zips, no per-area API.
  - Calgary: "3D Buildings - Citywide" has heights, but the shapes are roof edge line strings in a
    WKT text column (no polygons), and the Open Calgary Terms of Use page renders by script and
    couldn't be read.
  - Cambridge, MA (PDDL, heights): the City's data dictionary doesn't state the units of the
    elevation fields, so they would be guessed.
  - Baton Rouge: the portal says Public Domain, but the City-Parish's own metadata lists
    "copyright" as its access constraint.
  - Boulder County (CC0 copy on Colorado's state portal): height units not stated, last updated 2022.
  - Austin's 2013 footprints: no license on the dataset. Chicago: stories only, no heights.
  - Helsinki: its WFS building layers carry no heights (3D only as KMZ, as before).
  - Vienna: its site was again unreachable for checking (added in round 7, below). Brisbane: no
    building footprint dataset on its portal. Sydney, Auckland, Los Angeles County, Zurich,
    Hamburg: not checked this round (see round 7).
  - Washington, DC and Philadelphia: as round 5.

- Real buildings for Vienna (round 7, b11-cities), on under `CITY_MODELS`, stood up as blocks like
  round 6 (`crates/server/src/footprints_eu.rs`, wired through footprints_world's `url`/`parse`/`more`),
  in Feed Health and Credits; live check `tools/ci/probe-b11-cities.sh` (the St. Stephen's square
  E1658515709 with the app's own address, plus the dataset's licence on data.gv.at):
  - Vienna: City of Vienna "Baukörpermodell (LOD0.4) Grunddaten aus der Flächen-MZK" (MA 41),
    GeoServer WFS layer `ogdwien:FMZKBKMOGD` on data.wien.gv.at, WFS 2.0, GeoJSON in EPSG:4326
    (the box is latitude first, the answer longitude first), 5000 per page sorted by
    `SE_SDO_ROWID`, paged by `numberMatched` (checked in CI: the St. Stephen's square holds about
    4000 parts, two pages of 2000 met with no gap or overlap). Each building part stands from
    `T_KOTE` (lowest ground on its edges) to `O_KOTE` (absolute eaves height), metres above Wiener
    Null, which MA 41 puts at 156.68 m above the Adriatic: the app adds that (`WIENER_NULL`), so a
    building's base is metres above sea level like every other city's (checker, round 7); the cathedral's south tower comes out at about 136 m. Kept: F_KLASSE 11 (Gebäude),
    14 (Glashaus), 19 (sonstige Gebäudefläche); left out: 12 (Überbauung: passages over a street,
    with an underside `U_KOTE`), 13 (Flugdach), 16 (bridge piers) and the small street furniture
    classes (portals, phone boxes, kiosks). CC BY 4.0 per the dataset's data.gv.at record
    (dataset 76c2e577-268f-4a93-bccd-7d5b43b14efd), credit "Datenquelle: Stadt Wien –
    data.wien.gv.at". Eaves heights make pitched roofs a little low.
  Left out this round:
  - Zurich: Stadt Zürich "3D-Blockmodell" (CC0 per data.stadt-zuerich.ch, footprints with eaves
    and ridge heights, WFS at www.ogd.stadt-zuerich.ch) is a strong candidate, but every
    stadt-zuerich.ch host (www, www.ogd, www.gis) timed out from GitHub's runners (the catalogue
    on data.stadt-zuerich.ch answered), so the WFS's layer names, fields and GeoJSON output
    could not be checked. The probe prints what the WFS answers each run.
  - Switzerland (swissBUILDINGS3D 3.0): left out then because its STAC collection says
    "proprietary"; swisstopo's own terms allow free use, so Zurich uses it since round 12 (below).
  - Hamburg: LGV's LoD1/LoD2 are still only a citywide download (INSPIRE "HH Gebäude LOD 2",
    dl-de/by-2.0); the 2D ALKIS WFS has no heights.
  - Sydney: City of Sydney and NSW publish height controls and an I3S scene layer, but no
    footprint layer with measured heights was found.
  - Auckland: LINZ NZ Building Outlines and Auckland Council's outlines carry no heights.
  - Los Angeles County: LARIAC building outlines (HEIGHT, ELEV) on public.gis.lacounty.gov,
    but the units are not stated on the layer or the County's metadata page, and the County's
    terms of use page renders by script and couldn't be read. Checked again (second pass): the
    2023 "Building Outline" layer's own item info (GISNET_Public MapServer 434) gives its licence
    as "LARIAC Members only", and the 2020 layer states no units and no terms. Not open; left out.
  - Hamburg, second pass: the INSPIRE record "INSPIRE HH Gebäude LOD 2" (gdi-de catalogue) lists
    only a CityGML download; the queryable WFS (HH_WFS_INSPIRE_Gebaeude_2D_ALKIS) is 2D.
  - Zurich, third try (Dec 24, 2026): the WFS and every other stadt-zuerich.ch host still time out
    at the connection from GitHub's runners (194.56.34.175, no TCP answer), so it stays out.
    data.stadt-zuerich.ch lists downloads only on those same hosts.
  - North Rhine-Westphalia (round 10): from about Dec 23, 2026 its OGC API answered 400 to the
    app. The server had not gone down: it stopped offering CityJSON (its API description now
    lists `citygml`, `glb` and `html` only). The app now reads CityGML; `tools/ci/probe-nrw.sh`
    prints the formats offered. The state's tile downloads on www.opengeodata.nrw.de time out
    from GitHub's runners, so they are no fallback here.
  - The Netherlands (round 10): 3DBAG's API now redirects to archive.3dbag.nl, whose next-page
    links the app didn't follow, so the Amsterdam square held 377 of its 2,173 buildings (NRW's
    failure stopped the live check before it showed). The archive's links are followed now, a next
    page at any other address fails the square, and Dutch squares saved before are fetched again.
  - Zurich, second pass: three CI runs in a row timed out on every stadt-zuerich.ch host (the
    city's own network, 194.56.34.x) while data.stadt-zuerich.ch (the CKAN catalogue, hosted
    elsewhere) answered; the catalogue confirms CC0 for "Bauten - Blockmodell (inkl. 3D)"
    (footprints with eaves "Traufe" and ridge "First" heights, layer BAUTEN_BLOCKMODELL_2D), so
    it is ready to add once a later round can read the WFS's answer. The canton of Zurich has no
    building layer with heights of its own (it points to swisstopo's swissBUILDINGS3D).

- Africa, South America and Asia (round 5, b3-south). Added: Hong Kong's buildings in the close-up
  view, from the Lands Department's "Building" layer on the CSDI Portal (public WFS, GeoJSON, no
  key; each footprint carries a base and a top height in metres above Principal Datum). The app
  raises each footprint into a plain block (no real roofs), on by default under `CITY_MODELS`.
  A tower's base height is the roof of the podium it stands on (One IFC: base 33.9 m, its
  podium 3.5 to 33.9 m), and the page stands every block on the ground, so a block whose middle
  lies inside a lower one that reaches up to its base is carried down to that one's base
  (`opencity_hk::blocks`); the box asked for reaches about 100 m past the square for this.
  The terms allow reuse, distribution and commercial use with credit; they say nothing either
  way about changing the data (the app only draws it, as blocks, on the user's own computer).
  Terms: the CSDI Portal's terms of use (free for commercial and non-commercial use, name the
  Government and the CSDI Portal as the source); credited on screen, in Credits and Feed Health
  ("3D buildings (Lands Department, Hong Kong)"). Code: `crates/server/src/opencity_hk.rs`;
  live check: `tools/ci/probe-b3-south.sh`. Left out:
  - Hong Kong's real 3D models (3D-BIT00, LoD1 to LoD3): the Lands Department's 3D Tiles API
    needs a key that is given on request by e-mail.
  - Taiwan (Freeway Bureau and city cameras such as Taichung's): the city lists name the Open
    Government Data License 1.0, but the picture addresses couldn't be read from here to check
    for https still pictures (round 1 found Taiwan county cameras to be video streams).
  - South Africa (SANRAL i-traffic), Istanbul, Korea (ITS, key), Hong Kong Observatory weather
    photos (not in its open data), and Thailand, Malaysia, India, Kenya, Chile, Colombia,
    Argentina, Brazil and Mexico cameras: no official camera list with open terms and https
    still pictures was found.
  - Buenos Aires ("Tejido Urbano", heights by building): the portal refused automated reading,
    so the license and download couldn't be checked; it is one city-wide file in any case.
  - São Paulo (GeoSampa, CC BY-SA 4.0): its WFS is listed over plain http only, and no building
    layer with heights was confirmed. Bogotá: its "Tejido Urbano" layer is urban blocks, not
    buildings. Taipei, Seoul, Singapore, Santiago and Johannesburg 3D or building heights: not
    checked this round.
  - Cape Town ("2D Building Footprints Low Detail", LiDAR mean heights, ArcGIS query in
    GeoJSON): its own item page says no restrictions only for non-commercial use and "All rights
    reserved" otherwise, so it is left out.

- Zurich (round 12, r12-zurich), on under `CITY_MODELS`: swisstopo's swissBUILDINGS3D 3.0 Beta, real
  roofs (`crates/server/src/swiss.rs`; `fetch_zurich` and `sheet_file` in citymodels.rs). swisstopo's
  terms (https://www.swisstopo.admin.ch/ogd-conditions) allow any use, commercial too, with the source
  named. The STAC list gives the newest CityGML sheet for a square; central Zurich's is 258 MB zipped
  and 2.46 GB unpacked, so it is read tag by tag from the zip (about 10 s on a CI runner) and never
  held whole; four zips are kept on disk, for two weeks. Nothing is downloaded on zooming in: the
  square answers 428 and the page shows a button with the size; its press (`POST /api/city-sheets`)
  allows two sheets, and a failed one takes the permission back (`sheets_left` in citymodels.rs). Walls start about 3 m under the earth in the data and are cut
  at `GELAENDEPUNKT` (top minus that equals `measuredHeight`). Live check: `tools/ci/probe-r12-zurich.sh`
  and the Grossmünster square E1648415083. The rest of Switzerland is not switched on: many sheets
  (Geneva, Lausanne, Chur, Zermatt) have no CityGML, only DWG and FileGDB; Bern, Basel and Lugano do,
  so they need only their boxes added (opencity.rs and the page's city.rs). swisstopo's 3D Tiles
  (3d.geo.admin.ch) cover the whole country in small files but are Draco-compressed, which this app
  can't read; a Draco reader would replace the big downloads. The City of Zurich's own server
  (www.ogd.stadt-zuerich.ch) still timed out on December 25, 2026.

- Africa, South America and Asia again (round 11, r11-countries). Added: Belo Horizonte's buildings
  (`crates/server/src/footprints_south.rs`, wired through footprints_world like Vienna), on under
  `CITY_MODELS`, in Feed Health and Credits: the city's "Edificação" layer, `ide_bhgeo:EDIFICACAO` on
  bhmap.pbh.gov.br (WFS 2.0, GeoJSON, no key; 3,494 buildings in the Praça Sete square). Licence on
  dados.pbh.gov.br: "Creative Commons Attribution" (cc-by, no version). Heights are the city's own
  estimate to the most common surface point (`ALT_EST_MODAMDE_MINMDT`); the one to the highest point
  often catches the tower next door. A slim tower on a wide podium comes out at its podium. Live
  check: `tools/ci/probe-r11-countries.sh`. The close-up camera
  stands on the ground's height since round 12 and leans less where a hill would cover it or the town
  (`follow.rs`; checked by `tools/ci/high_ground.py`). Left out:
  - Bogotá ("Construcción", CC BY 4.0, ArcGIS query, GeoJSON): it has floor counts only. Its
    `CONALTURA` ("Altura") is a level code from -5 to 1, not metres. Heights would be guesses.
  - Medellín (cadastre layers with `altura`): no licence stated on the layer or its page; the city's
    "open" image licence forbids selling. Contagem (Brazil, `ALTURA`): no licence stated.
  - Taipei (building footprints, Open Government Data License 1.0): a city-wide SHP with no
    height listed. Taichung: the building list names no height. Seoul: only a 47-zone height-limit file found.
  - Cameras: searches for Brazil, Colombia, Uruguay, Ecuador, Thailand, Malaysia, Indonesia, the
    Philippines, India, Israel and Kazakhstan found no official open list with still pictures
    (Thailand's portal has camera counts and places, not pictures).

- Round 5, opt-in and missing feeds (b4-optin). Added, on (`LIGHTNING=true`): lightning over
  Northern Europe from FMI's open WFS (`fmi::observations::lightning::simple`, CC BY 4.0) and
  over Denmark and nearby seas from DMI's Lightning Data API (CC BY 4.0, no key since
  2 Dec 2025), each the last 15 minutes, in sources/lightning_eu.rs. The two networks share
  sensors, so the globe's data (build.rs) leaves out a DMI flash that FMI's latest update already
  has (within about 5 km and 1.5 s; FMI gives whole seconds). This runs when the globe's data is
  put together, so it holds whichever feed updated last. Requests: one each per 5 minutes, only
  while the page is open (FMI allows 20,000 a day and 600 per 5 minutes; DMI 500 per 5 seconds).
  A very large FMI answer (over 24 MB, roughly 50,000 strokes in 15 minutes) would fail that
  update with "sent too much data". Feed Health shows each with its
  flash count. `tools/ci/probe-b4-optin.sh` checks both live. Left out:
  - EUMETSAT MTG Lightning Imager: downloads go through the EUMETSAT Data Store, which needs an
    account (consumer key and secret).
  - Met Norway lightning: only through Frost, which needs a registered client ID.
  - Wider ships: no other official, open, live AIS without an account was found. BarentsWatch's
    live AIS API (Kystverket's data over HTTP) needs a registered API client; the Danish Maritime
    Authority publishes past days only, as zipped CSV (free use with credit, but not live); NOAA
    MarineCadastre is historic only. Digitraffic (already on) covers the Baltic. Kystverket's open
    TCP stream still gave no answer from GitHub's servers on 2026-12-17, so `SHIPS_NORWAY` stays
    opt-in.
- Round 6, live transit (b6-transit). Added, on by default: GTFS-realtime vehicle positions with no key
  from HSL (Helsinki region, CC BY 4.0), Adelaide Metro (CC BY 4.0 on data.sa.gov.au; the
  answer is the protobuf written out as base64 text, which the app decodes), Calgary Transit
  (Open Calgary, Open Government Licence – City of Calgary; its vehicles move from one update
  to the next but most carry times from early 2025, so the file's own time, refreshed every
  30 s, stands for those while a fresh vehicle time is kept; a file over 15 minutes old, dated
  ahead or with no time is refused) and Halifax Transit (Open Government
  Licence – Halifax; its server answers 406 unless the request also accepts `*/*`), all in
  sources/transit_world.rs behind `TRANSIT_WORLD`. And, opt-in (`TRANSIT_NDOV=true`), every
  Dutch bus, tram and metro from the NDOV loket best-effort KV6 stream (ND-OV data is CC0, see
  the `NL_TRANSIT` note below) in sources/ndov.rs. It is opt-in because no license line sits on
  the best-effort stream itself and GOVI's FAQ (govi.nu/faq.html, "Hoe krijg ik toegang tot
  data?") says access to its data streams comes after signing up and signing its user
  agreement (checker, 2026-12-18). It is a small ZeroMQ 3.0 subscriber (NULL security, SUB socket, one topic per
  operator group as GOVI lists them), gzip-packed KV6 XML, RD New metres turned into degrees
  with the published polynomial, Dutch local times read as CET/CEST. Each fetch holds one
  connection for 30 s, at most every 90 s while the page is open (GOVI: fair use, one
  connection per stream); the server keeps each vehicle's last position for 15 minutes and its
  heading from its last move (at most 20,000 vehicles, 100,000 positions per listen; frames
  over 8 MB, reserved flag bits, a ZMTP ERROR command or a non-NULL server stop the listen).
  KV6 times come three ways on the stream: local time with no offset (Arriva ONROUTE),
  `+00:00` UTC (Arriva DEPARTURE) and `+01:00` with seven decimals (GVB); all are read. The stream answers from GitHub's servers (about 190 KV6 messages
  and 1,000 positions in 25 s late at night). `NDOV_OPTIN` in sources/mod.rs turns it
  on by default with one change, if GOVI ever states that the best-effort streams need no
  agreement. With `NL_TRANSIT` (OVapi) also on, Dutch vehicles show twice.
  `tools/ci/probe-b6-transit.sh` checks all five live. Left out:
  - Grand River Transit (Waterloo Region, open licence): its vehicle feed answered with the same
    48 buses at the same places twice, a header time from February 2026 and no vehicle times, so
    it looks frozen.
  - Edmonton (ETS): the feed works over https, but no official page was found that ties it to
    the City's Open Data Terms of Use (only the Mobility Database links them).
  - MiWay (Mississauga), Saskatoon Transit and Föli (Turku): keyless, but no license named on
    their pages. BC Transit, RTD Denver and the MBTA: their own developer terms (checked the
    MBTA again: still the MassDOT Developers License Agreement, so `BOSTON_BUSES` stays opt-in).
  - Need a key or account: Digitransit's other APIs, Transport Canberra (MuleSoft account),
    TransLink Vancouver, STM Montréal, STO Gatineau, Transport for NSW, PTV Victoria, TFI
    Ireland, SPTrans, Trafiklab, Rejseplanen, opentransportdata.swiss, Golemio Prague.

- Round 6 cameras (b7-cams). Added, on (`CAMERAS`): GeoNet's volcano cameras in New Zealand
  (about 10, CC BY 3.0 NZ, Earth Sciences New Zealand; GeoNet's acknowledgement is in the
  credit). Its list (`volcano/cameras/all.json`) is one FeatureCollection per volcano, points
  written [lat, lon], pictures relative (`latest/<id>.jpg`), refreshed about every 10 minutes.
  Opt-in (`CAMERAS_EXTRA`): USGS Ashcam (about 190 cameras with a picture from the last two
  days, most in Alaska); USGS's own pictures are public domain, but the list also carries FAA
  weather cameras and partner cameras with no stated license. Ashcam's pictures get the HEAD
  check, and cameras whose last picture is over two days old are left off. Code:
  `crates/server/src/sources/cameras3.rs`; live check: `tools/ci/probe-b7-cams.sh`. Left out:
  - Denmark (Vejdirektoratet): public access to its traffic cameras was stopped in Feb 2026.
  - New Zealand road cameras (NZTA): terms still forbid commercial use and need registration.
  - Norway: Statens vegvesen is already in (NLOD).
  - Taiwan: Taichung's and Tainan's camera lists name the Open Government Data License 1.0,
    but both servers timed out from GitHub's runners; Chiayi and the Freeway Bureau give video
    streams only; Taipei needs an application; New Taipei and Hsinchu lists have no pictures.
  - Italy: South Tyrol's Open Data Hub licenses the webcam list (CC0) but says the pictures
    behind it are not covered; Valle d'Aosta's open layer has no camera pictures.
  - Austria (Tirol webcams: no license stated; ASFINAG: not open), Slovenia (promet.si: no
    license stated), Czechia, Poland, Croatia (Zagreb), Portugal (Porto's CC0 list has places
    only, no pictures; Lisbon's portal refused reading), Hamburg (dl-de/by-2.0 list, no picture
    addresses), Estonia (pictures, but no license stated), Latvia and Lithuania: no open list
    with https still pictures.
  - Japan: Shizuoka's river cameras (CC BY list) link to script-built web pages, Tokyo's river
    cameras are YouTube videos, MLIT's coast cameras are web pages only.
  - Australia: VicRoads, South Australia, WA Main Roads, Tasmania, ACT and NT publish no open
    camera picture list; WA's CoastCam list (CC BY 4.0) links to web pages only; Queensland's
    open dataset has no working link and its API needs a key.
  - Korea (key), Thailand and Mexico (portals refused reading, 403), India, Brazil, Argentina,
    Chile (only a non-commercial Valdivia list), South Africa (portal did not resolve), Kenya:
    no official open list with https still pictures was found.
  - Geneva (checked 2026-12-18): main's camera check failed once on an HTTP 406 for the list and
    once on an empty picture. A diagnosis from GitHub's runners found the list and all 18
    pictures answer the app's own Accept headers, `*/*` and no Accept alike; the pictures are all
    rewritten in place each minute (one Last-Modified for all), so a read can land mid-write and
    come back empty. The 406 was a passing refusal on Geneva's side. The picture proxy now asks
    once more when a picture comes back empty, and the probes report a 406 or a twice-empty
    picture as SKIP instead of failing.

## First-run setup (round 2)

- The first visit opens a four-step setup over the globe (web/setup.js): home base (the
  app's own place search, or "use this view"), layers on at start (the app's own layer
  switches), look (command, glass or classic), Reduce effects, sound and units, and a
  button to the voice and assistant settings. Each step can be skipped; Menu, Setup opens it
  again. `?setup=0` keeps it closed (CI screenshots and the feature test use it), `?setup=1`
  opens it, and a shared view link (#v=…) doesn't open it.
- Home and units go to `settings.env` next to the program (crates/server/src/settings.rs,
  GET and POST `/api/settings`, only HOME_NAME, HOME_LAT, HOME_LON and UNITS). Real
  environment variables win over it; it wins over `.env`. The page sees a new home at once;
  temperatures switch units on the next start. "Forget saved home" removes the file.
  In the static preview the home stays in the browser.
- The assistant helper can mark its settings button with `data-setup-target="assistant"`;
  the setup's extras button opens that, else the Voice & Ask drawer.
- Cameras: Live Traffic NSW's picture links answer with a "temporarily unavailable" web
  page from outside, and some of Surrey's answer 404. Both feeds now check each picture
  (HEAD, 8 at a time, at most 150 s) when the list is read, and leave off cameras whose
  picture is gone. When none works (NSW from GitHub's servers), the feed shows no cameras
  and says why in Feed Health. NSW's other camera API needs a key, so there is no other
  official picture address.

## Opt-in plugins (off by default)

Set these to `true` in `.env`. Each is off because its terms are not one of the open
licenses the spec allows (non-commercial, account-based or no license stated).

- `OPENSKY`: OpenSky Network planes (non-commercial only). The open alternative, adsb.lol
  (ODbL), is already on by default and covers the world.
- `NYC_SUBWAY`: MTA subway trains (MTA developer terms). Checked round 5: MTA's licensing page
  still points the realtime feeds to its own terms; no open-licensed official copy exists.
- `BOSTON_BUSES`: MBTA buses (MassDOT developer license); no open-licensed official copy found.
- `RADIO`: Radio Browser stations (no data license stated; checked again round 5, its API page
  still names none). There is no official worldwide station list to use instead.
- `SHIPS_NORWAY`: ships off Norway from Kystverket's open AIS stream (NLOD 2.0). Its
  license is open, but the stream is a raw TCP connection that did not answer from
  GitHub's servers, so it stays off until it can be checked.
- `NL_TRANSIT`: Dutch buses, trams and trains from OVapi ("free to use", but no standard
  license named). Checked round 5: the data underneath is NDOV open data, released as open data under CC0 by
  the transit authorities (DOVA's "Concessiebijlage Datasets OV", Dec 2025: "De data worden als
  open data (CC-0 licentie) beschikbaar gesteld"). GOVI's realtime page
  (https://govi.nu/realtime.html, run like OVapi by Stichting OpenGeo) names CC0 for NDOV data in
  general but no license on the best-effort streams themselves, and offers them only as ZeroMQ streams over raw TCP
  (pubsub.besteffort.ndovloket.nl, port 7658 for the BISON KV6, KV15 and KV17
  messages, fair use: one connection per stream). OVapi's own GTFS-realtime copy still names
  no license, so it stays opt-in. Reading the CC0 stream directly would need a ZeroMQ reader and
  a check that the port answers from outside the Netherlands; `tools/ci/probe-b4-optin.sh`
  tries the port. Round 6 reads that stream directly (`TRANSIT_NDOV`, opt-in: GOVI's page that
  gives the stream says ND-OV data is available under CC0, but its FAQ asks for a sign-up and
  a signed user agreement before its data streams), and OVapi's copy stays opt-in too.
- Ask box: off until you turn it on in the page; its model downloads only on request.

Open-Meteo weather, wind and air quality (CC BY 4.0, free API is non-commercial) and publisher RSS
headlines stay on and are labeled, as the spec says.

## Licenses

Every default layer, tile, model and voice is public domain, MIT, Apache-2.0, BSD, CC0,
CC BY or ODbL, each with a link in `CREDITS.md` and in the app's Credits panel.
God's Eye View is credited under MIT (Copyright (c) 2026 Bilawal Sidhu) as the
inspiration and the source of the 3D fleet models. The product's own name is
Northern Lights (Globe Dashboard until the round-4 rename on 2026-12-17).

## The mixed look and its helpers (added 2026-12-16)

- Top bar with Live, Replay, City 3D and Ask; one big tracking number; five pinned layers
  with "All 21 layers"; search, 3D and mic in one dock at the bottom; zoom rail on the right.
- `?` lists every keyboard shortcut. `H` hides the controls so only the globe shows.
- A dot by the clock shows feed health (green, amber, red); click it for Feed Health.
- Recent searches show when you click into the empty search box.
- Menu, Look: Shortcuts, Hide controls, Bigger text, Classic look.
- Plane emergencies: a plane squawking 7700, 7600 or 7500, or sending an ADS-B emergency
  status (low fuel, radio failure and so on), gets its own pin and alert, in its own layer
  ("Plane emergencies"). The plane's card shows its squawk code and what it means, and a
  MILITARY line when the open aircraft database flags it. Unit tests cover the squawk
  parser (crates/server adsb) and the card rows (crates/globe `plane_flags`).
- `X` measures: click two places for the distance (km and miles) and starting heading,
  drawn as the shortest path on the globe.
- `G` follows a random plane in the air.
- `W` (or Menu, Look, Wall mode) is wall mode: full screen, controls hidden, the globe
  turning, and a new random plane every 45 seconds. `W` or `Esc` stops it.
- Ways back: the Classic look switch, or open the page with `?look=classic`. If the new
  look ever fails to start, the page reopens once in the classic look by itself.

## God's Eye View extras (added 2026-12-17, round 2)

Ported from God's Eye View (MIT, Copyright (c) 2026 Bilawal Sidhu) into this app's own
code: `crates/globe/src/gev.rs`, `web/gev.js`, `web/gev.css`, and the Noir and Anime
grades in the shaders of `gl.rs` and `ground.rs`.

- Sensor looks `6` Noir (black and white, hard contrast, film grain) and `7` Anime
  (flat colour bands with ink edges). Voice and Ask words: "noir", "film noir",
  "anime", "cartoon"; "flir" now means Thermal.
- Planes and ships far away are drawn as small shaded top-down sprites by class
  (airliner, widebody, helicopter, tanker, sailing boat and so on), cut from God's Eye
  View's view sheets (`web/models/plane-sprites.png`, `ship-sprites.png`, made by
  `tools/gev_sprites.py`). Military planes are tinted orange, the locked or picked one
  is white and larger. Off with Reduce effects (the old symbols come back).
- A tracked satellite shows its footprint on the ground: the horizon ring, the 10°
  elevation ring, the sensor cone and the nadir line, with both sizes in km.
- Zoomed out, a ring round the Earth marks where the Sun and the Moon are overhead,
  with the Moon's phase (off with Reduce effects).
- With a plane or ship locked, a heading-up radar scope (40 nm for planes, 12 nm for
  ships) shows the nearest 60 craft round it.
- `O` orbits the view slowly (refused under reduce motion), `Shift+N` locks north up,
  `P` copies the point under the pointer, `` ` `` shows the frame rate, and the bottom bar
  shows CURSOR with the point under the pointer.
- Status text (the sensor look, the lock-on line, the newest event) flips in like a
  split-flap board; off under reduce motion or Reduce effects.

## The assistant (added 2026-12-17)

- Talk to the app: `A` opens the console (web/assistant.js, web/assistant.css), hold `V`
  to talk (local speech model), answers read aloud (Kokoro or the browser's voice).
- Models: the local Qwen3 1.7B (default, free) or the user's own key for Anthropic
  (`claude-haiku-5-5` default), OpenAI (`gpt-6-luna`, Responses API) or Gemini
  (`gemini-3.5-flash-lite`, generateContent). Code: crates/server/src/assistant/.
- Keys: only in the OS credential store (`keyring` crate), service `northern-lights`. A key
  saved under the old service `globe-dashboard` is copied over the first time it is read and
  then removed there (crates/server/src/assistant/keys.rs, `get_moving`).
  assistant.json in the data folder holds the provider, models and each key's last 4.
- ChatGPT plan: OpenAI's "Sign in with ChatGPT" token sharing for locally hosted apps
  (PKCE, loopback `/auth/callback`, ID token checked against OpenAI's keys). The
  refresh token is in the key store; the access token only in memory. `/auth/callback`
  skips the DASH_TOKEN check (the one-time state is the check). Anthropic and Google
  don't allow subscription use by other apps, so those are API key only.
- Actions are a fixed list (globe_core::assist): fly_to, set_layer, open_camera, track
  (plane, ship, satellite), stop_tracking, show_alerts, show_dossier, search,
  set_time_window. The server checks every call; the page runs it.
- Not tested yet: real calls to each provider and a real ChatGPT sign-in (CI makes no
  calls with keys), the key store on a real Windows, Mac and Linux desktop.

## Mode tabs and side panel (round 7)

- `web/panel.js` and `web/panel.css` (own files, loaded from `boot.js`; if they fail the
  rest runs as before) and `crates/globe/src/panel.rs` (`panel_state(mode)`, one JSON
  snapshot of real counts, events, passes and the spotlight).
- Modes ATLAS/AIR/ORBIT/SEA/CITIES switch the existing layer switches; ATLAS keeps the
  owner's own mix (saved when leaving it). Stored in `globe.panel.v1`.
- Sparklines come from the counts sampled this session (ring buffer in sessionStorage),
  so they start flat and fill as the feeds change. No new data source.
- Spotlight shows only fields the feed gives (squawk and type only when present). City:
  model credit and buildings in the squares on screen, nearest live public camera within 5 km.
- Event feed: newest first under "Latest"; items whose time is ahead (a warning that starts
  tomorrow, a satellite pass) go under "Coming up", soonest first (first in ORBIT). CITIES lists
  events within 500 km of the view when there are any (the header says so), else worldwide.
- At 1101 px and wider the HUD shrinks by the panel width (the search dock then moves right of
  the bottom-left credits when there is no room to centre it); 901-1100 it floats and the zoom
  rail, card and alerts step left of it; below 1400 px the card starts under the mode-tab row;
  on a phone it is a sheet opened from the rail. Colours use `--nl-*` variables with dark fallbacks.
- `panel_state(mode, full)`: once a second; while the panel is folded only the counts and the
  lock-on (for the trend lines and the feed's lock-on rows), no event sorting or spotlight.
- In the Atlas look (`html.atlas` rules at the end of `web/panel.css`): white cards, thin grey
  borders, rounded corners, sans labels in sentence case, blue accent, alert-layer switches red
  when on. The command look's panel takes its amber accent from `web/theme.css`; the glass look
  keeps light blue. One token for text on the accent: `--nl-accent-ink`. Feature test:
  "Atlas look: side panel ..." checks, pictures ft-atlas-panel and ft-atlas-panel-phone.

## Checked in CI

- Linux: format, tests, clippy, shader compile, the one-file program with the page
  inside, a recording of the live feeds made in the job (RECORD_TO), a smoke test that
  plays it back (PLAY_FROM), a no-internet test (the globe stays empty and every feed
  shows its error), token lock, MCP origin check, live feeds check,
  headless Chrome screenshots of the globe and the 3D close-up.
- Feature test (`tools/ci/feature_test.mjs`): headless Chrome tries 42 features one by
  one on that recording of real data and fails the build if any miss. Checks that need a
  plane, a pin or an emergency use one from the recording and say so when it has none. It
  covers the "Recorded <time>" chip, the layers list, fly to a
  place, place search, recent searches, Ask, the menu, every keyboard helper, zoom keys and
  rail, sensor looks, the Info panel, all five drawers, Feed Health, Credits, Bigger text,
  City 3D, Replay, an Inspect card from a link, export, the Classic switch and back, phone
  width, and no script errors.
- Windows: builds, runs live, records the feeds and plays the recording back.
- Full build on Linux: says "Fly to Tokyo" into each speech model twice, once with a
  robot voice (espeak) and once with the app's own Kokoro voice. Parakeet and Whisper
  heard "Fly to Tokyo" both times. Moonshine heard the Kokoro clip right ("Fly to
  Tokyo") but still mishears the robot voice ("Fly Toto Kino"), so it is fine on a
  natural voice and Parakeet stays the default. The Kokoro clip must contain "Tokyo"
  for every model or the build fails. Then the Ask model answered "The capital of
  France is Paris."
  Round 7 (b12-voice): Parakeet's misses ("Flicht tofje af", or nothing) were all on
  runners with an AMD EPYC 7763 (AVX2, no VNNI); every runner with VNNI (EPYC 9V74,
  Xeon 8573C, Xeon 6975P-C) heard it right. ONNX Runtime's quantization guide warns that
  its U8S8 int8 maths "might suffer from saturation issues" on AVX2/AVX512 without VNNI.
  So `cpu.rs` checks for AVX512-VNNI or AVX-VNNI at run time; without it (x86 only; Arm
  is unchanged) Parakeet can't be downloaded or chosen, the suggestion becomes Whisper
  (Moonshine for English under 6 GB), a Parakeet chosen earlier gives way to an installed
  Whisper or Moonshine, and the Voice and Ask drawer, Feed Health ("Speech to text", full
  build only) and the log name the processor and the model used. CI checks that the app's
  VNNI verdict matches /proc/cpuinfo, tests Parakeet only on VNNI runners, and on others
  checks that its download and use are refused; Moonshine and Whisper must hear "Tokyo"
  on every runner. A second start with the test switch `NL_TEST_NO_VNNI=1` (real
  environment only, not .env) checks the no-VNNI path on any runner: a chosen Parakeet
  gives way to Whisper, which must still hear "Tokyo". A non-int8 Parakeet was not added
  (no new model download this round).
- Full build on Windows: builds, starts, reports voice and Ask as built in.
- Installers (round 2, release helper): both Windows jobs build a per-user Inno Setup
  installer, install it quietly, check the program (with its icon and version details),
  the Start-menu shortcut and the uninstall entry, start the installed program, then
  uninstall it and check it's gone. Artifacts: `northern-lights-windows-installer` and
  `northern-lights-windows-full-installer`. The smoke test checks the update routes
  (off while playing a recording, nothing installs without the page asking).

- Performance (round 3, `tools/perf/`): jobs `perf-linux` and `perf-windows` run the
  server live with the default feeds and with every opt-in feed, then play a recording
  back, sampling RAM (working set / RSS, peak, private), CPU, threads, handles and the
  disk cache; then headless Chrome measures the page at the start view, over busy Europe
  and in the 3D close-up of New York (JS heap, wasm memory, an estimate of WebGL
  texture and buffer memory, frame time, process memory). The full-build jobs add the
  speech, read-aloud and Ask models: RAM with each loaded and after they are let go.
  Each job prints a table, warns (never fails) on large numbers and uploads perf.json.
  Measured in CI on 2026-12-17 (round 3, before → after the memory changes): Linux server
  steady RSS 139 → 71-73 MB with the default feeds and 142 → 90-95 MB with every opt-in
  feed (Windows working set stays 44-55 MB); /api/health 9-13 ms → 1.4 ms; after
  leaving the 3D close-up the page's GPU textures
  drop from 307 to 104 MB and buffers from 126 to 1 MB; the full build falls from
  2.9 GB (speech + read aloud + Ask loaded) to 84 MB (Linux) and 51 MB (Windows) once the
  models sit unused for MODEL_IDLE_S.
  Run by hand: `python3 tools/perf/server_perf.py --exe <program> --name x --out perf-out`,
  `node tools/perf/page_perf.mjs <url> perf-out`, `python3 tools/perf/report.py perf-out`.

## Installer, updates and releases (round 2)

- Installer: `tools/release/` (Inno Setup, per user, no admin; Start menu, icon,
  uninstall entry). The portable folders stay.
- Update check: `crates/server/src/update.rs`. At most once a day it reads
  `releases/latest` of the repo named in `REPO` at the top of that file, shows a note
  with the release notes as plain text, downloads the installer only on Download,
  checks it against the release's `SHA256SUMS.txt` (and GitHub's own digest), and opens
  it only on Install. Off: `AUTO_UPDATE=false` or the menu's "Daily update check".
- Releases: `.github/workflows/release.yml`, on a `v*` tag or by hand. A tag makes a
  draft release; the owner publishes it. Steps: tools/release/README.md.
- Signing: off until the owner sets it up (SignPath Foundation, free, or Azure
  Artifact Signing, $9.99 a month). What to do: docs/SIGNING.md.

## Round 3 tester notes

- Slow computers: when frames run slower than about 70 ms, the globe drops the glow blur
  round satellites, pins and country names and draws its GL picture at 0.6 size (stretched);
  both come back when frames are quicker than 22 ms. Reduce effects also drops the glows.
- The relief tiles are read from a memory-backed canvas (`willReadFrequently`); reading
  GPU canvases held up start-up for about 15 s under CI's software GPU.
- `web/place.js` keeps the assistant console, its ASSIST button and the update note clear
  of the header, card, zoom rail, alerts, radar scope and search dock; on a phone the
  button moves off the search bar.
- Feature test: start-up and frame timing in the log (`window.__prof` turns on the
  per-part frame report, `prof_report()`), console and button overlap checks on desktop
  and phone, classic look's top row on a phone and at 1024 px.
- Queensland and Norway vehicles pick train, ferry, metro-bus and coach models from their
  route ids (Translink four-letter rail codes, F and M routes; Entur VYG, GOA, FLT, VYX).

## Round 4: the Northern Lights name, look pass, fixes

- The name. Every place a user sees it says Northern Lights: page title, boot screen, the
  top bars of all three looks (a three-ribbon mark drawn in `web/brand.js`, no image file),
  assistant and voice replies and prompts, startup line, exports (`northern-lights-*.globe`),
  Windows file details, installer names and Start-menu shortcut, and download names
  (`northern-lights*.exe/.zip`, SHA256SUMS, the update check's `ASSET_PREFIX`).
- Kept on purpose, so nothing breaks for existing users: internal crate names (`globe`,
  `globe-server`, `globe_core`, `whisper-helper`), the wasm file `pkg/globe.js`,
  browser storage keys `globe.*`, the `.globe` file type, the file markers
  `globe-dashboard-recording` and `globe-dashboard-replay` (old files still load), the
  repo slug `Yuno550/globe-dashboard` (one constant, `REPO` in `crates/server/src/update.rs`),
  both installer AppId GUIDs, and the data folder (`data/` next to the program).
- Upgrades. The installer keeps the AppId, so it installs into the old folder and keeps
  `data/`; it deletes the old `globe-dashboard.exe`, `globe-whisper.exe`, the old icon and the
  old "Globe Dashboard" shortcuts (`[InstallDelete]`); the installer test checks this.
  Assistant keys: the OS credential store service is now `northern-lights`; a key still under
  `globe-dashboard` is read once, saved under the new name and removed from the old one.
  The voice helper is `northern-lights-whisper` (an old `globe-whisper` next to it still works).
- Fixes: R, N and T no longer stop their own camera flight (the key handler marked the key
  press as user input after starting the flight, which cancelled it), so R leaves a 3D
  close-up opened from a link; feature test "R leaves a 3D close-up opened from a link".
  Parakeet gets the same quiet padding and level as Moonshine; once it heard nothing in the
  flat espeak clip, which is now a warning in CI (the Kokoro clip must still say Tokyo).
  The camera catalog probe asks a silent server once more and allows one skip.
- Look pass: the assistant console and update note take the glass and command styles;
  station and SUN/MOON names keep off each other and the bars; the credit, status line,
  shortcut sheet (two columns) and the Setup button fit; the "Loading 3D map" line sits
  above the time bar; HUD text keeps a dark edge over the light 3D city; the name fits a phone.

## Round 7: the Atlas look (light theme)

- Optional light paper theme on top of the command look, off by default. Menu: COMMAND row,
  "Atlas look" (and "Command look" back); first-run setup LOOK: ATLAS; or `?look=atlas`
  for one visit. Saved as `atlas: true` in the browser's `globe.mix.v1`, like the other looks.
- Shared theme tokens in `web/theme.css`: `--nl-bg`, `--nl-surface`, `--nl-border`,
  `--nl-text`, `--nl-muted`, `--nl-accent`, `--nl-alert`, `--nl-ok` and more, with command
  values on `:root` and Atlas values on `html.atlas`. New panels should use these only.
  The command look's `--ops-*` variables now read them (same colours as before).
- `web/atlas.css` recolours the HUD; `web/atlas.js` sets the class and the switches. The
  app's canvas reads the `atlas` class once at start (`crates/globe/src/theme.rs`): pale
  land and blue sea from the same NASA GIBS / Natural Earth data, dark labels with a white
  halo, layer colours darkened until they read (WCAG AA for text), City 3D as white and grey
  blocks on the OpenFreeMap map (aerial photos are not used in Atlas). No new data source.
- The radar scope beside a locked plane stays a dark instrument in Atlas.
- The app has no separate flat world map: the close-up map (City 3D and the street map under
  it, `ground.rs`) is the 2D map, and it draws light in Atlas (`paint_atlas`).
- Feature test: "Atlas look ..." checks (menu switch, City 3D, phone with `?look=atlas`, and
  picking ATLAS then COMMAND in first-run setup), pictures ft-atlas, ft-atlas-city3d,
  ft-atlas-phone, ft-atlas-setup.

## Round 7 join fixes

- JTWC: invest numbers 90-99 (formation alert texts such as `sh9427web.txt`, no warning
  position) are skipped by `jtwc::warning_links` and print SKIP in `tools/ci/probe-alerts.sh`;
  a numbered warning (01-89) with the wrong shape still fails the probe.
- Satellite passes over home: every satellite's next pass is kept, then the soonest others,
  then others up to 240, and every later one that can be seen (it was the 40 soonest, which could drop the ISS's next pass).
- Voice: on x86 processors without VNNI Parakeet is off (b12, `crates/server/src/cpu.rs`);
  a Parakeet already downloaded stays on disk (DELETE offered) and Whisper or Moonshine hears
  the mic if installed, else Voice and Ask says to download one.

## Round 14: satellites over any place

- The math is `crates/core/src/passes.rs` (shared): a place on the flattened Earth, Earth's shadow, the sun 6° down,
  and `scan`, which finds passes. The drawer is `crates/globe/src/overhead.rs`.
- "Overhead now" uses the tracks already on the page. Passes over a place other than home need the orbit data, so
  the page asks this program (`POST /api/passes?lat&lon`); home's still come in `/api/globe`. Nothing is asked outside.
- "Can I see it" counts the two big stations and CelesTrak's "visual" list as bright enough, and nothing else. There
  is no magnitude, moonlight, cloud or horizon in it.
- The whole "visual" list is on the globe now (it was the first 80); no feed is asked more often.
- Privacy: a picked place lives only in the page's memory. `without_home` still empties `passes` in a `.globe` file.

## Round 14: the other three parts, and joining them

- Usual routes: `crates/server/src/flightroute.rs` reads one airline's file when an airliner's card opens, never for
  private, military or privacy-listed planes. Airport weather and flight hazards: `avwx.rs` in core, server and globe.
- Conflict reports, wrecks, storm outlook, US alert areas, plates: `hazmap.rs` in core, server and globe, sources
  `gdelt.rs`, `wrecks.rs`, `spc.rs`, `nws.rs::fetch_us`. Reports are software's reading of the news; every card says so.
- Both groups start switched off and no source is asked until a layer is on (`resting` in `avwx.rs` and `hazmap.rs`,
  used by `registry.rs`).
- Counting inside real borders or a drawn area: `core/src/regions.rs`, `web/data/regions.txt`. KML and GPX: `geoimport.rs`.
  Satellite photo of a day and the slider: `sentinel.rs`. MCP has seven read-only tools and never says where home is.
- A click takes dots and lines first, then alert and outlook areas, then flight hazards, so an airport inside an alert
  area opens its own card (`App::pick`; checked live at the end of `tools/ci/events_shot.mjs`, also at phone size).
- The feature test's limit went from 20 to 25 minutes: slow CI machines already took 17.

## Not tested yet

- A real Windows PC: double-click start, the browser opening, SmartScreen warning text.
- The update note with a real published release (there is none yet), and installing an
  update over a running copy on a real PC.
- A real microphone, and speech models on Windows (they run in CI on Linux only).
- GPU drawing on real graphics cards (CI draws with a software renderer).
- Phone use over Tailscale.
- The Feed Doctor weekly issue (first run is next Monday).
- Unusual activity flags need 7 days of history on your computer before they show.

## Parts of the page kept apart (round 13)
- `web/layout.css` (own file, last in `index.html`): the map credit has its own backing in every look and on a
  phone sits under the top bar, or above the time bar while a card is open; it stays on in the clean view (H).
  An open drawer hides the ASSIST button and moves the alerts, card and search dock clear of itself.
- On a phone, drawing with a card open puts the card above the time bar, left of the zoom buttons; short phones and
  phones on their side have their own card height. The zoom buttons hide only while an answer or a result list is open.
- The static preview now loads every stylesheet the page has; `preview.sh` fails if one is missing.
- Checked in `feature_test.mjs` (`creditFault`, `drawerFault`) on phone, laptop and desktop sizes in all looks.

## Wrong or missing things put right (round 13)
- Buildings: Zurich's big sheets wait at their own gate, so they never hold up another city. A square its source cut
  short is saved as `<square>.cut`, still shows, and is asked for again a day later. `CityModels::page_keeps` lets the
  page keep such a square for an hour, not a week.
- `.globe` files: `GlobeFile::without_home` takes the home, passes and nearby places out of an export. Opening one sets
  the page's clock back to when it was saved (`set_clock`); the page then stops asking the server.
- Links: five decimals close up, and the Nearby circle's middle unless that is home. A link pasted into an open tab opens.
- Feeds: a moving-things feed that stopped comes off after 45 minutes; resting feeds read stale. The camera list is read
  again every 20 seconds while a camera feed is still on its first fetch.
