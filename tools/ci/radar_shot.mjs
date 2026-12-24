// CI helper (not shipped): switches the rain radar layer on in the live app, checks its
// picture arrives and changes the view, and saves pictures.
// Usage: node radar_shot.mjs <base url> <folder>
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
page.on('response', (r) => { if (/\/tex\/radar-\d+$/.test(r.url())) asked.push(r.status()); });
page.on('pageerror', (e) => console.log('page error:', e.message));
page.on('console', (m) => { if (/radar/i.test(m.text())) console.log('page:', m.text()); });

// Everything but the Earth, borders and names off, so what changes is the radar.
await page.goto(`${base}/?setup=0#v=39.000,-97.000,2.60,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
await page.waitForSelector('.lrow[data-key="radar"]', { timeout: 30000 });
await sleep(8000);
await page.evaluate(() => {
  for (const r of document.querySelectorAll('.lrow.on')) if (!['borders', 'labels'].includes(r.dataset.key)) r.click();
});
await sleep(3000);
if (asked.length) throw new Error('the radar picture was fetched with the layer off');

// Saves a picture of the page and returns it (base64 PNG).
async function look(name) {
  const png = await page.screenshot({ encoding: 'base64' });
  writeFileSync(`${dir}/${name}.png`, Buffer.from(png, 'base64'));
  // Into the log here: the step prints its pictures only when nothing after this fails.
  console.log(`=====SHOT ${name} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 70, encoding: 'base64' })}\n=====SHOT END`);
  return png;
}

// Counts the pixels in the middle of the view that differ between two pictures. Light
// rain is a dull blue and a dry day has little of it, so any clear change counts.
const changed = (a, b) => page.evaluate(async (...pics) => {
  const [p, q] = await Promise.all(pics.map(async (b64) => {
    const img = new Image();
    img.src = 'data:image/png;base64,' + b64;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = 700;
    c.height = 600;
    const x = c.getContext('2d');
    x.drawImage(img, 450, 150, 700, 600, 0, 0, 700, 600);
    return x.getImageData(0, 0, 700, 600).data;
  }));
  let n = 0;
  for (let i = 0; i < p.length; i += 4) if (Math.max(...[0, 1, 2].map((k) => Math.abs(p[i + k] - q[i + k]))) > 40) n++;
  return n;
}, a, b);

const before = await look('live-radar-off');
await sleep(6000);
// What moves by itself with the layer still off.
const idle = await changed(before, await page.screenshot({ encoding: 'base64' }));
await page.evaluate(() => document.querySelector('.lrow[data-key="radar"]').click());
for (let i = 0; i < 60 && !asked.length; i++) await sleep(500);
await sleep(6000);
const wet = await changed(before, await look('live-radar'));
const time = await page.evaluate(() => document.querySelector('.lrow[data-key="radar"] .lcount')?.textContent);
console.log(`radar: picture asked for ${asked.length} time(s) ${asked}, changed pixels ${wet} (${idle} with it off), layer row says ${time}`);
// The same on the light Atlas map; the layer choice is remembered.
await page.goto(`${base}/?setup=0&look=atlas#v=39.000,-97.000,2.60,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
await sleep(15000);
await look('live-radar-atlas');
await browser.close();
if (asked[0] !== 200) throw new Error('the radar picture did not arrive');
if (wet <= idle + 200) throw new Error('the radar layer changed nothing in the view');
