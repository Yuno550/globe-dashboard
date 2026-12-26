// Round 7 layout pieces (our own design, after the owner's sketches): five mode
// tabs (Atlas, Air, Orbit, Sea, Cities), and a side panel with an overview row
// of counts and their trend lines, a spotlight card for what is picked, a grid of
// layer switches, and a timestamped event feed. It runs after ops.js in the
// command and glass looks, and only adds to the page: the layer switches click the
// app's own layer rows, so the app keeps the layer state.
//
// Every number comes from the app (panel_state in crates/globe/src/panel.rs): the
// live feeds, the orbit data, the open city models and the camera list. The trend
// lines are counts this page saw, sampled over the browser session; nothing is
// drawn from made-up shapes, and a field the feeds don't give is left out.
// Colours come from --nl-* variables (with dark fallbacks) so a theme can restyle it.
// No HTML strings: every element is made with createElement and textContent.
import { panel_state } from "./pkg/globe.js";

const KEY = "globe.panel.v1";
const SPARK = "globe.panel.spark.v1";
const NS = "http://www.w3.org/2000/svg";
const SPARK_MAX = 120;
const SPARK_EVERY = 30_000;
const FEED_MAX = 40;

function load(store, k) {
  try { return JSON.parse(store.getItem(k)) || {}; } catch { return {}; }
}
function save(store, k, v) {
  try { store.setItem(k, JSON.stringify(v)); } catch { /* private mode */ }
}
function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null && text !== "") e.textContent = String(text);
  return e;
}
function svg(tag, attrs) {
  const e = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, String(v));
  return e;
}
function press(key) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
}

// Small line icons, drawn for this panel (24 x 24, stroke only).
const ICONS = {
  plane: "M2 13l8-2 4-8h2l-2 8 6 1 2-3h2l-1 5 1 5h-2l-2-3-6 1 2 8h-2l-4-8-8-2z",
  ship: "M3 15h18l-3 5H6zM6 15V9h12v6M9 9V5h6v4",
  sat: "M10 10l4 4M7 7l3 3-3 3-3-3zM17 17l-3-3 3-3 3 3zM14 6a4 4 0 014 4M14 2a8 8 0 018 8",
  cam: "M3 7h12v10H3zM15 10l6-3v10l-6-3",
  bell: "M6 16V11a6 6 0 0112 0v5l2 2H4zM10 20a2 2 0 004 0",
  wave: "M2 12c3-4 5-4 8 0s5 4 8 0 3-3 4-2M2 18c3-4 5-4 8 0s5 4 8 0",
  quake: "M2 12h4l2-6 3 12 3-9 2 3h6",
  bolt: "M13 2L5 14h6l-2 8 8-12h-6z",
  wind: "M3 9h12a3 3 0 10-3-3M3 15h16a3 3 0 11-3 3",
  storm: "M12 12m-3 0a3 3 0 106 0 3 3 0 10-6 0M12 3c-5 0-8 3-8 6M12 21c5 0 8-3 8-6",
  pin: "M12 21s-7-6-7-11a7 7 0 0114 0c0 5-7 11-7 11zM12 10m-2 0a2 2 0 104 0 2 2 0 10-4 0",
  train: "M6 4h12v11H6zM6 10h12M9 19l-2 2M15 19l2 2M9 15v1M15 15v1",
  aurora: "M3 18c2-8 5-12 9-12s7 4 9 12M7 18c1-5 3-8 5-8s4 3 5 8",
  grid: "M3 3h18v18H3zM3 9h18M3 15h18M9 3v18M15 3v18",
  tag: "M4 4h8l8 8-8 8-8-8zM8 8h.01",
  globe: "M12 3a9 9 0 100 18 9 9 0 100-18M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18",
  building: "M4 21V7l6-3v17M10 21V9h8v12M3 21h18M13 12h2M13 15h2M13 18h2",
};
const ICON_OF = {
  planes: "plane", squawk: "bell", ships: "ship", sats: "sat", cams: "cam", quake: "quake", wxalert: "bell", alert: "bell",
  tsunami: "wave", buoy: "wave", storm: "storm", cones: "storm", lightning: "bolt", wind: "wind", places: "pin",
  transit: "train", aurora: "aurora", clouds: "wind", labels: "tag", borders: "globe", grid: "grid", news: "tag",
  hazard: "bolt", volcano: "quake", river: "wave", flood: "wave", weather: "wind", air: "wind", radio: "tag", boxes: "grid",
  airspace: "grid", metar: "wind", avhaz: "bolt", launch: "sat", cables: "wave", datacenters: "building", dams: "wave",
  conflict: "bell", wrecks: "ship", outlook: "storm", usalerts: "bell", plates: "quake",
};
function icon(name) {
  const s = svg("svg", { viewBox: "0 0 24 24", width: 16, height: 16, fill: "none", stroke: "currentColor", "stroke-width": 1.6, "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" });
  s.append(svg("path", { d: ICONS[name] || ICONS.tag }));
  return s;
}

