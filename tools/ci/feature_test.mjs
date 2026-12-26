// CI helper (not shipped): opens the app in Chrome, playing a recording of the
// real live feeds (PLAY_FROM), and tries each feature the way a person would.
// Prints PASS or FAIL per feature, small pictures for the log, and exits
// non-zero if anything failed. A recording holds whatever the feeds sent, so
// checks that need a plane or a pin use one from the recording, and say so
// when it has none instead of failing.
// Usage: node feature_test.mjs <base url>
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import puppeteer from 'puppeteer-core';

const base = (process.argv[2] || 'http://127.0.0.1:8792').replace(/\/$/, '');
const results = [];
const errors = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// What the recording holds: a real plane (moving, nearest home), one in an
// emergency if any, and a pin.
const data = await (await fetch(base + '/api/globe')).json();
const home = data.home || { lat: 40.7, lon: -74 };
const away = (p) => Math.hypot(p.lat - home.lat, (p.lon - home.lon) * Math.cos((home.lat * Math.PI) / 180));
const moving = (data.planes || []).filter((p) => p.speed_ms > 50).sort((a, b) => away(a) - away(b));
const plane = moving[0] || (data.planes || [])[0];
const trouble = (data.planes || []).find((p) => ['7500', '7600', '7700'].includes(p.sqk));
const pin = (data.events || []).find((e) => /^[\w.-]{1,80}$/.test(e.id));
console.log(`recording: ${new Date(data.recorded_at).toISOString()} · ${(data.events || []).length} pins · ${(data.planes || []).length} planes`);
if (!(data.recorded_at > 0)) throw new Error('the server is not playing a recording');
const at = (p) => `#v=${p.lat.toFixed(3)},${p.lon.toFixed(3)},7.00,0,30.0,50.0`;

const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
page.on('pageerror', (e) => errors.push(e.message));
// Start-up timing lines the app prints (console.debug "timing: ..."), and long tasks.
const timings = [];
page.on('console', (m) => { if (/^timing: /.test(m.text())) timings.push(m.text().slice(8)); });
await page.evaluateOnNewDocument(() => {
  window.__long = [];
  window.__prof = true; // the app then adds up where each frame's time goes (prof_report)
  try {
    new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push([Math.round(e.startTime), Math.round(e.duration)]); }).observe({ type: 'longtask', buffered: true });
  } catch { /* not offered */ }
});
page.on('console', (m) => {
  if (m.type() === 'error' && !/favicon|Failed to load resource/.test(m.text())) errors.push('console: ' + m.text());
});

async function shot(name) {
  // Headlines can name people, and the log is public: round 14's pictures go without them.
  const bare = /^(sky|count)-/.test(name);
  const news = (v) => bare && page.evaluate((v) => { for (const e of document.querySelectorAll('.toasts, .opsticker, .nlp-feed')) e.style.visibility = v; }, v);
  try {
    await news('hidden');
    const b64 = await page.screenshot({ type: 'jpeg', quality: 55, encoding: 'base64' });
    console.log(`=====SHOT ft-${name} BEGIN`);
    console.log(b64);
    console.log('=====SHOT END');
  } catch (e) {
    console.log(`(no picture for ${name}: ${e.message})`);
  }
  await news('');
}

async function check(name, fn) {
  const t0 = Date.now();
  try {
    const note = await fn();
    results.push([name, true, note || '']);
    console.log(`PASS  ${name}${note ? '  · ' + note : ''}  (${Date.now() - t0} ms)`);
  } catch (e) {
    results.push([name, false, e.message]);
    console.log(`FAIL  ${name}  · ${e.message}`);
  }
}

// Waits until fn() in the page returns something truthy.
async function until(fn, arg, ms = 10000, what = 'condition') {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await page.evaluate(fn, arg).catch(() => null);
    if (v) return v;
    await sleep(250);
  }
  throw new Error(`timed out waiting for ${what}`);
}

// Waits until the close-up's "Loading 3D map · n of m" line has stayed away (or turned
// into a note that some pieces aren't available) for `settle` ms, at most `ms` in all.
// Says how it ended, for the log; never throws, since a slow map server isn't a page fault.
async function mapLoaded(ms = 60000, settle = 2000) {
  const t0 = Date.now();
  let since = 0;
  let last = '';
  while (Date.now() - t0 < ms) {
    last = await page.evaluate(() => {
      const l = document.querySelector('.load3d');
      return l && !l.classList.contains('hidden') ? l.textContent.trim() : '';
    }).catch(() => '');
    if (/^Loading 3D map/i.test(last)) since = 0;
    else if (!since) since = Date.now();
    else if (Date.now() - since >= settle) return `3D map ready in ${((Date.now() - t0) / 1000).toFixed(1)} s${last ? ' (' + last + ')' : ''}`;
    await sleep(250);
  }
  return `3D map still loading after ${ms / 1000} s (${last})`;
}

const q = (sel) => page.evaluate((s) => !!document.querySelector(s), sel);
const shown = (sel) => page.evaluate((s) => { const e = document.querySelector(s); return !!e && !e.classList.contains('hidden') && getComputedStyle(e).display !== 'none' && e.getClientRects().length > 0; }, sel);
const click = (sel) => page.evaluate((s) => { const e = document.querySelector(s); if (!e) throw new Error('missing ' + s); e.click(); return true; }, sel);
const tele = (k) => page.evaluate((k) => {
  for (const c of document.querySelectorAll('.tcell')) if (c.querySelector('.tk')?.textContent.trim().toUpperCase() === k) return c.querySelector('.tv')?.textContent.trim();
  return null;
}, k);
async function key(k) {
  await page.evaluate(() => document.activeElement && document.activeElement.blur && document.activeElement.blur());
  await page.keyboard.press(k);
  await sleep(300);
}
async function typeSearch(text) {
  await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.focus(); });
  await page.keyboard.type(text);
  await page.keyboard.press('Enter');
}
let freshMs = '';
async function fresh(path = '/') {
  // A blank page first, so a link that differs only after # still loads fresh.
  const t0 = Date.now();
  await page.goto('about:blank');
  const t1 = Date.now();
  await page.goto(base + path, { waitUntil: 'load', timeout: 60000 });
  const t2 = Date.now();
  await until(() => document.querySelector('.hud-root.calm'), null, 30000, 'the page to start');
  freshMs = `leave ${t1 - t0} ms, load ${t2 - t1} ms, start ${Date.now() - t2} ms`;
  await sleep(800);
}

// Start as a first-time visitor: load once, wait for the page to settle,
// then forget everything it saved.
await page.goto(base + '/?setup=0', { waitUntil: 'load', timeout: 60000 });
const startT0 = Date.now();
await until(() => document.querySelector('.hud-root.calm'), null, 30000, 'the page to start').catch(() => {});
const startMs = Date.now() - startT0;
await sleep(2500);
// The first visit of a session plays the start-up list of live feeds, then gets out of the way.
// Under a software GPU the page runs slowly, so give it a few seconds to leave.
const bootT0 = Date.now();
await until(() => !document.getElementById('boot'), null, 6000, 'the start-up to end').catch(() => {});
const firstBoot = await page.evaluate(() => {
  const b = document.getElementById('boot');
  return { seen: sessionStorage.getItem('globe.booted'), left: !b, cls: b ? b.className : '', text: b ? (b.textContent || '').replace(/\s+/g, ' ').slice(0, 120) : '' };
}).catch(() => ({}));
firstBoot.ms = Date.now() - bootT0;
await page.evaluate(() => localStorage.clear());
// The first-run setup is checked on its own near the end; the other checks start past it.
await page.evaluate(() => localStorage.setItem('globe.setup.v1', JSON.stringify({ done: true })));

await check('Page starts in the mixed look', async () => {
  await fresh();
  await until(() => document.querySelector('.hud-root.mix'), null, 15000, 'the mixed look');
  // The first-visit tip stays up for 6 s only, which a slow runner can spend on the picture below:
  // the page itself notes what the tip said while it was showing, for the check further down.
  await page.evaluate(() => {
    const look = () => { const n = document.querySelector('.mixnote'); if (n && !n.classList.contains('off') && n.textContent) window.__tip ??= n.textContent; };
    new MutationObserver(look).observe(document.querySelector('.hud-root.mix'), { subtree: true, childList: true, attributes: true, attributeFilter: ['class'] });
    look();
  });
  for (const s of ['.mixhead', '.mixtabs', '.mixhero', '.mixdock', 'input.search', '.rail']) if (!(await q(s))) throw new Error('missing ' + s);
  const t0 = Date.now();
  await shot('start');
  return `${freshMs}; picture ${Date.now() - t0} ms`;
});

await check('Start-up sequence ran once and got out of the way', async () => {
  if (firstBoot.seen !== '1') throw new Error('the start-up did not run on the first visit');
  if (!firstBoot.left) throw new Error(`the start-up screen was still up 6 s after the page started (waited ${firstBoot.ms} ms; class "${firstBoot.cls}"; says "${firstBoot.text}")`);
  if (await q('#boot')) throw new Error('the start-up screen came back on a later visit');
  return `ran on the first visit only; the first start took ${(startMs / 1000).toFixed(1)} s, the start-up left ${(firstBoot.ms / 1000).toFixed(1)} s after`;
});

await check('Command-center look: frame, edge readout, layer counts, ticker', async () => {
  for (const s of ['.hud-root.ops', '.opsframe', '.opsbar', '.opsview', '.opsstats', '.opsticker .opsti']) if (!(await q(s))) throw new Error('missing ' + s);
  const pos = await until(() => { const c = document.querySelector('.opsview .opscell span'); return c && /°[NS]/.test(c.textContent) && c.textContent; }, null, 8000, 'the view position');
  const tick = await page.evaluate(() => document.querySelector('.opsti').textContent);
  return `${pos} · ticker: ${tick.slice(0, 60)}`;
});

await check('First-visit tip shows', async () => {
  const t = await until(() => window.__tip, null, 6000, 'the tip');
  if (!/^Tip: press \?/.test(t)) throw new Error('the first note was not the tip: ' + t);
  return t;
});

await check('The page says the data is a recording, and when', async () => {
  const t = await until(() => { const c = document.querySelector('.chip.live'); return c && /^RECORDED \d{4}-\d\d-\d\d \d\d:\d\d UTC/.test(c.textContent) && c.textContent; }, null, 15000, 'the RECORDED chip');
  if (await page.evaluate(() => /SAMPLE/.test(document.body.textContent))) throw new Error('the page shows a SAMPLE mark');
  // The page clock starts at the recording's time.
  const skew = await page.evaluate((rec) => Date.now() - rec, data.recorded_at);
  if (skew < 0 || skew > 10 * 60_000) throw new Error(`page clock is ${Math.round(skew / 1000)} s from the recording`);
  return t;
});

await check('Tracking number fills in', async () => {
  const n = await until(() => { const t = document.querySelector('.mixnum')?.textContent || '–'; return t !== '–' && t; }, null, 20000, 'a number');
  const sub = await page.evaluate(() => document.querySelector('.mixsub')?.textContent);
  return `${n} (${sub})`;
});

await check('Feed status dot', async () => {
  const t = await until(() => { const f = document.querySelector('.mixfeeds'); return f && !f.classList.contains('hidden') && f.textContent; }, null, 20000, 'the feed dot');
  return t;
});

await check('Start-up and frame timing (for the log)', async () => {
  const t = await page.evaluate(async () => {
    let m = null;
    try { m = await import('/pkg/globe.js'); m.prof_report(); } catch { /* not built in */ }
    const frames = [];
    let last = performance.now();
    await new Promise((done) => {
      const end = last + 3000;
      const step = (now) => { frames.push(now - last); last = now; if (now < end) requestAnimationFrame(step); else done(); };
      requestAnimationFrame(step);
    });
    frames.sort((a, b) => a - b);
    const long = (window.__long || []).slice().sort((a, b) => b[1] - a[1]).slice(0, 8);
    const prof = m ? m.prof_report() : 'no report';
    // What the page's load event waited for: the slowest files, by when they finished.
    const nav = performance.getEntriesByType('navigation')[0] || {};
    const files = performance.getEntriesByType('resource').sort((a, b) => b.responseEnd - a.responseEnd).slice(0, 8)
      .map((r) => `${r.initiatorType} ${new URL(r.name).pathname.slice(0, 48)} ends ${Math.round(r.responseEnd)} (${Math.round(r.duration)})`);
    return { boot: window.__bootT, frame_ms: Math.round(frames[frames.length >> 1] || 0), frames: frames.length, long, prof, load: Math.round(nav.loadEventStart || 0), dcl: Math.round(nav.domContentLoadedEventEnd || 0), files, glsize: (() => { const g = document.querySelector('canvas.earth'); return g ? `${g.width}x${g.height}` : '?'; })() };
  });
  const b = t.boot || {};
  return `GL picture ${t.glsize}; page load event at ${t.load} ms (DOM ready ${t.dcl} ms, first visit ${startMs} ms to start); last files: ${t.files.join('; ')}; boot ms: health ${b.health} · wasm ${b.wasm} · start ${b.start} · calm ${b.calm} · ops ${b.ops} · ready ${b.ready}; median frame ${t.frame_ms} ms (${t.frames} frames in 3 s); longest tasks [start, ms]: ${JSON.stringify(t.long)}; app: ${timings.slice(-4).join(' | ')}; ms per frame by part: ${t.prof}`;
});

await check('Layer switch turns a layer off and on', async () => {
  const sel = '.lrow[data-key="planes"]';
  const before = await page.evaluate((s) => document.querySelector(s)?.classList.contains('on'), sel);
  await click(sel);
  await sleep(400);
  const mid = await page.evaluate((s) => document.querySelector(s)?.classList.contains('on'), sel);
  await click(sel);
  await sleep(400);
  const after = await page.evaluate((s) => document.querySelector(s)?.classList.contains('on'), sel);
  if (before === mid || before !== after) throw new Error(`on: ${before} → ${mid} → ${after}`);
});

await check('Rain radar layer: off at first, switches on, remembered', async () => {
  const on = () => page.evaluate(() => { const r = document.querySelector('.lrow[data-key="radar"]'); if (!r) throw new Error('no radar row'); return r.classList.contains('on'); });
  if (await on()) throw new Error('on before anyone asked for it');
  await click('.lrow[data-key="radar"]');
  await sleep(400);
  if (!(await on())) throw new Error('did not switch on');
  await fresh('/?setup=0');
  const kept = await on();
  await click('.lrow[data-key="radar"]');
  await sleep(400);
  if (!kept) throw new Error('forgotten after a reload');
  if (await on()) throw new Error('did not switch off');
});

await check('Undersea cables and data centers: off at first, read when switched on, a card on a click', async () => {
  const row = (k) => page.evaluate((k) => { const r = document.querySelector(`.lrow[data-key="${k}"]`); if (!r) throw new Error('no row ' + k); return { on: r.classList.contains('on'), n: r.querySelector('.lcount').textContent }; }, k);
  for (const k of ['cables', 'datacenters', 'dams']) if ((await row(k)).on) throw new Error(k + ' on before anyone asked for it');
  for (const [k, least] of [['cables', 1500], ['datacenters', 4000]]) {
    await click(`.lrow[data-key="${k}"]`);
    let n = 0;
    for (let i = 0; i < 40 && !(n >= least); i++) { await sleep(250); n = +(await row(k)).n; }
    if (!(n >= least)) throw new Error(`${k}: the row says ${n}`);
  }
  await fresh('/?setup=0#v=52.3031,4.9379,60,0,0,0&inspect=dc:n717740190');
  const text = await until(() => { const t = document.body.innerText; return /Equinix AM7/.test(t) && /OpenStreetMap contributors/i.test(t) && t.length; }, null, 10000, 'the data center card').then(() => true);
  if (!text) throw new Error('no card');
  await fresh('/?setup=0');
  for (const k of ['cables', 'datacenters']) {
    if (!(await row(k)).on) throw new Error(k + ' forgotten after a reload');
    await click(`.lrow[data-key="${k}"]`);
  }
});

await check('Wildlife layer: off at first, switches on and off', async () => {
  const sel = '.lrow[data-key="wildlife"]';
  const on = () => page.evaluate((s) => document.querySelector(s).classList.contains('on'), sel);
  if (await on()) throw new Error('on before anyone asked for it');
  await click(sel);
  await sleep(400);
  const mid = await on();
  await click(sel);
  await sleep(400);
  if (!mid || (await on())) throw new Error(`on after one click: ${mid}`);
});

await check('Airport weather and flight hazard layers: off at first, switch on and off', async () => {
  for (const k of ['metar', 'avhaz']) {
    const sel = `.lrow[data-key="${k}"]`;
    const on = () => page.evaluate((s) => document.querySelector(s).classList.contains('on'), sel);
    if (await on()) throw new Error(k + ' on before anyone asked for it');
    await click(sel);
    await sleep(400);
    const mid = await on();
    await click(sel);
    await sleep(400);
    if (!mid || (await on())) throw new Error(`${k} on after one click: ${mid}`);
  }
  // A recording has no routes: the server says so, and refuses anyone but the page.
  const post = (headers) => fetch(base + '/api/flightroute?cs=DAL1', { method: 'POST', headers }).then((r) => r.status);
  const got = [await post({}), await post({ 'x-requested-with': 'globe' })];
  if (got.join() !== '403,404') throw new Error('flight route answers: ' + got);
});

await check('Plate boundaries and the other round 14 layers: off at first, a card on a link', async () => {
  const row = (k) => page.evaluate((k) => { const r = document.querySelector(`.lrow[data-key="${k}"]`); if (!r) throw new Error('no row ' + k); return { on: r.classList.contains('on'), n: r.querySelector('.lcount').textContent }; }, k);
  for (const k of ['conflict', 'wrecks', 'outlook', 'usalerts', 'plates']) if ((await row(k)).on) throw new Error(k + ' on before anyone asked for it');
  await click('.lrow[data-key="plates"]');
  let n = 0;
  for (let i = 0; i < 40 && !(n > 1000); i++) { await sleep(250); n = +(await row('plates')).n; }
  if (!(n > 1000)) throw new Error('the row says ' + n);
  await fresh('/?setup=0#v=-54.6,0,4,0,0,0&inspect=plate:0');
  await until(() => { const t = document.body.innerText; return /PLATE BOUNDARY/i.test(t) && /Peter Bird/i.test(t) && t.length; }, null, 10000, 'the plate card');
  await fresh('/?setup=0');
  if (!(await row('plates')).on) throw new Error('forgotten after a reload');
  await click('.lrow[data-key="plates"]');
});

