# Northern Lights

A live 3D globe of what's happening in the world, written in Rust. (It was called Globe
Dashboard until December 2026; the GitHub repository keeps that name for now.)
It is one program with the page built in. There is nothing else to install.
Look and feature ideas are inspired by God's Eye View by Bilawal Sidhu (MIT). See CREDITS.md.

Every pin, alert and card shows where it came from and when it was fetched.
Everything on the globe is real data from the live feeds; there is no made-up or sample
data. A feed that is failing shows its last good copy with a STALE badge. With no
internet connection the globe starts empty, the top chip says "No live data yet: check
your connection", and Feed Health shows each feed's error.

## Run it (Windows)

1. Open the latest green CI run (Actions, then the run), and download one of these under Artifacts:
   - `northern-lights-windows-full`: everything, including local voice and the Ask box (bigger).
   - `northern-lights-windows`: the same without voice and Ask (smaller).
2. Unzip it and double-click `northern-lights.exe`. Your browser opens http://127.0.0.1:8788.
3. The first visit opens a short setup: your home city, the layers on at start, the look,
   sound and units, and where voice and the assistant are set. Skip it at any step; Menu,
   Setup opens it again. Home and units are saved in `settings.env` next to the exe (only
   the program writes it; real environment variables win over it, and it wins over `.env`).
   Layers, look and sound stay in your browser. Open the page with `?setup=0` to keep it closed.
   The looks are Command (dark, the default), Atlas (light paper map), Glass and Classic;
   `?look=atlas` opens Atlas for one visit.
   Optional: copy `.env.example` to `.env` next to the exe for every other setting.
4. To stop it, close its window (or press Ctrl+C in it).

Windows may warn the first time because the program isn't signed yet. Pick "More info", then "Run anyway".

**Installer instead of a zip.** The same CI run has `northern-lights-windows-installer` and
`northern-lights-windows-full-installer`: a setup program that installs for your Windows
user only (no administrator rights) into `%LOCALAPPDATA%\Programs`, with a Start-menu
shortcut and an entry in Settings > Apps to uninstall it. Once a release is published on
GitHub, its page has the same files plus `SHA256SUMS.txt`.

**Updates.** Once a day the program asks GitHub whether a newer release is out (only
api.github.com, nothing about you is sent). If one is, a small note shows its release
notes. Nothing installs by itself: press Download (the file is checked against the
release's SHA-256 checksums), then Install, which opens the installer. Turn it off with
"Daily update check" in the menu or `AUTO_UPDATE=false` in `.env`. Making a release and
signing: [tools/release/README.md](tools/release/README.md), [docs/SIGNING.md](docs/SIGNING.md).

Run `northern-lights.exe --no-browser` to start without opening a tab.

### Record the live feeds and play them back

For tests, demos and the static preview, the program can save what the live feeds sent
and serve it again later, without fetching anything:

- `RECORD_TO=recording.json` runs live as usual and, once the feeds have loaded
  (`RECORD_AFTER` seconds, 120 by default, plus up to five minutes for feeds still
  loading), saves the globe data, the road camera list, each item's raw payload and the
  history to that file. It saves again every 10 minutes while it runs.
- `PLAY_FROM=recording.json` serves that file instead of the feeds. The page shows
  "Recorded <date> <time> UTC · not live" and runs its clock from that moment. Camera
  pictures are live only, so they don't show; zooming in close still loads the real
  street map, and a typed address is still looked up online (set `CITY_3D=false` and
  `PLACE_SEARCH=false` too for no network calls at all).

A recording holds only what the feeds sent at that moment.

## Use it on your phone (Tailscale)

1. In `.env`, set `HOST=0.0.0.0` and `DASH_TOKEN` to at least 16 random characters.
   The program refuses to start off this computer without a long token.
2. On your phone, open `http://YOUR-PC-TAILSCALE-NAME:8788/?token=YOUR_TOKEN` once.
   The browser keeps the token in a locked cookie and removes it from the address.
3. Every page file, picture and data request needs that token.

## What's on it

- Earthquakes, fires, storms, volcanoes, hurricanes, typhoons (JTWC), tsunami messages (NOAA),
  world weather, air quality (Open-Meteo, CAMS), weather alerts across Canada (ECCC), your home weather alerts,
  and official weather warnings in Norway (MET Norway), Sweden (SMHI), Finland (FMI), Germany (DWD),
  Austria (GeoSphere Austria) and Spain (AEMET).
- Aurora forecast and Kp (NOAA SWPC), ocean buoys (NOAA NDBC), volcano alerts (USGS, GeoNet),
  New Zealand's felt quakes (GeoNet), rivers in flood (NOAA NWS gauges, England's Environment Agency),
  and live buses, trains and ferries in South East Queensland (Translink), Norway (Entur), the Helsinki
  region (HSL), Adelaide (Adelaide Metro), Calgary and Halifax.
