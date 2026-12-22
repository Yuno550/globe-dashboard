// First-run setup (Dec 17): a short welcome the first time the page opens, and
// later from Menu, Setup. Four steps, each skippable: home base, layers at
// start, look and comfort, extras. Every choice takes effect as it is made.
//
// Where things are kept:
// - Home and units: with the program running, the server saves them in
//   settings.env next to the program (POST /api/settings) and the globe gets
//   them at once. In the static preview there is no server, so they stay in
//   this browser (localStorage) and are handed to the globe directly.
// - Layers: the app's own layer switches (the rows in the layers panel), so
//   they are kept the way the app always keeps them.
// - Look, Reduce effects and sound: the page's existing switches.
//
// ?setup=0 never opens it by itself (tests, screenshots); ?setup=1 opens it.
// A shared view link (#v=…) doesn't open it either.
// No HTML strings: every element is made with createElement and textContent.
import { place_search, view_spot, set_home, reload_globe } from "./pkg/globe.js";
import { markSvg } from "./brand.js";

const KEY = "globe.setup.v1";
const LOOK = "globe.mix.v1";
// The address as the page was opened, before the globe starts writing its
// view into it (#v=…), so only a link someone opened counts as a shared view.
const OPENED_HASH = location.hash.replace(/^#/, "");

function load(k) {
  try { return JSON.parse(localStorage.getItem(k)) || {}; } catch { return {}; }
}
function save(k, v) {
  try { localStorage.setItem(k, JSON.stringify(v)); } catch { /* private mode */ }
}
function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}
function btn(cls, text, title) {
  const b = mk("button", cls, text);
  b.type = "button";
  if (title) b.title = title;
  return b;
}
function fmtPos(lat, lon) {
  return `${Math.abs(lat).toFixed(2)}°${lat >= 0 ? "N" : "S"} ${Math.abs(lon).toFixed(2)}°${lon >= 0 ? "E" : "W"}`;
}

// The layers offered first; every other layer the app has follows under MORE.
const FIRST = ["planes", "ships", "sats", "transit", "quake", "storm", "hazard", "wxalert", "alert", "cams", "lightning", "news"];

// What the page talks to: the program (server) or the static preview (local).
let mode = null;
async function server() {
  if (mode) return mode;
  try {
    const r = await fetch("/api/settings", { cache: "no-store" });
    const j = r.ok ? await r.json() : null;
    mode = j && j.server ? { server: true, ...j } : { server: false };
  } catch {
    mode = { server: false };
  }
  return mode;
}

async function saveHome(home) {
  const m = await server();
  if (m.server) {
    try {
      const r = await fetch("/api/settings", {
        method: "POST",
        headers: { "content-type": "application/json", "x-requested-with": "globe" },
        body: JSON.stringify(home),
      });
      const j = await r.json().catch(() => ({}));
      if (!r.ok) return { ok: false, why: j.error || `the program answered ${r.status}` };
      Object.assign(mode, j);
      return { ok: true, where: "server" };
    } catch (e) {
      return { ok: false, why: "couldn't reach the program: " + String(e).slice(0, 80) };
    }
  }
  const s = load(KEY);
  s.home = { name: home.name, lat: home.lat, lon: home.lon };
  s.units = home.units;
  save(KEY, s);
  return { ok: true, where: "browser" };
}

/** Puts a home kept in this browser (static preview only) on the globe. */
async function applyLocalHome() {
  const m = await server();
  if (m.server) return;
  const s = load(KEY);
  if (s.home && Number.isFinite(s.home.lat) && Number.isFinite(s.home.lon)) {
    try { set_home(String(s.home.name || ""), s.home.lat, s.home.lon, s.units !== "metric", true, false); } catch (e) { console.warn("home skipped:", e); }
  }
}

function wantsAutoOpen() {
  const p = new URLSearchParams(location.search).get("setup");
  if (p === "0" || p === "off") return false;
  if (p === "1") return true;
  if (load(KEY).done) return false;
  // Someone opened a shared view: show them that, not a welcome.
  if (/(^|&)(v|track|inspect)=/.test(OPENED_HASH)) return false;
  return true;
}

