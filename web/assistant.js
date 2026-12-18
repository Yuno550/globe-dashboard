// The assistant console: talk to the globe, typed or out loud, and it answers
// in a line or two and moves the view. The model is the small one on this
// computer (free, no key) or a cloud model with your own key; the server asks
// it, checks every action it wants, and this console runs them on the globe
// and lists what it did ("FLYING TO OSLO", "LAYER: SHIPS ON").
//
// A key typed here goes once to this computer's own server, which saves it in
// the operating system's credential store; the console only ever gets back its
// last 4 characters. No HTML strings: every element is made with createElement
// and textContent, and model and feed text is shown as plain text.
import {
  assistant_context, assistant_run, assistant_speak, assistant_listen, assistant_stop_listening, assistant_command,
} from "./pkg/globe.js";
import { stayClear } from "./place.js";

const H = { "content-type": "application/json", "x-requested-with": "globe" };
const OPEN_KEY = "globe.assist.open";
const SPEAK_KEY = "globe.assist.speak";

function mk(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}
function stored(k) {
  try { return localStorage.getItem(k); } catch { return null; }
}
function store(k, v) {
  try { localStorage.setItem(k, v); } catch { /* private mode */ }
}
async function api(path, body) {
  const r = await fetch(path, body === undefined ? { cache: "no-store" } : { method: "POST", headers: H, body: JSON.stringify(body) });
  const text = await r.text();
  if (!r.ok) throw new Error(text.slice(0, 400) || `error ${r.status}`);
  return text ? JSON.parse(text) : {};
}
const SHORT = { local: "LOCAL", anthropic: "CLAUDE", openai: "OPENAI", gemini: "GEMINI" };