- Street photos near a place, on request (STREET PHOTOS on a card or in Nearby): openly licensed pictures
  from Panoramax with author, license and date. Mostly France, with some elsewhere.
- Recent satellite photos of the area on screen, on request (SAT PHOTO, zoomed in): the newest clear Copernicus
  Sentinel-2 picture, laid on the close-up map with its date. 10 m a pixel, so streets show but cars do not. Pick an
  earlier day to see the newest clear photo up to then (back to 2015), alone or beside the first one with a
  slider. Each press fetches one photo.
- Bike share stations with the bikes there now, in nine cities whose feeds are openly licensed.
- Recent wildlife sightings from iNaturalist, openly licensed records only (off until you switch the layer on).
- Five more layers that start off: conflict reports of the last 24 hours (coded by software from the news, may be
  wrong), shipwrecks, today's US storm outlook, US weather alert areas and tectonic plate boundaries.
- Place and address search: type "fly to 350 5th Ave, New York". Cities, states and countries come from
  the built-in list. Other places after "fly to", and typed addresses, are looked up online with Photon
  (OpenStreetMap) when you press Enter; other words only after you press SEARCH ONLINE. Nothing is looked
  up while typing, for spoken commands or from the assistant, and the answer says when it went online.
  Turn it off in the menu or with `PLACE_SEARCH=false`.
- Headlines with the words that made them good or bad.
- Satellites, and planes from adsb.lol.
- Satellites over any place: PASSES (home), or SATELLITES on a card, the view's centre or a spot picked on the globe.
  Lists what is overhead now and the passes of the next 24 hours, each with whether you can see it: the satellite in
  sunlight, the sky dark, 10° or higher, and bright enough. Worked out on this computer; the place is not sent, saved or exported.
- GPS interference estimate worked out from the accuracy planes report, and a military flights only switch.
- Directions for a drive, a bike ride or a walk (opt-in, `DIRECTIONS=true`): DIRECTIONS on a card, or `Y`,
  then pick the ends on the globe or start at home. Drawn on the globe with length, time and steps,
  from the OSRM server FOSSGIS runs. It is asked only when you press GET ROUTE, and there is no live traffic in the time.
  The credit and a "Fix the map" link stay on the globe while a route is drawn.
- Undersea cables and data centers from OpenStreetMap (a dated copy that ships with the app), with cables it lacks
  added from NOAA's charts (and Europe's from EMODnet, opt-in, `CABLES_EU=true`), and large US dams
  from the National Inventory of Dams. All three layers are off until you switch them on.