await check('All layers / fewer layers', async () => {
  const n0 = await page.evaluate(() => [...document.querySelectorAll('.lrow')].filter((r) => r.offsetParent).length);
  await click('.mixmore');
  await sleep(300);
  const n1 = await page.evaluate(() => [...document.querySelectorAll('.lrow')].filter((r) => r.offsetParent).length);
  await click('.mixmore');
  await sleep(300);
  if (n1 === n0) throw new Error(`still ${n0} rows`);
  return `${n0} → ${n1} rows`;
});

await check('Fly to a place (Tokyo)', async () => {
  const c0 = await page.evaluate(() => document.querySelector('.coords')?.textContent);
  await typeSearch('Tokyo');
  await until((c0) => { const c = document.querySelector('.coords')?.textContent; return c && c !== c0 && c; }, c0, 10000, 'the view to move');
  // Then it should land on Tokyo (35.7° N, 139.7° E).
  const c1 = await until(() => { const c = document.querySelector('.coords')?.textContent || ''; return /3[56]\.\d+°N 139\.\d+°E/.test(c) && c; }, null, 8000, 'the view to reach Tokyo');
  await sleep(400);
  await shot('tokyo');
  return c1;
});

await check('Recent searches remember Tokyo', async () => {
  await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.blur(); s.focus(); });
  const t = await until(() => { const r = document.querySelector('.mixrecent'); return r && !r.classList.contains('hidden') && r.textContent; }, null, 3000, 'the recent list');
  if (!/Tokyo/.test(t)) throw new Error('list: ' + t);
  await page.evaluate(() => document.querySelector('input.search').blur());
});

await check('Fly-to shows the ACQUIRING line', async () => {
  await typeSearch('London');
  const t = await until(() => { const a = document.querySelector('.acquire'); return a && !a.classList.contains('hidden') && /ACQUIRING|ON TARGET/.test(a.textContent) && a.textContent; }, null, 5000, 'the ACQUIRING line');
  await sleep(300);
  await shot('acquire');
  await until(() => document.querySelector('.acquire')?.classList.contains('hidden'), null, 8000, 'the line to go');
  return t;
});

await check('Place search shows results', async () => {
  await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.focus(); });
  await page.keyboard.type('Paris');
  const n = await until(() => document.querySelectorAll('.results > *').length, null, 6000, 'results');
  await shot('results');
  await page.keyboard.press('Escape');
  await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.blur(); });
  return `${n} results`;
});

await check('Ask a question', async () => {
  await typeSearch('how many people live in Japan');
  const t = await until(() => { const a = document.querySelector('.answer'); return a && !a.classList.contains('hidden') && a.textContent; }, null, 10000, 'an answer');
  await shot('ask');
  await page.evaluate(() => document.querySelector('[data-act="close-answer"]')?.click());
  return t.slice(0, 120);
});

// The page's own request is answered here with what /api/places makes of a real Photon answer
// (geocode.rs tests hold it), so this check doesn't depend on, or bother, the outside service.
await check('Address search: only on Enter, says it went online, credits OpenStreetMap, switch works', async () => {
  await page.evaluate(() => {
    window.__places = [];
    window.__fetch0 = window.fetch;
    window.fetch = async function (r, ...rest) {
      if (!/\/api\/places$/.test(r?.url || String(r))) return window.__fetch0.call(window, r, ...rest);
      window.__places.push(await r.clone().json());
      await new Promise((ok) => setTimeout(ok, 1200));
      return new Response(JSON.stringify({ source: 'x', hits: [
        { name: 'Empire State Building', sub: '350 5th Avenue, Manhattan, New York, United States', lat: 40.7484421, lon: -73.9856589, zoom: 9000 },
        { name: 'WNEW-FM (New York)', sub: '350 5th Avenue, Manhattan, New York, United States', lat: 40.7484311, lon: -73.9856903, zoom: 9000 },
      ] }), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  });
  const asked = () => page.evaluate(() => window.__places.length);
  const says = (re, what) => until((src) => { const a = document.querySelector('.answer'); return a && !a.classList.contains('hidden') && new RegExp(src).test(a.textContent) && a.textContent; }, re, 10000, what);
  try {
    // A place the built-in list has stays off the network.
    await typeSearch('fly to Oslo');
    await says('Flying to Oslo', 'the Oslo answer');
    await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.focus(); });
    await page.keyboard.type('fly to 350 5th Ave, New York');
    await sleep(600);
    if (await asked()) throw new Error('looked up while typing');
    await page.keyboard.press('Enter');
    await says('Searching online', 'the note that it goes online');
    const t = await says('Found online.*Empire State Building', 'the result');
    if (!/OPENSTREETMAP CONTRIBUTORS/i.test(t)) throw new Error('no credit: ' + t);
    const sent = await page.evaluate(() => JSON.stringify(window.__places));
    if (sent !== '[{"q":"350 5th ave, new york"}]') throw new Error('sent ' + sent);
    await until(() => /40\.7\d*°N 73\.9\d*°W/.test(document.querySelector('.coords')?.textContent || ''), null, 12000, 'the view to arrive');
    await shot('places');
    // The other match, then a plain word: offered, not sent by itself.
    await page.evaluate(() => document.querySelectorAll('.results > *')[1].click());
    await says('Flying to WNEW-FM', 'the second match');
    await typeSearch('zzqxwv');
    await says('look it up as a place online', 'the offer');
    if ((await asked()) !== 1) throw new Error('a plain word was sent without a press');
    // Spoken words and the assistant's commands stay on this computer.
    for (const spoken of [true, false]) {
      await page.evaluate(async (sp) => {
        const m = await import('/pkg/globe.js');
        if (!m.assistant_command(`fly to ${sp ? 7 : 9} Nowhere Street, Oslo`, sp)) throw new Error('not run as a command');
      }, spoken);
      await says(`couldn't find "${spoken ? 7 : 9} nowhere street.*Type it in the search bar`, 'the note that it stays offline');
      await sleep(300);
      if ((await asked()) !== 1) throw new Error((spoken ? 'spoken words' : "the assistant's command") + ' went online');
    }
    // Switched off in the menu: nothing is sent.
    await page.evaluate(() => document.querySelector('.menu .placeswitch').click());
    if (!/: off/.test(await page.evaluate(() => document.querySelector('.menu .placeswitch').textContent))) throw new Error('the switch does not say off');
    await typeSearch('fly to 350 5th Ave, New York');
    await says('Online place search is off', 'the off note');
    if ((await asked()) !== 1) throw new Error('sent while switched off');
    await shot('places-off');
    await page.evaluate(() => document.querySelector('[data-talk="place-go"]').click());
    await says('Found online', 'the result after turning it on');
    if (!/: on/.test(await page.evaluate(() => document.querySelector('.menu .placeswitch').textContent))) throw new Error('the switch does not say on');
  } finally {
    await page.evaluate(() => { window.fetch = window.__fetch0; document.querySelector('[data-act="close-answer"]')?.click(); });
    // Back out to the whole globe, where the checks after this one start.
    await key('r');
    await sleep(4000);
  }
  return 'one lookup for one Enter';
});

await check('Menu opens with M and closes', async () => {
  await key('m');
  if (!(await shown('.menu'))) throw new Error('menu did not open');
  await shot('menu');
  await key('m');
  if (await shown('.menu')) throw new Error('menu did not close');
});

await check('Shortcuts sheet (?)', async () => {
  await key('?');
  if (!(await shown('.mixkeys'))) throw new Error('did not open');
  await shot('keys');
  await key('Escape');
  if (await shown('.mixkeys')) throw new Error('did not close');
});

await check('Clean view (H)', async () => {
  await key('h');
  if (!(await q('.hud-root.clean'))) throw new Error('did not hide');
  await shot('clean');
  await key('h');
  if (await q('.hud-root.clean')) throw new Error('did not come back');
});

await check('Zoom in and out', async () => {
  const z0 = await tele('ZOOM');
  await key('=');
  await key('=');
  await sleep(1200);
  const z1 = await tele('ZOOM');
  await key('-');
  await sleep(1200);
  const z2 = await tele('ZOOM');
  if (z0 === z1 && z1 === z2) throw new Error(`zoom stayed ${z0}`);
  return `${z0} → ${z1} → ${z2}`;
});

await check('Rail zoom buttons', async () => {
  const z0 = await tele('ZOOM');
  await page.evaluate(() => [...document.querySelectorAll('.rail button')].find((b) => b.textContent.trim() === '+')?.click());
  await sleep(1200);
  const z1 = await tele('ZOOM');
  if (z0 === z1) throw new Error(`zoom stayed ${z0}`);
  return `${z0} → ${z1}`;
});

await check('Sensor looks (keys 2 and 1)', async () => {
  await key('2');
  await sleep(400);
  const nvg = await q('.hud-root.mode-nvg');
  await shot('nvg');
  await key('1');
  await sleep(400);
  const back = !(await q('.hud-root.mode-nvg'));
  if (!nvg || !back) throw new Error(`nvg ${nvg}, back ${back}`);
});

await check('Noir and anime looks (keys 6 and 7)', async () => {
  await key('6');
  await sleep(400);
  const noir = await q('.hud-root.mode-noir');
  await shot('noir');
  await key('7');
  await sleep(400);
  const anime = await q('.hud-root.mode-anime') && !(await q('.hud-root.mode-noir'));
  await shot('anime');
  await key('1');
  await sleep(400);
  const back = !(await q('.hud-root.mode-anime'));
  if (!noir || !anime || !back) throw new Error(`noir ${noir}, anime ${anime}, back ${back}`);
});

await check('Plane and ship sprites are served', async () => {
  const r = await page.evaluate(async () => Promise.all(['/models/plane-sprites.png', '/models/ship-sprites.png'].map(async (u) => {
    const res = await fetch(u);
    const b = await res.blob();
    return `${res.status} ${b.type} ${b.size}`;
  })));
  if (!r.every((x) => /^200 image\/png \d+/.test(x))) throw new Error(r.join(' | '));
  return r.join(' · ');
});

await check('Layers and Info panels', async () => {
  await key('i');
  await sleep(400);
  const info = await shown('.panel.right');
  await key('i');
  await sleep(300);
  return `info panel ${info ? 'opens' : 'did not show'}`;
});

for (const [k, name] of [['passes', 'Passes'], ['dossiers', 'Dossiers'], ['away', 'While away'], ['voice', 'Voice & Ask'], ['scenes', 'Scenes']]) {
  await check(`${name} drawer`, async () => {
    await click(`[data-key="${k}"]`);
    await until(() => { const d = document.querySelector('.drawer'); return d && !d.classList.contains('hidden'); }, null, 5000, 'the drawer');
    const text = await page.evaluate(() => document.querySelector('.drawer').textContent.replace(/\s+/g, ' ').slice(0, 90));
    if (k === 'voice') await shot('voice');
    await page.evaluate(() => document.querySelector('[data-act="close-drawer"]')?.click());
    await sleep(300);
    return text;
  });
}

await check('Feed health window', async () => {
  await click('.mixfeeds');
  await until(() => { const d = document.querySelector('.modal.health'); return d && !d.classList.contains('hidden'); }, null, 5000, 'feed health');
  await shot('health');
  await page.evaluate(() => document.querySelector('[data-act="close-health"]')?.click());
});

await check('Credits window', async () => {
  await click('.mixcredit');
  const t = await until(() => { const d = [...document.querySelectorAll('.modal')].find((m) => !m.classList.contains('hidden') && /Bilawal Sidhu/.test(m.textContent)); return d && 'credit shown'; }, null, 5000, 'credits');
  await page.evaluate(() => document.querySelector('[data-act="close-credits"]')?.click());
  return t;
});

await check('Bigger text switch', async () => {
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /bigger text/i.test(b.textContent))?.click());
  const on = await q('.hud-root.big');
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /bigger text/i.test(b.textContent))?.click());
  const off = !(await q('.hud-root.big'));
  if (!on || !off) throw new Error(`on ${on}, off ${off}`);
});

await check('City 3D tab', async () => {
  const z0 = await tele('ZOOM');
  await page.evaluate(() => [...document.querySelectorAll('.mixtabs button')].find((b) => /city/i.test(b.textContent))?.click());
  await sleep(3500);
  const z1 = await tele('ZOOM');
  // The picture waits for the 3D map: the "Loading 3D map" line gone (or saying what
  // isn't available) for two seconds in a row, or 60 s at most.
  const loaded = await mapLoaded(60000);
  await shot('city3d');
  if (z0 === z1) throw new Error(`zoom stayed ${z0}`);
  await key('r');
  return `${z0} → ${z1} · ${loaded}`;
});

await check('Replay tab', async () => {
  await page.evaluate(() => [...document.querySelectorAll('.mixtabs button')].find((b) => /replay/i.test(b.textContent))?.click());
  await sleep(1500);
  const chip = await page.evaluate(() => { const c = document.querySelector('.chip.replay'); return c && !c.classList.contains('hidden') ? c.textContent : ''; });
  await page.evaluate(() => [...document.querySelectorAll('.mixtabs button')].find((b) => /live/i.test(b.textContent))?.click());
  return chip ? chip : 'no replay chip (the recording has little history)';
});

await check('R leaves a 3D close-up opened from a link', async () => {
  await fresh('/#v=40.706,-74.011,8000.00,0,30.0,70.0');
  const num = (z) => parseFloat(String(z || '').replace(/[^0-9.]/g, ''));
  const z0 = await until(() => {
    for (const c of document.querySelectorAll('.tcell')) if (c.querySelector('.tk')?.textContent.trim().toUpperCase() === 'ZOOM') return c.querySelector('.tv')?.textContent.trim();
    return null;
  }, null, 15000, 'the zoom readout');
  await sleep(2500);
  await key('r');
  const t0 = Date.now();
  let z = await tele('ZOOM');
  while (num(z) > 3 && Date.now() - t0 < 15000) { await sleep(500); z = await tele('ZOOM'); }
  if (!(num(z) <= 3)) throw new Error(`zoom ${z0} → ${z} after R`);
  return `${z0} → ${z} in ${((Date.now() - t0) / 1000).toFixed(1)} s`;
});

await check('Inspect a plane from a link', async () => {
  const link = plane ? `/${at(plane)}&inspect=plane:${plane.id}` : pin ? `/${at(pin)}&inspect=event:${pin.id}` : '';
  if (!link) return 'the recording has no planes or pins to open';
  await fresh(link);
  await until(() => { const c = document.querySelector('.card'); return c && !c.classList.contains('hidden'); }, null, 15000, 'the card');
  const said = await page.evaluate(() => document.querySelector('.card').textContent);
  if (plane && !said.includes(plane.id.toUpperCase())) throw new Error('card is not for ' + plane.id + ': ' + said.slice(0, 120));
  await sleep(800);
  await shot('card');
  await page.evaluate(() => document.querySelector('.card [data-act="close"]')?.click());
  await sleep(300);
  if (await shown('.card')) throw new Error('card did not close');
  return plane ? `plane ${plane.cs || plane.id}` : `pin ${pin.title}`;
});

await check('Card and alerts keep clear of the zoom rail', async () => {
  const hits = await page.evaluate(() => {
    const r = document.querySelector('.rail')?.getBoundingClientRect();
    if (!r) return 'no rail';
    const out = [];
    for (const sel of ['.card', '.toasts > *']) {
      for (const e of document.querySelectorAll(sel)) {
        if (e.classList.contains('hidden') || !e.getClientRects().length) continue;
        const b = e.getBoundingClientRect();
        if (b.left < r.right && b.right > r.left && b.top < r.bottom && b.bottom > r.top) out.push(sel);
      }
    }
    return out.join(', ');
  });
  if (hits) throw new Error('overlaps: ' + hits);
});

const noteSays = (re, what) => until((src) => [...document.querySelectorAll('.toasts > .note')].some((t) => new RegExp(src).test(t.textContent)), re.source, 6000, what);

// The squawk rows on the card are unit-tested in crates/globe (plane_flags) and
// the emergency pin in crates/server (adsb parser); here the layer must be there,
// and a real plane in an emergency, if the recording caught one, shows its code.
await check('Plane emergency: layer, and squawk on the card', async () => {
  const row = await page.evaluate(() => [...document.querySelectorAll('.lrow')].some((r) => /Plane emergencies/i.test(r.textContent)));
  if (!row) throw new Error('no Plane emergencies layer');
  if (!trouble) return 'layer present; no plane in the recording was squawking an emergency code';
  await fresh(`/${at(trouble)}&inspect=plane:${trouble.id}`);
  await until((sq) => { const c = document.querySelector('.card'); return c && !c.classList.contains('hidden') && c.textContent.includes(sq); }, trouble.sqk, 15000, 'the squawk on the card');
  const card = await page.evaluate(() => document.querySelector('.card').textContent);
  if (!/EMERGENCY|HIJACK|RADIO FAILURE/.test(card)) throw new Error('card lacks the meaning: ' + card.slice(0, 120));
  await shot('emergency');
  await page.evaluate(() => document.querySelector('.card [data-act="close"]')?.click());
  return `${trouble.cs || trouble.id} squawking ${trouble.sqk}`;
});

// The same cells the app makes (crates/core/src/gnss.rs), counted here from the recording.
const gpsCells = () => {
  const m = new Map();
  for (const p of data.planes || []) {
    if (p.nac_p === null || p.nac_p === undefined) continue;
    const row = Math.min(59, Math.floor((p.lat + 90) / 3));
    const mid = -90 + (row + 0.5) * 3;
    const n = Math.max(1, Math.round(120 * Math.cos((mid * Math.PI) / 180)));
    const col = Math.min(n - 1, Math.floor(((p.lon + 180) / 360) * n));
    const c = m.get(`${row}-${col}`) || { lat: mid, lon: -180 + ((col + 0.5) * 360) / n, planes: 0, low: 0 };
    c.planes += 1;
    if (p.nac_p < 8) c.low += 1;
    m.set(`${row}-${col}`, c);
  }
  return [...m.values()].filter((c) => c.planes >= 5).map((c) => ({ ...c, share: Math.max(0, c.low - 1) / c.planes })).sort((a, b) => b.share - a.share || b.planes - a.planes);
};

