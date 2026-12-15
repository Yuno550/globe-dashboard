# Globe Dashboard

A live 3D globe of what's happening in the world, written in Rust.
It is one program with the page built in. There is nothing else to install.
Look and feature ideas are inspired by God's Eye View by Bilawal Sidhu (MIT). See CREDITS.md.

Every pin, alert and card shows where it came from and when it was fetched.
Made-up demo data always carries a SAMPLE badge, and a feed that is failing shows its
last good copy with a STALE badge.

## Run it (Windows)

1. Open the latest green CI run (Actions, then the run), and download `globe-dashboard-windows` under Artifacts.
2. Unzip it and double-click `globe-dashboard.exe`. Your browser opens http://127.0.0.1:8788.
3. Optional: copy `.env.example` to `.env` next to the exe, set your home place, and start it again.
4. To stop it, close its window (or press Ctrl+C in it).

Windows may warn the first time because the program isn't signed yet. Pick "More info", then "Run anyway".

Run `globe-dashboard.exe --demo` to see sample data with no network calls, and
`--no-browser` to start without opening a tab.

## Use it on your phone (Tailscale)

1. In `.env`, set `HOST=0.0.0.0` and `DASH_TOKEN` to at least 16 random characters.
   The program refuses to start off this computer without a long token.
2. On your phone, open `http://YOUR-PC-TAILSCALE-NAME:8788/?token=YOUR_TOKEN` once.
   The browser keeps the token in a locked cookie and removes it from the address.
3. Every page file, picture and data request needs that token.

## What's on it

- Earthquakes, fires, storms, volcanoes, hurricanes, world weather, your home weather alerts.
- Headlines with the words that made them good or bad.
- Satellites, and planes from adsb.lol.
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
The program is `target/release/globe-dashboard` (`.exe` on Windows).

## Keys

Drag to move, wheel to zoom, double-click to fly in. Right-drag (or Shift-drag) turns and
tilts the camera. `/` search, `1`-`5` sensor looks (normal, NVG, thermal, CRT, tactical),
`Q` quiet, `R` reset, arrow keys and `+`/`-` move the camera, `,` and `.` turn it,
`PageUp`/`PageDown` tilt it, `T` tilt on or off, `N` north up, `B` Nearby around the
centre, `F` follow the tracked item again, `Esc` closes cards.

Shared links keep the view, heading, tilt, what is tracked, the open card and the Nearby
circle, like `#v=40.700,-74.000,7.00,0,30.0,50.0&track=plane:HEX&near=250`.

## Layout

- `crates/core`: shared types, alert rules, backoff and math (no network).
- `crates/server`: fetches the feeds, keeps the cache and serves the page and the API.
- `crates/globe`: the page (WebGL Earth, labels, HUD), compiled to WebAssembly.
- `web`: page shell, styles and bundled Natural Earth place data.

## API

- `/api/globe`: everything the page draws.
- `/api/health`: every feed's health as JSON.
- `/api/raw/{id}`: one item as its source sent it, as plain text.
- `POST /api/refresh` (with header `x-requested-with: globe`): fetch again now.
