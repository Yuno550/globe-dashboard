// The whole app is Rust compiled to WebAssembly. This only loads it.
import init, { start } from "./pkg/globe.js";

const boot = document.getElementById("boot");
try {
  await init();
  start();
  boot?.remove();
} catch (err) {
  if (boot) {
    boot.querySelector(".boot-text").textContent = "COULD NOT START: " + String(err).slice(0, 160);
    boot.classList.add("failed");
  }
  console.error(err);
}
