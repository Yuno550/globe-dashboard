// The Atlas look (round 7): an optional light paper theme on top of the
// command look. Off by default. Picked in the menu, in first-run setup, or
// with ?look=atlas in the address; the menu and setup choice is remembered
// in the same place as the other looks ("globe.mix.v1"). The page's colours
// come from the --nl-* tokens (web/theme.css, web/atlas.css); the app's
// canvas reads the "atlas" class on <html> once at start (theme.rs).
// No HTML strings: every element is made with createElement and textContent.

const KEY = "globe.mix.v1";

function load() {
  try { return JSON.parse(localStorage.getItem(KEY)) || {}; } catch { return {}; }
}
function save(s) {
  try { localStorage.setItem(KEY, JSON.stringify(s)); } catch { /* private mode */ }
}

/** The look asked for in the address, if any ("atlas", "classic", ...). */
export function lookParam() {
  return new URLSearchParams(location.search).get("look") || "";
}

/** Atlas is on with ?look=atlas, or when it was picked and no other look is asked for. */
export function atlasWanted() {
  const p = lookParam();
  if (p === "atlas") return true;
  if (p) return false;
  const s = load();
  return !!s.atlas && !s.classic && !s.glass;
}

/** Runs first thing on page load, before the app starts, so the canvas and the loading screen start light. */
export function atlasEarly() {
  const on = atlasWanted();
  document.documentElement.classList.toggle("atlas", on);
  document.body?.classList.toggle("atlas", on);
  if (on) {
    const meta = document.querySelector('meta[name="color-scheme"]');
    if (meta) meta.setAttribute("content", "light");
  }
  return on;
}

/** Saves a look and loads the page again without ?look, so the saved choice is what shows. */
export function pickLook(look) {
  const s = load();
  s.atlas = look === "atlas";
  s.glass = look === "glass";
  s.classic = look === "classic";
  save(s);
  const u = new URL(location.href);
  u.searchParams.delete("look");
  history.replaceState(null, "", u.toString());
  location.reload();
}

/** A menu button that switches between the command look and Atlas. */
export function atlasButton() {
  const on = document.documentElement.classList.contains("atlas");
  const b = document.createElement("button");
  b.className = "btn atlasbtn";
  b.textContent = on ? "Command look" : "Atlas look";
  b.title = on ? "Back to the dark command-center look" : "Light paper map with white cards and dark text";
  b.addEventListener("click", () => pickLook(on ? "command" : "atlas"));
  return b;
}
