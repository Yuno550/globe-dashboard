// CI helper (not shipped): opens an airline plane's card in the live app and checks its usual
// route and the line on the globe, then the airport weather and flight hazard layers with a card
// of each. Saves pictures. Usage: node flights_shot.mjs <base url> <folder>
import puppeteer from 'puppeteer-core';
import { writeFileSync } from 'node:fs';

const [base, dir] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const get = async (p, method = 'GET') => {
  const r = await fetch(base + p, { method, headers: { 'x-requested-with': 'globe' } });
  if (!r.ok) throw new Error(`${p}: ${r.status} ${await r.text()}`);
  return r.json();
};
// Waits for a list the server reads on its own timer.
async function until(p, some, secs) {
  let v;
  for (let i = 0; i < secs / 3; i++) { v = await get(p); if (some(v)) return v; await sleep(3000); }
  throw new Error(`nothing in ${p} after ${secs} s`);
}
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
const bad = [], asked = [];
page.on('pageerror', (e) => bad.push('page error: ' + e.message));
page.on('request', (r) => { const u = new URL(r.url()); if (/flightroute|avwx/.test(u.pathname)) asked.push(u.pathname + u.search); });
// What a person can read: the floating card, or the side panel that stands in for it.
const card = () => page.evaluate(() => [...document.querySelectorAll('.card:not(.hidden), .nlp-spot')].filter((e) => e.checkVisibility()).map((e) => e.innerText).join('\n'));
const count = (k) => page.evaluate((k) => +document.querySelector(`.lrow[data-key="${k}"] .lcount`).textContent, k);
async function open(hash, look = '') {
  await page.goto('about:blank');
  await page.goto(`${base}/?setup=0${look}#v=${hash}`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForSelector('.lrow[data-key="metar"]', { timeout: 30000 });
  await sleep(7000);
}
const only = (keys) => page.evaluate((keep) => {
  for (const r of document.querySelectorAll('.lrow[data-key]')) if (r.classList.contains('on') !== keep.includes(r.dataset.key)) r.click();
}, ['borders', 'labels', ...keys]);
async function look(name) {
  const jpg = await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' });
  writeFileSync(`${dir}/${name}.jpg`, Buffer.from(jpg, 'base64'));
  console.log(`=====SHOT ${name} BEGIN\n${jpg}\n=====SHOT END`);
}
async function part(name, run) {
  try { await run(); console.log('ok:', name); } catch (e) { bad.push(`${name}: ${e.message}`); await look('live-flights-failed').catch(() => {}); }
}

await part('usual route', async () => {
  const d = await until('/api/globe', (d) => d.planes.length > 200, 150);
  const air = d.planes.filter((p) => /^[A-Z]{3}\d/.test(p.cs) && !p.mil && ['A3', 'A5'].includes(p.cat));
  // A long flight still far from both ends shows best; most flight numbers are in the list.
  const km = (a, b) => { const r = Math.PI / 180, c = Math.sin(a[0] * r) * Math.sin(b[0] * r) + Math.cos(a[0] * r) * Math.cos(b[0] * r) * Math.cos((a[1] - b[1]) * r); return 6371 * Math.acos(Math.min(1, c)); };
  let best = null, found = 0, tried = 0;
  for (const p of air.filter((_, i) => i % Math.ceil(air.length / 40) === 0)) {
    tried += 1;
    const r = await get(`/api/flightroute?cs=${p.cs}`, 'POST');
    const s = r.stops.filter((x) => x.at);
    if (!r.stops.length) continue;
    found += 1;
    if (s.length !== 2) continue;
    const leg = km(s[0].at, s[1].at), here = [p.lat, p.lon], way = km(s[0].at, here) + km(here, s[1].at);
    if (way <= leg * 1.1 && leg < 9000 && (!best || leg > best.leg)) best = { p, s, leg };
  }
  console.log(`usual routes: ${found} of ${tried} airline flights are in the list (${air.length} airline planes of ${d.planes.length})`);
  if (!best) throw new Error('no plane near its usual route');
  const { p, s, leg } = best, zoom = Math.max(1.3, Math.min(8, 7000 / leg)).toFixed(2);
  const hash = `${p.lat.toFixed(2)},${p.lon.toFixed(2)},${zoom},0,0.0,0.0&inspect=plane:${p.id}`;
  await open(hash);
  asked.length = 0;
  await open(hash);
  const t = await card();
  console.log(`${p.cs}:`, JSON.stringify(t.slice(0, 700)), 'asked:', asked);
  if (!/USUAL ROUTE/i.test(t) || !t.toUpperCase().includes(`(${s[0].iata || s[0].code})`)) throw new Error('the card does not name the route');
  if (asked.filter((a) => a.startsWith('/api/flightroute')).length !== 1) throw new Error('asked ' + asked);
  await look('live-route');
  await open(hash, '&look=atlas');
  await look('live-route-atlas');
  // A plane that is not an airline's is never looked up.
  const own = d.planes.find((p) => /^N\d/.test(p.cs));
  if (own) {
    asked.length = 0;
    await open(`${own.lat.toFixed(2)},${own.lon.toFixed(2)},3.00,0,0.0,0.0&inspect=plane:${own.id}`);
    const t = await card();
    console.log('a private plane: card open', /PLANE/i.test(t), 'route asked for:', asked.length);
    if (asked.length || /USUAL ROUTE/i.test(t)) throw new Error('a private plane was looked up');
  }
});

await part('airport weather', async () => {
  const m = (await until('/api/avwx/metar', (v) => v.metars.length > 0, 60)).metars;
  if (m.length < 1000) throw new Error(`only ${m.length} airports`);
  asked.length = 0;
  await open('39.500,-90.000,4.50,0,0.0,0.0');
  if (asked.length) throw new Error('read with the layers off: ' + asked);
  await only(['metar']);
  await sleep(4000);
  console.log('airport weather row says', await count('metar'), 'of', m.length);
  if (!((await count('metar')) > 1000)) throw new Error('no count');
  await look('live-metar');
  const jfk = m.find((x) => x.id === 'KJFK') || m[0];
  await open(`${jfk.lat},${jfk.lon},40.00,0,0.0,0.0`);
  await page.mouse.click(800, 450);
  await sleep(1500);
  const t = await card();
  console.log('airport card:', JSON.stringify(t.slice(0, 700)));
  if (!t.includes(jfk.id) || !/FLIGHT CATEGORY/i.test(t)) throw new Error('no airport card');
  await look('live-metar-card');
});

await part('flight hazard areas', async () => {
  const h = (await until('/api/avwx/avhaz', (v) => v.at > 0, 60)).hazards;
  if (!h.length) throw new Error('no areas at all, which has not been seen');
  await open('40.000,-95.000,2.20,0,0.0,0.0');
  await only(['avhaz']);
  await sleep(4000);
  console.log('hazard row says', await count('avhaz'), 'of', h.length);
  if (!((await count('avhaz')) > 0)) throw new Error('no count');
  await look('live-hazards');
  await open('25.000,60.000,1.30,0,0.0,0.0', '&look=atlas');
  await look('live-hazards-atlas');
  // One SIGMET, clicked in its middle.
  const mid = (a, i) => a.ring.reduce((n, p) => n + p[i], 0) / a.ring.length;
  // Some outlines bend round their own middle (one follows the coast of Chile): not those.
  const holds = (a, y, x) => a.ring.reduce((hit, p, i) => { const q = a.ring[(i + 1) % a.ring.length]; return (p[0] > y) !== (q[0] > y) && x < ((q[1] - p[1]) * (y - p[0])) / (q[0] - p[0]) + p[1] ? !hit : hit; }, false);
  const span = (a) => Math.max(...a.ring.map((p) => p[1])) - Math.min(...a.ring.map((p) => p[1]));
  const one = h.filter((a) => a.product === 'SIGMET' && span(a) > 2 && span(a) < 15 && holds(a, mid(a, 0), mid(a, 1)) && [-0.3, 0.3].every((k) => holds(a, mid(a, 0) + k, mid(a, 1) + k)))[0];
  if (!one) return;
  await open(`${mid(one, 0).toFixed(3)},${mid(one, 1).toFixed(3)},8.00,0,0.0,0.0`);
  await page.mouse.click(800, 450);
  await sleep(1500);
  const t = await card();
  console.log('hazard card:', JSON.stringify(t.slice(0, 500)));
  if (!/FLIGHT HAZARD AREA/i.test(t)) throw new Error('no hazard card');
  await look('live-hazard-card');
});

await browser.close();
if (bad.length) { console.log('FLIGHT PICTURES:', bad.join('; ')); process.exit(1); }
console.log('flight pictures: all as expected');
