// The mixed look (Dec 16): neutral glass, a top bar with mode tabs, one big
// number, a short layers list, the detail card on the right, and the search
// dock with the timeline at the bottom. The app draws its own compass ring
// round the globe. It runs after calm.js and only moves and restyles what the Rust app
// built, so every button keeps its data-key and the app's own click handling.
// No HTML strings: every element is made with createElement and textContent.

import { wordmark } from "./brand.js";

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
  const state = load();
  // A way back: ?look=classic, or the "Classic look" switch in the menu,
  // keeps the earlier look. The menu then offers the new look again.
  const lookAsked = new URLSearchParams(location.search).get("look");
  const wantClassic = lookAsked === "classic" || (lookAsked !== "atlas" && state.classic);
  if (wantClassic) {
    const menuEl = root.querySelector(".menu");
    if (menuEl) {
      const back = mk("button", "btn", "NEW LOOK");
      back.title = "Switch to the mixed glass look";
      back.addEventListener("click", () => {
        state.classic = false;
        save(state);
        // Drop ?look=classic from the address, then load the page again.
        // (Changing only the address would not reload when it has a #view.)
        const u = new URL(location.href);
        u.searchParams.delete("look");
        history.replaceState(null, "", u.toString());
        location.reload();
      });
      menuEl.append(mk("div", "ptitle", "LOOK"), back);
    }
    return;
  }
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
  // A soft shade behind the top bar and the big number, so map labels
  // drawn under them don't fight the text.
  root.prepend(mk("div", "mixscrim"));

  // The command-center dressing goes; the soft vignette stays.
  document.querySelectorAll(".ccframe, .ccreticle, .cmdhint").forEach((e) => e.remove());

  // Top bar: name and clock on the left, mode tabs in the middle,
  // coordinates and the menu on the right.
  const head = mk("header", "mixhead");
  const brand = mk("div", "mixbrand");
  brand.append(wordmark("mixname", false));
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
  // The big number counts up to its new value instead of jumping.
  const calmMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let shownTotal = null;
  let countAnim = 0;
  function countTo(target) {
    if (shownTotal === target) return;
    const from = shownTotal ?? 0;
    shownTotal = target;
    cancelAnimationFrame(countAnim);
    if (calmMotion) { heroNum.textContent = target.toLocaleString(); return; }
    const t0 = performance.now();
    const ms = from === 0 ? 900 : 400;
    const step = (t) => {
      const k = Math.min(1, (t - t0) / ms);
      const e = 1 - Math.pow(1 - k, 3);
      heroNum.textContent = Math.round(from + (target - from) * e).toLocaleString();
      if (k < 1) countAnim = requestAnimationFrame(step);
    };
    countAnim = requestAnimationFrame(step);
  }
  const NAMES = { planes: ["plane", "planes"], ships: ["ship", "ships"], sats: ["satellite", "satellites"] };
  function countHero() {
    let total = 0;
    const parts = [];
    for (const k of COUNTED) {
      const r = rowOf(k);
      if (!r || !r.classList.contains("on")) continue;
      const n = parseInt((r.querySelector(".lcount")?.textContent || "").replace(/[^\d]/g, ""), 10);
      if (!Number.isFinite(n)) continue;
      total += n;
      parts.push(`${n.toLocaleString()} ${NAMES[k][n === 1 ? 0 : 1]}`);
    }
    if (!parts.length) { shownTotal = null; heroNum.textContent = "–"; }
    else countTo(total);
    heroSub.textContent = parts.length ? parts.join(" · ") : "Turn on planes, ships or satellites to count them";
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
  const plainHint = window.matchMedia("(max-width: 600px)").matches ? "Search or ask" : "Fly to a place, find a flight, or ask a question";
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
  north.addEventListener("click", () => press("n"));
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

  const tele = (k) => [...right.querySelectorAll(".tcell")].find((c) => c.querySelector(".tk")?.textContent === k)?.querySelector(".tv")?.textContent || "";
  // A small note under the top bar for tips and problems. It never takes clicks.
  const note = mk("div", "mixnote off");
  note.setAttribute("role", "status");
  root.append(note);
  let noteTimer = 0;
  function say(text, ms = 5000) {
    note.textContent = text;
    note.classList.remove("off");
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => note.classList.add("off"), ms);
  }

  // Feed health at a glance: a dot by the clock, green when every feed is
  // fine, amber when some are late or down. A click opens the full list.
  const feeds = mk("button", "mixfeeds");
  const feedsDot = mk("i");
  const feedsText = mk("span", "", "");
  feeds.append(feedsDot, feedsText);
  feeds.addEventListener("click", () => menu.querySelector('[data-key="health"]')?.click());
  brand.append(feeds);
  const status = root.querySelector(".status");
  function feedDot() {
    // Count from the feed list (ok, stale, down; switched-off feeds don't count),
    // or from the status line when the list is empty.
    const dots = [...root.querySelectorAll(".sources .sdot")].filter((d) => ["ok", "stale", "error"].some((c) => d.classList.contains(c)));
    let ok, all;
    if (dots.length) {
      all = dots.length;
      ok = dots.filter((d) => d.classList.contains("ok")).length;
    } else {
      const m = /SOURCES (\d+)\/(\d+)/.exec(status?.textContent || "");
      if (!m) { feeds.classList.add("hidden"); return; }
      [ok, all] = [+m[1], +m[2]];
    }
    feeds.classList.remove("hidden");
    feeds.classList.toggle("warn", ok < all);
    feeds.classList.toggle("bad", all > 0 && ok * 2 < all);
    feedsText.textContent = `${ok}/${all} feeds`;
    feeds.title = ok < all ? `${all - ok} feed${all - ok === 1 ? " is" : "s are"} late or down. Click for details.` : "Every feed is working. Click for details.";
  }

  // Recent searches, shown when the empty search box gets focus.
  const recent = mk("div", "mixrecent hidden");
  recent.setAttribute("aria-label", "Recent searches");
  tc.append(recent);
  const past = () => (Array.isArray(state.recent) ? state.recent : []);
  function runSearch(text) {
    search.value = text;
    search.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  }
  function showRecent() {
    recent.replaceChildren();
    const list = past();
    if (!list.length || search.value) { recent.classList.add("hidden"); return; }
    recent.append(mk("span", "mixrk", "Recent"));
    for (const q of list) {
      const b = mk("button", "mixrq", q);
      b.addEventListener("mousedown", (e) => e.preventDefault());
      b.addEventListener("click", () => { recent.classList.add("hidden"); runSearch(q); });
      recent.append(b);
    }
    const clear = mk("button", "mixrclear", "Clear");
    clear.addEventListener("mousedown", (e) => e.preventDefault());
    clear.addEventListener("click", () => { state.recent = []; save(state); recent.classList.add("hidden"); });
    recent.append(clear);
    recent.classList.remove("hidden");
  }
  search.addEventListener("focus", showRecent);
  search.addEventListener("input", () => recent.classList.add("hidden"));
  search.addEventListener("blur", () => setTimeout(() => recent.classList.add("hidden"), 120));
  search.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    const q = search.value.trim();
    if (!q || q.length > 80) return;
    state.recent = [q, ...past().filter((x) => x.toLowerCase() !== q.toLowerCase())].slice(0, 6);
    save(state);
    recent.classList.add("hidden");
  }, true);

  // Keyboard shortcuts sheet (?).
  const KEYS = [
    ["/", "Search or ask"], ["?", "This list"], ["M", "Menu"], ["L", "Layers list"], ["I", "Info panel"],
    ["H", "Hide or show the controls"], ["D", "3D city view here"], ["C", "Ride along with a picked plane"],
    ["F", "Lock on: the camera follows what you picked (F again lets go)"], ["B", "What's nearby"], ["N", "Point north"], ["T", "Tilt"],
    ["R", "Reset the view"], ["G", "Follow a random plane"], ["X", "Measure distance (click two places)"], ["K", "Draw lines, areas and pins"], ["Y", "Directions (when switched on)"],
    ["W", "Wall mode: full screen tour"], ["Q", "Quiet alerts"], ["1 to 7", "Sensor looks"], ["O", "Orbit the view slowly"], ["Shift+N", "North lock"], ["P", "Copy the point under the pointer"], ["`", "Frame rate"], ["Arrows", "Move"],
    [", and .", "Turn"], ["Page Up / Down", "Tilt more or less"], ["+ and −", "Zoom"], ["Esc", "Close or stop"],
  ];
  const sheet = mk("div", "modal hidden mixkeys");
  const box = mk("div", "mbox");
  box.setAttribute("role", "dialog");
  box.setAttribute("aria-label", "Keyboard shortcuts");
  const kx = mk("button", "x", "✕");
  kx.setAttribute("aria-label", "Close");
  const khead = mk("div", "chead");
  khead.append(mk("span", "ckind", "KEYBOARD SHORTCUTS"), kx);
  box.append(khead);
  const grid = mk("div", "mixkgrid");
  for (const [k, what] of KEYS) grid.append(mk("kbd", "", k), mk("span", "", what));
  box.append(grid);
  sheet.append(box);
  root.append(sheet);
  const setKeys = (open) => sheet.classList.toggle("hidden", !open);
  kx.addEventListener("click", () => setKeys(false));
  sheet.addEventListener("click", (e) => { if (e.target === sheet) setKeys(false); });

  // Clean view (H): only the globe, for watching or a screenshot.
  function setClean(on) {
    root.classList.toggle("clean", on);
    if (on) say("Controls hidden. Press H to bring them back.", 3500);
  }

  // Wall mode (W): full screen, controls hidden, the globe turning, and every
  // 45 seconds the camera picks up another random plane. For a spare screen.
  let wall = null;
  function spinBtn() { return menu.querySelector('[data-key="spin"]'); }
  function setWall(on) {
    if (on === !!wall) return;
    if (on) {
      const b = spinBtn();
      wall = { spun: !!(b && !b.classList.contains("on")), timer: setInterval(() => press("g"), 45000) };
      if (wall.spun) b.click();
      root.classList.add("wall");
      setClean(true);
      const d = document.documentElement;
      if (d.requestFullscreen && !document.fullscreenElement) d.requestFullscreen().catch(() => {});
      say("Wall mode. A new plane every 45 seconds. Press W or Esc to stop.", 4000);
    } else {
      clearInterval(wall.timer);
      const b = spinBtn();
      if (wall.spun && b && b.classList.contains("on")) b.click();
      wall = null;
      root.classList.remove("wall");
      setClean(false);
      if (document.fullscreenElement && document.exitFullscreen) document.exitFullscreen().catch(() => {});
    }
  }

  // Bigger text, kept between visits.
  function setBig(on) {
    root.classList.toggle("big", on);
    state.big = on;
    save(state);
    bigBtn.classList.toggle("on", on);
  }

  // The look section of the menu.
  const lookRow = mk("div", "mixpanels");
  const keysBtn = mk("button", "btn", "Shortcuts");
  keysBtn.title = "Keyboard shortcuts (?)";
  keysBtn.addEventListener("click", () => setKeys(true));
  const cleanBtn = mk("button", "btn", "Hide controls");
  cleanBtn.title = "Show only the globe (H)";
  cleanBtn.addEventListener("click", () => setClean(true));
  const wallBtn = mk("button", "btn", "Wall mode");
  wallBtn.title = "Full screen tour of the globe (W)";
  wallBtn.addEventListener("click", () => setWall(true));
  const bigBtn = mk("button", "btn", "Bigger text");
  bigBtn.addEventListener("click", () => setBig(!root.classList.contains("big")));
  const classicBtn = mk("button", "btn", "Classic look");
  classicBtn.title = "Go back to the earlier look. The menu there switches back.";
  classicBtn.addEventListener("click", () => { state.classic = true; save(state); location.reload(); });
  lookRow.append(keysBtn, cleanBtn, wallBtn, bigBtn, classicBtn);
  const creditEl = menu.querySelector(".inspired");
  menu.insertBefore(mk("div", "ptitle", "LOOK"), creditEl || null);
  menu.insertBefore(lookRow, creditEl || null);
  if (state.big) setBig(true);

  window.addEventListener("keydown", (e) => {
    const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
    if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "?") { setKeys(sheet.classList.contains("hidden")); e.preventDefault(); }
    else if (e.key === "h" || e.key === "H") { if (wall) setWall(false); else setClean(!root.classList.contains("clean")); }
    else if (e.key === "w" || e.key === "W") setWall(!wall);
    else if (e.key === "Escape") { setKeys(false); if (wall) setWall(false); else if (root.classList.contains("clean")) setClean(false); }
  });

  // A safety net: if something on the page fails, say so once a minute,
  // quietly, and keep going. Details stay in the browser console.
  let lastErr = 0;
  function oops() {
    if (Date.now() - lastErr < 60000) return;
    lastErr = Date.now();
    say("Part of the page hit a problem. Everything else still works. Reload if something looks stuck.", 7000);
  }
  window.addEventListener("error", oops);
  window.addEventListener("unhandledrejection", oops);

  // One tip the first time.
  if (!state.tipped) {
    state.tipped = true;
    save(state);
    setTimeout(() => say("Tip: press ? for keyboard shortcuts, or H to hide the controls.", 6000), 1500);
  }

  function tick() {
    countHero();
    feedDot();
  }
  tick();
  setInterval(tick, 400);
}