export function assistant() {
  if (document.querySelector(".asst")) return;
  const css = mk("link");
  css.rel = "stylesheet";
  css.href = new URL("./assistant.css", import.meta.url).href; // also inside the preview's build folder
  document.head.append(css);

  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let status = null;
  let history = [];
  let busy = false;
  let listening = false;

  // ---- the console
  const launch = mk("button", "asstlaunch", "ASSIST");
  launch.title = "Talk to the globe (A). Hold V to speak.";
  launch.setAttribute("aria-expanded", "false");
  launch.dataset.setupTarget = "assistant"; // the first-run setup's "voice & assistant settings" button opens this
  const box = mk("section", "asst hidden");
  box.setAttribute("aria-label", "Assistant");
  const head = mk("div", "asthead");
  const title = mk("span", "astitle", "ASSIST");
  const chip = mk("span", "astchip", "—");
  const setBtn = mk("button", "astbtn", "SETUP");
  setBtn.title = "Pick the model and add your own API key";
  const close = mk("button", "astbtn", "×");
  close.title = "Close (A)";
  close.setAttribute("aria-label", "Close the assistant");
  head.append(mk("i", "astdot"), title, chip, setBtn, close);
  const log = mk("div", "astlog");
  log.setAttribute("aria-live", "polite");
  const form = mk("div", "astform");
  const input = mk("input", "astin");
  input.type = "text";
  input.maxLength = 1000;
  input.placeholder = "Ask or tell it what to show…";
  input.setAttribute("aria-label", "Ask the assistant");
  const mic = mk("button", "astbtn astmic", "MIC");
  mic.title = "Talk (or hold V). Uses the speech model on this computer.";
  const send = mk("button", "astbtn", "SEND");
  form.append(input, mic, send);
  const hint = mk("div", "asthint", "HOLD V TO TALK · A OPENS AND CLOSES");
  const setup = mk("div", "astsetup hidden");
  box.append(head, log, form, hint, setup);
  document.body.append(launch, box);
  // On a phone the button's corner is the search bar's; it moves to the nearest free spot.
  stayClear(launch, { want: 40, least: 24, near: true });

  // `still` lines show at once, with no slide-in: the greeting appears in the same
  // moment as the console, and a slide-in that starts on a busy frame (the globe
  // drawing while the console opens) left it at its first, see-through step.
  function line(cls, text, still = false) {
    const l = mk("div", "al " + cls, text);
    if (!still && !reduced && !document.body.classList.contains("fxlow")) l.classList.add("in");
    log.append(l);
    while (log.children.length > 60) log.firstChild.remove();
    log.scrollTop = log.scrollHeight;
    return l;
  }

  let unclear = null;
  function setOpen(on) {
    box.classList.toggle("hidden", !on);
    unclear?.();
    unclear = on ? stayClear(box, { want: 520, least: 220 }) : null;
    launch.classList.toggle("on", on);
    launch.setAttribute("aria-expanded", on ? "true" : "false");
    store(OPEN_KEY, on ? "1" : "0");
    if (on) {
      refresh();
      if (!log.children.length) line("sys greet", "NORTHERN LIGHTS ONLINE. ASK ABOUT WHAT'S ON THE GLOBE, OR SAY WHERE TO GO.", true);
    }
  }
  launch.addEventListener("click", () => setOpen(box.classList.contains("hidden")));
  close.addEventListener("click", () => setOpen(false));

  function chipText() {
    if (!status) return "OFFLINE";
    const p = status.provider;
    const info = status.providers.find((x) => x.id === p);
    if (p === "local") return status.local.ready ? "LOCAL · QWEN3" : "LOCAL · COMMANDS ONLY";
    if (p === "openai" && status.openai_auth === "plan") return "OPENAI · CHATGPT PLAN";
    return `${SHORT[p] || p.toUpperCase()} · ${(info?.model || "").toUpperCase()}`;
  }
  async function refresh() {
    try {
      status = await api("/api/assistant/status");
    } catch (e) {
      status = null;
      console.warn("assistant status:", e.message);
    }
    chip.textContent = chipText();
    if (!setup.classList.contains("hidden")) drawSetup();
  }

  // ---- asking
  async function ask(q, spoken) {
    q = String(q || "").trim();
    if (!q || busy) return;
    busy = true;
    box.classList.add("busy");
    line("you", "› " + q);
    const wait = line("sys work", "PROCESSING");
    try {
      if (!status) await refresh();
      // With no model at all, the plain command words still work.
      if (status && status.provider === "local" && !status.local.ready) {
        wait.remove();
        if (assistant_command(q, !!spoken)) line("act", "COMMAND RUN");
        else line("err", "No model yet. Add the free local model in Tools, Voice and Ask, or your own key under SETUP. Plain commands like \"fly to Oslo\" or \"ships on\" work now.");
        return;
      }
      let view = {};
      try { view = JSON.parse(assistant_context()); } catch { /* not ready */ }
      const a = await api("/api/assistant/ask", { q, history, view });
      wait.remove();
      for (const act of a.actions || []) {
        let said = "";
        try { said = assistant_run(JSON.stringify(act)); } catch (e) { said = "ACTION FAILED"; console.warn(e); }
        line("act", "▸ " + said);
      }
      for (const why of a.refused || []) line("err", "SKIPPED: " + why);
      const text = String(a.text || "");
      if (text) line("say", text);
      if (a.source) line("src", a.source.toUpperCase());
      history.push({ role: "user", text: q }, { role: "assistant", text: text || (a.labels || []).join(". ") });
      history = history.slice(-12);
      if (text && (spoken || stored(SPEAK_KEY) === "1")) {
        try { assistant_speak(text); } catch (e) { console.warn(e); }
      }
    } catch (e) {
      wait.remove();
      line("err", e.message || String(e));
    } finally {
      busy = false;
      box.classList.remove("busy");
    }
  }
  send.addEventListener("click", () => { const q = input.value; input.value = ""; ask(q, false); });
  input.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter") { const q = input.value; input.value = ""; ask(q, false); }
    else if (e.key === "Escape") { input.blur(); }
  });

  // ---- push-to-talk: the speech model on this computer
  async function listen() {
    if (listening) { assistant_stop_listening(); return; }
    listening = true;
    box.classList.add("listening");
    mic.classList.add("on");
    const l = line("sys work", "LISTENING");
    try {
      const words = String(await assistant_listen() || "").trim();
      l.remove();
      if (words) await ask(words, true);
      else line("err", "I didn't hear any words.");
    } catch (e) {
      l.remove();
      line("err", typeof e === "string" ? e : (e?.message || "The microphone didn't work."));
    } finally {
      listening = false;
      box.classList.remove("listening");
      mic.classList.remove("on");
    }
  }
  mic.addEventListener("click", listen);

  const typingIn = (t) => t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement;
  window.addEventListener("keydown", (e) => {
    if (typingIn(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "a" || e.key === "A") setOpen(box.classList.contains("hidden"));
    else if ((e.key === "v" || e.key === "V") && !e.repeat && !listening) {
      if (box.classList.contains("hidden")) setOpen(true);
      listen();
    }
  });
  window.addEventListener("keyup", (e) => {
    if ((e.key === "v" || e.key === "V") && listening) assistant_stop_listening();
  });

  // ---- setup: which model, your own key, or your ChatGPT plan
  setBtn.addEventListener("click", () => {
    const on = setup.classList.contains("hidden");
    setup.classList.toggle("hidden", !on);
    setBtn.classList.toggle("on", on);
    if (on) refresh();
  });
  async function act(fn) {
    try { await fn(); } catch (e) { line("err", e.message || String(e)); }
    await refresh();
  }
  function drawSetup() {
    setup.replaceChildren();
    if (!status) {
      setup.append(mk("p", "astp", "The assistant's settings aren't available here."));
      return;
    }
    setup.append(mk("div", "astsec", "MODEL"));
    const row = mk("div", "astprov");
    for (const p of status.providers) {
      const b = mk("button", "astbtn" + (p.id === status.provider ? " on" : ""), SHORT[p.id] || p.id);
      b.title = p.label;
      b.addEventListener("click", () => act(() => api("/api/assistant/use", { provider: p.id })));
      row.append(b);
    }
    setup.append(row);
    const p = status.providers.find((x) => x.id === status.provider);
    if (!p) return;
    if (p.id === "local") {
      setup.append(mk("p", "astp", status.local.ready
        ? "Qwen3 1.7B runs on this computer. Free, no key, nothing leaves the computer."
        : status.local.built
          ? "The free local model isn't downloaded yet: get it in Tools, Voice and Ask. Until then plain commands work."
          : "This copy was built without the local model. Pick a cloud model and add your own key, or use plain commands."));
    } else {
      const usingPlan = p.id === "openai" && status.openai_auth === "plan";
      if (!usingPlan) {
        const sel = mk("select", "astsel");
        sel.setAttribute("aria-label", "Model");
        for (const m of p.models) {
          const o = mk("option", "", `${m.id} — ${m.note}`);
          o.value = m.id;
          if (m.id === p.model) o.selected = true;
          sel.append(o);
        }
        sel.addEventListener("change", () => act(() => api("/api/assistant/use", { provider: p.id, model: sel.value })));
        setup.append(sel);
        setup.append(mk("div", "astsec", "YOUR API KEY"));
        if (p.key_last4) {
          const k = mk("div", "astkey");
          const rm = mk("button", "astbtn", "REMOVE");
          rm.addEventListener("click", () => act(() => api("/api/assistant/key/delete", { provider: p.id })));
          k.append(mk("span", "", `SAVED · ····${p.key_last4}`), rm);
          setup.append(k);
        }
        const kin = mk("input", "astin");
        kin.type = "password";
        kin.autocomplete = "off";
        kin.spellcheck = false;
        kin.placeholder = p.key_last4 ? "Paste a new key to replace it" : "Paste your key";
        kin.setAttribute("aria-label", `${p.label} API key`);
        kin.addEventListener("keydown", (e) => e.stopPropagation());
        const save = mk("button", "astbtn", "SAVE");
        save.addEventListener("click", () => {
          const key = kin.value;
          kin.value = "";
          act(() => api("/api/assistant/key", { provider: p.id, key }));
        });
        const kr = mk("div", "astkey");
        kr.append(kin, save);
        setup.append(kr);
        const where = mk("p", "astp", "Saved only in this computer's own key store (Keychain, Credential Manager or Secret Service). Get a key at ");
        if (/^https:\/\//.test(p.key_page)) {
          const a = mk("a", "", p.key_page.replace(/^https:\/\//, ""));
          a.href = p.key_page;
          a.target = "_blank";
          a.rel = "noopener noreferrer";
          where.append(a, document.createTextNode(". Use is billed to your account by the provider."));
        }
        setup.append(where);
      }
      if (p.id === "openai") drawPlan(usingPlan);
    }
    setup.append(mk("div", "astsec", "VOICE"));
    const sp = mk("button", "astbtn" + (stored(SPEAK_KEY) === "1" ? " on" : ""), "READ TYPED ANSWERS ALOUD");
    sp.title = "Spoken questions are always answered out loud.";
    sp.addEventListener("click", () => { store(SPEAK_KEY, stored(SPEAK_KEY) === "1" ? "0" : "1"); drawSetup(); });
    setup.append(sp);
  }
  function drawPlan(usingPlan) {
    setup.append(mk("div", "astsec", "CHATGPT PLAN"));
    const plan = status.plan || {};
    if (plan.signed_in) {
      setup.append(mk("p", "astp", usingPlan ? "Using ChatGPT plan." : "Signed in with ChatGPT."));
      const r = mk("div", "astprov");
      const use = mk("button", "astbtn" + (usingPlan ? " on" : ""), usingPlan ? "USE API KEY INSTEAD" : "USE CHATGPT PLAN");
      use.addEventListener("click", () => act(() => api("/api/assistant/use", { provider: "openai", openai_auth: usingPlan ? "key" : "plan" })));
      const out = mk("button", "astbtn", "SIGN OUT");
      out.addEventListener("click", () => act(async () => {
        const r2 = await api("/api/assistant/chatgpt/signout", {});
        line("sys", r2.revoked ? "SIGNED OUT OF CHATGPT." : "Signed out here. To be sure, disconnect this app in ChatGPT's settings.");
      }));
      r.append(use, out);
      setup.append(r);
      setup.append(mk("p", "astp", "Eligible usage in this app uses your ChatGPT plan. Manage usage in your ChatGPT settings."));
      return;
    }
    if (!plan.possible) {
      setup.append(mk("p", "astp", "ChatGPT sign-in works when Northern Lights runs on this computer."));
      return;
    }
    const go = mk("button", "astbtn astwide", "Continue with ChatGPT");
    go.addEventListener("click", () => {
      if (!plan.notice_seen && !go.dataset.ok) {
        go.dataset.ok = "1";
        go.textContent = "Continue with ChatGPT";
        setup.insertBefore(mk("p", "astp astnote", "Eligible usage in this app uses your ChatGPT plan. Manage usage in your ChatGPT settings. Press again to go on."), go.nextSibling);
        return;
      }
      act(async () => {
        if (!plan.notice_seen) await api("/api/assistant/chatgpt/notice", {});
        const r = await api("/api/assistant/chatgpt/start", {});
        if (!/^https:\/\/auth\.openai\.com\//.test(r.url || "")) throw new Error("Unexpected sign-in address.");
        location.href = r.url;
      });
    });
    setup.append(go);
    setup.append(mk("p", "astp", "Uses your ChatGPT plan instead of an API key, through OpenAI's own sign-in page. This app never sees your password."));
  }

  if (stored(OPEN_KEY) === "1") setOpen(true);
  else refresh();
}