export async function setup() {
  await applyLocalHome();
  const menu = document.querySelector(".hud-root .menu");
  if (menu && !menu.querySelector(".setupbtn")) {
    const b = btn("btn setupbtn", "Setup", "Home base, layers at start, look and sound");
    b.addEventListener("click", () => {
      // Close the menu first (its own button does that), then open the setup.
      if (!menu.classList.contains("hidden")) document.querySelector(".hud-root .menubtn")?.click();
      open();
    });
    const credit = menu.querySelector(".inspired");
    menu.insertBefore(mk("div", "ptitle", "SETUP"), credit || null);
    // In a grid row like the menu's other buttons, so it has the same size.
    const row = mk("div", "mixpanels setuprow");
    row.append(b);
    menu.insertBefore(row, credit || null);
  }
  if (!wantsAutoOpen()) return;
  const m = await server();
  // The program already has a home from an earlier setup (maybe another browser).
  if (m.server && m.saved && new URLSearchParams(location.search).get("setup") !== "1") {
    const s = load(KEY);
    s.done = true;
    save(KEY, s);
    return;
  }
  open();
}

let shown = null;

/** The look showing now: the address asks first, then the saved choice. */
function lookNow(looks) {
  const p = new URLSearchParams(location.search).get("look");
  if (p === "classic" || p === "atlas") return p;
  if (looks.classic) return "classic";
  if (looks.glass) return "glass";
  return looks.atlas ? "atlas" : "command";
}

