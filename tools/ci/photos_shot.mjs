// CI helper (not shipped): presses STREET PHOTOS in the live app's Nearby list and on the
// light Atlas map, checks that pictures arrive with their credits, and saves pictures.
// Usage: node photos_shot.mjs <base url> <folder>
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
page.on('response', (r) => { if (/\/(api\/photos|photo\/)/.test(r.url())) asked.push(r.status()); });
page.on('pageerror', (e) => console.log('page error:', e.message));

async function look(name, extra) {
  await page.goto('about:blank');
  asked.length = 0;
  await page.goto(`${base}/?setup=0${extra}#v=48.8530,2.3499,1500.00,0,0.0,0.0&near=100`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForSelector('.drawer [data-photos]', { timeout: 40000 });
  await sleep(4000);
  if (asked.length) throw new Error('photos were fetched before the press');
  await page.evaluate(() => document.querySelector('.drawer [data-photos]').click());
  await page.waitForFunction(() => [...document.querySelectorAll('.sphoto img')].some((i) => i.complete && i.naturalWidth > 0), { timeout: 60000 }).catch(() => {});
  await sleep(4000);
  const got = await page.evaluate(() => [...document.querySelectorAll('.sphoto')].map((e) => {
    const i = e.querySelector('img');
    return [i.naturalWidth, i.naturalHeight, e.querySelector('.camnote').textContent];
  }));
  writeFileSync(`${dir}/${name}.png`, Buffer.from(await page.screenshot({ encoding: 'base64' }), 'base64'));
  console.log(`=====SHOT ${name} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' })}\n=====SHOT END`);
  console.log(`street photos on the page (${name}): ${got.length}, answers ${asked}`);
  // This log is public: the credits are checked below, without the people's names in the text.
  for (const g of got) console.log('  ', g.join(' | ').replace(/© [^·]+·/, '© (name) ·'));
  if (!got.some((g) => g[0] > 0)) throw new Error('no street photo loaded');
  if (got.some((g) => /[^\s@]@[\w-]/.test(g[2]))) throw new Error('a credit shows an email address');
  if (!got.every((g) => /©.+(CC BY-SA 4\.0|Licence Ouverte 2\.0)/.test(g[2]))) throw new Error('a photo has no credit');
}

await look('live-street-photos', '');
await look('live-street-photos-atlas', '&look=atlas');
await browser.close();
