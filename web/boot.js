// The whole app is Rust compiled to WebAssembly. This only loads it.
import init, { start } from "./pkg/globe.js";
import { calm } from "./calm.js";
import { mix } from "./mix.js";

const boot = document.getElementById("boot");
// While the program plays a recording of the live feeds (PLAY_FROM), the page's
// clock starts at the moment it was recorded, so ages and moving planes read as
// they did then. The page says "Recorded <time>" the whole time.
try {
  const h = await fetch("/api/health", { cache: "no-store" });
  const rec = h.ok ? Number((await h.json()).recorded_at) || 0 : 0;
  if (rec > 0) {
    const realNow = Date.now.bind(Date);
    const t0 = realNow();
    Date.now = () => rec + (realNow() - t0);
  }
} catch (e) {
  console.warn("clock check skipped:", e);
}
try {
  await init();
  start();
  // The calm layout is extra: if it fails, the app still runs as built.
  try { calm(); } catch (e) { console.warn("calm layout off:", e); }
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
  boot?.remove();
} catch (err) {
  if (boot) {
    boot.querySelector(".boot-text").textContent = "COULD NOT START: " + String(err).slice(0, 160);
    boot.classList.add("failed");
  }
  console.error(err);
}
