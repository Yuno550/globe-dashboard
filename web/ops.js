// The command-center look (Dec 17): a thin frame round the page, terse
// uppercase status lines, a live readout of the view at the bottom edge,
// per-layer counts, and a ticker of new real events. It runs after mix.js and
// only adds to and restyles what is there, so every control keeps working.
// The app's own canvas draws the reticles that snap onto planes, ships,
// satellites, trains, storms and quakes. Things only, never people.
// No HTML strings: every element is made with createElement and textContent.
import { set_effects } from "./pkg/globe.js";
import { atlasButton, lookParam, pickLook } from "./atlas.js";

const KEY = "globe.mix.v1";

function load() {
  try { return JSON.parse(localStorage.getItem(KEY)) || {}; } catch { return {}; }
}
function save(s) {
  try { localStorage.setItem(KEY, JSON.stringify(s)); } catch { /* private mode */ }
}
function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

/** The command-center look is on unless the classic or glass look was picked. */
export function opsWanted() {
  const s = load();
  const p = lookParam();
  if (p === "atlas") return true;
  const classic = p === "classic" || s.classic;
  return !classic && !s.glass;
}

/** "Reduce effects" from the menu: no blur, no motion, no snap-on. */
export function effectsLow() {
  return !!load().fxlow;
}

// Short names for the per-layer counts, in the order they show.
const SHORT = [
  ["planes", "AIR"], ["ships", "SEA"], ["sats", "ORBIT"], ["transit", "TRANSIT"], ["quake", "QUAKE"],
  ["storm", "STORM"], ["hazard", "FIRE"], ["squawk", "SQUAWK"], ["tsunami", "TSUNAMI"], ["lightning", "BOLT"],
  ["volcano", "VOLCANO"], ["river", "RIVER"], ["flood", "FLOOD"], ["aurora", "AURORA"], ["buoy", "BUOY"], ["launch", "LAUNCH"],
  ["alert", "ALERT"], ["wxalert", "WX ALERT"], ["news", "NEWS"], ["cams", "CAMS"], ["air", "AIR Q"],
];