await check('GPS interference layer: cells, count and card', async () => {
  const sent = (data.planes || []).filter((p) => p.nac_p !== null && p.nac_p !== undefined).length;
  const cells = gpsCells();
  const marked = cells.filter((c) => c.share > 0.02);
  const words = `${sent} of ${(data.planes || []).length} planes report an accuracy; ${cells.length} cells with 5 or more; ${marked.length} marked`;
  if (!cells.length) return words;
  const c = cells[0];
  await fresh(`/#v=${c.lat.toFixed(3)},${c.lon.toFixed(3)},8.00,0,0.0,0.0`);
  const n = await until(() => document.querySelector('.lrow[data-key="gnss"] .lcount')?.textContent, null, 15000, 'the count');
  if (Number(n) !== marked.length) throw new Error(`the layer counts ${n} marked cells; ${words}`);
  await sleep(2500);
  await shot('gps-interference');
  if (!marked.length) return words;
  // Click inside the cell where no plane or pin is, and read the card.
  let card = '';
  for (const [dx, dy] of [[0, 25], [30, 30], [-30, 30], [30, -30], [-30, -30], [45, 0], [-45, 0]]) {
    const g = await page.evaluate(() => { const r = document.querySelector('canvas.overlay').getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
    await page.mouse.click(g[0] + dx, g[1] + dy);
    await sleep(500);
    card = await page.evaluate(() => { const e = document.querySelector('.card'); return e && !e.classList.contains('hidden') ? e.textContent : ''; });
    if (/GPS INTERFERENCE/.test(card)) break;
  }
  if (!/GPS INTERFERENCE · ESTIMATE/.test(card)) throw new Error('no estimate card for the marked cell: ' + card.slice(0, 120));
  if (!card.includes(`${c.low} of ${c.planes} planes`)) throw new Error(`the card does not say ${c.low} of ${c.planes}: ` + card.slice(0, 200));
  if (!/adsb\.lol/i.test(card)) throw new Error('the card names no source: ' + card);
  await shot('gps-interference-card');
  await page.evaluate(() => document.querySelector('.card [data-act="close"]')?.click());
  return `${words}; worst cell ${c.low} of ${c.planes}`;
});

await check('Military flights only: hides the rest, remembered, and off again', async () => {
  const mil = (data.planes || []).filter((p) => p.mil).length;
  const total = (data.planes || []).length;
  const sel = '.lfilter[data-key="mil-only"]';
  const st = () => page.evaluate((s) => ({ on: document.querySelector(s).classList.contains('on'), mil: document.querySelector(s + ' .lcount').textContent, planes: document.querySelector('.lrow[data-key="planes"] .lcount').textContent }), sel);
  const want = async (on, planes, when) => {
    await until((s) => document.querySelector(s + ' .lcount')?.textContent, sel, 15000, 'the military count');
    const s = await st();
    if (s.on !== on || Number(s.mil) !== mil || Number(s.planes) !== planes) throw new Error(`${when}: ${JSON.stringify(s)}, expected on ${on}, ${planes} planes, ${mil} military`);
  };
  const one = (data.planes || []).find((p) => p.mil) || { lat: 45, lon: 5 };
  const view = `/#v=${one.lat.toFixed(3)},${one.lon.toFixed(3)},6.00,0,0.0,0.0`;
  await fresh(view);
  await want(false, total, 'at the start');
  await click('.mixmore');
  await click(sel);
  await sleep(800);
  await want(true, mil, 'switched on');
  // The side panel counts every plane, and says so while the globe shows fewer.
  if (await page.evaluate(() => !!document.querySelector('.nlpanel.open'))) {
    await until(() => document.querySelector('.nlpanel.open .nlp-stat[data-stat="planes"] .nlp-sk')?.textContent === 'All airborne', null, 5000, 'the "All airborne" label');
  }
  await page.evaluate((s) => document.querySelector(s).scrollIntoView({ block: 'center' }), sel);
  await sleep(300);
  await shot('military-only');
  await fresh(view);
  await want(true, mil, 'after a reload');
  await click(sel);
  await sleep(300);
  await want(false, total, 'switched off');
  return `${mil} of ${total} planes flagged military`;
});

await check('Measure distance (X and two clicks)', async () => {
  const vp = page.viewport();
  const [cx, cy] = [vp.width / 2, vp.height / 2];
  await key('x');
  await noteSays(/MEASURE/, 'the measure note');
  await page.mouse.click(cx - 160, cy + 40);
  await sleep(300);
  await page.mouse.click(cx + 160, cy - 40);
  const t = await noteSays(/KM \(.*MI\) · HEADING \d+° [A-Z]+/, 'the distance note');
  await sleep(300);
  await shot('measure');
  await key('x');
  const said = await page.evaluate(() => [...document.querySelectorAll('.toasts > .note')].map((n) => n.textContent).find((x) => /HEADING/.test(x)));
  return said || String(t);
});

// Drawing on the globe. The list as saved in the browser, and the words on the bar.
const drawn = () => page.evaluate(() => { const t = localStorage.getItem('gd_draw'); return t ? JSON.parse(t).features : []; });
const barSays = (re, what) => until((src) => { const b = document.querySelector('.drawbar:not(.hidden) .drawtext'); return b && new RegExp(src).test(b.textContent) && b.textContent; }, re.source, 6000, what);
const inDraw = (act) => click(`.drawpane [data-draw="${act}"]`);
async function wantDrawn(n, when) {
  const got = (await drawn()).length;
  if (got !== n) throw new Error(`${when}: ${got} drawings saved, expected ${n}`);
}

await check('Draw a line, an area and a named pin (K), with undo', async () => {
  await fresh('/?setup=0#v=46.500,8.000,8.00,0,0.0,0.0');
  const vp = page.viewport();
  const [cx, cy] = [vp.width / 2, vp.height / 2];
  const at = async (dx, dy) => { await page.mouse.click(cx + dx, cy + dy); await sleep(250); };
  await key('k');
  await until(() => document.querySelector('.drawer:not(.hidden) .drawpane'), null, 5000, 'the draw panel');
  await inDraw('line');
  await barSays(/^Line · click where it starts/, 'the line tool');
  // Left of the alerts, which can sit over the globe and take a click.
  await at(-420, 120);
  await at(-340, -60);
  await at(-260, 60);
  await barSays(/^Line · 3 points · [\d,]+ km \([\d,]+ mi\)$/, 'the length of three points');
  await key('Backspace');
  await barSays(/^Line · 2 points/, 'undo to take a point back');
  await at(-220, 110);
  const line = await barSays(/^Line · 3 points/, 'the third point again');
  await key('Enter');
  await wantDrawn(1, 'after the line');
  await key('Escape');
  if (await shown('.drawbar')) throw new Error('Esc did not put the tool away');
  await key('k');
  await inDraw('area');
  await at(-180, 90);
  await at(-10, 100);
  await at(0, -80);
  await at(-160, -100);
  const area = await barSays(/^Area · 4 points · [\d,]+ km² \([\d,]+ mi²\) · [\d,]+ km \([\d,]+ mi\) round the edge$/, 'the area of four corners');
  await shot('draw-area-open');
  const onCounts = await page.evaluate(() => {
    const [a, b] = ['.drawbar', '.opsstats'].map((s) => document.querySelector(s)?.getBoundingClientRect());
    return a && b && b.width > 0 && a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
  });
  if (onCounts) throw new Error('the drawing bar covers the counts');
  await click('.drawbar [data-draw="finish"]');
  await wantDrawn(2, 'after the area');
  await click('.drawbar [data-draw="stop"]');
  await until(() => document.querySelector('.drawer:not(.hidden) .drawpane'), null, 5000, 'the panel after DONE');
  await inDraw('pin');
  // A name with page code in it has to stay plain words.
  await page.click('.drawbar .drawname');
  await page.keyboard.type('Camp <b>one</b>');
  await page.keyboard.press('Enter');
  // A double click makes one pin, and doesn't zoom in.
  await page.mouse.click(cx - 90, cy - 170, { count: 2 });
  await sleep(400);
  await wantDrawn(3, 'after a double click for the pin');
  await click('.drawbar [data-draw="stop"]');
  await sleep(400);
  const list = await page.evaluate(() => ({ names: [...document.querySelectorAll('.drawpane .crow .drawname')].map((i) => i.value), code: !!document.querySelector('.drawer b, .toasts b, .drawbar b') }));
  if (list.names.join('|') !== 'Camp <b>one</b>|Area 1|Line 1' || list.code) throw new Error('the list says ' + JSON.stringify(list));
  await shot('draw');
  // The saved line's length matches the sum of its own points.
  const f = (await drawn())[0];
  const rad = Math.PI / 180;
  const km = f.geometry.coordinates.slice(1).reduce((sum, [lo, la], i) => {
    const [lo0, la0] = f.geometry.coordinates[i];
    return sum + 6371 * Math.acos(Math.min(1, Math.sin(la * rad) * Math.sin(la0 * rad) + Math.cos(la * rad) * Math.cos(la0 * rad) * Math.cos((lo - lo0) * rad)));
  }, 0);
  if (Math.abs(km - f.properties.length_km) > 0.5) throw new Error(`the line says ${f.properties.length_km} km, its points say ${km}`);
  return `${line} · ${area}`;
});

await check('Drawings: kept after a reload, renamed, exported, cleared, undone, imported', async () => {
  await fresh('/?setup=0#v=46.500,8.000,8.00,0,0.0,0.0');
  await click('[data-key="draw"]');
  await until(() => document.querySelectorAll('.drawpane .crow').length === 3, null, 5000, 'the three drawings after a reload');
  await page.click('.drawpane .crow .drawname', { clickCount: 3 });
  await page.keyboard.type('Base camp');
  await page.keyboard.press('Enter');
  await sleep(300);
  if ((await drawn())[2].properties.name !== 'Base camp') throw new Error('the new name was not saved');
  // Export: read the file the page hands to the browser.
  await page.evaluate(() => {
    const make = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (b) => { b.text().then((t) => { window.__export = t; }); return make(b); };
  });
  await inDraw('export');
  const text = await until(() => window.__export, null, 5000, 'the exported file');
  const file = JSON.parse(text);
  const kinds = file.features.map((f) => f.geometry.type).join(' ');
  if (file.type !== 'FeatureCollection' || kinds !== 'LineString Polygon Point') throw new Error('the file holds ' + kinds);
  await inDraw('clear');
  await sleep(300);
  await wantDrawn(0, 'after CLEAR ALL');
  await inDraw('undo');
  await sleep(300);
  await wantDrawn(3, 'after undoing the clear');
  await inDraw('clear');
  // Import the same file, and one that isn't GeoJSON.
  const dir = mkdtempSync(join(tmpdir(), 'draw-'));
  const give = async (name, body) => {
    writeFileSync(join(dir, name), body);
    await (await page.$('.drawpane .drawfile')).uploadFile(join(dir, name));
  };
  await give('bad.geojson', '{"hello":1}');
  await noteSays(/ISN'T GEOJSON/, 'the note about a wrong file');
  await give('good.geojson', text);
  await noteSays(/3 DRAWINGS IMPORTED/, 'the import note');
  const back = await drawn();
  if (JSON.stringify(back) !== JSON.stringify(file.features)) throw new Error('the import differs from the export');
  // Another tab adds a pin: it shows here, and the next save here keeps it. A plain file
  // from the same address is enough of a tab, and quick.
  const other = await page.browser().newPage();
  try {
    await other.goto(base + '/styles.css');
    await other.evaluate(() => {
      const f = JSON.parse(localStorage.getItem('gd_draw'));
      f.features.push({ type: 'Feature', properties: { name: 'Other tab' }, geometry: { type: 'Point', coordinates: [9, 46] } });
      localStorage.setItem('gd_draw', JSON.stringify(f));
    });
  } finally {
    await other.close();
  }
  await page.bringToFront();
  await until(() => document.querySelector('.drawpane .crow .drawname')?.value === 'Other tab', null, 5000, 'the pin from the other tab');
  await click('.drawpane .crow:last-of-type [data-draw="del"]');
  await sleep(300);
  if (!(await drawn()).some((f) => f.properties.name === 'Other tab')) throw new Error("a save here wrote over the other tab's pin");
  await inDraw('undo');
  await inDraw('undo');
  await sleep(300);
  await wantDrawn(3, 'after undoing the delete and the other tab');
  await page.evaluate(() => document.querySelector('[data-act="close-drawer"]')?.click());
  return `${kinds} · ${text.length} bytes`;
});

await check('Drawing on a phone: the bar fits and the globe stays clear', async () => {
  try {
    await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
    await fresh('/?setup=0#v=46.500,8.000,6.00,0,0.0,0.0');
    await click('[data-key="draw"]');
    await inDraw('area');
    if (await shown('.drawer')) throw new Error('the panel still covers the globe');
    for (const [x, y] of [[120, 330], [240, 340], [230, 460]]) { await page.touchscreen.tap(x, y); await sleep(600); }
    const t = await barSays(/^Area · 3 points/, 'three taps');
    const r = await page.evaluate(() => { const b = document.querySelector('.drawbar').getBoundingClientRect(); return [b.left, b.right, b.top, b.bottom].map(Math.round); });
    await shot('draw-phone');
    if (r[0] < 0 || r[1] > 390) throw new Error('the bar runs off the screen: ' + r);
    await key('Escape');
    await key('Escape');
    await wantDrawn(3, 'after dropping the unfinished area');
    return t;
  } finally {
    await page.setViewport({ width: 1600, height: 900 });
    await fresh('/');
  }
});

await check('KML and GPX in, counting inside an area and inside borders', async () => {
  const before = (await drawn()).length;
  await fresh('/?setup=0#v=47.500,10.000,4.00,0,0.0,0.0');
  await click('[data-key="draw"]');
  await until(() => document.querySelector('.drawer:not(.hidden) .drawpane'), null, 5000, 'the draw panel');
  const dir = mkdtempSync(join(tmpdir(), 'geo-'));
  const give = async (name, body) => {
    writeFileSync(join(dir, name), body);
    await (await page.$('.drawpane .drawfile')).uploadFile(join(dir, name));
  };
  await give('trap.kml', '<!DOCTYPE kml [<!ENTITY a "b">]><kml/>');
  await noteSays(/DOCUMENT TYPE/, 'the note about a document type');
  await give('area.kml', `<?xml version="1.0"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document><Placemark><name>Test &lt;b&gt;box&lt;/b&gt;</name><Polygon><outerBoundaryIs><LinearRing><coordinates>
    5,45,0 15,45,0 15,53,0 5,53,0 5,45,0</coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark></Document></kml>`);
  await noteSays(/1 DRAWING IMPORTED/, 'the KML import');
  await give('walk.gpx', '<gpx version="1.1"><wpt lat="46.6" lon="8.4"><name>Pass</name></wpt><trk><name>Walk</name><trkseg><trkpt lat="46.5" lon="8"/><trkpt lat="47.5" lon="9"/><trkpt lat="48" lon="11"/></trkseg></trk></gpx>');
  await noteSays(/2 DRAWINGS IMPORTED/, 'the GPX import');
  const got = (await drawn()).slice(before).map((f) => `${f.geometry.type} ${f.properties.name}`).join(' | ');
  if (got !== 'Polygon Test <b>box</b> | Point Pass | LineString Walk') throw new Error('the files gave ' + got);
  const answer = (re, what) => until((src) => { const a = document.querySelector('.answer:not(.hidden) .atext'); return a && new RegExp(src).test(a.textContent) && a.textContent; }, re.source, 15000, what);
  await click('.drawpane [data-draw="count"]');
  const inBox = await answer(/^Inside "Test <b>box<\/b>" right now: /, 'the counts inside the area');
  await shot('count-area');
  // On a phone the list makes way for the answer.
  await page.setViewport({ width: 390, height: 844 });
  await fresh('/?setup=0#v=47.500,10.000,4.00,0,0.0,0.0');
  await click('[data-key="draw"]');
  await until(() => document.querySelector('.drawer:not(.hidden) .drawpane'), null, 5000, 'the draw panel on a phone');
  await click('.drawpane [data-draw="count"]');
  await sleep(800);
  const over = await page.evaluate(() => { const r = document.querySelector('.answer').getBoundingClientRect(); const e = document.elementFromPoint((r.left + r.right) / 2, r.top + 24); return e?.closest('.answer') && r.left >= 0 && r.right <= 390 ? '' : `${e?.className} is there; the answer is ${Math.round(r.left)} to ${Math.round(r.right)}, from ${Math.round(r.top)} down`; });
  await shot('count-area-phone');
  await page.setViewport({ width: 1600, height: 900 });
  await fresh('/?setup=0#v=47.500,10.000,4.00,0,0.0,0.0');
  if (over) throw new Error('on a phone the counts are covered or run off the screen: ' + over);
  await page.evaluate(() => document.querySelector('[data-act="close-drawer"]')?.click());
  // The same count worked out here from the border file.
  const planes = (data.planes || []).map((p) => [p.lon * 100, p.lat * 100]);
  const want = await page.evaluate(async (planes) => {
    const line = (await (await fetch('/data/regions.txt')).text()).split('\n').find((l) => l.startsWith('Germany|'));
    const rings = line.split('|')[3].split(';').map((r) => { let x = 0, y = 0; const n = r.split(' ').map(Number), out = []; for (let i = 0; i < n.length; i += 2) out.push([x += n[i], y += n[i + 1]]); return out; });
    const inside = ([x, y]) => rings.reduce((hit, r) => r.reduce((h, [ax, ay], i) => { const [bx, by] = r[(i + 1) % r.length]; return (ay > y) !== (by > y) && x < ((bx - ax) * (y - ay)) / (by - ay) + ax ? !h : h; }, hit), false);
    return planes.filter(inside).length;
  }, planes);
  await typeSearch('how many planes in Germany');
  let said = await answer(/in Germany right now|feed isn't loaded/, 'the count in Germany');
  if (!/isn't loaded/.test(said) && !said.startsWith(want.toLocaleString('en-US') + ' plane')) throw new Error(`${want} planes by the border file, but: ${said}`);
  await sleep(2500);
  await shot('count-germany');
  await typeSearch('how many planes in Oslo');
  const near = await answer(/of Oslo right now|feed isn't loaded/, 'a city is counted around');
  await page.evaluate(() => { document.querySelector('[data-act="close-answer"]')?.click(); document.querySelector('[data-act="close-drawer"]')?.click(); });
  // The later checks look for the drawings made before this one.
  await page.evaluate((n) => { const f = JSON.parse(localStorage.getItem('gd_draw')); f.features.length = n; localStorage.setItem('gd_draw', JSON.stringify(f)); }, before);
  await fresh('/');
  await wantDrawn(before, 'after taking the imports away');
  return `${inBox} · ${said} · ${near}`;
});

await check('Follow a random plane (G)', async () => {
  if (!(data.planes || []).length) return 'the recording has no planes to follow';
  await key('g');
  await noteSays(/LOCKED ON/, 'the lock-on note');
  await sleep(1500);
  await shot('lock');
  // F lets go of the lock, and F again locks back on.
  await key('f');
  await noteSays(/LOCK RELEASED/, 'the release note');
  await key('f');
  await noteSays(/LOCKED ON/, 'the lock-on note again');
  await key('Escape');
});

await check('Radar scope beside a locked plane', async () => {
  if (!(data.planes || []).length) return 'the recording has no planes to follow';
  await key('g');
  await noteSays(/LOCKED ON/, 'the lock-on note');
  await until(() => { const e = document.querySelector('.gevradar'); return e && !e.classList.contains('hidden') && e.width > 10; }, null, 6000, 'the radar scope');
  await sleep(800);
  await shot('radar');
  await key('f');
  await noteSays(/LOCK RELEASED/, 'the release note');
  await until(() => document.querySelector('.gevradar.hidden'), null, 6000, 'the radar to go when the lock ends');
});

await check('Cursor point, frame rate (`) and copy (P)', async () => {
  await until(() => document.querySelector('.gevcursor'), null, 8000, 'the cursor cell');
  await page.mouse.move(Math.round(page.viewport().width / 2), Math.round(page.viewport().height / 2));
  const pt = await until(() => { const v = document.querySelector('.gevcursor span')?.textContent || ''; return /^-?\d+\.\d{5}, -?\d+\.\d{5}$/.test(v) && v; }, null, 6000, 'a point under the pointer');
  await key('`');
  const fps = await until(() => { const e = document.querySelector('.gevfps'); return e && !e.classList.contains('hidden') && /FPS/.test(e.textContent) && e.textContent; }, null, 4000, 'the frame rate');
  await key('`');
  if (!(await q('.gevfps.hidden'))) throw new Error('the frame rate did not go away');
  await key('p');
  await noteSays(/COPIED|\d+\.\d{5}/, 'the copy note');
  return `${pt} · ${fps}`;
});

async function shiftN() {
  await page.evaluate(() => document.activeElement && document.activeElement.blur && document.activeElement.blur());
  await page.keyboard.down('Shift');
  await page.keyboard.press('N');
  await page.keyboard.up('Shift');
  await sleep(300);
}

await check('Orbit (O) and north lock (Shift+N)', async () => {
  await key('o');
  await noteSays(/ORBIT ON|ORBIT IS OFF WHILE REDUCE MOTION/, 'the orbit note');
  const orbit = await shown('.gevchip:not(.hidden)');
  await key('o');
  await noteSays(/ORBIT OFF|ORBIT IS OFF WHILE REDUCE MOTION/, 'the orbit-off note');
  await shiftN();
  await noteSays(/NORTH LOCK ON/, 'the north lock note');
  await shiftN();
  await noteSays(/NORTH LOCK OFF/, 'the north lock off note');
  if (await shown('.gevchip:not(.hidden)')) throw new Error('a camera chip stayed up');
  return `orbit chip ${orbit ? 'shown' : 'not shown'}`;
});

await check('Wall mode (W) and back', async () => {
  await key('w');
  if (!(await q('.hud-root.wall.clean'))) throw new Error('wall mode did not start');
  await key('w');
  if (await q('.hud-root.wall') || await q('.hud-root.clean')) throw new Error('wall mode did not stop');
});

await check('Sound switch (off by default)', async () => {
  const b = '[data-key="mute"]';
  const t0 = await page.evaluate((s) => document.querySelector(s)?.textContent, b);
  if (!/SOUND OFF/.test(t0 || '')) throw new Error('sound starts as ' + t0);
  await click(b);
  const t1 = await page.evaluate((s) => document.querySelector(s)?.textContent, b);
  await click(b);
  const t2 = await page.evaluate((s) => document.querySelector(s)?.textContent, b);
  if (!/SOUND ON/.test(t1) || !/SOUND OFF/.test(t2)) throw new Error(`${t0} → ${t1} → ${t2}`);
  return `${t0} → ${t1} → ${t2}`;
});

await check('Reduce effects switch', async () => {
  const btn = () => page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /reduce effects/i.test(b.textContent))?.click());
  await btn();
  const on = await page.evaluate(() => document.body.classList.contains('fxlow'));
  await btn();
  const off = !(await page.evaluate(() => document.body.classList.contains('fxlow')));
  if (!on || !off) throw new Error(`on ${on}, off ${off}`);
});

await check('Saved file download works', async () => {
  const [s, f] = await page.evaluate(async () => { const r = await fetch('/api/export'); return [r.status, await r.json()]; });
  if (s !== 200) throw new Error('status ' + s);
  // It is made to be shared: no home, and nothing that points at it.
  const near = f.data.events.concat(f.history.events.map((x) => x.event)).filter((e) => e.home).length;
  if (f.data.home.name || f.data.home.lat || f.data.home.lon || f.data.passes.length || f.data.pois.length || near) throw new Error('the file says where home is');
  return `${f.data.events.length} pins, no home`;
});

await check('Classic look switch and back', async () => {
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /classic look/i.test(b.textContent))?.click());
  await until(() => document.querySelector('.hud-root.calm') && !document.querySelector('.hud-root.mix'), null, 20000, 'the classic look');
  await sleep(600);
  await shot('classic');
  const onRail = await page.evaluate(() => {
    const r = document.querySelector('.rail')?.getBoundingClientRect();
    if (!r) return '';
    return [...document.querySelectorAll('.toasts > *')].filter((e) => {
      const b = e.getBoundingClientRect();
      return e.getClientRects().length && b.left < r.right && b.right > r.left && b.top < r.bottom && b.bottom > r.top;
    }).length;
  });
  if (onRail) throw new Error(`${onRail} alert(s) under the zoom rail in the classic look`);
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /new look/i.test(b.textContent))?.click());
  await until(() => document.querySelector('.hud-root.mix'), null, 20000, 'the new look again');
});

