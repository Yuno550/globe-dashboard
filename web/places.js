// The menu switch for online place search. Names in the built-in list never go
// online; other typed places and addresses are looked up with Photon (geocode.rs).
// The choice lives in this browser as "gd_places_online"; the Rust side reads it
// before each search, so switching it off counts at once.
const KEY = "gd_places_online";

function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

function isOn() {
  try { return localStorage.getItem(KEY) !== "0"; } catch { return true; }
}

export function places() {
  const menu = document.querySelector(".hud-root .menu");
  if (!menu || menu.querySelector(".placeswitch")) return;
  const sw = mk("button", "btn placeswitch");
  const line = mk("div", "updline");
  const box = mk("div", "updmenu");
  box.append(sw, line);
  // Under the UPDATES part when it is there, above the credit line either way.
  const credit = menu.querySelector(".inspired");
  menu.insertBefore(mk("div", "ptitle", "PLACE SEARCH"), credit || null);
  menu.insertBefore(box, credit || null);
  function draw() {
    const on = isOn();
    sw.classList.toggle("on", on);
    sw.setAttribute("aria-pressed", String(on));
    sw.textContent = on ? "Online place search: on" : "Online place search: off";
    line.textContent = on
      ? "Typed places and addresses that aren't in the built-in list are sent to Photon (komoot) when you press Enter. Only the words you typed are sent."
      : "Only the built-in place list is used. Nothing you type is sent to a search service.";
  }
  sw.addEventListener("click", () => {
    try { localStorage.setItem(KEY, isOn() ? "0" : "1"); } catch { /* private mode */ }
    draw();
  });
  // The answer card has the same switch; keep this one's words true.
  document.addEventListener("click", () => setTimeout(draw, 0));
  draw();
}