/** Opens the setup (from the menu, or by itself on a first visit). */
export async function open() {
  if (shown) return;
  const m = await server();
  const local = load(KEY);
  const looks = load(LOOK);
  const st = {
    step: 0,
    home: m.server ? m.home : local.home || null,
    units: (m.server ? m.units : local.units) || "imperial",
    look: "",
    lookAtStart: lookNow(looks),
  };
  st.look = st.lookAtStart;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  const wrap = mk("div", "gsetup");
  if (reduced || document.body.classList.contains("fxlow")) wrap.classList.add("still");
  wrap.setAttribute("role", "dialog");
  wrap.setAttribute("aria-modal", "true");
  wrap.setAttribute("aria-label", "Setup");
  const box = mk("div", "gsbox");
  const head = mk("div", "gshead");
  const kick = mk("span", "gskick");
  const kickText = document.createTextNode("");
  kick.append(markSvg(18), kickText);
  const dots = mk("div", "gsdots");
  const skipAll = btn("gsskip", "SKIP SETUP", "Close and keep what's set now (Esc)");
  head.append(kick, dots, skipAll);
  const title = mk("h2", "gstitle");
  const lead = mk("p", "gslead");
  const body = mk("div", "gsbody");
  const status = mk("div", "gsstatus");
  status.setAttribute("aria-live", "polite");
  const foot = mk("div", "gsfoot");
  const back = btn("gsbtn", "BACK");
  const later = btn("gsbtn ghost", "SKIP STEP", "Leave this as it is and go on");
  const next = btn("gsbtn main", "NEXT");
  foot.append(back, mk("span", "gsgap"), later, next);
  box.append(head, title, lead, body, status, foot);
  wrap.append(box);
  document.body.append(wrap);
  shown = wrap;

  const STEPS = [
    ["HOME BASE", "Pick where you are. Distances, places nearby and satellite passes overhead are worked out from here."],
    ["LAYERS AT START", "Choose what's on the globe when it opens. Each switch works right away, and the layers list changes them later."],
    ["LOOK AND COMFORT", "How the screen looks and sounds. Reduce effects keeps things smooth on slower laptops."],
    ["EXTRAS", "Optional: speech, the Ask box and an assistant. Nothing downloads until you ask for it."],
  ];
  for (let i = 0; i < STEPS.length; i++) dots.append(mk("i", "", ""));

  function say(text, bad) {
    status.textContent = text || "";
    status.classList.toggle("bad", !!bad);
  }

  // Step 1: home base.
  function stepHome() {
    const cur = mk("div", "gscur");
    const showCur = () => {
      cur.replaceChildren(mk("b", "", "HOME"), mk("span", "", st.home ? `${st.home.name} · ${fmtPos(st.home.lat, st.home.lon)}` : "not set"));
    };
    showCur();
    const row = mk("div", "gsrow");
    const input = mk("input", "gsinput");
    input.type = "search";
    input.placeholder = "Search a city, state or country, or type 40.7, -74.0";
    input.setAttribute("aria-label", "Search for your home place");
    input.autocomplete = "off";
    const here = btn("gsbtn", "USE THIS VIEW", "Make the spot in the middle of the globe your home");
    row.append(input, here);
    const list = mk("div", "gsresults");
    list.setAttribute("role", "listbox");
    async function pick(h) {
      const home = { name: String(h.name || "").slice(0, 80), lat: +h.lat, lon: +h.lon, units: st.units };
      say("SAVING HOME…");
      const r = await saveHome(home);
      if (!r.ok) { say("Couldn't save the home: " + r.why, true); return; }
      st.home = { name: home.name, lat: home.lat, lon: home.lon };
      try {
        set_home(home.name, home.lat, home.lon, st.units !== "metric", r.where === "browser", true);
        if (r.where === "server") reload_globe();
      } catch (e) { console.warn("home view skipped:", e); }
      showCur();
      list.replaceChildren();
      say(r.where === "server" ? "HOME SAVED ON THIS COMPUTER" : "HOME SAVED IN THIS BROWSER");
    }
    function results() {
      list.replaceChildren();
      const q = input.value.trim();
      if (q.length < 2) return;
      let hits = [];
      try { hits = JSON.parse(place_search(q)); } catch { hits = []; }
      if (!hits.length) { list.append(mk("div", "gsnone", "No match in the built-in place names")); return; }
      for (const h of hits.slice(0, 6)) {
        const b = btn("gsresult");
        b.setAttribute("role", "option");
        b.append(mk("span", "gsrname", h.name), mk("span", "gsrsub", `${h.sub} · ${fmtPos(h.lat, h.lon)}`));
        b.addEventListener("click", () => pick(h));
        list.append(b);
      }
    }
    input.addEventListener("input", results);
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") { e.preventDefault(); list.querySelector(".gsresult")?.click(); }
      e.stopPropagation();
    });
    here.addEventListener("click", () => {
      let v = {};
      try { v = JSON.parse(view_spot()); } catch { v = {}; }
      if (Number.isFinite(v.lat) && Number.isFinite(v.lon)) pick({ name: v.name || fmtPos(v.lat, v.lon), lat: v.lat, lon: v.lon });
      else say("The globe isn't ready yet", true);
    });
    body.append(cur, row, list);
    if (m.server && (m.locked || []).length) {
      body.append(mk("p", "gsnote", `Set in the environment, which wins after a restart: ${m.locked.join(", ")}.`));
    }
    if (m.recording) body.append(mk("p", "gsnote", "This program is playing a recording; the home you pick is saved for live use too."));
    setTimeout(() => input.focus(), 30);
  }

  // Step 2: layers, mirrored from the app's own switches.
  function stepLayers() {
    const rows = [...document.querySelectorAll(".hud-root .lrow[data-key]")];
    if (!rows.length) { body.append(mk("p", "gsnote", "The layers list isn't ready yet. Open Layers from the menu later.")); return; }
    const byKey = new Map(rows.map((r) => [r.getAttribute("data-key"), r]));
    const first = FIRST.filter((k) => byKey.has(k));
    const rest = rows.map((r) => r.getAttribute("data-key")).filter((k) => !first.includes(k));
    const grid = (keys) => {
      const g = mk("div", "gsgrid");
      for (const k of keys) {
        const r = byKey.get(k);
        const name = (r.querySelector(".lname")?.textContent || k).trim();
        const c = btn("gschip");
        c.setAttribute("data-layer", k);
        c.setAttribute("role", "switch");
        const sync = () => {
          const on = r.classList.contains("on");
          c.classList.toggle("on", on);
          c.setAttribute("aria-checked", on ? "true" : "false");
        };
        c.append(mk("i", "gsled"), mk("span", "", name));
        sync();
        c.addEventListener("click", () => { r.click(); sync(); });
        g.append(c);
      }
      return g;
    };
    body.append(grid(first));
    if (rest.length) {
      const more = btn("gsmore", `MORE LAYERS (${rest.length})`);
      const g2 = grid(rest);
      g2.classList.add("hidden");
      more.addEventListener("click", () => { g2.classList.toggle("hidden"); more.classList.toggle("open"); });
      body.append(more, g2);
    }
  }

  // Step 3: look, effects, sound, units.
  function stepLook() {
    const opt = (label, choices, get, set) => {
      const row = mk("div", "gsopt");
      row.append(mk("span", "gsoptl", label));
      const seg = mk("div", "gsseg");
      seg.setAttribute("role", "radiogroup");
      seg.setAttribute("aria-label", label);
      for (const [val, text, title] of choices) {
        const b = btn("gsseg-b", text, title);
        b.setAttribute("role", "radio");
        b.setAttribute("data-val", val);
        const sync = () => seg.querySelectorAll("button").forEach((x) => {
          const on = x.getAttribute("data-val") === String(get());
          x.classList.toggle("on", on);
          x.setAttribute("aria-checked", on ? "true" : "false");
        });
        b.addEventListener("click", async () => { await set(val); sync(); });
        seg.append(b);
        queueMicrotask(sync);
      }
      row.append(seg);
      body.append(row);
    };
    opt("LOOK", [["command", "COMMAND", "Sharp frame, live readouts and an event ticker"], ["atlas", "ATLAS", "Light paper map, white cards and dark text"], ["glass", "GLASS", "Soft glass panels"], ["classic", "CLASSIC", "The first look, with every panel out"]],
      () => st.look, (v) => { st.look = v; say(v === st.lookAtStart ? "" : "THE NEW LOOK APPLIES WHEN SETUP CLOSES"); });
    const fxButton = () => [...document.querySelectorAll(".hud-root .menu button")].find((b) => /reduce effects/i.test(b.textContent));
    opt("EFFECTS", [["full", "FULL"], ["low", "REDUCED", "No blur, motion or snap-on boxes"]],
      () => (document.body.classList.contains("fxlow") ? "low" : "full"),
      (v) => { if ((v === "low") !== document.body.classList.contains("fxlow")) fxButton()?.click(); });
    const mute = () => document.querySelector('.hud-root [data-key="mute"]');
    opt("SOUND", [["off", "OFF"], ["on", "ON", "Short tones made by the page for new events"]],
      () => (/SOUND ON/i.test(mute()?.textContent || "") ? "on" : "off"),
      (v) => { const b = mute(); if (b && (v === "on") !== /SOUND ON/i.test(b.textContent)) b.click(); });
    opt("UNITS", [["imperial", "MI · °F"], ["metric", "KM · °C"]], () => st.units, async (v) => {
      st.units = v;
      if (!st.home) { save(KEY, { ...load(KEY), units: v }); say("UNITS KEPT; PICK A HOME TO USE THEM"); return; }
      const r = await saveHome({ ...st.home, units: v });
      if (!r.ok) { say("Couldn't save the units: " + r.why, true); return; }
      try {
        set_home(st.home.name, st.home.lat, st.home.lon, v !== "metric", r.where === "browser", false);
        if (r.where === "server") reload_globe();
      } catch (e) { console.warn("units skipped:", e); }
      say(r.where === "server" ? "UNITS SAVED · TEMPERATURES SWITCH ON THE NEXT START" : "UNITS SAVED IN THIS BROWSER");
    });
  }

  // Step 4: extras. Opens the panel where voice models and the assistant are set.
  function stepExtras() {
    const card = mk("div", "gscard");
    card.append(
      mk("b", "", "VOICE, ASK AND ASSISTANT"),
      mk("p", "", "Local speech models, the Ask box and an assistant key are set in their own panel. All of it stays off until you turn it on there."),
    );
    const go = btn("gsbtn main", "OPEN VOICE & ASSISTANT SETTINGS");
    go.addEventListener("click", () => {
      close(true);
      const target = document.querySelector('[data-setup-target="assistant"]') || document.querySelector('.hud-root [data-key="voice"]');
      target?.click();
    });
    card.append(go);
    const more = mk("div", "gscard");
    more.append(
      mk("b", "", "LATER"),
      mk("p", "", "Menu, Setup opens this again. Press ? for every keyboard shortcut."),
    );
    if (st.home) more.append(mk("p", "gsdim", `Home: ${st.home.name} · ${fmtPos(st.home.lat, st.home.lon)}`));
    if (m.server && m.saved) {
      const forget = btn("gsbtn ghost", "FORGET SAVED HOME", "Remove settings.env and go back to what .env says");
      forget.addEventListener("click", async () => {
        try {
          const r = await fetch("/api/settings", { method: "POST", headers: { "content-type": "application/json", "x-requested-with": "globe" }, body: '{"reset":true}' });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error || r.status);
          Object.assign(mode, j);
          st.home = j.home;
          reload_globe();
          say("SAVED HOME REMOVED · USING .ENV");
          forget.disabled = true;
        } catch (e) { say("Couldn't remove it: " + String(e.message || e).slice(0, 80), true); }
      });
      more.append(forget);
    }
    body.append(card, more);
  }

  const RENDER = [stepHome, stepLayers, stepLook, stepExtras];
  function render() {
    body.replaceChildren();
    say("");
    const [t, l] = STEPS[st.step];
    title.textContent = t;
    lead.textContent = l;
    kickText.textContent = `NORTHERN LIGHTS · FIRST RUN · ${st.step + 1}/${STEPS.length}`;
    [...dots.children].forEach((d, i) => { d.classList.toggle("on", i === st.step); d.classList.toggle("done", i < st.step); });
    back.classList.toggle("hidden", st.step === 0);
    later.classList.toggle("hidden", st.step === STEPS.length - 1);
    next.textContent = st.step === STEPS.length - 1 ? "FINISH" : "NEXT";
    box.setAttribute("data-step", String(st.step + 1));
    if (!wrap.classList.contains("still")) {
      box.classList.remove("swap");
      void box.offsetWidth;
      box.classList.add("swap");
    }
    RENDER[st.step]();
  }

  function close(finished) {
    if (!shown) return;
    const s = load(KEY);
    s.done = true;
    s.at = Date.now();
    if (finished) s.finished = true;
    save(KEY, s);
    window.removeEventListener("keydown", onKey, true);
    wrap.remove();
    shown = null;
    // A new look needs the page to start again.
    if (st.look !== st.lookAtStart) {
      const l = load(LOOK);
      l.glass = st.look === "glass";
      l.classic = st.look === "classic";
      l.atlas = st.look === "atlas";
      save(LOOK, l);
      const u = new URL(location.href);
      u.searchParams.delete("look");
      u.searchParams.delete("setup");
      history.replaceState(null, "", u.toString());
      location.reload();
    }
  }
  function onKey(e) {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(false); return; }
    // Keep the app's own shortcuts away while the setup is open, except Tab.
    if (e.key !== "Tab" && !(e.target instanceof HTMLInputElement)) e.stopPropagation();
  }
  window.addEventListener("keydown", onKey, true);
  skipAll.addEventListener("click", () => close(false));
  back.addEventListener("click", () => { if (st.step > 0) { st.step--; render(); } });
  later.addEventListener("click", () => { if (st.step < STEPS.length - 1) { st.step++; render(); } });
  next.addEventListener("click", () => {
    if (st.step < STEPS.length - 1) { st.step++; render(); } else close(true);
  });
  render();
}