await check('Glass look switch and back', async () => {
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /glass look/i.test(b.textContent))?.click());
  await until(() => document.querySelector('.hud-root.mix') && !document.querySelector('.hud-root.ops'), null, 20000, 'the glass look');
  await sleep(600);
  await shot('glass');
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /command look/i.test(b.textContent))?.click());
  await until(() => document.querySelector('.hud-root.ops'), null, 20000, 'the command look again');
});

await check('First-run setup opens on a first visit, Skip closes it for good', async () => {
  await page.evaluate(() => localStorage.removeItem('globe.setup.v1'));
  await fresh();
  await until(() => document.querySelector('.gsetup .gsbox'), null, 15000, 'the setup to open');
  const t = await page.evaluate(() => [document.querySelector('.gstitle').textContent, document.querySelectorAll('.gsdots i').length]);
  if (t[0] !== 'HOME BASE' || t[1] !== 4) throw new Error('opened as ' + t.join(' / '));
  await shot('setup');
  await click('.gsskip');
  await until(() => !document.querySelector('.gsetup'), null, 5000, 'the setup to close');
  const done = await page.evaluate(() => JSON.parse(localStorage.getItem('globe.setup.v1') || '{}').done);
  if (!done) throw new Error('skipping did not remember');
  await fresh();
  await sleep(1500);
  if (await q('.gsetup')) throw new Error('the setup came back after it was skipped');
  await fresh('/?setup=0');
  return 'opened once, then stayed closed';
});

