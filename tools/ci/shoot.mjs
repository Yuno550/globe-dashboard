// CI helper (not shipped): opens a page in Chrome, waits for the close-up 3D
// view to finish loading its tiles, prints the page's console and saves a picture.
// Usage: node shoot.mjs <url> <out.png> [max seconds]
import puppeteer from 'puppeteer-core';

const [url, out, maxS = '75'] = process.argv.slice(2);
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
let last = '';
let ready = false;
let first = null;
const tStart = Date.now();
page.on('console', (m) => {
  const t = m.text();
  if (/3D (view|tile)|panicked|error/i.test(t)) console.log('page:', t);
  const g = t.match(/3D view: (\d+) of (\d+) tiles drawn, \d+ kept, (\d+) loading/);
  if (g) {
    last = t;
    if (first === null && +g[1] > 0) first = Math.round((Date.now() - tStart) / 100) / 10;
    if (+g[2] > 0 && +g[1] >= +g[2] * 0.9 && +g[3] === 0) ready = true;
  }
});
page.on('pageerror', (e) => console.log('page error:', e.message));
await page.goto(url, { waitUntil: 'load', timeout: 60000 });
const t0 = Date.now();
while (!ready && Date.now() - t0 < +maxS * 1000) await new Promise((r) => setTimeout(r, 1000));
await new Promise((r) => setTimeout(r, 2500));
const line = await page.evaluate(() => document.querySelector('.load3d')?.textContent || '').catch(() => '');
console.log(`shot ${out} after ${Math.round((Date.now() - t0) / 1000)} s, ready=${ready}, first tiles after ${first ?? '-'} s, loading line "${line}", last: ${last}`);
await page.screenshot({ path: out });
await browser.close();
