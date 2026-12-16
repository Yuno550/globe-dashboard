// Calm layout: the globe comes first. The Rust app builds every button and
// panel; this only tucks them away until they are wanted. The buttons keep
// their data-key attributes, so the app's own click handling still works.
// No HTML strings: every element is made with createElement and textContent.

const KEY = "globe.calm.v1";

function load() {
  try { return JSON.parse(localStorage.getItem(KEY)) || {}; } catch { return {}; }
}
function save(state) {
  try { localStorage.setItem(KEY, JSON.stringify(state)); } catch { /* private mode */ }
}
function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

// Reads "40.71°N 74.01°W" into numbers.
function parseLatLon(text) {
  const m = /([\d.]+)°([NS])\s+([\d.]+)°([EW])/.exec(text || "");
  if (!m) return null;
  return [(m[2] === "S" ? -1 : 1) * parseFloat(m[1]), (m[4] === "W" ? -1 : 1) * parseFloat(m[3])];
}

// The app listens for keys on the window; a key press here is the same as one typed.
function press(key) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
}

export function calm() {
  const root = document.querySelector(".hud-root");
  if (!root || root.classList.contains("calm")) return;
  const tr = root.querySelector(".hud.tr");
  const row = tr?.querySelector(".btnrow");
  const tools = root.querySelector(".tools");
  const left = root.querySelector(".panel.left");
  const right = root.querySelector(".panel.right");
  if (!tr || !row || !left || !right) return;
  root.classList.add("calm");

  // One small menu holds the nine view buttons and the tools.
  const wrap = mk("div", "menuwrap");
  const menuBtn = mk("button", "btn menubtn", "◈ COMMAND");
  menuBtn.setAttribute("aria-haspopup", "true");
  menuBtn.setAttribute("aria-expanded", "false");
  menuBtn.title = "View, tools and feed health (M)";
  const menu = mk("div", "menu hidden");
  menu.append(mk("div", "ptitle", "VIEW"), row);
  if (tools) {
    const toolsTitle = right.querySelector(".ptitle");
    if (toolsTitle && toolsTitle.textContent === "TOOLS") toolsTitle.remove();
    menu.append(mk("div", "ptitle", "TOOLS"), tools);
  }
  const credit = root.querySelector(".inspired");
  if (credit) menu.append(credit);
  wrap.append(menuBtn, menu);

  // Two quiet toggles for the side panels, closed until opened. They sit
  // in one row with the menu, under the clock.
  const dock = mk("div", "dock");
  const layersBtn = mk("button", "btn", "LAYERS");
  layersBtn.title = "Layers and sensor looks (L)";
  const infoBtn = mk("button", "btn", "INFO");
  infoBtn.title = "Telemetry, sources, home alerts and cyber (I)";
  dock.append(layersBtn, infoBtn, wrap);
  tr.append(dock);

  // A slim control rail on the right edge: zoom, the 3D city view, cameras.
  const rail = mk("div", "rail");
  const tip = mk("div", "railtip hidden");
  tip.setAttribute("aria-live", "polite");
  let tipTimer = 0;
  function say(text) {
    tip.textContent = text;
    tip.classList.remove("hidden");
    clearTimeout(tipTimer);
    tipTimer = setTimeout(() => tip.classList.add("hidden"), 6000);
  }
  function railBtn(text, label, onClick) {
    const b = mk("button", "rbtn", text);
    b.title = label;
    b.setAttribute("aria-label", label);
    b.addEventListener("click", onClick);
    rail.append(b);
    return b;
  }
  const canvas = document.querySelector("canvas.overlay");
  const sample = () => !!root.querySelector(".chip.live.sample");
  // The static preview carries 3D tiles for a few cities only; the program's own demo has them everywhere.
  let preview = false;
  fetch("/api/health")
    .then((r) => r.json())
    .then((j) => (preview = !!j.preview))
    .catch(() => {});
  railBtn("+", "Zoom in (+)", () => press("+"));
  railBtn("−", "Zoom out (−)", () => press("-"));
  rail.append(mk("div", "rsep"));
  railBtn("3D", "Dive into the 3D city view here (D)", dive);
  const camBtn = railBtn("◎", "Ride along with a plane: chase, cockpit, off (C)", cam);
  root.append(rail, tip);

  // Command-center dressing: soft dark edges, corner brackets and a faint
  // reticle at the centre. None of them take clicks.
  const vignette = mk("div", "ccvignette");
  const frame = mk("div", "ccframe");
  for (let i = 0; i < 4; i++) frame.append(mk("i"));
  const reticle = mk("div", "ccreticle");
  reticle.append(mk("b"));
  document.body.insertBefore(vignette, root);
  document.body.insertBefore(frame, root);
  document.body.insertBefore(reticle, root);
  if (canvas) {
    canvas.addEventListener("pointerdown", () => reticle.classList.add("dragging"));
    window.addEventListener("pointerup", () => reticle.classList.remove("dragging"));
  }
  // "/" jumps to the command bar (the app handles the key); this is the hint.
  const bar = root.querySelector(".bar");
  if (bar) bar.append(mk("span", "cmdhint", "/"));

  // Drops from wherever you are to about 5 km over the ground, tilted.
  // City centres whose 3D tiles the preview carries (tools/ci/preview.sh saves them).
  const SAVED_3D = [
    ["New York", 40.7075, -74.011],
    ["London", 51.5074, -0.1278],
    ["Paris", 48.8566, 2.3522],
    ["Tokyo", 35.6812, 139.7671],
    ["San Francisco", 37.788, -122.4075],
    ["Chicago", 41.8827, -87.6233],
    ["Dubai", 25.1972, 55.2744],
    ["Sydney", -33.8568, 151.2153],
    ["Hong Kong", 22.283, 114.1588],
    ["Rome", 41.8902, 12.4922],
  ];

  function dive() {
    const zoomCell = [...right.querySelectorAll(".tcell")].find((c) => c.querySelector(".tk")?.textContent === "ZOOM");
    const zoom = parseFloat(zoomCell?.querySelector(".tv")?.textContent || "");
    const here = parseLatLon(tr.querySelector(".coords")?.textContent);
    // The preview only carries buildings for a few city centres: go to the nearest one.
    if (preview) {
      const at = here || [40.71, -74.0];
      const d = (c) => Math.hypot(c[1] - at[0], (((c[2] - at[1] + 540) % 360) - 180) * Math.cos((at[0] * Math.PI) / 180));
      const near = SAVED_3D.reduce((a, c) => (d(c) < d(a) ? c : a));
      if (!here || d(near) > 0.7) {
        say("The preview has 3D buildings for " + SAVED_3D.map((c) => c[0]).join(", ") + ". Taking you to " + near[0] + ".");
        location.hash = `v=${near[1]},${near[2]},2600,0,20,58`;
        location.reload();
        return;
      }
    }
    if (!zoom || !canvas) return;
    const target = 2600;
    if (zoom >= target * 0.8) {
      say("You're already in the 3D view. Drag to move, right-drag to turn.");
      return;
    }
    const r = canvas.getBoundingClientRect();
    const deltaY = -Math.log(target / zoom) / 0.0015;
    canvas.dispatchEvent(new WheelEvent("wheel", { deltaY, clientX: r.width / 2, clientY: r.height / 2, bubbles: true, cancelable: true }));
    const tilt = tr.querySelector('[data-key="tilt"]');
    if (tilt && !tilt.classList.contains("on")) tilt.click();
    say(sample() ? "3D city view. Drag to move, right-drag to turn, + and − to zoom." : "3D view. Buildings load as you get close.");
  }

  // Runs a command as if typed into the command bar.
  function run(cmd) {
    const input = root.querySelector("input.search");
    if (!input) return;
    input.value = cmd;
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    input.value = "";
  }

  // Chase, then cockpit, then back out. Needs a plane picked first.
  function cam() {
    const mode = camBtn.dataset.mode || "";
    if (mode === "cockpit") {
      press("Escape");
      return;
    }
    const next = mode === "chase" ? "cockpit" : "chase";
    run(next === "chase" ? "chase cam" : "cockpit view");
    const ans = root.querySelector(".answer:not(.hidden)");
    if (ans && /pick a plane/i.test(ans.textContent || "")) {
      camBtn.dataset.mode = "";
      camBtn.classList.remove("on");
      if (sample()) say("With the sample data, planes fly around New York and London. Click one, then ◎.");
      return;
    }
    camBtn.dataset.mode = next;
    camBtn.classList.add("on");
    say(next === "chase" ? "Chase cam. Press ◎ again for the cockpit, Esc to leave." : "Cockpit. Press ◎ or Esc to leave.");
  }

  const state = load();
  const narrow = () => window.matchMedia("(max-width: 900px)").matches;

  function setPanel(panel, btn, open, name) {
    panel.classList.toggle("shut", !open);
    btn.classList.toggle("on", open);
    btn.setAttribute("aria-pressed", String(open));
    state[name] = open;
    save(state);
  }
  function toggle(name) {
    const isLeft = name === "layers";
    const [p, b] = isLeft ? [left, layersBtn] : [right, infoBtn];
    const open = p.classList.contains("shut");
    // On a small screen only one panel at a time.
    if (open && narrow()) {
      const [op, ob, on] = isLeft ? [right, infoBtn, "info"] : [left, layersBtn, "layers"];
      setPanel(op, ob, false, on);
    }
    setPanel(p, b, open, name);
  }
  setPanel(left, layersBtn, !!state.layers && !narrow(), "layers");
  setPanel(right, infoBtn, !!state.info && !narrow(), "info");
  layersBtn.addEventListener("click", () => toggle("layers"));
  infoBtn.addEventListener("click", () => toggle("info"));

  function setMenu(open) {
    menu.classList.toggle("hidden", !open);
    menuBtn.classList.toggle("on", open);
    menuBtn.setAttribute("aria-expanded", String(open));
  }
  menuBtn.addEventListener("click", () => setMenu(menu.classList.contains("hidden")));
  // Picking something closes the menu, except the on/off switches.
  menu.addEventListener("click", (e) => {
    const b = e.target.closest("[data-key], a.btn, .inspired");
    if (!b) return;
    const keep = ["tilt", "quiet", "spin", "mute", "north"].includes(b.getAttribute("data-key"));
    if (!keep) setMenu(false);
  });
  document.addEventListener("click", (e) => {
    if (!wrap.contains(e.target)) setMenu(false);
  });
  window.addEventListener("keydown", (e) => {
    const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
    if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "Escape") {
      setMenu(false);
      camBtn.dataset.mode = "";
      camBtn.classList.remove("on");
    } else if (e.key === "m" || e.key === "M") setMenu(menu.classList.contains("hidden"));
    else if (e.key === "l" || e.key === "L") toggle("layers");
    else if (e.key === "i" || e.key === "I") toggle("info");
    else if (e.key === "d" || e.key === "D") dive();
    else if (e.key === "c" || e.key === "C") cam();
  });
}