await check('Setup: home by search, layers, look and sound, extras, then forget', async () => {
  const before = await page.evaluate(async () => (await (await fetch('/api/settings')).json()));
  if (!before.server) throw new Error('/api/settings did not answer');
  // Opened from the menu, the way a person would later.
  await page.evaluate(() => document.querySelector('.setupbtn').click());
  await until(() => document.querySelector('.gsetup .gsinput'), null, 8000, 'the setup from the menu');
  await page.type('.gsinput', 'Tokyo');
  await until(() => document.querySelector('.gsresult'), null, 5000, 'place results');
  await click('.gsresult');
  await until(() => /HOME SAVED/.test(document.querySelector('.gsstatus')?.textContent || ''), null, 8000, 'the home to save');
  const s = await page.evaluate(async () => (await (await fetch('/api/settings')).json()));
  if (!/Tokyo/i.test(s.home.name) || Math.abs(s.home.lat - 35.7) > 1 || !s.saved) throw new Error('saved ' + JSON.stringify(s.home));
  const g = await page.evaluate(async () => (await (await fetch('/api/globe')).json()).home);
  if (Math.abs(g.lat - s.home.lat) > 0.01) throw new Error('the globe still has home at ' + g.lat);
  await shot('setup-home');
  await click('.gsfoot .gsbtn.main');
  await until(() => document.querySelector('.gschip[data-layer]'), null, 5000, 'the layer switches');
  const k = await page.evaluate(() => document.querySelector('.gschip[data-layer]').getAttribute('data-layer'));
  const rowOn = () => page.evaluate((k) => document.querySelector(`.lrow[data-key="${k}"]`).classList.contains('on'), k);
  const was = await rowOn();
  await click(`.gschip[data-layer="${k}"]`);
  if ((await rowOn()) === was) throw new Error('the switch for ' + k + ' did not change the layer');
  await click(`.gschip[data-layer="${k}"]`);
  if ((await rowOn()) !== was) throw new Error('the switch for ' + k + ' did not change back');
  await click('.gsfoot .gsbtn.main');
  await until(() => document.querySelectorAll('.gsopt').length >= 4, null, 5000, 'the look options');
  const sound = () => page.evaluate(() => document.querySelector('[data-key="mute"]').textContent);
  await page.evaluate(() => [...document.querySelectorAll('.gsopt')].find((o) => /SOUND/.test(o.textContent)).querySelector('[data-val="on"]').click());
  if (!/SOUND ON/.test(await sound())) throw new Error('sound did not turn on');
  await page.evaluate(() => [...document.querySelectorAll('.gsopt')].find((o) => /SOUND/.test(o.textContent)).querySelector('[data-val="off"]').click());
  if (!/SOUND OFF/.test(await sound())) throw new Error('sound did not turn off');
  await click('.gsfoot .gsbtn.main');
  await until(() => document.querySelector('.gstitle')?.textContent === 'EXTRAS', null, 5000, 'the extras step');
  if (!(await page.evaluate(() => [...document.querySelectorAll('.gsetup button')].some((b) => /VOICE & ASSISTANT/.test(b.textContent))))) throw new Error('no button to the voice and assistant settings');
  await click('.gsfoot .gsbtn.main');
  await until(() => !document.querySelector('.gsetup'), null, 5000, 'the setup to finish');
  // Forget: settings.env goes, and the home goes back to the start.
  const r = await page.evaluate(async () => (await (await fetch('/api/settings', { method: 'POST', headers: { 'content-type': 'application/json', 'x-requested-with': 'globe' }, body: '{"reset":true}' })).json()));
  if (r.saved) throw new Error('settings.env is still there');
  const g2 = await page.evaluate(async () => (await (await fetch('/api/globe')).json()).home);
  if (Math.abs(g2.lat - home.lat) > 0.01) throw new Error('home did not go back: ' + g2.lat);
  const refused = await page.evaluate(async () => (await fetch('/api/settings', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"lat":1,"lon":1}' })).status);
  if (refused !== 403) throw new Error('a save without the page header answered ' + refused);
  return `home ${s.home.name}, layer ${k}, sound, extras; forgot it again`;
});

// Not a pass or fail on its own: where the time goes when the page starts, for the log.
// What a floating part (the assistant console or its button) covers of the page's own parts.
const covers = (sel) => page.evaluate((own) => {
  const box = document.querySelector(own);
  if (!box || box.classList.contains('hidden') || !box.getClientRects().length) return own + ' is not shown';
  const a = box.getBoundingClientRect();
  const out = [];
  for (const sel of ['.mixhead > *', '.mixhero', '.mixdock > *', '.mixcredit', '.hud.tl > *', '.panel:not(.shut)', '.card', '.rail', '.toasts > *', '.timebar', '.gevradar', '.status', '.asstlaunch', '.asst']) {
    for (const e of document.querySelectorAll(sel)) {
      if (e === box || e.classList.contains('hidden') || !e.getClientRects().length) continue;
      const st = getComputedStyle(e);
      if (st.visibility === 'hidden' || st.display === 'none' || Number(st.opacity) < 0.05) continue;
      const b = e.getBoundingClientRect();
      if (b.width < 1 || b.height < 1) continue;
      if (a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top) out.push(`${sel} (${Math.round(b.left)},${Math.round(b.top)} ${Math.round(b.width)}x${Math.round(b.height)})`);
    }
  }
  return out.length ? `${own} (${Math.round(a.left)},${Math.round(a.top)} ${Math.round(a.width)}x${Math.round(a.height)}) covers ${out.join(', ')}` : '';
}, sel);

// What is wrong with the map's credit line, which the map sources' licenses ask for: not there,
// off the screen, faded, with no backing of its own, or on another part of the page.
const creditFault = () => page.evaluate(() => {
  const c = document.querySelector('.attrib');
  if (!c || c.classList.contains('hidden') || !c.getClientRects().length) return 'the map credit is not shown';
  if (!/OpenStreetMap/i.test(c.innerText)) return 'the map credit says ' + JSON.stringify(c.innerText.slice(0, 40));
  const a = c.getBoundingClientRect();
  if (a.left < 0 || a.top < 0 || a.right > innerWidth || a.bottom > innerHeight) return `the map credit runs off the screen (${[a.left, a.top, a.right, a.bottom].map(Math.round)})`;
  const st = getComputedStyle(c);
  if (Number(st.opacity) < 0.9) return 'the map credit is faded';
  const m = st.backgroundColor.match(/[\d.]+/g).map(Number);
  if (m.length === 4 && m[3] < 0.6) return 'the map credit has no backing';
  const out = [];
  for (const s of ['.mixhead > *', '.mixhero > *', '.mixdock .tc > *', '.mixcredit', '.hud.tl > *', '.hud.tc > *', '.hud.tr > *', '.panel:not(.shut)', '.card', '.rail', '.toasts > *', '.timebar', '.status', '.drawbar', '.nlpanel.open', '.load3d', '.opsbar', '.asstlaunch']) {
    for (const e of document.querySelectorAll(s)) {
      const es = getComputedStyle(e);
      const b = e.getBoundingClientRect();
      if (es.visibility === 'hidden' || Number(es.opacity) < 0.05 || b.width < 1 || b.height < 1) continue;
      if (a.left < b.right - 1 && a.right > b.left + 1 && a.top < b.bottom - 1 && a.bottom > b.top + 1) out.push(`${s} (${[b.left, b.top, b.right, b.bottom].map(Math.round)})`);
    }
  }
  return out.length ? `the map credit (${[a.left, a.top, a.right, a.bottom].map(Math.round)}) and ${out.join(', ')} overlap` : '';
});
// The ASSIST button moves out of the way within a second or so: a fault has to last.
const lasting = async (f, ms = 5000) => {
  let bad = '';
  for (const t0 = Date.now(); Date.now() - t0 < ms; await sleep(400)) if (!(bad = await f())) break;
  return bad;
};

// Empty when the first `sel` shows, inside the window, with nothing over its middle: it can be pressed.
const pressFault = (sel) => page.evaluate((s) => {
  const e = document.querySelector(s);
  const r = e?.getBoundingClientRect();
  if (!r || r.width < 1 || getComputedStyle(e).visibility === 'hidden') return `${s} is not shown`;
  if (r.left < 0 || r.top < 0 || r.right > innerWidth || r.bottom > innerHeight) return `${s} runs off the screen`;
  const top = document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2);
  return top && e.contains(top) ? '' : `${s} is under ${top?.tagName}.${top?.className}`;
}, sel);
// Where the first two visible parts named overlap, else empty.
const overlap = (a, b) => page.evaluate((x, y) => {
  const [p, q] = [x, y].map((s) => { const e = document.querySelector(s); const r = e?.getBoundingClientRect(); return r && r.width > 0 && getComputedStyle(e).visibility !== 'hidden' ? r : null; });
  return p && q && p.left < q.right - 1 && p.right > q.left + 1 && p.top < q.bottom - 1 && p.bottom > q.top + 1 ? `${x} and ${y} overlap` : '';
}, a, b);

// What sits on an open drawer, or shows only in part beside it.
const drawerFault = () => page.evaluate(() => {
  const d = document.querySelector('.drawer:not(.hidden)')?.getBoundingClientRect();
  if (!d) return 'no drawer is open';
  const seen = (e) => { const s = getComputedStyle(e); const r = e.getBoundingClientRect(); return s.visibility !== 'hidden' && Number(s.opacity) > 0.05 && r.width > 1 && r.height > 1; };
  const out = [];
  for (const e of document.querySelectorAll('.asstlaunch')) if (seen(e) && e.getBoundingClientRect().right > d.left + 1) out.push('the ASSIST button is on the drawer');
  if (innerWidth > 1100) {
    const bar = document.querySelector('.mixdock .timebar');
    for (const s of ['.toasts > *', '.load3d']) {
      for (const e of document.querySelectorAll(`.hud-root.mix ${s}`)) {
        const others = s === '.load3d' ? [...document.querySelectorAll('.toasts > *')] : [bar];
        const r = e.getBoundingClientRect();
        if (seen(e) && others.some((o) => { const q = o && seen(o) && o.getBoundingClientRect(); return q && r.left < q.right - 1 && r.right > q.left + 1 && r.top < q.bottom - 1 && r.bottom > q.top + 1; })) out.push(s === '.load3d' ? 'the loading line is on an alert' : 'an alert is on the time bar');
      }
    }
    for (const s of ['.hud-root.mix .toasts', '.hud-root.mix .card', '.mixdock .bar', '.mixdock .timebar']) {
      for (const e of document.querySelectorAll(s)) if (seen(e) && e.getBoundingClientRect().left < d.left && e.getBoundingClientRect().right > d.left + 1) out.push(`${s} is cut by the drawer`);
    }
  }
  return out.join(', ');
});

// The console's first line: there, readable (not see-through) and inside the log's view.
// Waits for any slide-in to end first. Empty when all is well, else what is wrong.
const greeting = () => page.evaluate(async () => {
  const log = document.querySelector('.asst .astlog');
  const l = log && [...log.querySelectorAll('.al')].find((e) => /ONLINE/.test(e.textContent));
  if (!l) return 'the greeting line is missing from the console';
  await Promise.race([Promise.all(l.getAnimations().map((a) => a.finished.catch(() => null))), new Promise((r) => setTimeout(r, 3000))]);
  const op = Number(getComputedStyle(l).opacity);
  const a = l.getBoundingClientRect();
  const b = log.getBoundingClientRect();
  if (op < 0.9) return `the greeting is see-through (opacity ${op})`;
  if (a.height < 1 || a.top < b.top - 1 || a.bottom > b.bottom + 1) return `the greeting is outside the log's view (${Math.round(a.top)}-${Math.round(a.bottom)} in ${Math.round(b.top)}-${Math.round(b.bottom)})`;
  return '';
});

await check('Assistant console keeps clear of the card, rail and alerts', async () => {
  const link = plane ? `/${at(plane)}&inspect=plane:${plane.id}` : '/';
  await fresh(link);
  if (plane) await until(() => { const c = document.querySelector('.card'); return c && !c.classList.contains('hidden'); }, null, 15000, 'the card');
  await until(() => document.querySelector('.asstlaunch'), null, 10000, 'the ASSIST button');
  await click('.asstlaunch');
  await until(() => { const b = document.querySelector('.asst'); return b && !b.classList.contains('hidden'); }, null, 5000, 'the console');
  await sleep(1500);
  const greet = await greeting();
  await shot('assist');
  if (greet) throw new Error(greet);
  const bad = await covers('.asst');
  await click('.asstlaunch');
  if (bad) throw new Error(bad);
  return plane ? 'with the card for ' + (plane.cs || plane.id) + ' open' : 'no plane to open a card for';
});

// Round 7 (b9-layout): the mode tabs and the side panel (web/panel.js). Every number
// on it comes from the recording; the checks say what it showed, for the log.
const panelInfo = () => page.evaluate(() => {
  const p = document.querySelector('.nlpanel');
  const txt = (s) => [...document.querySelectorAll(s)].map((e) => e.textContent.trim());
  return {
    open: !!p && p.classList.contains('open'),
    mode: document.querySelector('.hud-root')?.getAttribute('data-nlmode') || '',
    stats: [...document.querySelectorAll('.nlp-stat')].map((s) => `${s.querySelector('.nlp-sk')?.textContent}: ${s.querySelector('.nlp-sv')?.textContent}`),
    spotKind: document.querySelector('.nlp-spot .nlp-sptag')?.textContent || '',
    spotTitle: document.querySelector('.nlp-spot .nlp-sptitle')?.textContent || '',
    fields: [...document.querySelectorAll('.nlp-spot .nlp-f')].map((f) => `${f.querySelector('dt')?.textContent}=${f.querySelector('dd')?.textContent}`),
    credit: document.querySelector('.nlp-spot .nlp-credit')?.textContent || '',
    img: !!document.querySelector('.nlp-spot img.nlp-img'),
    switches: txt('.nlp-sw .nlp-swname'),
    feed: txt('.nlp-ev').slice(0, 3),
    feedRows: document.querySelectorAll('.nlp-ev').length,
    sections: txt('.nlp-sec').map((t) => t + ' ' + [...document.querySelectorAll('.nlp-sec')].find((e) => e.textContent.trim() === t)?.nextElementSibling?.querySelector('time')?.textContent),
    feedNote: document.querySelector('.nlp-hnote')?.textContent || '',
    feedEmpty: document.querySelector('.nlp-none')?.textContent || '',
    // A count shown as a dash must not carry a trend line.
    dashLine: [...document.querySelectorAll('.nlp-stat')].filter((t) => t.querySelector('.nlp-sv')?.textContent === '–' && t.querySelector('.nlp-sparkline')).map((t) => t.getAttribute('data-stat')),
  };
});
const layerOn = (k) => page.evaluate((k) => !!document.querySelector(`.lrow[data-key="${k}"]`)?.classList.contains('on'), k);
const pickMode = async (m) => {
  await page.evaluate((m) => document.querySelector(`.mixhead .nlmode[data-nlmode="${m}"]`)?.click(), m);
  await until((m) => document.querySelector('.hud-root')?.getAttribute('data-nlmode') === m, m, 5000, `the ${m} mode`);
  await sleep(1500);
};
// The panel must never sit on the rail, the card, the alerts or the search dock.
const panelClash = () => page.evaluate(() => {
  const p = document.querySelector('.nlpanel.open');
  if (!p) return 'the panel is not open';
  const a = p.getBoundingClientRect();
  const out = [];
  for (const sel of ['.rail', '.card', '.toasts > *', '.mixdock > *', '.mixhero', '.mixhead > *']) {
    for (const e of document.querySelectorAll(sel)) {
      if (e.classList.contains('hidden') || !e.getClientRects().length || getComputedStyle(e).display === 'none') continue;
      const b = e.getBoundingClientRect();
      if (b.width < 1 || b.height < 1) continue;
      if (a.left < b.right - 1 && a.right > b.left + 1 && a.top < b.bottom - 1 && a.bottom > b.top + 1) out.push(sel);
    }
  }
  if (a.right > innerWidth + 1 || a.left < -1) out.push('runs off the screen');
  return out.join(', ');
});

await check('Side panel: mode tabs, overview, layer switches, event feed', async () => {
  await fresh('/');
  await until(() => document.querySelector('.nlpanel.open .nlp-stat'), null, 15000, 'the side panel');
  await until(() => [...document.querySelectorAll('.nlp-stat .nlp-sv')].some((e) => /\d/.test(e.textContent)), null, 15000, 'a count');
  const tabs = await page.evaluate(() => [...document.querySelectorAll('.mixhead .nlmode')].map((b) => b.textContent.trim()).join(' '));
  if (!/Atlas Air Orbit Sea Cities/i.test(tabs)) throw new Error('mode tabs: ' + tabs);
  const i = await panelInfo();
  if (i.stats.length !== 3) throw new Error('overview has ' + i.stats.length + ' counts');
  if (i.switches.length < 4) throw new Error('only ' + i.switches.length + ' layer switches');
  const clash = await panelClash();
  if (clash) throw new Error('the panel sits on: ' + clash);
  // A switch turns its layer off and on, through the app's own layer row.
  const k = await page.evaluate(() => document.querySelector('.nlp-sw')?.getAttribute('data-layer'));
  const was = await layerOn(k);
  await click(`.nlp-sw[data-layer="${k}"]`);
  await sleep(400);
  const mid = await layerOn(k);
  await click(`.nlp-sw[data-layer="${k}"]`);
  await sleep(400);
  if (mid === was || (await layerOn(k)) !== was) throw new Error(`the ${k} switch did not turn the layer off and on`);
  const spark = await page.evaluate(() => Object.values(JSON.parse(sessionStorage.getItem('globe.panel.spark.v1') || '{}').series || {}).map((l) => l.length));
  return `${i.stats.join(' · ')} · switches: ${i.switches.join(', ')} · ${i.feedRows} feed rows (${i.sections.join(', ') || 'one list'}), first: ${i.feed[0] || 'none'} · trend samples per count: ${spark.join(',')}`;
});

await check('Spotlight for a picked plane, and a lock-on in the feed', async () => {
  if (!plane) return 'the recording has no planes to pick';
  await fresh(`/${at(plane)}&inspect=plane:${plane.id}`);
  await until(() => document.querySelector('.nlp-spot .nlp-sptitle'), null, 15000, 'the spotlight');
  await sleep(1200);
  const i = await panelInfo();
  const want = (plane.cs || plane.id).toUpperCase().trim();
  if (!i.spotTitle.toUpperCase().includes(want)) throw new Error(`spotlight says "${i.spotTitle}", not ${want}`);
  for (const f of ['ALTITUDE', 'GROUND SPEED', 'HEADING']) if (!i.fields.some((x) => x.startsWith(f + '='))) throw new Error('no ' + f + ': ' + i.fields.join(' '));
  if (!plane.sqk && i.fields.some((x) => x.startsWith('SQUAWK='))) throw new Error('a squawk the feed did not send');
  if (!plane.typ && i.fields.some((x) => x.startsWith('TYPE='))) throw new Error('a type the feed did not send');
  const twice = () => page.evaluate(() => { const c = document.querySelector('.card'); return !!c && !c.classList.contains('hidden') && getComputedStyle(c).display !== 'none'; });
  if (await twice()) throw new Error('the floating card shows the plane a second time');
  const acts = await page.evaluate(() => [...document.querySelectorAll('.nlp-spot .nlp-act')].map((b) => b.textContent));
  for (const w of ['NEARBY', 'RAW PAYLOAD']) if (!acts.includes(w)) throw new Error('the spotlight has no ' + w + ': ' + acts.join(', '));
  await click('.nlpanel .nlp-top .nlp-x');
  if (!(await twice())) throw new Error('the card did not come back with the panel shut');
  await page.evaluate(() => window.__nlpanel.setOpen(true));
  await page.evaluate(() => [...document.querySelectorAll('.nlp-spot .nlp-act')].find((b) => /lock/i.test(b.textContent))?.click());
  const locked = await until(() => document.querySelector('.nlp-ev.k-lock')?.textContent, null, 6000, 'the lock-on line in the feed');
  await sleep(600);
  await shot('spotlight');
  await page.evaluate(() => [...document.querySelectorAll('.nlp-spot .nlp-act')].find((b) => /lock/i.test(b.textContent))?.click());
  await page.evaluate(() => document.querySelector('.card [data-act="close"]')?.click());
  return `${i.spotKind} ${i.spotTitle}: ${i.fields.join(' · ')} · feed: ${locked.trim().slice(0, 60)}`;
});

await check('Air mode: planes on, the rest of the picture off', async () => {
  await fresh('/');
  await until(() => document.querySelector('.nlpanel.open'), null, 15000, 'the side panel');
  await pickMode('air');
  if (!(await layerOn('planes'))) throw new Error('planes are off in Air');
  if (await layerOn('ships')) throw new Error('ships are still on in Air');
  const i = await panelInfo();
  await shot('mode-air');
  const clash = await panelClash();
  if (clash) throw new Error('the panel sits on: ' + clash);
  if (!i.feedRows && !/squawk/i.test(i.feedEmpty)) throw new Error('the empty Air feed does not say what it lists: ' + i.feedEmpty);
  return `${i.stats.join(' · ')} · ${i.spotTitle ? 'spotlight ' + i.spotTitle : 'no plane picked'} · ${i.feedRows} feed rows${i.feedRows ? '' : ' (' + i.feedEmpty + ')'}`;
});

await check('Orbit mode: satellites, passes over home, ISS spotlight', async () => {
  await pickMode('orbit');
  if (!(await layerOn('sats'))) throw new Error('satellites are off in Orbit');
  if (await layerOn('planes')) throw new Error('planes are still on in Orbit');
  const i = await panelInfo();
  await shot('mode-orbit');
  const iss = (data.sats || []).some((s) => /^ISS/i.test(s.name));
  if (iss && !/ISS/i.test(i.spotTitle)) throw new Error('the recording has the ISS but the spotlight shows ' + (i.spotTitle || 'nothing'));
  return `${i.stats.join(' · ')} · spotlight: ${i.spotTitle || 'none'} ${i.fields.join(' · ')} · ${i.feedRows} feed rows`;
});

await check('Cities mode: 3D city spotlight with its source and license', async () => {
  await fresh('/?mode=cities#v=40.7075,-74.011,2600,0,20,58');
  await until(() => document.querySelector('.hud-root')?.getAttribute('data-nlmode') === 'cities', null, 15000, 'the cities mode');
  if (!(await layerOn('cams'))) throw new Error('cameras are off in Cities');
  const loaded = await mapLoaded(45000);
  await sleep(1500);
  const i = await panelInfo();
  await shot('mode-cities');
  if (!i.spotTitle) throw new Error('no city in the spotlight');
  if (/3D/.test(i.spotKind) && !i.credit) throw new Error('the 3D city spotlight names no source');
  if (i.dashLine.length) throw new Error('a trend line under a count with no value: ' + i.dashLine.join(', '));
  if (!/within|worldwide/.test(i.feedNote)) throw new Error('the Cities feed does not say how far it reaches: ' + i.feedNote);
  return `${i.spotKind} ${i.spotTitle}: ${i.fields.join(' · ')} · ${i.credit.slice(0, 120)} · camera picture: ${i.img} · ${loaded} · feed ${i.feedNote}: ${i.feedRows} rows`;
});

await check('Cities spotlight: nearest public camera (London, TfL)', async () => {
  await fresh('/?mode=cities#v=51.5081,-0.1281,60,0,0,0');
  await until(() => document.querySelector('.hud-root')?.getAttribute('data-nlmode') === 'cities', null, 15000, 'the cities mode');
  await until(() => document.querySelector('.nlp-spot .nlp-sptitle'), null, 15000, 'the city spotlight');
  await sleep(2500);
  const i = await panelInfo();
  const cam = i.fields.find((f) => f.startsWith('NEAREST CAMERA='));
  if (!cam) return `${i.spotTitle}: no camera within 5 km in this recording`;
  const note = await page.evaluate(() => document.querySelector('.nlp-spot .nlp-imgnote')?.textContent || '');
  if (note) {
    await shot('mode-cities-cam');
    return `${i.spotTitle}: ${cam} · ${note}`;
  }
  if (!i.img) throw new Error('a camera is near but the spotlight shows no picture');
  const pic = await until(() => {
    const im = document.querySelector('.nlp-spot img.nlp-img');
    const w = im?.closest('figure');
    return w?.classList.contains('noimg') ? 'failed' : im?.complete && im.naturalWidth > 0 ? `${im.naturalWidth}x${im.naturalHeight}` : null;
  }, null, 20000, 'the camera picture').catch(() => 'not loaded');
  await shot('mode-cities-cam');
  return `${i.spotTitle}: ${cam} · picture ${pic}`;
});

await check('Atlas mode brings back the layers you had', async () => {
  await fresh('/');
  await until(() => document.querySelector('.nlpanel'), null, 15000, 'the side panel');
  await pickMode('atlas');
  for (const k of ['planes', 'ships', 'quake']) if (!(await layerOn(k))) throw new Error(k + ' did not come back on');
  // The panel folds away and comes back with J.
  await key('j');
  if (await shown('.nlpanel')) throw new Error('J did not fold the panel');
  await key('j');
  if (!(await shown('.nlpanel'))) throw new Error('J did not bring the panel back');
});

// With the panel open the page is narrower, and from 901 to 1100 px the panel floats over the
// right side: the map credits, the God's Eye View credit, the search dock, the zoom rail and
// the picked-item card must still sit apart.
await check('Side panel on a small laptop: credits, dock, rail and card stay clear', async () => {
  const out = [];
  const notes = [];
  const creditClash = () => page.evaluate(() => {
    const shown = (e) => e && !e.classList.contains('hidden') && e.getClientRects().length && getComputedStyle(e).display !== 'none' && getComputedStyle(e).visibility !== 'hidden';
    const hit = (a, b) => a.left < b.right - 1 && a.right > b.left + 1 && a.top < b.bottom - 1 && a.bottom > b.top + 1;
    const dock = [...document.querySelectorAll('.mixdock > *')].filter((e) => shown(e) && e.getBoundingClientRect().width > 1);
    const bad = [];
    for (const sel of ['.attrib', '.mixcredit']) {
      for (const e of document.querySelectorAll(sel)) {
        if (!shown(e) || !e.textContent.trim()) continue;
        if (dock.some((d) => hit(e.getBoundingClientRect(), d.getBoundingClientRect()))) bad.push(sel + ' under the search dock');
      }
    }
    return bad.join(', ');
  });
  try {
    for (const [w, h] of [[1280, 800], [1120, 760]]) {
      await page.setViewport({ width: w, height: h });
      await fresh('/?panel=1#v=40.7075,-74.011,2600,0,20,58');
      await until(() => document.querySelector('.nlpanel.open .nlp-stat'), null, 15000, 'the side panel');
      notes.push(`${w} px: ${await mapLoaded(45000)}`);
      if (w === 1280) await shot('panel-1280-city3d');
      const c = await creditClash();
      if (c) out.push(`${w} px: ${c}`);
      const p = await panelClash();
      if (p) out.push(`${w} px: the panel sits on ${p}`);
    }
    // Below 1400 px the mode tabs are a row under the top bar: the card must start under it.
    const tabsClash = () => page.evaluate(() => {
      const t = document.querySelector('.mixhead > .nlmodes');
      if (!t || !t.getClientRects().length) return '';
      const a = t.getBoundingClientRect();
      const bad = [];
      for (const sel of ['.card', '.panel.right:not(.shut)']) {
        for (const e of document.querySelectorAll(sel)) {
          if (e.classList.contains('hidden') || getComputedStyle(e).display === 'none') continue;
          const b = e.getBoundingClientRect();
          if (b.width > 1 && a.left < b.right - 1 && a.right > b.left + 1 && a.top < b.bottom - 1 && a.bottom > b.top + 1) bad.push(sel);
        }
      }
      return bad.join(', ');
    });
    for (const [w, h] of plane ? [[1280, 800], [1024, 700]] : []) {
      await page.setViewport({ width: w, height: h });
      await fresh(`/?panel=1${at(plane)}&inspect=plane:${plane.id}`);
      await until(() => document.querySelector('.nlpanel.open .nlp-spot .nlp-sptitle'), null, 15000, 'the spotlight');
      await sleep(1200);
      await shot(`panel-${w}`);
      const p = await panelClash();
      if (p) out.push(`${w} px with a card: the panel sits on ${p}`);
      const t = await tabsClash();
      // The ASSIST button keeps clear of the panel and the dock.
      const as = await page.evaluate(() => {
        const l = document.querySelector('.asstlaunch');
        if (!l || getComputedStyle(l).visibility === 'hidden' || !l.getClientRects().length) return '';
        const a = l.getBoundingClientRect();
        const hit = (b) => a.left < b.right - 1 && a.right > b.left + 1 && a.top < b.bottom - 1 && a.bottom > b.top + 1;
        return ['.nlpanel.open', '.mixdock > *'].filter((s) => [...document.querySelectorAll(s)].some((e) => e.getBoundingClientRect().width > 1 && hit(e.getBoundingClientRect()))).join(', ');
      });
      if (as) out.push(`${w} px: the ASSIST button sits on ${as}`);
      if (t) out.push(`${w} px: the mode tabs sit on ${t}`);
      const c = await creditClash();
      if (c) out.push(`${w} px: ${c}`);
      await page.evaluate(() => document.querySelector('.card [data-act="close"]')?.click());
    }
  } finally {
    await page.setViewport({ width: 1600, height: 900 });
  }
  if (out.length) throw new Error(out.join(' | '));
  return notes.join(' · ');
});

await check('Phone size fits the screen', async () => {
  await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
  await fresh();
  await until(() => document.querySelector('.hud-root.mix'), null, 15000, 'the mixed look');
  await sleep(1500);
  await shot('phone');
  const w = await page.evaluate(() => document.documentElement.scrollWidth);
  if (w > 392) throw new Error('page is ' + w + ' px wide');
  // The status chips sit under the tabs, not behind them.
  const clash = await page.evaluate(() => {
    const t = document.querySelector('.mixtabs')?.getBoundingClientRect();
    const c = document.querySelector('.mixhero .chips')?.getBoundingClientRect();
    return t && c && c.height > 0 && c.top < t.bottom - 1 && c.bottom > t.top ? `chips ${Math.round(c.top)}-${Math.round(c.bottom)} px, tabs ${Math.round(t.top)}-${Math.round(t.bottom)} px` : '';
  });
  if (clash) throw new Error('status chips overlap the tabs: ' + clash);
  // The chips and the time bar's words end inside the screen.
  const cut = await page.evaluate(() => [...document.querySelectorAll('.mixhero .chip, .timebar .tlabel')].filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && (r.right > innerWidth - 8 || r.left < 0 || e.scrollWidth > e.clientWidth + 1);
  }).map((e) => `"${e.textContent.trim().slice(0, 40)}" ends at ${Math.round(e.getBoundingClientRect().right)} px`).join(', '));
  if (cut) throw new Error('cut off: ' + cut);
});