// The five modes. `layers`: the layers a mode turns on (the other picture layers go
// off; the map aids in BASE stay as they are). Atlas brings back your own mix.
// `stats`: the overview row. `grid`: the layer switches. `feed`: the event kinds it lists.
const BASE = ["boxes", "borders", "labels", "grid", "clouds"];
const MODES = {
  atlas: {
    name: "Atlas", title: "Overview", layers: null,
    stats: [["planes", "Airborne"], ["ships", "Maritime"], ["alerts", "Alerts", "alert"]],
    grid: ["planes", "ships", "sats", "cams", "quake", "wxalert"],
    feed: null, empty: "Pick a plane, ship, satellite or pin on the globe to see it here.",
    none: "No events in the feeds right now.",
  },
  air: {
    name: "Air", title: "Airspace overview", layers: ["planes", "squawk", "gnss", "lightning", "storm", "cones", "wind", "places", "airspace"],
    stats: [["planes", "Airborne"], ["squawk", "Emergency", "alert"], ["mil", "Military"]],
    grid: ["planes", "mil-only", "squawk", "gnss", "lightning", "storm", "wind", "places"],
    feed: ["squawk", "storm", "volcano"], empty: "Pick a plane on the globe, or press G to follow a random one.",
    none: "No emergency squawks, storms or volcano alerts in the feeds right now.",
  },
  orbit: {
    name: "Orbit", title: "Orbit overview", layers: ["sats", "aurora", "launch"],
    stats: [["sats", "Tracked"], ["passes", "Can see 24 h"], ["up", "Up now", "ok"]],
    grid: ["sats", "aurora", "clouds", "labels", "borders", "grid"],
    feed: ["aurora", "launch"], passes: true, empty: "Pick a satellite on the globe to see it here.",
    none: "No passes over home, launches or aurora alerts right now. Set a home spot to get passes.",
  },
  sea: {
    name: "Sea", title: "Maritime overview", layers: ["ships", "buoy", "tsunami", "storm", "cones", "wxalert"],
    stats: [["ships", "Ships"], ["buoys", "Buoys"], ["tsunami", "Tsunami", "alert"]],
    grid: ["ships", "buoy", "tsunami", "storm", "wxalert", "cones"],
    feed: ["tsunami", "buoy", "storm", "wxalert", "flood"], empty: "Pick a ship on the globe to see it here.",
    none: "No tsunami, buoy, storm, flood or weather warnings in the feeds right now.",
  },
  cities: {
    name: "Cities", title: "City overview", layers: ["cams", "transit", "bikes", "places", "alert", "wxalert"],
    stats: [["cams", "Cameras"], ["transit", "Transit"], ["buildings", "Model bldgs"]],
    grid: ["cams", "transit", "places", "alert", "labels", "borders"],
    feed: ["alert", "wxalert", "river", "flood", "hazard"], empty: "",
    none: "No alerts, warnings or floods in the feeds right now.",
  },
};
// Grid labels where the app's own layer name does not fit a two-column cell; the full
// name stays in the switch's tooltip and spoken label.
const SHORT = { wxalert: "Weather warnings", gnss: "GPS trouble (est.)", "mil-only": "Military only" };
const ORDER = ["atlas", "air", "orbit", "sea", "cities"];
const STAT_KEYS = [...new Set(ORDER.flatMap((m) => MODES[m].stats.map((s) => s[0])))];

