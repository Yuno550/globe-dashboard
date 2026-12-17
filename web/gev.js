// Small controls brought over from God's Eye View (MIT, Copyright (c) 2026
// Bilawal Sidhu, https://github.com/bilawalsidhu/gods-eye-view), in this app's
// own code: the point under the pointer on the bottom bar and the P key that
// copies it, a frame-rate readout on the ` key, north lock on Shift+N, a slow
// orbit on O, and split-flap text when a status line changes (its splitFlap).
// No HTML strings: elements are made with createElement and textContent.
import { point_at, toggle_orbit, toggle_north_lock, frame_rate, hud_note } from "./pkg/globe.js";

const reduced = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const lowFx = () => document.body.classList.contains("fxlow");

function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

// Split-flap: the new text flips in letter by letter over the old one. The
// element's own text is always the real text; the flaps are drawn from data
// attributes, so they add no text, and they go after one timer.
const FLAP_MS = 16;
const FLIP_MS = 220;
function flap(el, before, after) {
  if (reduced() || lowFx() || !after || before === after) return;
  el.querySelector(":scope > .gevflap")?.remove();
  // Lay the flaps exactly over the element's own text.
  const tn = [...el.childNodes].find((x) => x.nodeType === Node.TEXT_NODE && x.data.trim());
  if (!tn) return;
  const range = document.createRange();
  range.selectNodeContents(tn);
  const tr = range.getClientRects()[0];
  if (!tr) return;
  const er = el.getBoundingClientRect();
  const n = Math.min(after.length, 48);
  const cells = mk("span", "gevflap");
  cells.setAttribute("aria-hidden", "true");
  cells.style.left = `${tr.left - er.left - el.clientLeft}px`;
  cells.style.top = `${tr.top - er.top - el.clientTop}px`;
  cells.style.color = getComputedStyle(el).color;
  for (let i = 0; i < n; i++) {
    const c = mk("i");
    c.dataset.p = before[i] || " ";
    c.dataset.n = after[i];
    c.style.setProperty("--d", `${i * FLAP_MS}ms`);
    cells.append(c);
  }
  el.classList.add("gevflapping");
  el.append(cells);
  setTimeout(() => {
    cells.remove();
    if (!el.querySelector(":scope > .gevflap")) el.classList.remove("gevflapping");
  }, n * FLAP_MS + FLIP_MS + 40);
}

// Watch an element's text; flap when it really changes.
function watchText(el) {
  if (!el || el.dataset.gevWatch) return;
  el.dataset.gevWatch = "1";
  let last = el.textContent;
  new MutationObserver(() => {
    const now = el.textContent;
    // The app replaced the text mid-flip: the flaps went with it.
    if (el.classList.contains("gevflapping") && !el.querySelector(":scope > .gevflap")) el.classList.remove("gevflapping");
    if (now === last) return;
    const was = last;
    last = now;
    flap(el, was, now);
  }).observe(el, { childList: true, characterData: true, subtree: false });
}

function setup(root) {
  // The point under the pointer, on the bottom bar of the command look, or a small line of its own.
  const cell = mk("span", "opscell gevcursor");
  cell.append(mk("b", "", "CURSOR"));
  const cv = mk("span", "", "—");
  cell.append(cv);
  const view = root.querySelector(".opsview");
  if (view) view.append(cell);
  else {
    cell.classList.add("gevalone");
    root.append(cell);
  }
  let px = -1;
  let py = -1;
  let lastPick = 0;
  let pending = false;
  function pick() {
    pending = false;
    lastPick = performance.now();
    let t = "";
    try { t = px >= 0 ? point_at(px, py) : ""; } catch { t = ""; }
    const v = t || "—";
    if (cv.textContent !== v) cv.textContent = v;
  }
  window.addEventListener("pointermove", (e) => {
    px = e.clientX;
    py = e.clientY;
    // At most ten picks a second.
    if (pending) return;
    pending = true;
    setTimeout(pick, Math.max(0, 100 - (performance.now() - lastPick)));
  }, { passive: true });
  document.addEventListener("pointerleave", () => { px = -1; cv.textContent = "—"; });

  // Frame rate: off until ` is pressed.
  const fps = mk("div", "gevfps hidden");
  fps.setAttribute("role", "status");
  fps.setAttribute("aria-label", "Frame rate");
  root.append(fps);
  let fpsTimer = 0;
  function setFps(on) {
    fps.classList.toggle("hidden", !on);
    clearInterval(fpsTimer);
    if (!on) return;
    const show = () => {
      let r = 0;
      try { r = frame_rate(); } catch { r = 0; }
      fps.textContent = r > 0 ? `${Math.round(r)} FPS · ${(1000 / r).toFixed(1)} MS` : "— FPS";
    };
    show();
    fpsTimer = setInterval(show, 500);
  }

  // Little state chips for the camera helpers.
  const chips = mk("div", "gevchips");
  const orbitChip = mk("span", "gevchip hidden", "ORBIT");
  const lockChip = mk("span", "gevchip hidden", "NORTH LOCK");
  chips.append(orbitChip, lockChip);
  root.append(chips);
  function camChips(orbit, lock) {
    orbitChip.classList.toggle("hidden", !orbit);
    lockChip.classList.toggle("hidden", !lock);
  }

  const note = (t) => { try { hud_note(t); } catch { /* the app is not up */ } };
  window.addEventListener("keydown", (e) => {
    const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target?.isContentEditable;
    if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "`") {
      setFps(fps.classList.contains("hidden"));
    } else if (e.key === "o" || e.key === "O") {
      if (reduced()) { note("Orbit is off while reduce motion is on"); return; }
      const on = toggle_orbit();
      camChips(on, false);
      note(on ? "Orbit on · O to stop" : "Orbit off");
    } else if (e.key === "N" && e.shiftKey) {
      const on = toggle_north_lock();
      camChips(false, on);
      note(on ? "North lock on · Shift+N to let go" : "North lock off");
    } else if (e.key === "p" || e.key === "P") {
      if (e.repeat) return;
      let t = "";
      try { t = px >= 0 ? point_at(px, py) : ""; } catch { t = ""; }
      if (!t) { note("Point at the Earth first"); return; }
      const done = () => note(`Copied ${t}`);
      if (navigator.clipboard?.writeText) navigator.clipboard.writeText(t).then(done, () => note(t));
      else note(t);
    }
  });

  // Split-flap on the sensor look, the lock-on line and the newest event.
  watchText(root.querySelector(".modechip"));
  watchText(root.querySelector(".acquire"));
  const tick = root.querySelector(".opsti");
  if (tick) {
    new MutationObserver(() => {
      const t = tick.querySelector(".opsttitle");
      if (t && !t.dataset.gevSeen) {
        t.dataset.gevSeen = "1";
        flap(t, "", t.textContent || "");
      }
    }).observe(tick, { childList: true });
  }
}

// Wait for the app to build its page (boot.js starts it), then add to it once.
function wait(tries) {
  const root = document.querySelector(".hud-root");
  // The command look is added a moment after the app starts; give it a beat.
  if (root && (root.classList.contains("ops") || tries > 20)) {
    if (root.dataset.gev) return;
    root.dataset.gev = "1";
    try { setup(root); } catch (e) { console.warn("God's Eye View extras off:", e); }
    return;
  }
  if (tries < 200) setTimeout(() => wait(tries + 1), 150);
}
wait(0);
