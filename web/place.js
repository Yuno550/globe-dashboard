// Keeps a floating panel (the assistant console, the update note) clear of the page's
// own parts: the header, the side panels, the card, the zoom rail, the alerts, the radar
// scope and the search dock. Our own code.
//
// The panel keeps its stylesheet place while that place is clear. When something sits
// there (a card opened, the window got smaller), it moves to the free strip nearest the
// bottom-right corner; when no strip is tall enough, the stylesheet place stands.

const PARTS = [
  ".mixhead > *", ".mixhero", ".mixdock > *", ".mixcredit", ".mixnote:not(.off)",
  ".hud.tl > *", ".hud.tr > *", ".hud.tc > *", ".panel:not(.shut)", ".card", ".rail", ".toasts",
  ".timebar", ".status", ".attrib", ".acquire", ".gevradar", ".asstlaunch", ".asst", ".updnote",
  ".nlpanel.open", ".drawbar", ".drawer", ".load3d",
];
const GAP = 8;

function seen(e) {
  if (e.classList.contains("hidden") || !e.getClientRects().length) return false;
  const s = getComputedStyle(e);
  return s.visibility !== "hidden" && s.display !== "none" && Number(s.opacity) > 0.05;
}

// The boxes the panel must not cover. The alerts column counts as three alerts tall even
// when empty, so a panel doesn't jump each time an alert comes or goes.
function parts(own) {
  const out = [];
  for (const e of document.querySelectorAll(PARTS.join(","))) {
    if (e === own || own.contains(e) || e.contains(own) || !seen(e)) continue;
    let r = e.getBoundingClientRect();
    if (e.classList.contains("toasts")) {
      const up = getComputedStyle(e).top === "auto";
      const h = Math.max(r.height, 240);
      r = { left: r.left, right: r.right, top: up ? r.bottom - h : r.top, bottom: up ? r.bottom : r.top + h };
    }
    if (r.right - r.left < 1 || r.bottom - r.top < 1) continue;
    out.push(r);
  }
  return out;
}

const hits = (a, b) => a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;

// The free strips between x0 and x1, from the top margin to the bottom one, as [top, bottom].
function strips(boxes, x0, x1, top, bottom) {
  const busy = boxes.filter((b) => b.left < x1 + GAP && b.right > x0 - GAP).map((b) => [b.top - GAP, b.bottom + GAP]).sort((a, b) => a[0] - b[0]);
  const out = [];
  let y = top;
  for (const [t, b] of busy.concat([[bottom, bottom]])) {
    if (Math.min(t, bottom) > y) out.push([y, Math.min(t, bottom)]);
    y = Math.max(y, b);
  }
  return out;
}

/** Places `el` (position: fixed) clear of the page's parts. `want` is the height it would
 *  like, `least` the smallest that still works; `near` prefers the place nearest its own
 *  (for a button) over the tallest. Returns true when it found a clear place. */
export function keepClear(el, { want = 520, least = 200, near = false } = {}) {
  if (!seen(el)) return true;
  const boxes = parts(el);
  // Still clear where it is: leave it, so it doesn't wander.
  if (!boxes.some((b) => hits(el.getBoundingClientRect(), b))) return true;
  el.style.left = el.style.top = el.style.bottom = el.style.right = el.style.maxHeight = "";
  const home = el.getBoundingClientRect();
  if (!boxes.some((b) => hits(home, b))) return true;
  const W = innerWidth;
  const H = innerHeight;
  const w = home.width;
  // Right edges to try: the window's edge, then just left of each part on the right half.
  const edges = [W - 16, ...boxes.filter((b) => b.left > W * 0.3).map((b) => b.left - GAP)].filter((x) => x - w >= 8);
  let pick = null;
  for (const x1 of [...new Set(edges.map(Math.round))].sort((a, b) => b - a)) {
    for (const [top, bottom] of strips(boxes, x1 - w, x1, 8, H - 8)) {
      const s = [top, near ? Math.min(bottom, home.bottom) : bottom];
      if (s[1] - s[0] < least) continue;
      // Taller first (up to what it wants), then nearer the right edge and its own place.
      const score = Math.min(s[1] - s[0], want) - (W - x1) * 0.15 - (near ? (home.bottom - s[1]) * 0.5 : 0);
      if (!pick || score > pick.score) pick = { x1, s, score };
    }
  }
  if (!pick) return false;
  el.style.right = `${Math.round(W - pick.x1)}px`;
  el.style.bottom = `${Math.round(H - pick.s[1])}px`;
  el.style.maxHeight = `${Math.round(Math.min(pick.s[1] - pick.s[0], want))}px`;
  return true;
}

/** Keeps `el` clear while it is open: now, when the window changes size, and every second
 *  (cards and alerts come and go). Returns a function that stops it. */
export function stayClear(el, opts) {
  const go = () => keepClear(el, opts);
  go();
  const t = setInterval(go, 1000);
  addEventListener("resize", go);
  return () => {
    clearInterval(t);
    removeEventListener("resize", go);
  };
}
