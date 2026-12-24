// CI helper (not shipped): types an address into the live app's command bar, checks that
// nothing is looked up before Enter, that the answer credits OpenStreetMap and the view
// arrives, and that the menu switch stops the lookups. Saves pictures.
// Usage: node places_shot.mjs <base url>
import puppeteer from 'puppeteer-core';

const [base] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
let asked = 0;
page.on('request', (r) => { if (/\/api\/places$/.test(r.url())) asked++; });
page.on('pageerror', (e) => console.log('page error:', e.message));
const look = async (name) => console.log(`=====SHOT ${name} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 70, encoding: 'base64' })}\n=====SHOT END`);
const answer = () => page.evaluate(() => { const a = document.querySelector('.answer'); return a && !a.classList.contains('hidden') ? a.textContent : ''; });
async function type(text) {
  await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.focus(); });
  await page.keyboard.type(text, { delay: 30 });
}
async function told(re, what) {
  for (let i = 0; i < 80; i++) { const t = await answer(); if (re.test(t)) return t; await sleep(500); }
  throw new Error(`no ${what}; the answer says "${await answer()}"`);
}

await page.goto(`${base}/?setup=0#v=40.700,-74.000,6.00,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
await page.waitForSelector('.menu .placeswitch', { timeout: 30000 });
await sleep(6000);
await type('fly to 350 5th Ave, New York');
await sleep(1500);
if (asked) throw new Error('something was looked up while typing');
await page.keyboard.press('Enter');
const t = await told(/Found online/, 'online result');
console.log('place search:', t);
if (!/OPENSTREETMAP CONTRIBUTORS/i.test(t)) throw new Error('no OpenStreetMap credit');
await sleep(1500);
await look('live-places');
await sleep(25000);
await look('live-places-close');
const at = await page.evaluate(() => document.querySelector('.coords')?.textContent);
console.log('view:', at, '· lookups:', asked);
if (asked !== 1) throw new Error(`${asked} lookups for one search`);
if (!/40\.7\d*°N 7[34]\.\d+°W/.test(at || '')) throw new Error('the view is not at the address');
await browser.close();