export function ops() {
  const root = document.querySelector(".hud-root.calm.mix");
  if (!root || root.classList.contains("ops")) return;
  const state = load();
  const menu = root.querySelector(".menu");
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Reduce effects: kept between visits; tells the app's canvas too.
  function setFx(on) {
    state.fxlow = on;
    save(state);
    document.body.classList.toggle("fxlow", on);
    fxBtn?.classList.toggle("on", on);
    try { set_effects(on, reduced); } catch (e) { console.warn("effects switch skipped:", e); }
  }
  let fxBtn = null;
  if (menu) {
    fxBtn = mk("button", "btn", "Reduce effects");
    fxBtn.title = "No blur, no motion and no snap-on boxes. Easier on slow laptops.";
    fxBtn.addEventListener("click", () => setFx(!document.body.classList.contains("fxlow")));
  }
  if (state.fxlow) document.body.classList.add("fxlow");

  if (!opsWanted()) {
    // The glass look: offer the command look back.
    if (menu) {
      const back = mk("button", "btn", "Command look");
      back.title = "Switch to the command-center look";
      back.addEventListener("click", () => { state.glass = false; save(state); location.reload(); });
      const row = mk("div", "mixpanels");
      row.append(back, atlasButton(), fxBtn);
      fxBtn.classList.toggle("on", !!state.fxlow);
      const credit = menu.querySelector(".inspired");
      menu.insertBefore(mk("div", "ptitle", "COMMAND"), credit || null);
      menu.insertBefore(row, credit || null);
    }
    return;
  }

  root.classList.add("ops");
  document.body.classList.add("ops");

  // A thin frame round the whole page: corner brackets and centre ticks.
  const frame = mk("div", "opsframe");
  frame.setAttribute("aria-hidden", "true");
  for (const c of ["f-tl", "f-tr", "f-bl", "f-br", "f-tm", "f-bm", "f-lm", "f-rm"]) frame.append(mk("i", c));
  document.body.insertBefore(frame, root);

  // The name in the top bar: capitals and the mono face in this look.
  const name = root.querySelector(".mixname .nlname");
  if (name) name.textContent = document.documentElement.classList.contains("atlas") ? "Northern Lights" : "NORTHERN LIGHTS";

  // The big number: one line, with the live counts per layer under it.
  const hero = root.querySelector(".mixhero");
  const kick = root.querySelector(".mixkick");
  if (kick) kick.textContent = "TRACKING";
  const stats = mk("div", "opsstats");
  stats.setAttribute("aria-label", "Live items per layer");
  if (hero) {
    const chips = hero.querySelector(".chips");
    hero.insertBefore(stats, chips || null);
  }

  // The bottom edge: what the view is looking at, and the event ticker.
  const bar = mk("div", "opsbar");
  const view = mk("div", "opsview");
  view.setAttribute("aria-label", "View");
  const cells = {};
  for (const [k, label] of [["VIEW", "POS"], ["ALT", "ALT"], ["ZOOM", "ZOOM"], ["HDG", "HDG"], ["TILT", "TILT"]]) {
    const c = mk("span", "opscell");
    c.append(mk("b", "", label));
    const v = mk("span", "", "—");
    c.append(v);
    view.append(c);
    cells[k] = v;
  }
  const ticker = mk("div", "opsticker");
  ticker.setAttribute("aria-live", "polite");
  ticker.setAttribute("aria-label", "New events");
  const tickHead = mk("span", "opstk", "EVENTS");
  const tickItem = mk("button", "opsti", "STANDING BY FOR NEW EVENTS");
  tickItem.disabled = true;
  ticker.append(tickHead, tickItem);
  bar.append(view, ticker);
  root.append(bar);

  // Menu: the look switches.
  if (menu && fxBtn) {
    const glass = mk("button", "btn", "Glass look");
    glass.title = "Go back to the plain glass look. The menu there switches back.";
    glass.addEventListener("click", () => pickLook("glass"));
    fxBtn.classList.toggle("on", !!state.fxlow);
    const row = mk("div", "mixpanels");
    row.append(fxBtn, atlasButton(), glass);
    const credit = menu.querySelector(".inspired");
    menu.insertBefore(mk("div", "ptitle", "COMMAND"), credit || null);
    menu.insertBefore(row, credit || null);
  }

  // The ticker: every new event the app pops up, newest first. A click opens it.
  const seen = [];
  let shownAt = 0;
  let idx = 0;
  function utc() {
    return new Date(Date.now()).toISOString().slice(11, 16) + "Z";
  }
  function showTick(i, fresh) {
    const e = seen[i];
    if (!e) return;
    tickItem.replaceChildren(mk("span", "opsttime", e.at), mk("span", "opstkind " + e.mood, e.kind), mk("span", "opsttitle", e.title));
    tickItem.disabled = !e.id;
    if (e.id) tickItem.setAttribute("data-id", e.id);
    else tickItem.removeAttribute("data-id");
    tickItem.title = e.place ? `${e.title} · ${e.place}` : e.title;
    tickHead.textContent = seen.length > 1 ? `EVENTS ${i + 1}/${seen.length}` : "EVENTS";
    if (fresh && !document.body.classList.contains("fxlow")) {
      tickItem.classList.remove("fresh");
      void tickItem.offsetWidth;
      tickItem.classList.add("fresh");
    }
    shownAt = Date.now();
  }
  function take(node) {
    if (!(node instanceof HTMLElement) || !node.classList.contains("toast")) return;
    if (node.classList.contains("note") || node.classList.contains("more")) return;
    const id = node.getAttribute("data-id") || "";
    if (id && seen.some((x) => x.id === id)) return;
    const mood = ["bad", "good", "weather"].find((m) => node.classList.contains(m)) || "neutral";
    const kind = (node.querySelector(".tkind")?.textContent || "").split("·")[0].trim().toUpperCase();
    const title = (node.querySelector(".ttitle")?.textContent || "").trim();
    if (!title) return;
    seen.unshift({ id, mood, kind, title, place: node.querySelector(".tplace")?.textContent || "", at: utc() });
    seen.length = Math.min(seen.length, 8);
    idx = 0;
    showTick(0, true);
  }
  const toasts = root.querySelector(".toasts");
  if (toasts) {
    for (const n of toasts.children) take(n);
    new MutationObserver((list) => {
      for (const m of list) for (const n of m.addedNodes) take(n);
    }).observe(toasts, { childList: true });
  }

  const tele = (k) => [...root.querySelectorAll(".tcell")].find((c) => c.querySelector(".tk")?.textContent === k)?.querySelector(".tv")?.textContent || "—";
  const rowOf = (key) => root.querySelector(`.lrow[data-key="${key}"]`);
  let lastStats = "";
  function tick() {
    for (const k of Object.keys(cells)) {
      const v = tele(k);
      if (cells[k].textContent !== v) cells[k].textContent = v;
    }
    // Counts for each layer that is on and has something.
    const parts = [];
    for (const [k, label] of SHORT) {
      const r = rowOf(k);
      if (!r || !r.classList.contains("on")) continue;
      const n = parseInt((r.querySelector(".lcount")?.textContent || "").replace(/[^\d]/g, ""), 10);
      if (Number.isFinite(n) && n > 0) parts.push([label, n]);
      if (parts.length >= 8) break;
    }
    const sig = parts.map((p) => p.join(":")).join(",");
    if (sig !== lastStats) {
      lastStats = sig;
      stats.replaceChildren();
      for (const [label, n] of parts) {
        const c = mk("span", "opsstat");
        c.append(mk("b", "", label), mk("span", "", n.toLocaleString()));
        stats.append(c);
      }
    }
    // Step through the last few events every six seconds.
    if (seen.length > 1 && Date.now() - shownAt > 6000) {
      idx = (idx + 1) % seen.length;
      showTick(idx, false);
    }
  }
  tick();
  setInterval(tick, 500);
}
