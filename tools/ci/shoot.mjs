// CI helper (not shipped): opens a page in Chrome, waits for the close-up 3D
// view to finish loading its tiles, prints the page's console and saves a picture.
// Usage: node shoot.mjs <url> <out.png> [max seconds] [WxH, a phone's size for a phone's page]
import puppeteer from 'puppeteer-core';
import { writeFileSync } from 'node:fs';

const [url, out, maxS = '75', size = '1600x900'] = process.argv.slice(2);
const [width, height] = size.split('x').map(Number);
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width, height, isMobile: width < 700, hasTouch: width < 700 },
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
// With base64 encoding puppeteer skips the file, so write it here.
const png = await page.screenshot({ encoding: 'base64' });
writeFileSync(out, Buffer.from(png, 'base64'));
// How much fine detail the middle of the picture has: the mean step between
// neighbouring pixels. A view hidden under one flat colour or blur scores near 0.
const detail = await page
  .evaluate(async (b64) => {
    const img = new Image();
    img.src = 'data:image/png;base64,' + b64;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = 800;
    c.height = 360;
    const x = c.getContext('2d');
    x.drawImage(img, 400, 200, 800, 360, 0, 0, 800, 360);
    const d = x.getImageData(0, 0, 800, 360).data;
    let sum = 0;
    let n = 0;
    for (let i = 0; i < d.length - 4; i += 4) {
      if ((i / 4) % 800 === 799) continue;
      sum += Math.abs(d[i] - d[i + 4]) + Math.abs(d[i + 1] - d[i + 5]) + Math.abs(d[i + 2] - d[i + 6]);
      n++;
    }
    return Math.round((sum / n) * 100) / 100;
  }, png)
  .catch(() => -1);
console.log(`shot ${out} after ${Math.round((Date.now() - t0) / 1000)} s, ready=${ready}, detail=${detail}, first tiles after ${first ?? '-'} s, loading line "${line}", last: ${last}`);
await browser.close();
