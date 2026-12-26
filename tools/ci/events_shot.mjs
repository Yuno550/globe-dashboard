// CI helper (not shipped): switches the conflict report, shipwreck, storm outlook, US alert area and
// plate boundary layers on in the live app, checks that nothing is fetched before, opens a card of
// each and prints pictures. Usage: node events_shot.mjs <base url> <folder>
// The log is public: counts only, never an article's address or a wreck's place.
import puppeteer from 'puppeteer-core';
import { writeFileSync } from 'node:fs';

const [base, dir] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const KEYS = ['conflict', 'wrecks', 'outlook', 'usalerts', 'plates'];
const FEEDS = ['conflict', 'wrecks', 'wrecks_eu', 'storm_outlook', 'alerts_us'];
const bad = [];
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
const asked = [];
page.on('response', (r) => { const p = new URL(r.url()).pathname; if (/^\/api\/hazmap\/|plates\.txt$/.test(p)) asked.push(p.split('/').pop()); });
page.on('pageerror', (e) => bad.push('page error: ' + e.message));
const feeds = async () => (await (await fetch(`${base}/api/health`)).json()).feeds.filter((f) => FEEDS.includes(f.id));

async function look(name) {
  // Headlines can name people, and these pictures are public: hide the news, not this check's own layers.
  await page.evaluate(() => { for (const e of document.querySelectorAll('.toasts, .opsticker, .nlp-feed')) e.style.setProperty('display', 'none', 'important'); });
  const jpg = await page.screenshot({ type: 'jpeg', quality: 72, encoding: 'base64' });
  writeFileSync(`${dir}/${name}.jpg`, Buffer.from(jpg, 'base64'));
  console.log(`=====SHOT ${name} BEGIN\n${jpg}\n=====SHOT END`);
}
async function open(hash, look = '') {
  await page.goto('about:blank');
  await page.goto(`${base}/?setup=0${look}#v=${hash}`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForSelector('.lrow[data-key="plates"]', { timeout: 30000 });
  await sleep(4000);
}
// Only the map, the names and the wanted layers.
const only = (keys) => page.evaluate((keep) => {
  for (const r of document.querySelectorAll('.lrow[data-key]')) if (r.classList.contains('on') !== keep.includes(r.dataset.key)) r.click();
}, ['borders', 'labels', ...keys]);
const count = (k) => page.evaluate((s) => document.querySelector(s)?.textContent, `.lrow[data-key="${k}"] .lcount`);
// What a frame costs the page's own code (the drawing itself is the graphics card's work, which CI lacks).
async function cost(what) {
  const a = await page.metrics();
  const n = await page.evaluate(() => new Promise((done) => { let n = 0; const end = performance.now() + 3000; const f = (t) => { n++; if (t < end) requestAnimationFrame(f); else done(n); }; requestAnimationFrame(f); }));
  const b = await page.metrics();
  console.log(`cost, ${what}: ${((b.ScriptDuration - a.ScriptDuration) * 1000 / n).toFixed(1)} ms of script a frame, ${n} frames in 3 s`);
}
const list = async (k) => (await fetch(`${base}/api/hazmap/${k}`)).json();

await open('25.000,-40.000,1.00,0,0.0,0.0');
if (asked.length) bad.push(`read with the layers off: ${asked}`);
const early = await feeds();
console.log('before any layer is on:', early.map((f) => `${f.id} ${f.status}`).join(', '));
if (early.length !== FEEDS.length || early.some((f) => f.status !== 'off')) bad.push('a source was asked before its layer was on');
await only([]);
for (const [key, hash, wait] of [
  ['plates', '10.000,-140.000,1.10,0,0.0,0.0', 10],
  ['outlook', '38.000,-96.000,3.00,0,0.0,0.0', 40],
  ['usalerts', '38.000,-96.000,3.00,0,0.0,0.0', 60],
  ['wrecks', '52.000,-2.000,6.00,0,0.0,0.0', 100],
  ['conflict', '35.000,40.000,1.80,0,0.0,0.0', 170],
]) {
  await open(hash);
  if (key === 'wrecks') { await only([]); await sleep(1000); await cost('no layer'); }
  asked.length = 0;
  await only([key]);
  const t0 = Date.now();
  // Wrecks come from two sources and reports from many files: wait for the whole list.
  let whole = false;
  while (!whole && Date.now() - t0 < wait * 1000) {
    await sleep(1000);
    whole = (await count(key)) !== '' && (key === 'plates' || !(await list(key)).waiting);
  }
  await sleep(5000);
  const n = await count(key);
  console.log(`${key}: layer row says ${n || 'nothing'} after ${Math.round((Date.now() - t0) / 1000)} s`);
  // A quiet winter day can have no storm area at all.
  if (n === '' || (key !== 'outlook' && !(+n > 0))) bad.push(`${key}: the row says "${n}"`);
  if (KEYS.some((k) => k !== key && asked.includes(k))) bad.push(`${key}: another list was read too`);
  if (key !== 'plates') await cost(key);
  await look(`live-${key}`);
}
for (const f of await feeds()) console.log(`feed ${f.id}: ${f.status}, ${f.note}, ${Math.round(f.latency_ms)} ms`);

const [conf, wrecks, spc, wwa] = [await list('conflict'), await list('wrecks'), await list('outlook'), await list('usalerts')];
for (const [k, l] of Object.entries({ conf, wrecks, spc, wwa })) console.log(`${k}: ${l.items.length} items, ${Math.round(JSON.stringify(l).length / 1024)} KB, waiting: ${l.waiting}`);
console.log('wrecks from (0 Wikidata, 1 Shom, 2 Ireland, 3 Historic England, 4 Oxford):', JSON.stringify(wrecks.items.reduce((m, w) => ({ ...m, [w[5]]: (m[w[5]] || 0) + 1 }), Object.create(null))), 'with a year:', wrecks.items.filter((w) => w[4] !== null).length);
console.log('conflict report fields:', Object.keys(conf.items[0] || {}).join(', '), '| alert areas by level:', JSON.stringify(wwa.items.reduce((m, z) => { m[z.level] = (m[z.level] || 0) + 1; return m; }, {})), '| points:', wwa.items.reduce((n, z) => n + z.rings.reduce((a, r) => a + r.length, 0), 0));
if (conf.items.some((r) => r.link && !r.link.startsWith('https://'))) bad.push('a report link is not https');
const ring = (z) => z.rings[0].reduce((a, p) => [a[0] + p[0] / z.rings[0].length, a[1] + p[1] / z.rings[0].length], [0, 0]).map((x) => x.toFixed(2));
const titanic = wrecks.items.find((w) => /titanic/i.test(w[1])) || wrecks.items[0];
const top = conf.items[0], storm = spc.items.at(-1), alert = wwa.items.find((z) => z.level === 3) || wwa.items[0];
for (const [layer, name, key, at, zoom, want] of [
  ['conflict', 'conf', top && `conf:${top.id}`, top && [top.lat, top.lon], 8, /MACHINE-CODED[\s\S]*may be wrong[\s\S]*GDELT Project/i],
  ['wrecks', 'wreck', titanic && `wreck:${titanic[0]}`, titanic && [titanic[2], titanic[3]], 8, /SHIPWRECK[\s\S]*(CC0|CC BY)/i],
  ['outlook', 'spc', storm && `spc:${storm.id}`, storm && ring(storm), 4, /STORM OUTLOOK[\s\S]*not a warning/i],
  ['usalerts', 'wwa', alert && `wwa:${alert.id}`, alert && ring(alert), 8, /WEATHER ALERT AREA[\s\S]*National Weather Service/i],
  ['plates', 'plate', 'plate:0', [-54.6, 0], 4, /PLATE BOUNDARY[\s\S]*Peter Bird[\s\S]*Nordpil/i],
]) {
  if (!key) { console.log(`card ${name}: nothing to open`); continue; }
  await only([layer]);
  await open(`${at[0]},${at[1]},${zoom}.00,0,0.0,0.0&inspect=${key}`);
  let ok = false;
  for (let i = 0; i < 30 && !ok; i++) { ok = want.test(await page.evaluate(() => [...document.querySelectorAll('.card:not(.hidden)')].map((e) => e.innerText).join('\n'))); if (!ok) await sleep(500); }
  console.log(`card ${name}: ${ok ? 'as expected' : 'MISSING OR WRONG'}`);
  if (!ok) bad.push(`${name} card`);
  await look(`live-card-${name}`);
}
await open('38.000,-96.000,2.60,0,0.0,0.0', '&look=atlas');
await only(['plates', 'usalerts']);
await sleep(5000);
await look('live-events-atlas');
// The round's layers together (added when its branches were joined): an airport inside an alert area
// still opens its own card, and on a phone the layers and a card fit.
{
  const over = (z, a) => z.rings.reduce((hit, r) => r.reduce((h, p, i) => { const q = r[(i + 1) % r.length]; return (p[0] > a.lat) !== (q[0] > a.lat) && a.lon < ((q[1] - p[1]) * (a.lat - p[0])) / (q[0] - p[0]) + p[1] ? !h : h; }, hit), false);
  let air = [];
  for (let i = 0; i < 20 && !air.length; i++) { air = (await (await fetch(`${base}/api/avwx/metar`)).json()).metars; if (!air.length) await sleep(3000); }
  const port = air.find((a) => /^K/.test(a.id) && wwa.items.some((z) => over(z, a)));
  const all = ['usalerts', 'outlook', 'metar', 'avhaz', 'plates', 'wrecks', 'conflict'];
  if (!port) console.log('no airport inside an alert area right now');
  else {
    await only(['usalerts', 'outlook', 'metar', 'avhaz']);
    await open(`${port.lat},${port.lon},40.00,0,0.0,0.0`);
    await page.mouse.click(800, 450);
    await sleep(1500);
    const t = await page.evaluate(() => [...document.querySelectorAll('.card:not(.hidden), .nlp-spot')].filter((e) => e.checkVisibility()).map((e) => e.innerText).join('\n'));
    const ok = t.includes(port.id) && /FLIGHT CATEGORY/i.test(t);
    console.log('an airport inside an alert area:', ok ? 'its own card opens' : 'WRONG CARD ' + JSON.stringify(t.slice(0, 200)));
    if (!ok) bad.push('airport under an alert area');
    await look('live-joined');
  }
  await only(all);
  await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
  await open('38.000,-96.000,1.60,0,0.0,0.0');
  await look('live-joined-phone');
  if (alert) {
    const [la, lo] = ring(alert);
    await open(`${la},${lo},8.00,0,0.0,0.0&inspect=wwa:${alert.id}`);
    await sleep(2000);
    const box = await page.evaluate(() => { const c = document.querySelector('.card:not(.hidden)'); if (!c) return null; const r = c.getBoundingClientRect(); return [r.left, r.right, r.top, r.bottom].map(Math.round); });
    console.log('alert card on a phone, left right top bottom:', JSON.stringify(box));
    if (!box || box[0] < 0 || box[1] > 390 || box[2] < 0 || box[3] > 844) bad.push('the alert card does not fit a phone');
    await look('live-joined-card-phone');
  }
}
await browser.close();
if (bad.length) { console.log('EVENTS PICTURES:', bad.join('; ')); process.exit(1); }
console.log('events pictures: all as expected');
