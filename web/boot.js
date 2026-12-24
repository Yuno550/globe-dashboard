// The whole app is Rust compiled to WebAssembly. This only loads it, and on
// the first visit of a browser session plays a short start-up: each live feed
// the server watches is listed with its real state, then the Earth turns in.
import init, { start, intro, set_effects } from "./pkg/globe.js";
import { calm } from "./calm.js";
import { mix } from "./mix.js";
import { ops, opsWanted, effectsLow } from "./ops.js";
import { update } from "./update.js";
import { places } from "./places.js";
import { setup } from "./setup.js";
import { wordmark, brandClassic } from "./brand.js";
import { atlasEarly } from "./atlas.js";

// The optional light Atlas look is set before anything draws (atlas.js).
const atlasOn = atlasEarly();

const boot = document.getElementById("boot");
// How long each start-up step took (ms from this file's start), for the CI feature test.
const bootT = (window.__bootT = { t0: performance.now() });
const mark = (k) => { bootT[k] = Math.round(performance.now() - bootT.t0); };
const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
let seenBoot = false;
try { seenBoot = sessionStorage.getItem("globe.booted") === "1"; } catch { /* private mode */ }
// The start-up runs once per browser session, in the command-center look,
// and never when the computer asks for less motion or effects are reduced.
const sequence = !!boot && !seenBoot && !reduced && opsWanted() && !effectsLow() && !atlasOn;

function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// Words for each state the server reports for a feed.
const STATE = {
  ok: ["ONLINE", "ok"],
  stale: ["DELAYED", "warn"],
  error: ["NO SIGNAL", "bad"],
  off: ["STANDBY", "off"],
  loading: ["CONNECTING", "warn"],
};

let seq = null;
if (sequence) {
  try { sessionStorage.setItem("globe.booted", "1"); } catch { /* private mode */ }
  boot.classList.add("seq");
  boot.replaceChildren();
  const box = mk("div", "bseq");
  const head = mk("div", "bhead");
  head.append(wordmark("btitle", true), mk("span", "bclock", new Date().toISOString().slice(11, 19) + " UTC"));
  const list = mk("div", "blist");
  const bar = mk("div", "bbar");
  bar.append(mk("i"));
  const foot = mk("div", "bfoot", "LINKING SENSORS");
  const skip = mk("div", "bskip", "ANY KEY TO SKIP");
  box.append(head, list, bar, foot, skip);
  boot.append(box);
  seq = { list, foot, bar, skipped: false, stop: false, t0: performance.now() };
  const skipNow = () => { if (seq) seq.skipped = true; };
  window.addEventListener("keydown", skipNow, { once: true });
  window.addEventListener("pointerdown", skipNow, { once: true });
}

// Lists the feeds coming online, in under two seconds in all.
async function playFeeds(feeds) {
  if (!seq) return;
  const shown = feeds
    .slice()
    .sort((a, b) => (a.status === "off") - (b.status === "off") || String(a.label).localeCompare(String(b.label)));
  const step = Math.max(18, Math.min(70, 1500 / Math.max(1, shown.length)));
  let ok = 0;
  for (let i = 0; i < shown.length && !seq.skipped && !seq.stop; i++) {
    const f = shown[i];
    const [word, cls] = STATE[f.status] || ["UNKNOWN", "off"];
    if (f.status === "ok") ok++;
    const row = mk("div", "brow " + cls);
    row.append(mk("span", "bname", String(f.label || f.id || "").toUpperCase().slice(0, 44)), mk("span", "bdots"), mk("span", "bstate", word));
    seq.list.append(row);
    // Keep the last dozen lines in view.
    while (seq.list.children.length > 12) seq.list.firstChild.remove();
    seq.bar.firstChild.style.width = `${Math.round(((i + 1) / shown.length) * 100)}%`;
    await wait(step);
  }
  const live = shown.filter((f) => f.status !== "off").length;
  seq.foot.textContent = shown.length ? `${ok}/${live} LIVE FEEDS ONLINE` : "NO FEED STATUS YET";
}

