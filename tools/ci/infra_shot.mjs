// CI helper (not shipped): switches the undersea cable, data center and dam layers on in the
// live app, one at a time, checks each list arrives only then, and prints pictures.
// Usage: node infra_shot.mjs <base url> <folder>
import puppeteer from 'puppeteer-core';
import { writeFileSync } from 'node:fs';

const [base, dir] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
const asked = [];
const PATHS = { cables: '/data/cables.txt', datacenters: '/data/datacenters.txt', dams: '/api/dams' };
page.on('response', (r) => { const p = new URL(r.url()).pathname; if (Object.values(PATHS).includes(p)) asked.push(p); });
page.on('pageerror', (e) => console.log('page error:', e.message));
const bad = [];

async function look(name) {
  const jpg = await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' });
  writeFileSync(`${dir}/${name}.jpg`, Buffer.from(jpg, 'base64'));
  // Into the log here: the step prints its pictures only when nothing after this fails.
  console.log(`=====SHOT ${name} BEGIN\n${jpg}\n=====SHOT END`);
}
const open = async (hash, look = '') => {
  await page.goto('about:blank');
  await page.goto(`${base}/?setup=0${look}#v=${hash}`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForSelector('.lrow[data-key="dams"]', { timeout: 30000 });
  await sleep(6000);
};
// Only the map, the names and the wanted layers.
const only = (keys) => page.evaluate((keep) => {
  for (const r of document.querySelectorAll('.lrow[data-key]')) if (r.classList.contains('on') !== keep.includes(r.dataset.key)) r.click();
}, ['borders', 'labels', ...keys]);
const count = (k) => page.evaluate((s) => document.querySelector(s)?.textContent, `.lrow[data-key="${k}"] .lcount`);

// Pictures go into a public log, so they leave out EMODnet's cables, which are off by default
// (CREDITS.md says why). Their count and card are checked without a picture.
let europe = false;
await page.setRequestInterception(true);
page.on('request', async (r) => {
  if (europe || new URL(r.url()).pathname !== '/api/cables') return r.continue();
  try {
    const all = await (await fetch(r.url())).json();
    all.rows = all.rows.filter((x) => x.split('|')[1].startsWith('noaa-'));
    await r.respond({ status: 200, contentType: 'application/json', body: JSON.stringify(all) });
  } catch { await r.abort(); }
});
await open('35.000,-35.000,2.60,0,0.0,0.0');
if (asked.length) bad.push(`read with the layers off: ${asked}`);
for (const [key, name, hash] of [
  ['cables', 'live-cables', '45.000,-30.000,3.20,0,0.0,0.0'],
  ['datacenters', 'live-datacenters', '51.000,6.000,14.00,0,0.0,0.0'],
  ['dams', 'live-dams', '39.500,-119.000,9.00,0,0.0,0.0'],
]) {
  await open(hash);
  asked.length = 0;
  await only([key]);
  for (let i = 0; i < 40 && !(+(await count(key)) > 0); i++) await sleep(500);
  await sleep(2500);
  const n = await count(key);
  console.log(`${key}: layer row says ${n}, asked for ${asked}`);
  if (!(+n > 0)) bad.push(`${key}: no count`);
  if (asked.filter((p) => p === PATHS[key]).length !== 1) bad.push(`${key}: asked for ${asked.length} time(s)`);
  await look(name);
}
// The Hoover Dam's card from a link, with its layer still on; then the cables on the light map.
await open('36.016,-114.737,40.00,0,0.0,0.0&inspect=dam:NV10122');
const card = await page.evaluate(() => document.body.innerText.match(/Hoover Dam[\s\S]{0,300}/i)?.[0] || '');
console.log('dam card:', JSON.stringify(card));
if (!/HEIGHT/.test(card)) bad.push('the Hoover Dam card did not open');
await look('live-dam-card');
await only(['cables']);
await open('45.000,-30.000,3.20,0,0.0,0.0', '&look=atlas');
await look('live-cables-atlas');
// The cables the server adds from NOAA's charts and EMODnet: a longer list, once, and a card that names its source.
const all = await (await fetch(`${base}/api/cables`)).json();
const copied = await page.evaluate(() => fetch('/data/cables.txt').then((r) => r.text()).then((t) => t.split('\n').filter((l) => l && !l.startsWith('#')).length));
const health = await page.evaluate(() => fetch('/api/health').then((r) => r.json()));
console.log('added cables, by feed:', health.feeds.filter((f) => f.id.startsWith('cables')).map((f) => `${f.id} ${f.status}: ${f.note}`).join(' | '));
for (const [name, tag, hash] of [['live-cables-us', 'noaa-', '38.000,-71.000,9.00,0,0.0,0.0'], ['live-cables-pacific', 'noaa-', '32.000,-150.000,2.60,0,0.0,0.0'], ['live-cables-eu', 'shom-', '47.500,-3.500,14.00,0,0.0,0.0']]) {
  europe = tag !== 'noaa-';
  const more = europe ? all.rows : all.rows.filter((r) => r.split('|')[1].startsWith(tag));
  const row = more.find((r) => r.split('|')[1].startsWith(tag));
  if (!row) { bad.push(`no ${tag} cable`); continue; }
  await open(`${hash}&inspect=cable:${row.split('|')[1]}`);
  for (let i = 0; i < 40 && !(+(await count('cables')) > copied); i++) await sleep(500);
  await sleep(1500);
  const n = +(await count('cables')), said = await page.evaluate(() => document.body.innerText.match(/(NOAA Office of Coast Survey charts|EMODnet Human Activities, data)[^\n]*/i)?.[0] || '');
  console.log(`${name}: ${copied} in the copy + ${more.length} added, layer row says ${n}; card: ${said}`);
  if (n !== copied + more.length || !said) bad.push(`${name}: count ${n} or no card`);
  if (!europe) await look(name);
}
await browser.close();
if (bad.length) { console.log('INFRA PICTURES:', bad.join('; ')); process.exit(1); }
console.log('infra pictures: all as expected');
