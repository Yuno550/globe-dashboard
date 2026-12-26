// CI helper (not shipped): presses SAT PHOTO over Lisbon in the live app, checks that nothing was
// asked before the press, that the photo arrives with its date and credit, and that the map credits
// it too, then takes it off again. Saves pictures.
// Usage: node sentinel_shot.mjs <base url> <folder>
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
let sent = 0;
page.on('request', (r) => { if (/\/sentinel/.test(r.url())) sent += 1; });
page.on('response', (r) => { if (/\/sentinel/.test(r.url())) asked.push(r.status()); });
page.on('pageerror', (e) => console.log('page error:', e.message));
const attrib = () => page.evaluate(() => document.querySelector('.attrib')?.textContent ?? '');
const text = () => page.evaluate(() => document.querySelector('.drawer')?.textContent ?? '');

async function look(name, extra) {
  await page.goto('about:blank');
  asked.length = 0;
  sent = 0;
  await page.goto(`${base}/?setup=0${extra}#v=38.7100,-9.1500,900.00,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForSelector('[data-key="sentinel"]', { timeout: 40000 });
  await sleep(8000);
  if (sent || /SATELLITE PHOTO/.test(await attrib())) throw new Error('a satellite photo was fetched before the press');
  const t0 = Date.now();
  await page.evaluate(() => document.querySelector('[data-key="sentinel"]').click());
  await page.waitForFunction(() => document.querySelector('.drawer .satimg')?.naturalWidth > 0 || !document.querySelector('[data-sentinel-wait]'), { timeout: 90000 });
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  await page.waitForFunction(() => /SATELLITE PHOTO OF/.test(document.querySelector('.attrib')?.textContent ?? ''), { timeout: 30000 }).catch(() => {});
  await sleep(6000);
  const [said, credit] = [await text(), await attrib()];
  writeFileSync(`${dir}/${name}.png`, Buffer.from(await page.screenshot({ encoding: 'base64' }), 'base64'));
  console.log(`=====SHOT ${name} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' })}\n=====SHOT END`);
  console.log(`satellite photo on the page (${name}): ${secs} s, answers ${asked}\n  drawer: ${said}\n  map credit: ${credit.slice(credit.indexOf('SATELLITE PHOTO'))}`);
  if (!/TAKEN 20\d\d-\d\d-\d\d \d\d:\d\d UTC/.test(said) || !/Contains modified Copernicus Sentinel data 20\d\d/.test(said)) throw new Error('no photo, or no date and credit with it');
  if (!/SATELLITE PHOTO OF 20\d\d-\d\d-\d\d: CONTAINS MODIFIED COPERNICUS SENTINEL DATA 20\d\d/.test(credit)) throw new Error('the map shows no credit for the photo');
}

await look('live-satphoto', '');
// Headlines can name people, and the log is public.
await page.evaluate(() => { for (const e of document.querySelectorAll('.toasts, .opsticker, .nlp-feed')) e.style.setProperty('display', 'none', 'important'); });
// The newest clear photo up to a year earlier, beside the first one.
const first = (await text()).match(/TAKEN (\S+)/)[1];
const n0 = sent;
const t1 = Date.now();
await page.evaluate(() => [...document.querySelectorAll('[data-sentinel="beside"]')].find((b) => !b.dataset.id).click());
await page.waitForFunction(() => document.querySelector('.drawer .satold')?.naturalWidth > 0 || !document.querySelector('[data-sentinel-wait]'), { timeout: 90000 });
await sleep(1500);
const both = (await text()).match(/LEFT: TAKEN (\S+) .*RIGHT: TAKEN (\S+) /);
await page.evaluate(() => document.querySelector('.satpair')?.scrollIntoView({ block: 'center' }));
console.log(`=====SHOT live-satphoto-compare BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' })}\n=====SHOT END`);
console.log(`compared in ${((Date.now() - t1) / 1000).toFixed(1)} s, ${sent - n0} requests from the page\n  drawer: ${await text()}`);
if (!both || both[2] !== first || (new Date(both[2]) - new Date(both[1])) / 864e5 < 364) throw new Error('no photo from a year earlier beside the first one');
if (sent - n0 !== 2) throw new Error('one press should ask for one photo and load one picture');
// The same drawer on a phone: everything inside it, and the slider still there to drag.
await page.setViewport({ width: 390, height: 844 });
await sleep(1500);
for (const [name, sel] of [['live-satphoto-compare-phone', '.satpair'], ['live-satphoto-compare-phone-end', '[data-sentinel="off"]']]) {
  await page.evaluate((s) => document.querySelector(s).scrollIntoView({ block: s === '.satpair' ? 'start' : 'end' }), sel);
  await sleep(500);
  console.log(`=====SHOT ${name} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' })}\n=====SHOT END`);
}
const wide = await page.evaluate(() => { const d = document.querySelector('.drawer'); const r = d.getBoundingClientRect(); return [...d.querySelectorAll('*')].filter((e) => { const b = e.getBoundingClientRect(); return b.width && (b.right > r.right + 1 || b.left < r.left - 1); }).map((e) => e.className || e.tagName); });
const slide = await page.evaluate(() => { const r = document.querySelector('.satslide').getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; });
console.log(`compare on a phone: slider ${slide.join(' x ')} px, past the edge: ${wide.join(', ') || 'nothing'}`);
if (wide.length || slide[0] < 200) throw new Error('the comparison does not fit a phone');
await page.setViewport({ width: 1600, height: 900 });
await sleep(1500);
const clip = () => page.evaluate(() => document.querySelector('.satold').style.clipPath);
const c0 = await clip();
await page.evaluate(() => { const s = document.querySelector('.satslide'); s.value = '20'; s.dispatchEvent(new Event('input', { bubbles: true })); });
if (c0 === (await clip()) || !/80/.test(await clip())) throw new Error('the slider does nothing: ' + (await clip()));
await page.evaluate(() => document.querySelector('[data-sentinel="swap"]').click());
await page.waitForFunction((d) => document.querySelector('.attrib')?.textContent.includes(`SATELLITE PHOTO OF ${d}`), { timeout: 15000 }, both[1]);
await sleep(4000);
console.log(`=====SHOT live-satphoto-before BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' })}\n=====SHOT END`);
await page.evaluate(() => document.querySelector('[data-sentinel="off"]').click());
await sleep(1500);
if (/SATELLITE PHOTO/.test(await attrib())) throw new Error('the photo stayed on the map');
await look('live-satphoto-atlas', '&look=atlas');
await browser.close();
