// The whole app is Rust compiled to WebAssembly. This only loads it.
import init, { start } from "./pkg/globe.js";
import { calm } from "./calm.js";

const boot = document.getElementById("boot");
try {
  await init();
  start();
  // The calm layout is extra: if it fails, the app still runs as built.
  try { calm(); } catch (e) { console.warn("calm layout off:", e); }
  boot?.remove();
} catch (err) {
  if (boot) {
    boot.querySelector(".boot-text").textContent = "COULD NOT START: " + String(err).slice(0, 160);
    boot.classList.add("failed");
  }
  console.error(err);
}