await check('Assistant console on a phone keeps clear', async () => {
  await click('.asstlaunch');
  await until(() => { const b = document.querySelector('.asst'); return b && !b.classList.contains('hidden'); }, null, 5000, 'the console');
  await sleep(1500);
  const greet = await greeting();
  await shot('assist-phone');
  if (greet) throw new Error(greet);
  const bad = [await covers('.asst'), await covers('.asstlaunch')].filter(Boolean).join('; ');
  await click('.asstlaunch');
  if (bad) throw new Error(bad);
});

await check('Side panel on a phone: opens from the rail as a sheet', async () => {
  if (await shown('.nlpanel')) throw new Error('the panel starts open on a phone');
  await click('.rail .nlpbtn');
  await until(() => document.querySelector('.nlpanel.open'), null, 5000, 'the panel');
  await sleep(800);
  await shot('panel-phone');
  const r = await page.evaluate(() => { const b = document.querySelector('.nlpanel').getBoundingClientRect(); return [b.left, b.right, b.top, b.bottom, innerWidth, innerHeight, document.documentElement.scrollWidth]; });
  const tabs = await shown('.nlpanel .nlp-phonemodes');
  await click('.nlpanel .nlp-x');
  if (r[0] < 0 || r[1] > r[4] + 1 || r[3] > r[5] + 1) throw new Error(`the sheet runs off the screen: ${r.map(Math.round).join(',')}`);
  if (r[6] > r[4] + 2) throw new Error('page is ' + r[6] + ' px wide');
  if (!tabs) throw new Error('the mode tabs are not in the sheet');
  if (await shown('.nlpanel')) throw new Error('the sheet did not close');
});

// The classic look's top row: brand, status chips, search, clock and buttons, side by side
// or stacked, never one on another, on a phone and on a small laptop.
const topClash = () => page.evaluate(() => {
  const vis = (e) => e && !e.classList.contains('hidden') && e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden';
  const parts = [];
  const add = (sel) => document.querySelectorAll(sel).forEach((e) => { if (vis(e)) parts.push([sel, e]); });
  ['.tl .brand', '.tl .chips > *', '.tc .search', '.tr .clock', '.tr .btnrow > *', '.chip.replay', '.panel:not(.shut)', '.rail', '.timebar', '.asstlaunch'].forEach(add);
  const out = [];
  for (let i = 0; i < parts.length; i++) {
    for (let j = i + 1; j < parts.length; j++) {
      const [sa, a] = parts[i];
      const [sb, b] = parts[j];
      if (a.contains(b) || b.contains(a)) continue;
      const r = a.getBoundingClientRect();
      const q = b.getBoundingClientRect();
      if (r.width < 1 || q.width < 1) continue;
      if (r.left < q.right - 1 && r.right > q.left + 1 && r.top < q.bottom - 1 && r.bottom > q.top + 1) out.push(`${sa} "${(a.textContent || '').trim().slice(0, 16)}" on ${sb} "${(b.textContent || '').trim().slice(0, 16)}"`);
    }
  }
  for (const [sel, e] of parts) {
    // A row that scrolls sideways (the status chips on a phone) may hold more than shows.
    if (e.parentElement && /auto|scroll/.test(getComputedStyle(e.parentElement).overflowX)) continue;
    const r = e.getBoundingClientRect();
    if (r.width > 0 && (r.left < -1 || r.right > innerWidth + 1)) out.push(`${sel} runs off the screen (${Math.round(r.left)} to ${Math.round(r.right)} px)`);
  }
  return out.slice(0, 6).join('; ');
});

await check('Classic look on a phone and a small laptop: top row parts apart', async () => {
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /classic look/i.test(b.textContent))?.click());
  await until(() => document.querySelector('.hud-root.calm') && !document.querySelector('.hud-root.mix'), null, 30000, 'the classic look');
  await sleep(1500);
  await shot('classic-phone');
  const phone = await topClash();
  await page.setViewport({ width: 1024, height: 700 });
  await sleep(1200);
  await shot('classic-1024');
  const small = await topClash();
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /new look/i.test(b.textContent))?.click());
  await until(() => document.querySelector('.hud-root.mix'), null, 30000, 'the new look again');
  const bad = [phone && 'phone: ' + phone, small && '1024 px: ' + small].filter(Boolean).join(' | ');
  if (bad) throw new Error(bad);
});

// The optional Atlas look (round 7): light paper map, white cards, dark text.
// Every text on the HUD it checks has to read at WCAG AA (4.5:1, or 3:1 for big text).
const atlasContrast = (extra = []) => page.evaluate((extra) => {
  const rgba = (c) => { const m = c.match(/rgba?\(([^)]+)\)/); if (!m) return null; const v = m[1].split(',').map(Number); return [v[0], v[1], v[2], v.length > 3 ? v[3] : 1]; };
  const over = (top, bot) => [0, 1, 2].map((i) => top[i] * top[3] + bot[i] * (1 - top[3]));
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const ratio = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  const page = rgba(getComputedStyle(document.body).backgroundColor) || [244, 242, 237, 1];
  const behind = (e) => {
    const stack = [];
    for (let n = e; n && n !== document.documentElement; n = n.parentElement) {
      const b = rgba(getComputedStyle(n).backgroundColor);
      if (b && b[3] > 0) { stack.push(b); if (b[3] >= 1) break; }
    }
    let c = page.slice(0, 3);
    for (const b of stack.reverse()) c = over(b, c);
    return c;
  };
  const sels = ['.mixname', '.mixbrand .clock', '.mixside .coords', '.mixkick', '.mixnum', '.mixtab', '.mixtab.on', '.chip.live', '.lrow', '.lrow.on', '.lcount', '.ptitle', '.mixmore', '.opscell b', '.opscell span', '.opstk', '.opsti', '.mixcredit', '.attrib', '.bar .search', '.asstlaunch', '.tk', '.tv', '.timebar .tlabel', ...extra];
  const out = [];
  let n = 0;
  for (const sel of sels) {
    for (const e of [...document.querySelectorAll(sel)].slice(0, 4)) {
      if (!e.getClientRects().length || getComputedStyle(e).visibility === 'hidden' || !(e.textContent || e.placeholder || '').trim()) continue;
      const cs = getComputedStyle(e);
      const fg = rgba(cs.color);
      if (!fg) continue;
      // Opacity on the element or a parent fades the text too (gev.css dims the CURSOR label that way).
      // Hidden on purpose (clean mode) and disabled controls are not text to read.
      for (let q = e; q && q !== document.documentElement; q = q.parentElement) fg[3] *= Number(getComputedStyle(q).opacity);
      if (fg[3] < 0.05 || e.disabled) continue;
      const bg = behind(e);
      const r = ratio(over(fg, bg), bg);
      const big = parseFloat(cs.fontSize) >= 24 || (parseFloat(cs.fontSize) >= 18.66 && Number(cs.fontWeight) >= 700);
      n++;
      if (r < (big ? 3 : 4.5)) out.push(`${sel} ${r.toFixed(2)}:1`);
    }
  }
  return { n, bad: out.slice(0, 8).join(', '), bg: page.slice(0, 3).join(',') };
}, extra);

await check('Atlas look: menu switch, light paper, readable text, remembered', async () => {
  await page.setViewport({ width: 1600, height: 900 });
  await fresh('/?setup=0');
  await until(() => document.querySelector('.hud-root.ops'), null, 20000, 'the command look');
  if (await page.evaluate(() => document.documentElement.classList.contains('atlas'))) throw new Error('Atlas was on before it was picked');
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /^atlas look$/i.test(b.textContent.trim()))?.click());
  await until(() => document.documentElement.classList.contains('atlas') && document.querySelector('.hud-root.ops'), null, 30000, 'the Atlas look');
  await until(() => { const c = document.querySelector('.opsview .opscell span'); return c && /°[NS]/.test(c.textContent); }, null, 10000, 'the view position');
  // The layers list open too, so its rows are in the picture and the contrast check.
  const opened = await page.evaluate(() => {
    const l = document.querySelector('.panel.left');
    if (!l || !l.classList.contains('shut')) return false;
    [...document.querySelectorAll('.menu button')].find((b) => /^layers panel$/i.test(b.textContent.trim()))?.click();
    return true;
  });
  await sleep(2500);
  await shot('atlas');
  const card = await page.evaluate(() => {
    const p = document.querySelector('.panel.left') || document.querySelector('.mixtabs');
    return p ? getComputedStyle(p).backgroundColor : '';
  });
  if (!/255, 255, 255/.test(card)) throw new Error('cards are not white: ' + card);
  const c = await atlasContrast();
  if (c.bg !== '244,242,237') throw new Error('page background is ' + c.bg);
  if (opened) await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /^layers panel$/i.test(b.textContent.trim()))?.click());
  if (c.bad) throw new Error('text below WCAG AA: ' + c.bad);
  // Remembered between visits, and the menu offers the command look back.
  await fresh('/?setup=0');
  await until(() => document.querySelector('.hud-root.ops'), null, 20000, 'the page again');
  if (!(await page.evaluate(() => document.documentElement.classList.contains('atlas')))) throw new Error('Atlas was not remembered');
  const back = await page.evaluate(() => !![...document.querySelectorAll('.menu button')].find((b) => /^command look$/i.test(b.textContent.trim())));
  if (!back) throw new Error('no Command look switch in the Atlas menu');
  return `${c.n} text parts at AA or better`;
});

await check('Atlas look: City 3D over lower Manhattan', async () => {
  if (!(await page.evaluate(() => [...document.querySelectorAll('.mixtabs button')].some((b) => /city/i.test(b.textContent))))) throw new Error('no City 3D tab');
  // The same close-up link the other 3D checks use, so the picture shows buildings.
  await fresh('/?setup=0#v=40.706,-74.011,8000.00,0,30.0,70.0');
  if (!(await page.evaluate(() => document.documentElement.classList.contains('atlas')))) throw new Error('Atlas was not kept');
  await sleep(3000);
  const loaded = await mapLoaded(60000);
  await shot('atlas-city3d');
  const c = await atlasContrast();
  await key('r');
  if (c.bad) throw new Error('text below WCAG AA over the 3D city: ' + c.bad);
  return loaded;
});

// The round 7 side panel in the Atlas look: white cards, thin grey borders, a blue accent,
// red alerts, every panel text at WCAG AA, and nothing under the panel.
const PANEL_TEXT = ['.nlmode', '.nlmode.on', '.nlp-kick', '.nlp-h', '.nlp-sk', '.nlp-sv', '.nlp-sptag', '.nlp-sptitle', '.nlp-spsub', '.nlp-hint', '.nlp-f dt', '.nlp-f dd', '.nlp-credit', '.nlp-act', '.nlp-swname', '.nlp-more', '.nlp-evt', '.nlp-evtext', '.nlp-none'];
const atlasPanelLook = () => page.evaluate(() => {
  const p = document.querySelector('.nlpanel.open');
  const sp = document.querySelector('.nlp-spot');
  const on = document.querySelector('.nlp-sw.on .nlp-knob');
  return {
    panel: p ? getComputedStyle(p).backgroundColor : '',
    spot: sp ? getComputedStyle(sp).backgroundColor : '',
    radius: sp ? getComputedStyle(sp).borderTopLeftRadius : '',
    knob: on ? getComputedStyle(on).backgroundColor : '',
  };
});

await check('Atlas look: side panel with a spotlight (desktop)', async () => {
  await page.setViewport({ width: 1600, height: 900 });
  const iss = (data.sats || []).find((s) => /^ISS/i.test(s.name));
  // A plane from the recording, or else the ISS in Orbit mode.
  await fresh(plane ? `/?setup=0&panel=1${at(plane)}&inspect=plane:${plane.id}` : '/?setup=0&panel=1&mode=orbit');
  if (!(await page.evaluate(() => document.documentElement.classList.contains('atlas')))) throw new Error('Atlas was not kept');
  await until(() => document.querySelector('.nlpanel.open .nlp-spot .nlp-sptitle'), null, 15000, 'the spotlight');
  await until(() => [...document.querySelectorAll('.nlp-stat .nlp-sv')].some((e) => /\d/.test(e.textContent)), null, 15000, 'a count');
  await sleep(2500);
  const i = await panelInfo();
  await shot('atlas-panel');
  const look = await atlasPanelLook();
  if (!/255, 255, 255/.test(look.panel) || !/255, 255, 255/.test(look.spot)) throw new Error(`panel ${look.panel}, spotlight ${look.spot}: not white`);
  if (parseFloat(look.radius) < 6) throw new Error('spotlight corners are square: ' + look.radius);
  if (look.knob && !/31, 95, 168|179, 38, 30/.test(look.knob)) throw new Error('a switch that is on is ' + look.knob + ', not the Atlas blue or red');
  const clash = await panelClash();
  if (clash) throw new Error('the panel sits on: ' + clash);
  const c = await atlasContrast(PANEL_TEXT);
  if (c.bad) throw new Error('panel text below WCAG AA: ' + c.bad);
  if (!plane && iss && !/ISS/i.test(i.spotTitle)) throw new Error('the spotlight shows ' + (i.spotTitle || 'nothing') + ', not the ISS');
  await page.evaluate(() => document.querySelector('.card [data-act="close"]')?.click());
  return `${i.spotKind} ${i.spotTitle}: ${i.fields.join(' · ')} · ${i.stats.join(' · ')} · ${c.n} text parts at AA or better`;
});

await check('Atlas look: GPS interference cells', async () => {
  const c = gpsCells()[0];
  if (!c) return 'no cell with 5 or more planes in the recording';
  await fresh(`/?setup=0#v=${c.lat.toFixed(3)},${c.lon.toFixed(3)},9.00,0,0.0,0.0`);
  if (!(await page.evaluate(() => document.documentElement.classList.contains('atlas')))) throw new Error('Atlas was not kept');
  await until(() => document.querySelector('.lrow[data-key="gnss"] .lcount')?.textContent, null, 15000, 'the count');
  await sleep(2500);
  await shot('atlas-gps-interference');
  return `${c.low} of ${c.planes} planes, share ${(c.share * 100).toFixed(1)}%`;
});

await check('Atlas look: drawings', async () => {
  if (!(await drawn()).length) throw new Error('the drawings made earlier are gone');
  await fresh('/?setup=0#v=46.500,8.000,8.00,0,0.0,0.0');
  if (!(await page.evaluate(() => document.documentElement.classList.contains('atlas')))) throw new Error('Atlas was not kept');
  await sleep(2000);
  await key('k');
  await sleep(500);
  await shot('atlas-draw');
  await inDraw('line');
  const c = await atlasContrast(['.drawbar .drawtext', '.drawbar .btn']);
  await key('Escape');
  // Leave nothing behind for the checks that follow.
  await page.evaluate(() => localStorage.removeItem('gd_draw'));
  await fresh('/?setup=0&mode=atlas');
  if (c.bad) throw new Error('bar text below WCAG AA: ' + c.bad);
  return `${c.n} text parts at AA or better`;
});

await check('Atlas look: side panel on a phone (Orbit)', async () => {
  try {
    await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
    await fresh('/?setup=0&mode=orbit');
    await until(() => document.documentElement.classList.contains('atlas') && document.querySelector('.hud-root.ops .rail .nlpbtn'), null, 20000, 'the Atlas look on a phone');
    if (!(await shown('.nlpanel'))) await click('.rail .nlpbtn');
    await until(() => document.querySelector('.nlpanel.open .nlp-stat'), null, 8000, 'the sheet');
    await sleep(2000);
    const i = await panelInfo();
    await shot('atlas-panel-phone');
    const r = await page.evaluate(() => { const b = document.querySelector('.nlpanel').getBoundingClientRect(); return [b.left, b.right, b.top, b.bottom, innerWidth, innerHeight, document.documentElement.scrollWidth]; });
    const look = await atlasPanelLook();
    const c = await atlasContrast(PANEL_TEXT);
    await click('.nlpanel .nlp-x');
    if (r[0] < 0 || r[1] > r[4] + 1 || r[3] > r[5] + 1) throw new Error(`the sheet runs off the screen: ${r.map(Math.round).join(',')}`);
    if (r[6] > r[4] + 2) throw new Error('page is ' + r[6] + ' px wide');
    if (!/255, 255, 255/.test(look.panel)) throw new Error('the sheet is ' + look.panel + ', not white');
    if (c.bad) throw new Error('panel text below WCAG AA: ' + c.bad);
    return `${i.mode}: ${i.stats.join(' · ')} · spotlight ${i.spotTitle || 'none'} · ${c.n} text parts at AA or better`;
  } finally {
    // Back to a desktop page in the Atlas mode, as the next check expects.
    await page.setViewport({ width: 1600, height: 900 });
    await fresh('/?setup=0&mode=atlas');
    await until(() => document.querySelector('.hud-root.ops .menu'), null, 20000, 'the page again').catch(() => {});
  }
});

