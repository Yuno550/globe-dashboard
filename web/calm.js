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
  const menuBtn = mk("button", "btn menubtn", "☰ MENU");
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
    if (e.key === "Escape") setMenu(false);
    else if (e.key === "m" || e.key === "M") setMenu(menu.classList.contains("hidden"));
    else if (e.key === "l" || e.key === "L") toggle("layers");
    else if (e.key === "i" || e.key === "I") toggle("info");
  });
}