- Click an airline plane to see its usual route and its line on the globe (Virtual Radar Server's open list; never private planes).
- Airport weather worldwide (METAR) and flight hazard areas (SIGMET, G-AIRMET) from NOAA; both layers start off.
- US prohibited and restricted airspace (FAA) and upcoming rocket launches at their pads (Launch Library 2).
- NASA GIBS Earth pictures (day and night), downloaded once and kept on disk.
- Cyber panel: CISA's exploited bugs with EPSS attack chance and NVD scores, the latest
  Have I Been Pwned breach, and security news.
- Feed Health (HEALTH button): every feed's status, age, speed, source address, license,
  failures and next try. REFRESH NOW fetches again, except feeds that ask to be fetched rarely.
- RAW PAYLOAD on any card shows what the source sent, as plain text.
- Sound is off at start. The MUTED button turns on a short tone for big alerts.
- Click a plane, satellite or pin for its Inspect card: height, speed, heading, distance
  from home, source and age. TRACK locks the camera on it and draws its trail; planes slide
  smoothly to each new report instead of jumping. NEARBY lists everything within
  100, 250, 500 or 1,000 km (or miles) and draws the circle on the globe.
- Detection boxes (a layer you can turn off) tag big events, and planes near the centre
  when you are zoomed in.
- TILT leans the camera over for a 3D look, N-UP turns north back to the top. The red N on
  the ring always points north.

- Ships (Baltic AIS), trains across Finland (Digitraffic), lightning (NOAA GOES over the Americas,
  FMI and DMI over Northern Europe), wind, rain radar over the US (off until you switch the layer on), cloud pictures you
  can scrub through time, hurricane forecast cones, airports, power plants and hospitals near
  home, satellite passes over home, place dossiers, and a "while you were away" replay. Ships
  off Norway (Kystverket AIS), Dutch buses and trains (OVapi, or every operator's KV6 stream
  from the NDOV loket), NYC subway trains, Boston buses
  and world radio stations are opt-in.
- Close-up 3D: fly in low and the globe turns into ground with height, OpenFreeMap streets
  and buildings, NASA ground colour, and planes, ships, trains and buses drawn as 3D models
  (God's Eye View's fleet models, MIT). Chase and cockpit cameras follow a tracked plane.
  Copernicus flood maps show where they exist. Tiles you have seen are saved on disk and
  used when a tile server is down; your home area is saved at start.
- Real building shapes in the close-up view where governments publish open 3D city models:
  Japan (PLATEAU), Germany's North Rhine-Westphalia (Geobasis NRW), Berlin (Geoportal Berlin) and
  Bavaria (Bayerische Vermessungsverwaltung), Brandenburg (GeoBasis-DE/LGB) and Mecklenburg-Vorpommern
  (GeoBasis-DE/M-V), the Netherlands (3DBAG), and building blocks from official footprints with
  heights in New York City (NYC Open Data), San Francisco (DataSF), Hong Kong (the Lands
  Department's footprints and heights, through the CSDI Portal), all of France (IGN BD TOPO),
  Melbourne (City of Melbourne), Boston (City of Boston), Edmonton (City of Edmonton), Vienna
  (City of Vienna) and Belo Horizonte in Brazil (Prefeitura de Belo Horizonte), and real roofs in
  Zurich (swisstopo; nothing is downloaded until you press the button shown there, since a 4 by 3 km
  map sheet is up to about 260 MB).
  Everywhere else the OpenStreetMap buildings are drawn.
- Public road cameras from agencies that publish them as open data: London, Finland, British
  Columbia, New South Wales, Calgary, Toronto, Hong Kong, Iceland, Norway, Spain, Singapore,
  Iowa, Illinois, York Region (Ontario), Surrey (British Columbia), Newfoundland and Labrador,
  Luxembourg, Geneva and Lyon, plus GeoNet's volcano cameras in New Zealand. Caltrans, WSDOT,
  Austin, Nebraska, USGS Ashcam (Alaska volcano and FAA weather cameras) and NYC DOT are opt-in.
  Pictures come through your own server.
- Command bar (`/` or the mic): "fly to Tokyo", "show lightning", "track UAL123",
  "how many flights near NYC", "how many planes in Texas" (inside the real borders of a country or US
  state) or "in Area 1" (inside an area you drew).
- Ask box (off until you turn it on): answers country questions like "how many people are
  in the U.S." from bundled Natural Earth facts, with the year the figure is from. The full
  download can add a small local model (Qwen3 1.7B) for other questions. Answers are plain
  text and always say they may be wrong.
- Voice (full download): speech to text on this computer with Parakeet (25 European
  languages) or Moonshine (English, low memory). Models download only when you ask, and each file is checked against a pinned
  fingerprint. The browser's own speech service is a fallback that asks first.
  On x86 processors without VNNI (for example AMD Zen 3 and older, or Intel before Ice
  Lake), Parakeet's int8 files hear wrong words, so the app keeps Parakeet off there and
  suggests Whisper (or Moonshine for English on a small computer); Voice and Ask and Feed
  Health say so and name the processor.
- Draw on the globe (`K`, or Menu, Draw): lines, areas and named pins, with length and area as you
  click, undo and clear. Drawings are saved only in your browser on that device and are never sent
  anywhere. Export them as GeoJSON, or import a GeoJSON, KML or GPX file up to 5 MB (longitude and latitude in degrees;
  holes in areas are left out, long tracks are drawn with fewer points, and it says so; links and pictures
  in a file are never opened). COUNT INSIDE on an area says what the globe shows in it now. Sizes use a round Earth: lengths are good to about half a
  percent, areas to about one.
- Alerts get quieter for kinds you keep ignoring (never louder), and open one to undo it.
- Unusual activity: after a week, flags places with far more quakes, news or alerts than
  their own 30-day normal.
- Local MCP endpoint at `/mcp` (read-only tools: list events, count things near a point or inside a
  country or US state, the nearest planes, ships or quakes, find a plane or ship, satellites now, feed status) for AI tools on this computer. It never says where your home is, and
  leaves out the weather and warnings there. Other web sites are refused.

Feeds back off when they fail (with a little randomness), stop for a while after repeated
failures, and keep a copy on disk so the page fills in right away next time.

## Build from source

```
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.100
cargo build --release -p globe --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/globe.wasm
cargo build --release -p globe-server
```

Build the page first: the server build puts the `web` folder inside the program.
The program is `target/release/northern-lights` (`.exe` on Windows).

## Keys

Drag to move, wheel to zoom, double-click to fly in. Right-drag (or Shift-drag) turns and
tilts the camera. `/` search, `1`-`5` sensor looks (normal, NVG, thermal, CRT, tactical),
`Q` quiet, `R` reset, arrow keys and `+`/`-` move the camera, `,` and `.` turn it,
`PageUp`/`PageDown` tilt it, `T` tilt on or off, `N` north up, `B` Nearby around the
centre, `F` follow the tracked item again, `X` measure, `K` draw, `Y` directions (when switched on), `Esc` closes cards.

Mode tabs (ATLAS, AIR, ORBIT, SEA, CITIES) in the top bar pick which layers are on and
what the side panel shows; the choice is remembered, and ATLAS brings back your own mix.
`J` opens or folds the side panel (overview counts, spotlight of what you picked, layer
switches, event feed). Links can carry `?mode=air` and `?panel=1` or `?panel=0`.

Shared links keep the view, heading, tilt, what is tracked, the open card and the Nearby
circle, like `#v=40.700,-74.000,7.00,0,30.0,50.0&track=plane:HEX&near=250`.

## Talk to it (the assistant)

Press `A` (or the ASSIST button, bottom right) to open the assistant, then type, or hold
`V` and speak. It answers in a sentence or two and moves the globe: "fly to Oslo and show
ships", "what are the biggest alerts right now?", "lock onto the ISS", "only the last 6
hours". The console lists what it did, like `FLYING TO OSLO` and `LAYER: SHIPS ON`.
It can only change the view (fly, layers, cameras, lock on, alerts, dossiers, search,
time window). It can't send messages, browse, run code or change settings.

Pick the model under SETUP:

- **Local (free, the default):** the Ask model from Tools, Voice and Ask, on this
  computer. No key. Without it, plain commands ("fly to Oslo", "ships on") still work.
- **Claude, OpenAI or Gemini with your own API key:** choose the provider, paste the key,
  press SAVE. The key is kept only in your computer's own key store (Windows Credential
  Manager, macOS Keychain or the Linux Secret Service), never in `.env`, files, logs or
  recordings; the page only ever shows its last 4 characters, and REMOVE deletes it. Only
  this program sends it, and only to the provider's own address. The provider bills
  your account for what the assistant uses. The cheapest current model is picked by
  default; the list offers others.
- **Your ChatGPT plan:** on OpenAI, press "Continue with ChatGPT" and sign in on OpenAI's
  own page (works when the dashboard runs on this computer). Eligible usage in this app
  uses your ChatGPT plan. Manage usage in your ChatGPT settings. Claude and Gemini plans
  can't be used this way: Anthropic and Google don't allow other apps to use them, so
  those take an API key.

Speech in uses the speech model from Voice and Ask; spoken questions are answered out
loud with Kokoro (or the browser's voice). There is no wake word.

## Layout

- `crates/core`: shared types, alert rules, backoff and math (no network).
- `crates/server`: fetches the feeds, keeps the cache and serves the page and the API.
- `crates/globe`: the page (WebGL Earth, labels, HUD), compiled to WebAssembly.
- `web`: page shell, styles and bundled Natural Earth place data.

## API

- `/api/globe`: everything the page draws.
- `/api/health`: every feed's health as JSON.
- `/api/raw/{id}`: one item as its source sent it, as plain text.
- `/api/settings`: the home and units in use (GET); the page's Setup saves a new home
  or `{"reset": true}` with POST (from the page only).
- `POST /api/refresh` (with header `x-requested-with: globe`): fetch again now.
- `/api/history?since=MS`, `/api/export`: the replay history and a `.globe` export. The export leaves out your home and its weather,
  alerts, nearby places and satellite passes; the planes in it still show roughly which region was watched.
- `/tiles/{terrain|vt|ground}/{z}/{x}/{y}`: close-up 3D tiles, saved on disk.
- `/city/{square}`: real 3D buildings for one 1 km square, converted from open city models and saved on disk: an 8-digit JIS mesh code in Japan (PLATEAU, PDL1.0), or an `E` square (E plus 10 digits) in North Rhine-Westphalia (Geobasis NRW, dl-de/zero-2-0), Berlin (Geoportal Berlin, dl-de/zero-2-0), Bavaria (Bayerische Vermessungsverwaltung, CC BY 4.0), Brandenburg (GeoBasis-DE/LGB, dl-de/by-2-0), Mecklenburg-Vorpommern (GeoBasis-DE/M-V, CC BY 4.0), the Netherlands (3DBAG, CC BY 4.0), New York City (NYC Open Data building footprints, no restrictions on use), San Francisco (DataSF building footprints, PDDL 1.0), Hong Kong (Lands Department through the CSDI Portal, free reuse with credit), France (IGN BD TOPO, Licence Ouverte 2.0), Melbourne (City of Melbourne, CC BY 4.0), Boston (City of Boston, PDDL 1.0), Edmonton (City of Edmonton Open Data Terms of Use), Vienna (City of Vienna, CC BY 4.0), Belo Horizonte (Prefeitura de Belo Horizonte, CC BY) and Zurich (swisstopo, free use with the source named); 204 when no model covers the square.
- `/api/voice/*`, `/api/ask*`: voice and Ask (full download only; others answer 501).
- `POST /mcp`: read-only JSON-RPC tools for local AI clients.

## License

Northern Lights is released under the MIT License (see `LICENSE`). Parts made by others,
and every data source, keep their own licenses; `CREDITS.md` lists each one.