await check('Atlas look on a phone (?look=atlas), then back to the command look', async () => {
  // Back to the command look by the menu, so ?look=atlas alone has to turn Atlas on.
  await page.evaluate(() => [...document.querySelectorAll('.menu button')].find((b) => /^command look$/i.test(b.textContent.trim()))?.click());
  await until(() => !document.documentElement.classList.contains('atlas') && document.querySelector('.hud-root.ops'), null, 30000, 'the command look');
  await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
  await fresh('/?setup=0&look=atlas');
  await until(() => document.documentElement.classList.contains('atlas') && document.querySelector('.hud-root.ops'), null, 20000, 'the Atlas look from the address');
  await sleep(2000);
  await shot('atlas-phone');
  const w = await page.evaluate(() => document.documentElement.scrollWidth);
  if (w > 392) throw new Error('page is ' + w + ' px wide');
  const c = await atlasContrast();
  if (c.bad) throw new Error('text below WCAG AA: ' + c.bad);
  // The address only asks for this visit; without it the saved command look shows.
  await fresh('/?setup=0');
  if (await page.evaluate(() => document.documentElement.classList.contains('atlas'))) throw new Error('?look=atlas was kept after it was gone from the address');
  await page.setViewport({ width: 1600, height: 900 });
  return `${c.n} text parts at AA or better`;
});

await check('Atlas look picked in first-run setup, then the command look again', async () => {
  await fresh('/?setup=0');
  // Opens the setup from the menu and steps on to the LOOK row (NEXT only moves on).
  const toLook = async () => {
    await page.evaluate(() => document.querySelector('.setupbtn').click());
    await until(() => document.querySelector('.gsetup .gsbox'), null, 8000, 'the setup from the menu');
    for (let i = 0; i < 2; i++) { await click('.gsfoot .gsbtn.main'); await sleep(250); }
    await until(() => [...document.querySelectorAll('.gsopt')].some((o) => /^LOOK/.test(o.textContent) && o.querySelector('[data-val="atlas"]')), null, 5000, 'the LOOK row with ATLAS');
  };
  const pick = (v) => page.evaluate((v) => [...document.querySelectorAll('.gsopt')].find((o) => /^LOOK/.test(o.textContent)).querySelector(`[data-val="${v}"]`).click(), v);
  const finish = async () => {
    for (let i = 0; i < 6; i++) {
      const t = await page.evaluate(() => document.querySelector('.gsfoot .gsbtn.main')?.textContent || '');
      await click('.gsfoot .gsbtn.main');
      if (t === 'FINISH') return;
      await sleep(250);
    }
    throw new Error('no FINISH button in the setup');
  };
  if (await page.evaluate(() => document.documentElement.classList.contains('atlas'))) throw new Error('Atlas was on before setup picked it');
  await toLook();
  await pick('atlas');
  await finish();
  await until(() => document.documentElement.classList.contains('atlas') && document.querySelector('.hud-root.ops'), null, 30000, 'the Atlas look after setup');
  const saved = await page.evaluate(() => JSON.parse(localStorage.getItem('globe.mix.v1') || '{}'));
  if (!saved.atlas || saved.glass || saved.classic) throw new Error('setup saved ' + JSON.stringify(saved));
  await sleep(1500);
  // The setup itself in Atlas: a white card, dark text, the ATLAS choice lit.
  await toLook();
  if (!(await page.evaluate(() => document.querySelector('.gsseg-b.on')?.getAttribute('data-val') === 'atlas'))) throw new Error('setup does not show ATLAS as the look in use');
  await sleep(400);
  await shot('atlas-setup');
  const c = await atlasContrast(['.gskick', '.gstitle', '.gslead', '.gsoptl', '.gsseg-b', '.gsseg-b.on', '.gsbtn', '.gsbtn.main', '.gsbtn.ghost', '.gsskip']);
  await pick('command');
  await finish();
  await until(() => !document.documentElement.classList.contains('atlas') && document.querySelector('.hud-root.ops'), null, 30000, 'the command look after setup');
  if (c.bad) throw new Error('setup text below WCAG AA in Atlas: ' + c.bad);
  return `${c.n} text parts at AA or better`;
});

await check('Street photos are asked for only on a press', async () => {
  const asked = [];
  const note = (r) => { if (/\/(api\/photos|photo\/)/.test(r.url())) asked.push(r.url()); };
  page.on('request', note);
  await fresh('/?setup=0#v=48.8530,2.3499,1500.00,0,0.0,0.0&near=100');
  await until(() => document.querySelector('.drawer [data-photos]'), null, 30000, 'STREET PHOTOS in the Nearby list');
  await sleep(3000);
  if (asked.length) throw new Error('asked before the press: ' + asked[0]);
  await page.evaluate(() => document.querySelector('.drawer [data-photos]').click());
  // A recording holds no photos and says so; the live check shows real ones.
  await until(() => /this is a recording/.test(document.querySelector('.drawer')?.textContent || ''), null, 10000, 'the answer in the drawer');
  if (asked.length !== 1 || !/lat=48\.8530&lon=2\.3499$/.test(asked[0])) throw new Error('asked for ' + JSON.stringify(asked));
  await page.evaluate(() => document.querySelector('.drawer [data-near]').click());
  await until(() => /ITEMS/.test(document.querySelector('.drawer')?.textContent || ''), null, 5000, 'the Nearby list again');
  // The same button on an event's card asks for that event's place; a plane's card has none.
  if (!pin) throw new Error('the recording has no pin to open');
  const card = async (id, p) => {
    await fresh(`/?setup=0${at(p)}&inspect=${id}`);
    await until(() => document.querySelector('.card:not(.hidden) [data-near]'), null, 15000, 'the card of ' + id);
  };
  asked.length = 0;
  await card('event:' + pin.id, pin);
  if (asked.length) throw new Error('an open card asked before the press: ' + asked[0]);
  const b = await page.evaluate(() => {
    const e = document.querySelector('.card [data-photos]');
    if (!e) return null;
    const r = e.getBoundingClientRect();
    return r.width > 0 ? { at: e.dataset.photos } : null;
  });
  if (!b) throw new Error("no STREET PHOTOS on the event's card");
  const [la, lo] = b.at.split(',').map(Number);
  if (Math.abs(la - pin.lat) > 1e-4 || Math.abs(lo - pin.lon) > 1e-4) throw new Error(`the button is for ${b.at}, the event is at ${pin.lat},${pin.lon}`);
  await page.evaluate(() => document.querySelector('.card [data-photos]').scrollIntoView({ block: 'center' }));
  await click('.card [data-photos]');
  await until(() => /^STREET PHOTOS[^]*this is a recording/.test(document.querySelector('.drawer:not(.hidden)')?.textContent || ''), null, 10000, "the answer to the card's button");
  if (asked.length !== 1 || !asked[0].endsWith(`lat=${b.at.replace(',', '&lon=')}`)) throw new Error('the card asked for ' + JSON.stringify(asked));
  await shot('street-photos-card');
  if (plane) {
    await card('plane:' + plane.id, plane);
    if (await page.evaluate(() => !!document.querySelector('.card [data-photos]'))) throw new Error('a plane has a STREET PHOTOS button');
  }
  page.off('request', note);
  return 'one request each from Nearby and an event card, after the press';
});

