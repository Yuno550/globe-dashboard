// The mixed look (Dec 16): neutral glass, a top bar with mode tabs, one big
// number, a short layers list, the detail card on the right, and the search
// dock with the timeline at the bottom. A faint compass ring sits round the
// globe. It runs after calm.js and only moves and restyles what the Rust app
// built, so every button keeps its data-key and the app's own click handling.
// No HTML strings: every element is made with createElement and textContent.

const KEY = "globe.mix.v1";
const NS = "http://www.w3.org/2000/svg";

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
function svg(tag, attrs) {
  const e = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, String(v));
  return e;
}
function press(key) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
}

// The layers shown in the short list. The rest open with "All layers".
const PINNED = ["planes", "sats", "ships", "quake", "news"];
// The moving things the big number counts.
const COUNTED = ["planes", "sats", "ships"];

export function mix() {
  const root = document.querySelector(".hud-root.calm");
  if (!root || root.classList.contains("mix")) return;
  const tl = root.querySelector(".hud.tl");
  const tc = root.querySelector(".hud.tc");
  const tr = root.querySelector(".hud.tr");
  const left = root.querySelector(".panel.left");
  const right = root.querySelector(".panel.right");
  const menuWrap = root.querySelector(".menuwrap");
  const menu = menuWrap?.querySelector(".menu");
  const menuBtn = menuWrap?.querySelector(".menubtn");
  const rail = root.querySelector(".rail");
  const bar = root.querySelector(".bar");
  const search = root.querySelector("input.search");
  if (!tl || !tc || !tr || !left || !right || !menuWrap || !menu || !menuBtn || !rail || !bar || !search) return;
  root.classList.add("mix");
  document.body.classList.add("mixed");
  const state = load();

  // The command-center dressing goes; the soft vignette stays.
  document.querySelectorAll(".ccframe, .ccreticle, .cmdhint").forEach((e) => e.remove());

  // Top bar: name and clock on the left, mode tabs in the middle,
  // coordinates and the menu on the right.
  const head = mk("header", "mixhead");
  const brand = mk("div", "mixbrand");
  brand.append(mk("span", "mixname", "Globe"));
  const clock = tr.querySelector(".clock");
  if (clock) brand.append(clock);
  const tabs = mk("div", "mixtabs");
  tabs.setAttribute("role", "tablist");
  tabs.setAttribute("aria-label", "Mode");
  const side = mk("div", "mixside");
  const coords = tr.querySelector(".coords");
  if (coords) side.append(coords);
  menuBtn.textContent = "";
  menuBtn.classList.add("mixmenu");
  menuBtn.setAttribute("aria-label", "Menu: view, tools, panels and credits (M)");
  const burger = svg("svg", { width: 16, height: 16, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": 1.8, "aria-hidden": "true" });
  for (const y of [7, 12, 17]) burger.append(svg("line", { x1: 4, y1: y, x2: 20, y2: y }));
  menuBtn.append(burger);
  side.append(menuWrap);
  head.append(brand, tabs, side);
  root.append(head);

  // The two panel toggles from the calm dock move into the menu.
  const dock = tr.querySelector(".dock");
  const [layersBtn, infoBtn] = dock ? [...dock.querySelectorAll(":scope > .btn")] : [];
  if (layersBtn && infoBtn) {
    layersBtn.textContent = "Layers panel";
    infoBtn.textContent = "Info panel";
    const row = mk("div", "mixpanels");
    row.append(layersBtn, infoBtn);
    const credit = menu.querySelector(".inspired");
    menu.insertBefore(mk("div", "ptitle", "PANELS"), credit || null);
    menu.insertBefore(row, credit || null);
  }
  dock?.remove();
  tr.classList.add("hidden");

  // One big number: planes, ships and satellites on the globe right now.
  const hero = mk("div", "mixhero");
  hero.append(mk("div", "mixkick", "Tracking now"));
  const heroNum = mk("div", "mixnum", "–");
  const heroSub = mk("div", "mixsub", "planes, ships and satellites");
  hero.append(heroNum, heroSub);
  const chips = tl.querySelector(".chips");
  if (chips) hero.append(chips);
  root.append(hero);
  // The credit line sits small in the bottom left corner.
  const credit = menu.querySelector(".inspired");
  const foot = mk("button", "mixcredit", "Inspired by God's Eye View · credits");
  foot.addEventListener("click", () => credit?.click());
  root.append(foot);
  tl.classList.add("hidden");

  const rowOf = (key) => left.querySelector(`.lrow[data-key="${key}"]`);
  function countHero() {
    let total = 0;
    let any = false;
    for (const k of COUNTED) {
      const r = rowOf(k);
      if (!r || !r.classList.contains("on")) continue;
      const n = parseInt((r.querySelector(".lcount")?.textContent || "").replace(/[^\d]/g, ""), 10);
      if (Number.isFinite(n)) { total += n; any = true; }
    }
    heroNum.textContent = any ? total.toLocaleString() : "–";
  }

  // The layers list: a short list first, everything one tap away.
  const allRows = [...left.querySelectorAll(".lrow")];
  for (const r of allRows) if (PINNED.includes(r.getAttribute("data-key"))) r.classList.add("pin");
  const more = mk("button", "mixmore", `All ${allRows.length} layers`);
  more.setAttribute("aria-expanded", "false");
  function setFew(few) {
    left.classList.toggle("few", few);
    more.textContent = few ? `All ${allRows.length} layers` : "Fewer layers";
    more.setAttribute("aria-expanded", String(!few));
  }
  more.addEventListener("click", () => setFew(!left.classList.contains("few")));
  left.append(more);
  setFew(true);
  // The first time the mixed look runs on a wide screen, the layers list starts open.
  const wide = () => window.matchMedia("(min-width: 1101px)").matches;
  if (!state.seen) {
    state.seen = true;
    save(state);
    if (wide() && left.classList.contains("shut") && layersBtn) layersBtn.click();
  }

  // Mode tabs. Live goes back to now, Replay plays the last day's events,
  // City 3D drops into the buildings, Ask opens the search box for questions.
  const replayGo = mk("button", "hidden", "");
  replayGo.setAttribute("data-key", "replay");
  const replayStop = mk("button", "hidden", "");
  replayStop.setAttribute("data-key", "replay-stop");
  root.append(replayGo, replayStop);
  const replayChip = root.querySelector(".chip.replay");
  const tabBtns = {};
  function tab(id, text, onClick) {
    const b = mk("button", "mixtab", text);
    b.setAttribute("role", "tab");
    b.setAttribute("aria-selected", "false");
    b.addEventListener("click", onClick);
    tabs.append(b);
    tabBtns[id] = b;
  }
  function select(id) {
    for (const [k, b] of Object.entries(tabBtns)) {
      b.classList.toggle("on", k === id);
      b.setAttribute("aria-selected", String(k === id));
    }
  }
  const askHint = "Ask a question, like how many people live in Japan";
  const plainHint = "Fly to a place, find a flight, or ask a question";
  search.placeholder = plainHint;
  tab("live", "Live", () => {
    if (replayChip && !replayChip.classList.contains("hidden")) replayStop.click();
    search.placeholder = plainHint;
    select("live");
  });
  tab("replay", "Replay", () => {
    replayGo.click();
    // The app says "nothing to replay yet" itself when the day was quiet.
    select(replayChip && !replayChip.classList.contains("hidden") ? "replay" : "live");
  });
  tab("city", "City 3D", () => press("d"));
  tab("ask", "Ask", () => {
    select("ask");
    search.placeholder = askHint;
    search.focus();
  });
  select("live");
  // When the replay ends by itself, Live lights up again.
  if (replayChip) {
    new MutationObserver(() => {
      if (replayChip.classList.contains("hidden") && tabBtns.replay.classList.contains("on")) select("live");
    }).observe(replayChip, { attributes: true, attributeFilter: ["class"] });
  }
  search.addEventListener("blur", () => {
    if (tabBtns.ask.classList.contains("on") && !search.value) {
      search.placeholder = plainHint;
      select("live");
    }
  });

  // The view toolbar: zoom, point north, ride-along camera. The 3D button
  // moves next to the search box.
  const rbtns = [...rail.querySelectorAll(".rbtn")];
  const dive = rbtns.find((b) => b.textContent === "3D");
  const north = mk("button", "rbtn", "N");
  north.title = "Point north";
  north.setAttribute("aria-label", "Point north");
  north.addEventListener("click", () => menu.querySelector('[data-key="north"]')?.click());
  const sep = rail.querySelector(".rsep");
  rail.insertBefore(north, sep || null);
  sep?.remove();

  // Bottom dock: answers and results on top, then the timeline, then the
  // search box with the 3D and talk buttons.
  const bottom = mk("div", "mixdock");
  const timebar = root.querySelector(".timebar");
  if (timebar) tc.append(timebar);
  if (replayChip) tc.append(replayChip);
  if (dive) {
    dive.classList.remove("rbtn");
    dive.classList.add("mix3d");
    bar.insertBefore(dive, bar.querySelector(".mic"));
  }
  bottom.append(tc);
  root.append(bottom);

  // A faint compass ring round the globe. North stays on the marker as you turn.
  const ring = svg("svg", { class: "mixring", viewBox: "0 0 720 720", "aria-hidden": "true" });
  const turn = svg("g");
  turn.append(svg("circle", { cx: 360, cy: 360, r: 330, fill: "none", stroke: "currentColor", "stroke-opacity": 0.1 }));
  for (let i = 0; i < 72; i++) {
    const a = (i * 5 * Math.PI) / 180;
    const long = i % 6 === 0;
    const r2 = long ? 312 : 322;
    turn.append(svg("line", {
      x1: 360 + 330 * Math.sin(a), y1: 360 - 330 * Math.cos(a),
      x2: 360 + r2 * Math.sin(a), y2: 360 - r2 * Math.cos(a),
      stroke: "currentColor", "stroke-opacity": long ? 0.35 : 0.14,
    }));
  }
  turn.append(svg("path", { d: "M360 30 L354 18 L366 18 Z", class: "mixnorth" }));
  ring.append(turn);
  document.body.insertBefore(ring, root);
  const canvas = document.querySelector("canvas.overlay");
  if (canvas) {
    canvas.addEventListener("pointerdown", () => ring.classList.add("dragging"));
    window.addEventListener("pointerup", () => ring.classList.remove("dragging"));
  }
  const tele = (k) => [...right.querySelectorAll(".tcell")].find((c) => c.querySelector(".tk")?.textContent === k)?.querySelector(".tv")?.textContent || "";
  let lastHdg = NaN;
  function tick() {
    const hdg = parseFloat(tele("HDG"));
    if (Number.isFinite(hdg) && hdg !== lastHdg) {
      turn.setAttribute("transform", `rotate(${-hdg} 360 360)`);
      lastHdg = hdg;
    }
    // Close to the ground the ring is in the way, so it fades out.
    const zoom = parseFloat(tele("ZOOM"));
    ring.classList.toggle("away", Number.isFinite(zoom) && zoom > 2.5);
    countHero();
  }
  tick();
  setInterval(tick, 400);
}
