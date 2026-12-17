// Update note (Dec 17). The program asks GitHub at most once a day for a newer
// release (crates/server/src/update.rs). When there is one, a small note shows
// the new version and its release notes as plain text. Nothing installs by
// itself: Download fetches the installer and checks it against the release's
// SHA-256 checksum file; Install opens the installer's own windows.
// The menu gets an UPDATES switch to turn the daily check off.
// No HTML strings: every element is made with createElement and textContent.

import { stayClear } from "./place.js";

const SEEN = "globe.update.later";
const H = { "x-requested-with": "globe" };

function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

async function api(path, post) {
  const r = await fetch(path, post ? { method: "POST", headers: H } : { cache: "no-store" });
  let j = {};
  try { j = await r.json(); } catch { /* not JSON */ }
  if (!r.ok) throw new Error(j.error || `HTTP ${r.status}`);
  return j;
}

function ago(s) {
  if (s < 0) return "not yet";
  if (s < 90) return "just now";
  if (s < 5400) return `${Math.round(s / 60)} min ago`;
  if (s < 129600) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} days ago`;
}

function mb(n) {
  return n > 0 ? ` (${(n / 1048576).toFixed(0)} MB)` : "";
}

/** Only links to GitHub release pages, over https. */
function safePage(u) {
  return typeof u === "string" && /^https:\/\/github\.com\/[^\s"<>]+\/releases\//.test(u) ? u : "";
}

export function update() {
  if (document.querySelector(".updmenu")) return;
  const css = document.createElement("link");
  css.rel = "stylesheet";
  css.href = new URL("./update.css", import.meta.url).href;
  document.head.append(css);

  let st = null;
  let note = null;
  let poll = 0;

  // The menu: a switch for the daily check and one line on where it stands.
  const menu = document.querySelector(".hud-root .menu");
  const sw = mk("button", "btn updswitch", "Daily update check");
  sw.title = "Once a day, ask GitHub whether a newer version is out. Nothing installs by itself.";
  const line = mk("div", "updline", "…");
  const box = mk("div", "updmenu");
  box.append(sw, line);
  if (menu) {
    const credit = menu.querySelector(".inspired");
    menu.insertBefore(mk("div", "ptitle", "UPDATES"), credit || null);
    menu.insertBefore(box, credit || null);
  }
  sw.addEventListener("click", async () => {
    if (!st || st.env_off || st.playing) return;
    sw.disabled = true;
    try { show(await api(`/api/update/setting?on=${st.app_off ? "true" : "false"}`, true)); } catch (e) { line.textContent = String(e.message || e); }
    sw.disabled = false;
  });

  function showMenu() {
    const on = !!st.enabled;
    sw.classList.toggle("on", on);
    sw.textContent = on ? "Daily update check: on" : "Daily update check: off";
    sw.disabled = !!(st.env_off || st.playing);
    let t = `Version ${st.current}${st.flavor === "full" ? " (voice + ask)" : ""}. `;
    if (st.playing) t += "Off while playing a recording.";
    else if (st.env_off) t += "Turned off in .env (AUTO_UPDATE=false).";
    else if (!on) t += "Turn it on to hear about new versions.";
    else if (st.error) t += `Last check failed: ${st.error}`;
    else if (st.update && st.latest) t += `Version ${st.latest.version} is out.`;
    else if (st.last_check > 0 && !st.released) t += `No release published yet (checked ${ago(st.checked_ago_s)}).`;
    else if (st.last_check > 0) t += `Up to date (checked ${ago(st.checked_ago_s)}).`;
    else t += "First check in about a minute.";
    line.textContent = t;
  }

  let unclear = null;
  function drop() {
    unclear?.();
    unclear = null;
    note?.remove();
    note = null;
  }

  function later() {
    try { localStorage.setItem(SEEN, st?.latest?.version || ""); } catch { /* private mode */ }
    drop();
  }

  function showNote() {
    const L = st.latest;
    let dismissed = "";
    try { dismissed = localStorage.getItem(SEEN) || ""; } catch { /* private mode */ }
    if (!st.update || !L || dismissed === L.version) {
      drop();
      return;
    }
    if (!note) {
      note = mk("section", "updnote");
      note.setAttribute("role", "status");
      note.setAttribute("aria-live", "polite");
      note.setAttribute("aria-label", "Update available");
      document.body.append(note);
      unclear = stayClear(note, { want: 420, least: 160 });
    }
    note.replaceChildren();
    const head = mk("div", "updhead");
    head.append(mk("span", "updtag", "UPDATE AVAILABLE"), mk("span", "updver", `${L.version} · you have ${st.current}`));
    note.append(head);
    if (L.name) note.append(mk("div", "updname", L.name));
    if (L.notes) note.append(mk("pre", "updnotes", L.notes));
    const msg = mk("div", "updmsg");
    const row = mk("div", "updrow");
    const page = safePage(L.page);
    const d = st.download || {};
    if (st.can_download) {
      if (d.state === "downloading") {
        msg.textContent = d.pct >= 0 ? `Downloading the installer… ${d.pct}%` : "Downloading the installer…";
      } else if (d.state === "ready") {
        msg.textContent = "Downloaded, and it matches the release's SHA-256 checksum. Install opens the installer; Northern Lights then closes so it can update.";
        const go = mk("button", "btn on", "Install");
        go.addEventListener("click", async () => {
          go.disabled = true;
          try {
            await api("/api/update/install", true);
            clearInterval(poll);
            msg.textContent = "The installer is open. Northern Lights is closing so it can update. When the installer is done, start it again from the Start menu.";
            row.replaceChildren();
          } catch (e) {
            msg.textContent = `Couldn't start the installer: ${e.message || e}`;
            go.disabled = false;
          }
        });
        row.append(go);
      } else {
        if (d.state === "failed") msg.textContent = `Download failed: ${d.error}`;
        else if (!st.installed) msg.textContent = "This copy wasn't installed with the installer. The installer puts the new version in your Programs folder.";
        const dl = mk("button", "btn on", `Download${mb(L.installer_size)}`);
        dl.addEventListener("click", async () => {
          dl.disabled = true;
          try { show(await api("/api/update/download", true)); } catch (e) { msg.textContent = String(e.message || e); dl.disabled = false; }
          watch();
        });
        row.append(dl);
      }
    } else if (page) {
      msg.textContent = st.windows ? "This release has no installer for this build yet." : "Get the new version from its release page.";
    }
    if (page) {
      const a = mk("a", "btn", "Release page");
      a.href = page;
      a.target = "_blank";
      a.rel = "noopener noreferrer";
      row.append(a);
    }
    const no = mk("button", "btn", "Later");
    no.title = "Hide this note until the next version";
    no.addEventListener("click", later);
    if (d.state !== "downloading") row.append(no);
    if (msg.textContent) note.append(msg);
    note.append(row);
  }

  function show(s) {
    st = s;
    showMenu();
    showNote();
  }

  function watch() {
    clearInterval(poll);
    poll = setInterval(async () => {
      try {
        const s = await api("/api/update/status");
        show(s);
        if (s.download?.state !== "downloading") clearInterval(poll);
      } catch { clearInterval(poll); }
    }, 1000);
  }

  async function refresh() {
    try { show(await api("/api/update/status")); } catch { line.textContent = "Update status unavailable."; }
  }
  refresh();
  // The server checks on its own schedule; the page looks again now and then.
  setInterval(refresh, 30 * 60 * 1000);
  // The first check runs about a minute after the program starts.
  setTimeout(refresh, 75 * 1000);
}