const where = at;
// Satellites over home and over a picked place. A recording holds no orbit data, so a picked
// place shows what is up now (from the satellites on the globe) and says why it has no passes.
await check('Satellites over home and a picked place, and can I see them', async () => {
  await fresh('/?setup=0#v=46.500,8.000,3.00,0,0.0,0.0');
  const asked = [];
  const note = (r) => { if (r.url().includes('/api/passes')) asked.push(r.method()); };
  page.on('request', note);
  const says = (re, what) => until((src) => { const m = (document.querySelector('.drawer:not(.hidden)')?.textContent || '').match(new RegExp(src)); return m && m[0]; }, re.source, 15000, what);
  try {
    await until(() => document.querySelector('[data-key="passes"]') && /[1-9]/.test(document.querySelector('.lrow[data-key="planes"] .lcount')?.textContent || ''), null, 30000, 'the data');
    await click('[data-key="passes"]');
    await says(/SATELLITES OVER HOME/, "home's sky");
    const home = await says(/PASSES YOU CAN SEE IF THE SKY IS CLEAR: \d+|NO PASSES ABOVE/, "home's passes");
    if (asked.length) throw new Error("home's passes come with the data, yet the page asked for them");
    const answers = await page.evaluate(() => {
      document.querySelector('.drawer [data-sky="all"]')?.click();
      return [...document.querySelectorAll('.drawer .crow')].map((r) => r.textContent).filter((t) => !/YOU CAN SEE IT|NO: (THE SKY IS TOO BRIGHT|IT IS IN EARTH'S SHADOW|TOO FAINT|IT COULD BE SEEN UNTIL)/.test(t));
    });
    if (answers.length) throw new Error('rows with no answer: ' + answers.slice(0, 2).join(' | '));
    await shot('sky-home');
    await click('.drawer [data-sky="pick"]');
    if (await shown('.drawer')) throw new Error('the drawer stayed in the way of the pick');
    // Esc gives up the pick and brings the drawer back; the measuring tool takes the clicks over.
    await key('Escape');
    await says(/SATELLITES OVER HOME/, 'the drawer again after Esc');
    await click('.drawer [data-sky="pick"]');
    const vp = page.viewport();
    await page.mouse.click(vp.width / 2, vp.height / 2 - 40);
    await says(/SATELLITES OVER THE PLACE YOU PICKED/, 'the place picked');
    const up = await says(/\d+ UP AT \d\d:\d\d:\d\d UTC/, 'what is up now');
    await says(/A RECORDING HOLDS NO ORBIT DATA/, 'why there are no passes');
    // [rows, how many the list says are up]; read together, since it renews itself.
    const listed = () => page.evaluate(() => { const l = document.querySelector('.drawer [data-sky-up]'); return [l.querySelectorAll('.crow').length, parseInt(l.querySelector('.cwhy').textContent, 10)]; });
    if ((await listed())[1] > 6) {
      await click('.drawer [data-sky="up"]');
      const [rows, said] = await listed();
      if (rows !== said) throw new Error(`SHOW ALL lists ${rows} of ${said}`);
      await click('.drawer [data-sky="up"]');
    }
    if (asked.join() !== 'POST') throw new Error('one pick must be one question to the program: ' + asked);
    await shot('sky-picked');
    const link = await page.evaluate(() => location.hash);
    if (/sky|pick/.test(link)) throw new Error('the place picked went into the link: ' + link);
    return `home: ${home} · picked: ${up}`;
  } finally {
    page.off('request', note);
    await page.evaluate(() => document.querySelector('[data-act="close-drawer"]')?.click());
  }
});

// The same drawer in the other looks and on a phone: nothing past its edge, and a tap picks a place.
await check('Satellites drawer: Atlas, Classic and phones', async () => {
  const bad = [];
  try {
    for (const [name, look, phone] of [['atlas', '&look=atlas', false], ['phone', '', true], ['atlas-phone', '&look=atlas', true], ['classic-phone', '&look=classic', true]]) {
      const [w, h] = phone ? [390, 844] : [1600, 900];
      await page.setViewport(phone ? { width: w, height: h, isMobile: true, hasTouch: true } : { width: w, height: h });
      await fresh(`/?setup=0${look}#v=46.500,8.000,3.00,0,0.0,0.0`);
      await until(() => document.querySelector('[data-key="passes"]') && /[1-9]/.test(document.querySelector('.lrow[data-key="planes"] .lcount')?.textContent || ''), null, 30000, 'the data');
      await page.evaluate(() => document.querySelector('[data-key="passes"]').click());
      await until(() => document.querySelector('.drawer:not(.hidden) [data-sky-up] .crow'), null, 15000, 'what is up over home');
      await sleep(500);
      const wide = () => page.evaluate(() => {
        const d = document.querySelector('.drawer');
        const r = d.getBoundingClientRect();
        const out = [...d.querySelectorAll('button, .cwhy, .prov, .ttitle span, .dim')].filter((e) => { const q = e.getBoundingClientRect(); return q.width && (q.right > r.right + 1 || q.left < r.left - 1 || e.scrollWidth > e.clientWidth + 1 && e.tagName === 'BUTTON'); });
        return out.slice(0, 3).map((e) => e.textContent.slice(0, 40)).join(' | ');
      });
      const home = (await wide()) || (await lasting(drawerFault));
      if (home) bad.push(`${name}, home: ${home}`);
      await shot(`sky-${name}`);
      await page.evaluate(() => document.querySelector('.drawer [data-sky="pick"]').click());
      await sleep(500);
      await page.mouse.click(w / 2, h / 2 - 20);
      await until(() => /PLACE YOU PICKED/i.test(document.querySelector('.drawer:not(.hidden)')?.textContent || ''), null, 15000, `${name}: the place picked`);
      const picked = await wide();
      if (picked) bad.push(`${name}, picked: ${picked}`);
    }
    if (bad.length) throw new Error(bad.join(' · '));
    return 'nothing runs past the drawer';
  } finally {
    await page.setViewport({ width: 1600, height: 900 });
    await page.evaluate(() => document.querySelector('[data-act="close-drawer"]')?.click());
  }
});

// The round 9 tools share the globe's clicks, the drawer and the top of the page. Directions are
// off with a recording, so the page is told here that they are on; no route is asked for.
await check('Drawing, directions, measuring, Nearby and search take turns', async () => {
  const id = await page.evaluateOnNewDocument(() => {
    const real = window.fetch;
    window.fetch = async function (r, ...rest) {
      const a = await real.call(window, r, ...rest);
      if (!/\/api\/globe$/.test(r?.url || String(r)) || !a.ok) return a;
      const d = await a.json();
      d.directions = true;
      setTimeout(() => { window.__renewed = (window.__renewed || 0) + 1; }, 1000);
      return new Response(JSON.stringify(d), { status: 200, headers: { 'content-type': 'application/json' } });
    };
  });
  const vp = page.viewport();
  const at = async (dx, dy) => { await page.mouse.click(vp.width / 2 + dx, vp.height / 2 + dy); await sleep(400); };
  const drawer = (re, what) => until((src) => new RegExp(src).test(document.querySelector('.drawer:not(.hidden)')?.textContent || ''), re.source, 10000, what);
  // New data on the page, asked for with REFRESH NOW in Feed Health.
  const renew = async () => {
    const n = await page.evaluate(() => window.__renewed || 0);
    await click('.mixfeeds');
    await until(() => document.querySelector('.modal.health:not(.hidden) [data-key="refresh"]'), null, 5000, 'REFRESH NOW');
    await click('.modal.health [data-key="refresh"]');
    await click('[data-act="close-health"]');
    await until((was) => (window.__renewed || 0) > was, n, 90000, 'new data');
  };
  const buttons = () => page.evaluate(() => [...document.querySelectorAll('.card .cacts :is(button, a)')].map((b) => {
    const r = b.getBoundingClientRect();
    const c = document.querySelector('.card').getBoundingClientRect();
    return [b.textContent, r.width > 0 && r.left >= c.left && r.right <= c.right + 1];
  }));
  const says = [];
  try {
    if (!pin) throw new Error('the recording has no pin to open');
    for (const phone of [false, true]) {
      if (phone) await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
      await fresh(`/?setup=0${where(pin)}&inspect=event:${pin.id}`);
      await until(() => document.querySelector('.card:not(.hidden) [data-route]'), null, 30000, "DIRECTIONS on the event's card");
      const b = await buttons();
      for (const w of ['NEARBY', 'STREET PHOTOS', 'DIRECTIONS', 'SATELLITES']) if (!b.some(([t]) => t === w)) throw new Error(`no ${w} on the card: ${JSON.stringify(b)}`);
      const out = b.filter(([, ok]) => !ok).map(([t]) => t);
      await page.evaluate(() => document.querySelector('.card [data-route]').scrollIntoView({ block: 'center' }));
      await shot(phone ? 'together-card-phone' : 'together-card');
      if (out.length) throw new Error(`${phone ? 'phone: ' : ''}buttons run off the card: ${out}`);
    }
    await page.setViewport(vp);
    await fresh('/?setup=0#v=46.500,8.000,8.00,0,0.0,0.0&near=100');
    await drawer(/ITEMS/, 'the Nearby list');
    await until(() => document.querySelector('.hud-root') && document.querySelector('.lrow[data-key="planes"]'), null, 10000, 'the layers');
    // Each list takes the drawer from Nearby and keeps it when new data comes in.
    await key('k');
    await renew();
    if (!(await shown('.drawer .drawpane'))) throw new Error('the Nearby list took the drawer back from DRAW');
    await key('b');
    await drawer(/ITEMS/, 'the Nearby list again');
    await key('y');
    await renew();
    await drawer(/GET ROUTE/, 'directions to keep the drawer');
    // Picking an end, then a drawing tool: the click is the drawing's.
    await click('.drawer [data-route="pick-to"]');
    await key('k');
    await inDraw('line');
    await at(-300, 60);
    await barSays(/^Line · click the next point/, "the click to go to the drawing");
    if (await shown('.drawer')) throw new Error('the click also picked an end for directions');
    // The other way round: picking an end puts the drawing tool away.
    await key('y');
    await click('.drawer [data-route="pick-to"]');
    if (await shown('.drawbar')) throw new Error('the drawing bar stayed while picking an end');
    await at(-300, -60);
    await drawer(/Picked on the globe/, 'the end picked');
    if ((await drawn()).length) throw new Error('the click also drew something');
    // Picking, then measuring.
    await click('.drawer [data-route="pick-to"]');
    await key('x');
    await at(-300, 60);
    if (await shown('.drawer')) throw new Error('the click went to directions, not to measuring');
    await at(-200, 60);
    await noteSays(/KM|MI/i, 'the measured distance');
    await key('x');
    // A search while drawing: the bar and the answer both stay readable, in both layouts.
    for (const classic of [false, true]) {
      await fresh(`/?setup=0${classic ? '&look=classic' : ''}#v=46.500,8.000,8.00,0,0.0,0.0`);
      await key('k');
      await inDraw('line');
      await typeSearch('help');
      await until(() => document.querySelector('.answer:not(.hidden)'), null, 8000, 'the answer');
      await sleep(500);
      await shot(classic ? 'together-classic' : 'together-search');
      const hit = await page.evaluate(() => {
        const [a, b, c] = ['.drawbar', '.answer', '.bar'].map((s) => document.querySelector(s).getBoundingClientRect());
        const over = (p, q) => p.left < q.right && p.right > q.left && p.top < q.bottom && p.bottom > q.top;
        return [over(a, b) && 'answer', over(a, c) && 'search bar', (a.top < 0 || a.bottom > innerHeight) && 'edge of the screen'].filter(Boolean).join(', ');
      });
      if (hit) throw new Error(`${classic ? 'classic' : 'new'} look: the drawing bar covers the ${hit}`);
      says.push(classic ? 'classic' : 'new look');
      await page.evaluate(() => document.querySelector('[data-act="close-answer"]')?.click());
      await key('Escape');
    }
  } finally {
    await page.removeScriptToEvaluateOnNewDocument(id.identifier);
    await page.setViewport(vp);
    await fresh('/');
  }
  return 'clicks go to one tool at a time; bar clear in the ' + says.join(' and the ');
});

// The glass look and a phone with a card open, which the route check below does not cover.
await check('Map credit, card and answer keep apart on a phone, and in the glass look', async () => {
  const vp = page.viewport();
  const bad = [];
  const glass = (on) => page.evaluate((v) => {
    const s = JSON.parse(localStorage.getItem('globe.mix.v1') || '{}');
    s.glass = v;
    localStorage.setItem('globe.mix.v1', JSON.stringify(s));
  }, on);
  const phone = { width: 390, height: 844, isMobile: true, hasTouch: true };
  const see = async (name) => { const f = await lasting(creditFault); if (f) bad.push(`${name}: ${f}`); await shot(name); };
  try {
    if (!pin) throw new Error('the recording has no pin to open');
    await page.setViewport(phone);
    await fresh(`/?setup=0#v=${pin.lat.toFixed(3)},${pin.lon.toFixed(3)},900.00,0,0.0,0.0&inspect=event:${pin.id}`);
    await until(() => document.querySelector('.card:not(.hidden) [data-act="close"]'), null, 30000, 'the card');
    await until(() => document.querySelector('.attrib:not(.hidden)'), null, 30000, 'the close-up');
    await sleep(1500);
    await see('credit-card-phone');
    // The card's close button can be pressed, not lost under the tabs.
    const x = await page.evaluate(() => {
      document.querySelector('.card').scrollTop = 0;
      const r = document.querySelector('.card [data-act="close"]').getBoundingClientRect();
      const top = document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2);
      return top?.closest('[data-act="close"]') ? '' : `the card's close button is under ${top?.tagName}.${top?.className}`;
    });
    if (x) bad.push(x);
    // A small phone, and one on its side: the card, the time bar, the zoom buttons and the credit.
    for (const [name, size] of [['small', { width: 360, height: 667 }], ['side', { width: 844, height: 390 }]]) {
      await page.setViewport({ ...phone, ...size });
      await sleep(600);
      for (const f of [await overlap('.card', '.mixtabs'), await overlap('.card', '.timebar'), await overlap('.card', '.rail'), await lasting(creditFault), await pressFault('.card [data-act="close"]')]) if (f) bad.push(`card, ${name} phone: ${f}`);
      await shot(`credit-card-${name}`);
    }
    await page.setViewport(phone);
    // Drawing with the card still open: the bar, the card and the zoom buttons stay apart.
    await key('k');
    await inDraw('line');
    await until(() => document.querySelector('.drawbar:not(.hidden)'), null, 5000, 'the drawing bar');
    if (!(await shown('.card'))) throw new Error('the card closed when drawing started');
    for (const f of [await overlap('.drawbar', '.card'), await overlap('.card', '.rail'), await lasting(() => overlap('.asstlaunch', '.card')), await lasting(creditFault), await pressFault('.card [data-act="close"]')]) if (f) bad.push(`drawing with a card: ${f}`);
    await shot('credit-card-drawing');
    await click('.drawbar [data-draw="stop"]');
    await click('[data-act="close-drawer"]'); // DONE goes back to the drawing panel
    await click('.card [data-act="close"]');
    await typeSearch('help');
    await until(() => document.querySelector('.answer:not(.hidden)'), null, 8000, 'the answer');
    // The ASSIST button moves off the answer, and the zoom buttons come back after it.
    const on = await lasting(() => overlap('.asstlaunch', '.answer'));
    if (on) bad.push(on);
    await see('credit-answer-phone');
    await click('[data-act="close-answer"]');
    const zoom = await lasting(() => pressFault('.rail .rbtn'));
    if (zoom) bad.push('after the answer: ' + zoom);
    await key('h');
    await sleep(800);
    if (!(await q('.hud-root.clean'))) throw new Error('H did not start the clean view');
    const clean = await page.evaluate(() => Number(getComputedStyle(document.querySelector('.attrib')).opacity));
    if (clean < 0.9) bad.push('clean view hides the map credit');
    await key('h');
    await glass(true);
    for (const [name, size] of [['credit-glass-phone', phone], ['credit-glass-laptop', { width: 1280, height: 800 }]]) {
      await page.setViewport(size);
      await fresh('/?setup=0#v=40.7300,-73.9950,900.00,0,0.0,0.0');
      await until(() => document.querySelector('.hud-root.mix:not(.ops)') && document.querySelector('.attrib:not(.hidden)'), null, 30000, 'the glass look close up');
      await sleep(1500);
      await see(name);
      const under = await page.evaluate(() => {
        const t = document.querySelector('.mixtabs').getBoundingClientRect();
        const c = document.querySelector('.mixhero .chips').getBoundingClientRect();
        return c.top < t.bottom && c.bottom > t.top && c.left < t.right && c.right > t.left;
      });
      if (under) bad.push(`${name}: the status chips are under the tabs`);
      if (await q('.mixhero .since:not(.hidden)')) {
        const since = await pressFault('.mixhero .since');
        if (since) bad.push(`${name}: ${since}`);
      }
    }
  } finally {
    await glass(false).catch(() => {});
    await page.setViewport(vp);
    await fresh('/');
  }
  if (bad.length) throw new Error(bad.join(' | '));
  return 'card, answer and clean view on a phone; glass on a phone and a laptop';
});

// The routing server's rules: the credit and a "fix the map" link on screen, and nothing asked
// without a press. The answer is a real drive it gave on December 24, 2026, kept for the unit
// tests, handed to the page here: this sends the server nothing.
await check('A route shows its credit and a fix the map link in every look', async () => {
  const osrm = JSON.parse(readFileSync(new URL('../../crates/server/src/testdata/osrm-drive.json', import.meta.url), 'utf8'));
  const r = osrm.routes[0];
  const route = {
    mode: 'car', km: r.distance / 1000, min: r.duration / 60, off_m: [0, 0],
    line: r.geometry.coordinates.map(([lon, lat]) => [lat, lon]),
    steps: r.legs[0].steps.map((s) => ({ text: s.name || 'Start', km: s.distance / 1000, lat: s.maneuver.location[1], lon: s.maneuver.location[0] })),
  };
  const id = await page.evaluateOnNewDocument((answer) => {
    const real = window.fetch;
    const json = (x) => new Response(JSON.stringify(x), { status: 200, headers: { 'content-type': 'application/json' } });
    window.__asked = 0;
    window.fetch = async function (q, ...rest) {
      const url = q?.url || String(q);
      if (url.includes('/api/directions')) { window.__asked += 1; return json(answer); }
      const a = await real.call(window, q, ...rest);
      if (!/\/api\/globe$/.test(url) || !a.ok) return a;
      return json({ ...(await a.json()), directions: true });
    };
  }, route);
  const vp = page.viewport();
  const asked = () => page.evaluate(() => window.__asked);
  // Which of the three links under `sel` can't be seen and clicked, and why.
  const look1 = (sel) => page.evaluate((s) => {
    const all = [...document.querySelectorAll(`${s} a`)];
    return ['openstreetmap.org/copyright', 'routing.openstreetmap.de/about', 'openstreetmap.org/fixthemap'].map((h) => {
      const a = all.find((e) => e.href.includes(h));
      if (!a) return `${h} missing`;
      for (let e = a; e; e = e.parentElement) if (Number(getComputedStyle(e).opacity) < 0.9) return `${h} faded`;
      const b = a.getClientRects()[0];
      const where = b && [b.left, b.top, b.right, b.bottom].map(Math.round).join(',');
      if (!b || b.left < 0 || b.top < 0 || b.right > innerWidth || b.bottom > innerHeight) return `${h} off the screen at ${where}`;
      const top = document.elementFromPoint((b.left + b.right) / 2, (b.top + b.bottom) / 2);
      return top === a ? '' : `${h} at ${where} is under ${top?.tagName}.${top?.className}`;
    }).filter(Boolean).join(', ');
  }, sel);
  // The drawer slides in, slowly on a runner that draws a 3D city without a graphics card.
  const lost = async (sel) => {
    let bad = '';
    for (const t0 = Date.now(); Date.now() - t0 < 8000; await sleep(250)) if (!(bad = await look1(sel))) break;
    return bad;
  };
  const bad = [];
  try {
    for (const [name, look, w, h] of [['new', '', 1600, 900], ['laptop', '', 1280, 800], ['atlas', '&look=atlas', 1600, 900], ['classic', '&look=classic', 1600, 900], ['phone', '', 390, 844], ['atlas-phone', '&look=atlas', 390, 844], ['classic-phone', '&look=classic', 390, 844]]) {
      const phone = name.endsWith('phone');
      await page.setViewport(phone ? { width: w, height: h, isMobile: true, hasTouch: true } : { width: w, height: h });
      await fresh(`/?setup=0${look}#v=40.7300,-73.9950,900.00,0,0.0,0.0`);
      await until(() => document.querySelector('.lrow[data-key="planes"]'), null, 30000, 'the layers');
      await sleep(1500);
      // With no route drawn the map's own credit has to be there all the same.
      const own = await lasting(creditFault);
      if (own) bad.push(`${name}, no route: ${own}`);
      if (phone) await shot(`map-credit-${name}`);
      await key('y');
      await until(() => document.querySelector('.drawer:not(.hidden) [data-route="go"]'), null, 10000, 'the directions drawer');
      if (await q('.routecredit')) throw new Error('a credit shows with no route');
      await click('.drawer [data-route="pick-to"]');
      await page.mouse.click(w / 2, h / 2);
      await until(() => document.querySelector('.drawer:not(.hidden) [data-route="go"]:not([disabled])'), null, 10000, 'both ends');
      await click('.drawer [data-route="mode"][data-route-n="1"]');
      await click('.drawer [data-route="swap"]');
      await sleep(1000);
      if (await asked()) throw new Error('a route was asked for before GET ROUTE was pressed');
      await click('.drawer [data-route="go"]');
      await until(() => document.querySelector('.drawer .cvalue'), null, 10000, 'the route');
      await until(() => document.querySelector('.attrib:not(.hidden) .routecredit'), null, 10000, 'the credit on the map');
      if (name !== 'laptop') await shot(`route-drawer-${name}`);
      for (const end of ['top', 'bottom']) {
        await page.evaluate((down) => { const d = document.querySelector('.drawer'); d.scrollTop = down ? d.scrollHeight : 0; }, end === 'bottom');
        await sleep(300);
        const inDrawer = await lost('.drawer .routetop');
        if (inDrawer) bad.push(`${name}, drawer scrolled to the ${end}: ${inDrawer}`);
      }
      const over = await lasting(drawerFault);
      if (over) bad.push(`${name}: ${over}`);
      if (name === 'laptop') await shot('route-drawer-laptop');
      await click('[data-act="close-drawer"]');
      await sleep(4000);
      const onMap = await lost('.routecredit');
      if (onMap) bad.push(`${name}, map: ${onMap}`);
      const back = await lasting(() => pressFault('.asstlaunch'));
      if (back) bad.push(`${name}, after the drawer: ${back}`);
      await shot(`route-credit-${name}`);
      if (name === 'new') {
        await key('h');
        await sleep(1000);
        const clean = await lost('.routecredit');
        if (clean) bad.push(`clean view: ${clean}`);
        await shot('route-credit-clean');
        await key('h');
      }
      if (phone) {
        // The drawing bar takes the same place under the top bar.
        await key('k');
        await inDraw('line');
        await until(() => document.querySelector('.drawbar:not(.hidden)'), null, 5000, 'the drawing bar');
        const drawing = await lost('.routecredit');
        if (drawing) bad.push(`${name}, drawing: ${drawing}`);
        await shot(`route-credit-drawing-${name}`);
        await click('.drawbar [data-draw="stop"]');
      }
      if ((await asked()) !== 1) throw new Error(`one press made ${await asked()} requests`);
      await key('y');
      await click('.drawer [data-route="clear"]');
      await until(() => !document.querySelector('.routecredit'), null, 5000, 'the credit to go with the route');
    }
  } finally {
    await page.removeScriptToEvaluateOnNewDocument(id.identifier);
    await page.setViewport(vp);
    await fresh('/');
  }
  if (bad.length) throw new Error('not clear on screen: ' + bad.join(' | '));
  return 'new look, laptop, atlas, classic, three phones (also while drawing) and clean view; one press, one request';
});

await check('A shared link pasted into the open tab opens', async () => {
  await fresh('/?setup=0#v=40.700,-74.000,3.00,0');
  await sleep(1500);
  await page.evaluate(() => { window.__before = true; location.hash = 'v=51.500,-0.120,6.00,0&near=100,51.5000,-0.1200'; });
  await until(() => !window.__before && document.querySelector('.hud-root.calm'), null, 30000, 'the link to load');
  const near = await until(() => { const d = document.querySelector('.drawer:not(.hidden)'); return d && /NEARBY/.test(d.textContent) && d.querySelector('.ckind').textContent; }, null, 15000, 'its Nearby circle');
  const hash = await page.evaluate(() => location.hash);
  if (!hash.startsWith('#v=51.5')) throw new Error('the view went back to ' + hash);
  return `${near} · ${hash}`;
});

await check('A saved .globe file opens with the day it was saved, and stays', async () => {
  await fresh('/?setup=0');
  await until(() => /RECORDED/.test(document.querySelector('.chip.live')?.textContent || ''), null, 20000, 'the first data');
  await page.evaluate(async () => {
    const j = await (await fetch('/api/export')).json();
    j.exported_at = Date.UTC(2026, 11, 1, 8, 5);
    j.data.recorded_at = 0;
    // A recording made before the first history step has none: its own pins stand in, so a replay always runs.
    if (!j.history.events.length) j.history.events = j.data.events.slice(0, 40).map((event) => ({ first_seen: event.fetched_at || Date.now(), event }));
    const list = new DataTransfer();
    list.items.add(new File([JSON.stringify(j)], 'saved.globe'));
    const input = document.querySelector('.hidden-file');
    input.files = list.files;
    input.dispatchEvent(new Event('change', { bubbles: true }));
  });
  const chip = () => page.evaluate(() => document.querySelector('.chip.live').textContent);
  await until(() => /REPLAY FILE/.test(document.querySelector('.chip.live').textContent), null, 20000, 'the file to open');
  if (!/SAVED 2026-12-01 08:05 UTC · NOT LIVE/.test(await chip())) throw new Error(await chip());
  // The page's clock goes back to the day it was saved, and keeps running.
  const clock = () => page.evaluate(() => document.querySelector('.clock').textContent);
  await until(() => /^08:0[5-9]:/.test(document.querySelector('.clock').textContent), null, 15000, 'the page clock to go back to 08:05');
  const first = await clock();
  await until((was) => document.querySelector('.clock').textContent !== was, first, 15000, 'the page clock to keep running');
  await sleep(2500);
  await shot('globe-file');
  // The file plays at once: its STOP button lifts the time bar, which stays clear of what is around it.
  const onBar = () => page.evaluate(() => {
    if (!document.querySelector('.chip.replay:not(.hidden)')) return ['no replay runs'];
    const b = document.querySelector('.timebar').getBoundingClientRect();
    if (!b.width) return ['no time bar'];
    return ['.toasts > .toast', '.chip.replay', '.bar', '.rail', '.asstlaunch'].filter((s) => [...document.querySelectorAll(s)].some((e) => {
      const a = e.getBoundingClientRect();
      return getComputedStyle(e).visibility !== 'hidden' && a.width > 0 && a.height > 0 && a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
    }));
  });
  let on = await onBar();
  if (on.length) throw new Error('on the time bar during a replay: ' + on.join(', '));
  const vp = page.viewport();
  await page.evaluate(() => [...document.querySelectorAll('.drawer button')].find((b) => /^[✕×]$/.test(b.textContent.trim()))?.click());
  // Same flags as before: changing those would load the page anew and lose the file.
  await page.setViewport({ ...vp, width: 390, height: 844 });
  await sleep(2500);
  await shot('globe-file-phone');
  on = await onBar();
  await page.setViewport(vp);
  if (on.length) throw new Error('on the time bar during a replay on a phone: ' + on.join(', '));
  await page.evaluate(() => [...document.querySelectorAll('button')].find((b) => /^refresh/i.test(b.textContent.trim()))?.click());
  await sleep(6500);
  if (!/REPLAY FILE/.test(await chip())) throw new Error('live data replaced the file: ' + (await chip()));
  return chip();
});

await check('No script errors on the page', async () => {
  if (errors.length) throw new Error(errors.slice(0, 5).join(' | '));
});

await browser.close();
const failed = results.filter((r) => !r[1]);
console.log(`\nFEATURE TEST: ${results.length - failed.length} passed, ${failed.length} failed`);
for (const [n, , m] of failed) console.log(`  failed: ${n} · ${m}`);
process.exit(failed.length ? 1 : 0);