// While the program plays a recording of the live feeds (PLAY_FROM), the page's
// clock starts at the moment it was recorded, so ages and moving planes read as
// they did then. The page says "Recorded <time>" the whole time.
let feeds = [];
try {
  const h = await fetch("/api/health", { cache: "no-store" });
  const j = h.ok ? await h.json() : {};
  const rec = Number(j.recorded_at) || 0;
  feeds = Array.isArray(j.feeds) ? j.feeds : [];
  // The static preview has no feed list of its own; its recorded globe data has one.
  if (!feeds.length && j.preview && seq) {
    const g = await fetch("/api/globe").then((r) => (r.ok ? r.json() : {})).catch(() => ({}));
    feeds = Object.entries(g.sources || {}).map(([id, v]) => ({ id, label: v.label, status: v.status }));
  }
  if (rec > 0) {
    const realNow = Date.now.bind(Date);
    const t0 = realNow();
    Date.now = () => rec + (realNow() - t0);
  }
} catch (e) {
  console.warn("clock check skipped:", e);
}
mark("health");
const listing = playFeeds(feeds);
try {
  await init();
  mark("wasm");
  start();
  mark("start");
  // The canvas reads the body class too, in every look (the classic look has no ops menu).
  if (effectsLow()) document.body.classList.add("fxlow");
  try { set_effects(effectsLow(), reduced); } catch (e) { console.warn("effects switch skipped:", e); }
  // The calm layout is extra: if it fails, the app still runs as built.
  try { brandClassic(); } catch (e) { console.warn("mark skipped:", e); }
  try { calm(); } catch (e) { console.warn("calm layout off:", e); }
  mark("calm");
  // The mixed glass look sits on top of the calm layout.
  try {
    mix();
  } catch (e) {
    // If the new look breaks, open the page once more in the classic look
    // so the globe still works. The menu there can switch back later.
    console.warn("mixed look off:", e);
    if (!sessionStorage.getItem("globe.mixfail")) {
      sessionStorage.setItem("globe.mixfail", "1");
      const u = new URL(location.href);
      u.searchParams.set("look", "classic");
      location.replace(u.toString());
    }
  }
  // The command-center look sits on top of the mixed look.
  try { ops(); } catch (e) { console.warn("command look off:", e); }
  mark("ops");
  // The mode tabs and side panel (panel.js, round 7); its own file, so if it fails the rest runs as before.
  import("./panel.js").then((m) => m.panel()).catch((e) => console.warn("side panel off:", e));
  // The update note and its menu switch (update.js); only adds to the page.
  try { update(); } catch (e) { console.warn("update note off:", e); }
  // The menu switch for looking up typed places online (places.js).
  try { places(); } catch (e) { console.warn("place search switch off:", e); }
  // The talk-to-the-app assistant: its own file, loaded last; if it fails, the rest runs as before.
  import("./assistant.js").then((m) => m.assistant()).catch((e) => console.warn("assistant off:", e));
  if (seq) {
    // The whole start-up stays under three seconds: the list gets about two
    // (a slow computer sees fewer lines), a short hold, then the Earth turns in.
    const since = () => performance.now() - seq.t0;
    await Promise.race([listing, wait(Math.max(0, 2000 - since()))]);
    seq.stop = true;
    const said = seq.foot.textContent;
    seq.foot.textContent = (said === "LINKING SENSORS" ? "" : said + " · ") + "CORE READY";
    if (!seq.skipped) await wait(Math.max(0, Math.min(350, 2400 - since())));
    boot.classList.add("out");
    if (!location.hash && !seq.skipped) {
      try { intro(); } catch (e) { console.warn("intro skipped:", e); }
    }
    await wait(seq.skipped ? 0 : 300);
    seq.skipped = true;
  }
  boot?.remove();
  mark("ready");
  // The first-run setup (and its Menu button). If it fails, the app runs as built.
  try { await setup(); } catch (e) { console.warn("setup off:", e); }
} catch (err) {
  if (seq) seq.skipped = true;
  if (boot) {
    boot.replaceChildren(mk("span", "boot-ring"), mk("span", "boot-text", "COULD NOT START: " + String(err).slice(0, 160)));
    boot.classList.remove("seq", "out");
    boot.classList.add("failed");
  }
  console.error(err);
}
