# Globe Dashboard

A live 3D globe of what's happening in the world, written in Rust.
The server is a small Rust program; the page is Rust compiled to WebAssembly.
Look and feature ideas are inspired by God's Eye View by Bilawal Sidhu (MIT). See CREDITS.md.

Every pin, alert and card shows where it came from and when it was fetched.
Made-up demo data always carries a SAMPLE badge.

## Run it (Windows)

1. Download the zip from the latest CI run (Actions, then the run, then Artifacts).
2. Unzip it and double-click `globe-dashboard.exe`. Your browser opens the page.
3. Optional: copy `.env.example` to `.env` next to the exe and set your home place.

Run with `--demo` to see sample data with no network calls.

## Build from source

```
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.100
cargo build --release -p globe --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/globe.wasm
cargo run --release -p globe-server
```

Then open http://127.0.0.1:8788.

## Keys

Drag to turn, wheel to zoom, double-click to fly in. `/` search, `1`-`5` sensor looks,
`Q` quiet, `R` reset, arrow keys and `+`/`-` move the camera, `Esc` closes cards.

## Layout

- `crates/core`: shared types and math (no network).
- `crates/server`: fetches the feeds and serves the page and `/api/globe`.
- `crates/globe`: the page (WebGL Earth, labels, HUD).
- `web`: page shell, styles and bundled Natural Earth place data.