const utc = (ms) => new Date(ms).toISOString().slice(11, 19);
const MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const dayOf = (ms) => { const d = new Date(ms); return `${d.getUTCDate()} ${MON[d.getUTCMonth()]}`; };
const isPhone = () => window.matchMedia("(max-width: 900px)").matches;
const isWide = () => window.matchMedia("(min-width: 1280px)").matches;

export function panel() {
  const root = document.querySelector(".hud-root.calm.mix");
  if (!root || document.querySelector(".nlpanel")) return;
  const head = root.querySelector(".mixhead");
  const brand = head?.querySelector(".mixbrand");
  const side = head?.querySelector(".mixside");
  if (!head || !brand || !side) return;

  const css = document.createElement("link");
  css.rel = "stylesheet";
  css.href = new URL("./panel.css", import.meta.url).href; // also inside the preview's build folder
  document.head.append(css);

  const st = load(localStorage, KEY);
  const params = new URLSearchParams(location.search);
  const asked = (params.get("mode") || "").toLowerCase();
  if (!MODES[st.mode]) st.mode = "atlas";
  const spark = load(sessionStorage, SPARK);
  spark.series = spark.series || {};

  // Clicks the app handles itself (pins, satellites, lock-on) go through a short-lived
  // button inside the app's own root, where its click handling listens.
  function appClick(attr, value) {
    const b = mk("button", "hidden");
    b.setAttribute(attr, value);
    root.append(b);
    b.click();
    b.remove();
  }

  // --- Mode tabs: in the top bar on wide screens, a row under it on smaller ones,
  // and inside the panel on a phone.
  const modeBtns = [];
  function modeTabs(cls) {
    const box = mk("div", cls);
    box.setAttribute("role", "tablist");
    box.setAttribute("aria-label", "What to watch");
    for (const m of ORDER) {
      const b = mk("button", "nlmode", MODES[m].name);
      b.setAttribute("role", "tab");
      b.setAttribute("data-nlmode", m);
      b.addEventListener("click", () => setMode(m));
      box.append(b);
      modeBtns.push(b);
    }
    return box;
  }
  const headModes = modeTabs("nlmodes");
  brand.after(headModes);

  // --- The panel and its button.
  const btn = mk("button", "nlpbtn");
  btn.title = "Side panel: overview, spotlight, layers and events (J)";
  btn.setAttribute("aria-label", "Side panel (J)");
  btn.setAttribute("aria-expanded", "false");
  const bicon = svg("svg", { width: 16, height: 16, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": 1.8, "aria-hidden": "true" });
  bicon.append(svg("rect", { x: 3, y: 4, width: 18, height: 16, rx: 1 }), svg("line", { x1: 15, y1: 4, x2: 15, y2: 20 }));
  btn.append(bicon);
  side.insertBefore(btn, side.querySelector(".menuwrap"));
  // On a phone the top bar has no room: the same switch sits in the zoom rail.
  const railBtn = btn.cloneNode(true);
  railBtn.classList.add("inrail", "rbtn");
  root.querySelector(".rail")?.append(railBtn);

  const box = mk("aside", "nlpanel");
  box.setAttribute("aria-label", "Side panel");
  const phoneModes = modeTabs("nlmodes nlp-phonemodes");
  const top = mk("div", "nlp-top");
  const kick = mk("div", "nlp-kick");
  const close = mk("button", "nlp-x", "✕");
  close.setAttribute("aria-label", "Close the side panel");
  close.addEventListener("click", () => setOpen(false));
  top.append(kick, close);

  const stats = mk("div", "nlp-stats");
  const spot = mk("section", "nlp-spot");
  spot.setAttribute("aria-label", "Spotlight");
  const layersHead = mk("div", "nlp-h", "Layers");
  const grid = mk("div", "nlp-grid");
  const more = mk("button", "nlp-more", "All layers");
  more.title = "The full layers list (L)";
  more.addEventListener("click", () => press("l"));
  const feedHead = mk("div", "nlp-h", "Event feed");
  const feedNote = mk("span", "nlp-hnote", "UTC");
  feedHead.append(feedNote);
  const feed = mk("ol", "nlp-feed");
  feed.setAttribute("aria-label", "Event feed, newest first");
  const body = mk("div", "nlp-body");
  body.append(stats, spot, layersHead, grid, more, feedHead, feed);
  box.append(phoneModes, top, body);
  root.append(box);
  root.classList.add("nlp");

  function setOpen(on, remember = true) {
    box.classList.toggle("open", on);
    root.classList.toggle("nlp-open", on);
    if (!on) root.classList.remove("nlp-spotcard");
    document.body.classList.toggle("nlp-open", on);
    for (const b of [btn, railBtn]) {
      b.classList.toggle("on", on);
      b.setAttribute("aria-expanded", String(on));
    }
    if (remember) { st.open = on; save(localStorage, KEY, st); }
    window.dispatchEvent(new Event("resize"));
    // A folded panel only keeps counts; opening it fetches the full state at once.
    if (on) tick(true);
  }
  for (const b of [btn, railBtn]) b.addEventListener("click", () => setOpen(!box.classList.contains("open")));
  window.addEventListener("keydown", (e) => {
    const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
    if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "j" || e.key === "J") setOpen(!box.classList.contains("open"));
  });

  // --- Layers: the app's own rows hold the state.
  const rowOf = (k) => root.querySelector(`.lrow[data-key="${k}"], .lfilter[data-key="${k}"]`);
  const isOn = (k) => !!rowOf(k)?.classList.contains("on");
  function setLayer(k, on) {
    const r = rowOf(k);
    if (r && r.classList.contains("on") !== on) r.click();
  }
  const allKeys = () => [...root.querySelectorAll(".lrow[data-key]")].map((r) => r.getAttribute("data-key"));
  const offList = () => allKeys().filter((k) => !isOn(k));

  function setMode(m, fromLink = false) {
    if (!MODES[m]) return;
    if (m !== st.mode || fromLink) {
      if (st.mode === "atlas" && m !== "atlas") st.atlasOff = offList();
      if (m === "atlas") {
        if (Array.isArray(st.atlasOff)) for (const k of allKeys()) setLayer(k, !st.atlasOff.includes(k));
      } else {
        const want = MODES[m].layers;
        for (const k of allKeys()) if (!BASE.includes(k)) setLayer(k, want.includes(k));
      }
      st.mode = m;
      save(localStorage, KEY, st);
    }
    for (const b of modeBtns) {
      const on = b.getAttribute("data-nlmode") === m;
      b.classList.toggle("on", on);
      b.setAttribute("aria-selected", String(on));
    }
    root.setAttribute("data-nlmode", m);
    tick(true);
  }

  // --- Trend lines: real counts this page saw, kept for the browser session.
  let lastGen = null;
  function sample(s) {
    const t = Number(s.now) || Date.now();
    const fresh = s.gen !== lastGen;
    lastGen = s.gen;
    let added = false;
    for (const k of STAT_KEYS) {
      const v = Number(s.counts?.[k]);
      // Buildings count only inside an open city model; elsewhere there is nothing to count.
      if (!Number.isFinite(v) || (k === "buildings" && !s.city_model)) continue;
      const list = (spark.series[k] = spark.series[k] || []);
      const last = list[list.length - 1];
      if (!last || (fresh && t - last[0] > 2000) || t - last[0] >= SPARK_EVERY) {
        list.push([Math.round(t), v]);
        if (list.length > SPARK_MAX) list.splice(0, list.length - SPARK_MAX);
        added = true;
      }
    }
    if (added) save(sessionStorage, SPARK, spark);
  }
  function sparkline(k, tone, missing) {
    const list = spark.series[k] || [];
    const s = svg("svg", { class: `nlp-spark ${tone || ""}`, viewBox: "0 0 80 24", preserveAspectRatio: "none", role: "img" });
    if (missing) {
      s.setAttribute("aria-label", "No count here, so no trend line");
      s.append(svg("line", { x1: 0, y1: 22, x2: 80, y2: 22, class: "nlp-sparkbase" }));
      return s;
    }
    if (list.length < 2) {
      s.setAttribute("aria-label", "Trend line starts after the next update");
      const t = svg("title");
      t.textContent = "The trend line starts after the next count";
      s.append(t, svg("line", { x1: 0, y1: 22, x2: 80, y2: 22, class: "nlp-sparkbase" }));
      return s;
    }
    const vs = list.map((p) => p[1]);
    const lo = Math.min(...vs);
    const hi = Math.max(...vs);
    const t0 = list[0][0];
    const span = Math.max(1, list[list.length - 1][0] - t0);
    const pts = list.map(([t, v]) => `${((80 * (t - t0)) / span).toFixed(1)},${(hi === lo ? 12 : 21 - (18 * (v - lo)) / (hi - lo)).toFixed(1)}`);
    const title = svg("title");
    title.textContent = `${list.length} counts since ${utc(t0)} UTC · low ${lo.toLocaleString()} · high ${hi.toLocaleString()}`;
    s.setAttribute("aria-label", title.textContent);
    s.append(title, svg("polyline", { points: pts.join(" "), class: "nlp-sparkline" }));
    return s;
  }

  // --- Drawing.
  let last = null;
  let sig = { stats: "", spot: "", grid: "", feed: "" };
  const locks = [];
  let lastLock = "";
  let imgAt = 0;

  function renderStats(s, force) {
    const m = MODES[st.mode];
    const key = JSON.stringify([s.city_model, isOn("mil-only"), m.stats.map(([k]) => [k, s.counts?.[k], (spark.series[k] || []).length])]);
    if (!force && key === sig.stats) return;
    sig.stats = key;
    stats.replaceChildren();
    for (const [k, label, tone] of m.stats) {
      // Buildings are counted only in an open city model; OSM map shapes have no count.
      const v = k === "buildings" && !s.city_model ? NaN : s.counts?.[k];
      const tile = mk("div", `nlp-stat ${tone || ""}`);
      tile.setAttribute("data-stat", k);
      // This counts every plane in the feed, also while the globe shows only military ones.
      tile.append(mk("span", "nlp-sk", k === "planes" && isOn("mil-only") ? "All airborne" : label));
      const row = mk("div", "nlp-srow");
      row.append(mk("span", "nlp-sv", Number.isFinite(v) ? v.toLocaleString() : "–"), sparkline(k, tone, !Number.isFinite(v)));
      tile.append(row);
      stats.append(tile);
    }
  }

  function renderSpot(s, force) {
    const p = s.spot;
    // A picked plane, ship or satellite is shown here instead of in the floating card,
    // so it is not on screen twice. The card stays in the page: its buttons do the work.
    const own = !!p && !p.default && (p.kind === "plane" || p.kind === "ship" || p.kind === "sat");
    const card = own ? root.querySelector(".card:not(.hidden)") : null;
    root.classList.toggle("nlp-spotcard", !!card && box.classList.contains("open"));
    const extra = card ? [...card.querySelectorAll(".cacts > *")].filter((e) => !e.hasAttribute("data-track")) : [];
    const key = JSON.stringify([st.mode, p, s.lock, extra.map((e) => e.textContent)]);
    if (!force && key === sig.spot) return;
    const sameImg = p && p.img && sig.spotImg === p.img;
    sig.spot = key;
    const keepImg = sameImg ? spot.querySelector("img.nlp-img") : null;
    spot.replaceChildren();
    spot.classList.toggle("alert", !!p?.alert);
    if (!p) {
      spot.classList.add("empty");
      spot.append(mk("div", "nlp-sptag", "Spotlight"), mk("p", "nlp-hint", MODES[st.mode].empty || "Nothing picked."));
      sig.spotImg = "";
      return;
    }
    spot.classList.remove("empty");
    const headRow = mk("div", "nlp-sphead");
    const tag = mk("span", "nlp-sptag", p.tag || "");
    headRow.append(icon(p.kind === "plane" ? "plane" : p.kind === "ship" ? "ship" : p.kind === "sat" ? "sat" : p.kind === "cam" ? "cam" : p.kind === "city" ? "building" : "bell"), tag);
    if (card) {
      const x = mk("button", "nlp-x nlp-spclose", "✕");
      x.setAttribute("aria-label", "Close");
      x.addEventListener("click", () => { root.querySelector('.card [data-act="close"]')?.click(); tick(true); });
      headRow.append(x);
    }
    spot.append(headRow, mk("div", "nlp-sptitle", p.title || ""));
    if (p.sub) spot.append(mk("div", "nlp-spsub", p.sub));
    if (p.img && s.recorded > 0) {
      // The server sends camera pictures only live, never from a recording.
      spot.append(mk("p", "nlp-imgnote", "Camera pictures come live only; this is a recording."));
    } else if (p.img) {
      const wrap = mk("figure", "nlp-imgwrap");
      let img = keepImg;
      if (!img) {
        img = document.createElement("img");
        img.className = "nlp-img";
        img.alt = `Latest picture from ${p.img_note || p.title || "a public camera"}`;
        img.decoding = "async";
        img.addEventListener("error", () => img.closest("figure")?.classList.add("noimg"));
        img.addEventListener("load", () => img.closest("figure")?.classList.remove("noimg"));
        img.src = p.img;
        imgAt = Date.now();
      } else if (keepImg.closest("figure")?.classList.contains("noimg")) {
        wrap.classList.add("noimg");
      }
      wrap.append(img, mk("figcaption", "", (p.img_note ? p.img_note + " · " : "") + "latest still"));
      spot.append(wrap);
    }
    sig.spotImg = p.img || "";
    if (Array.isArray(p.fields) && p.fields.length) {
      const f = mk("dl", "nlp-fields");
      for (const [k, v] of p.fields) {
        const c = mk("div", k === "USUAL ROUTE" ? "nlp-f wide" : "nlp-f");
        c.append(mk("dt", "", k), mk("dd", "", v));
        f.append(c);
      }
      spot.append(f);
    }
    if (p.credit) spot.append(mk("div", "nlp-credit", p.credit));
    const acts = mk("div", "nlp-acts");
    const track = p.kind === "plane" || p.kind === "ship" || p.kind === "sat" || p.kind === "event" ? p.key : "";
    if (p.default && p.kind === "sat" && p.sat) {
      const b = mk("button", "nlp-act", "Show on globe");
      b.addEventListener("click", () => appClick("data-sat", String(p.sat)));
      acts.append(b);
    } else if (track) {
      const locked = s.lock === track;
      const b = mk("button", `nlp-act${locked ? " on" : ""}`, locked ? "Locked ✓" : "Lock on · F");
      b.addEventListener("click", () => appClick("data-track", track));
      acts.append(b);
    }
    if (p.kind === "city" && !p.three_d) {
      const b = mk("button", "nlp-act", "Dive into 3D · D");
      b.addEventListener("click", () => press("d"));
      acts.append(b);
    }
    for (const e of extra) {
      if (e.tagName === "A") {
        const a = e.cloneNode(true);
        a.className = "nlp-act";
        acts.append(a);
      } else {
        const words = e.textContent;
        const b = mk("button", "nlp-act", words);
        // The card redraws itself, so the button to press is looked up at the time.
        b.addEventListener("click", () => [...root.querySelectorAll(".card .cacts > button")].find((c) => c.textContent === words)?.click());
        acts.append(b);
      }
    }
    if (acts.childElementCount) spot.append(acts);
  }

  function renderGrid(force) {
    const m = MODES[st.mode];
    const key = st.mode + ":" + m.grid.map((k) => (isOn(k) ? 1 : 0)).join("");
    if (!force && key === sig.grid) return;
    sig.grid = key;
    grid.replaceChildren();
    for (const k of m.grid) {
      const r = rowOf(k);
      if (!r) continue;
      const on = isOn(k);
      const full = r.querySelector(".lname")?.textContent || k;
      // The app's rows are in capitals; the grid uses sentence case.
      const name = SHORT[k] || full.charAt(0).toUpperCase() + full.slice(1).toLowerCase();
      const b = mk("button", `nlp-sw${on ? " on" : ""}`);
      b.setAttribute("role", "switch");
      b.setAttribute("aria-checked", String(on));
      b.setAttribute("data-layer", k);
      b.title = `${full}: ${on ? "on" : "off"}`;
      b.setAttribute("aria-label", full);
      const label = mk("span", "nlp-swname", name);
      const knob = mk("span", "nlp-knob");
      b.append(icon(ICON_OF[k] || "tag"), label, knob);
      b.addEventListener("click", () => { setLayer(k, !isOn(k)); renderGrid(true); });
      grid.append(b);
    }
  }

  function renderFeed(s, force) {
    const m = MODES[st.mode];
    const rows = [];
    // Cities: what happened near the view when there is any, else the whole world.
    const nearOnly = st.mode === "cities" && (s.near_events || []).some((e) => m.feed.includes(e.kind));
    feedNote.textContent = st.mode === "cities" ? (nearOnly ? `UTC · within ${s.near_km} km of the view` : "UTC · worldwide") : "UTC";
    for (const e of (nearOnly ? s.near_events : s.events) || []) {
      if (m.feed && !m.feed.includes(e.kind)) continue;
      // Leave the place off when the title already says it ("Northern lights: 11% chance · Northern lights").
      const place = e.place && !String(e.title || "").toLowerCase().includes(String(e.place).toLowerCase()) ? e.place : "";
      rows.push({ t: e.t, kind: e.kind, mood: e.mood, title: e.title, place, id: e.id, level: e.level, dayOnly: e.day_only });
    }
    if (m.passes) {
      for (const p of s.passes || []) {
        rows.push({ t: p.rise, kind: "pass", mood: "good", title: `${p.name} rises ${p.az}, ${p.max_el}° high over ${s.home || "home"}`, sat: p.sat, future: p.rise > s.now });
      }
    }
    for (const l of locks) if (st.mode === "atlas" || l.mode === st.mode || !l.mode) rows.push(l);
    // Some feeds give a start time ahead (a warning from tomorrow, a pass tonight): those
    // go under "Coming up", soonest first, so the latest list holds only what has happened.
    const soon = Number(s.now) + 60_000;
    const past = rows.filter((r) => !(r.t > soon)).sort((a, b) => b.t - a.t);
    const ahead = rows.filter((r) => r.t > soon).sort((a, b) => a.t - b.t);
    for (const r of ahead) r.ahead = true;
    const nAhead = Math.min(ahead.length, st.mode === "orbit" ? FEED_MAX : 12);
    const groups = [past.slice(0, FEED_MAX - nAhead), ahead.slice(0, nAhead)];
    if (st.mode === "orbit") groups.reverse();
    const list = groups.flat();
    const key = st.mode + ":" + feedNote.textContent + ":" + list.map((r) => `${r.kind}${r.id || r.sat || ""}${r.t}${r.ahead ? "+" : ""}`).join("|");
    if (!force && key === sig.feed) return;
    sig.feed = key;
    feed.replaceChildren();
    if (!list.length) {
      feed.append(mk("li", "nlp-none", m.none || "No events of this kind in the feeds right now."));
      return;
    }
    let sec = null;
    for (const r of list) {
      const now = r.ahead ? "ahead" : "past";
      if (now !== sec && (sec !== null || r.ahead || ahead.length)) {
        feed.append(mk("li", "nlp-sec", r.ahead ? "Coming up" : "Latest"));
      }
      sec = now;
      const li = mk("li", `nlp-ev ${r.mood || ""} k-${r.kind}${r.ahead ? " ahead" : ""}`);
      const b = mk("button", "nlp-evbtn");
      const when = mk("time", "nlp-evt", r.dayOnly ? dayOf(r.t) : utc(r.t));
      // Another day than today (UTC) gets its date too, so 20:00 yesterday does not read as tonight.
      if (!r.dayOnly && dayOf(r.t) !== dayOf(s.now)) when.append(mk("small", "nlp-evday", dayOf(r.t)));
      b.append(when, mk("i", "nlp-evdot"));
      const txt = mk("span", "nlp-evtext");
      txt.append(mk("b", "", r.kind === "pass" ? (r.future ? "Pass" : "Pass now") : r.kind === "lock" ? "Lock on" : r.kind), document.createTextNode(" " + r.title + (r.place ? " · " + r.place : "")));
      b.append(txt);
      b.title = r.dayOnly ? `${dayOf(r.t)}, time not set · ${r.title}` : `${utc(r.t)} UTC · ${r.title}`;
      if (r.id) b.addEventListener("click", () => appClick("data-id", r.id));
      else if (r.sat) b.addEventListener("click", () => appClick("data-sat", String(r.sat)));
      else b.disabled = true;
      li.append(b);
      feed.append(li);
    }
  }

  function render(force = false) {
    if (!last) return;
    const m = MODES[st.mode];
    kick.textContent = `${m.name} · ${m.title}`;
    if (box.classList.contains("open")) {
      renderStats(last, force);
      renderSpot(last, force);
      renderGrid(force);
      renderFeed(last, force);
    }
  }

  function tick(force = false) {
    let s;
    try { s = JSON.parse(panel_state(st.mode, box.classList.contains("open"))); } catch (e) { console.warn("panel state:", e); return; }
    if (!s || !s.counts) return;
    last = s;
    sample(s);
    // New lock-ons go in the feed with the time they happened.
    if (s.lock && s.lock !== lastLock && s.lock_name) {
      locks.unshift({ t: s.now, kind: "lock", mood: "good", title: s.lock_name, mode: s.lock.startsWith("sat:") ? "orbit" : s.lock.startsWith("ship:") ? "sea" : s.lock.startsWith("plane:") ? "air" : "" });
      locks.length = Math.min(locks.length, 10);
    }
    lastLock = s.lock || "";
    // A camera still in the spotlight gets a new picture each minute.
    const img = spot.querySelector("img.nlp-img");
    if (img && Date.now() - imgAt > 60_000) {
      imgAt = Date.now();
      img.src = (img.src.split("?")[0]) + "?t=" + Date.now();
    }
    render(force);
  }

  setMode(MODES[asked] ? asked : st.mode, !!MODES[asked]);
  const startOpen = params.get("panel") === "1" || (params.get("panel") !== "0" && (typeof st.open === "boolean" ? st.open : isWide()) && !isPhone());
  setOpen(startOpen, params.get("panel") == null && typeof st.open === "boolean");
  setInterval(() => tick(false), 1000);
  // Catch up as soon as the card changes, so picking something else is never a second late.
  const cardEl = root.querySelector(".card");
  if (cardEl) new MutationObserver(() => tick(false)).observe(cardEl, { childList: true, attributes: true, attributeFilter: ["class"] });
  window.__nlpanel = { setMode, setOpen, get mode() { return st.mode; } };
}
