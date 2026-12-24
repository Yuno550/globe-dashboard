// CI helper (not shipped): switches the wildlife layer on in the live app, opens cards the
// way a person would, and saves pictures. Usage: node wildlife_shot.mjs <base url> <folder>
// The log is public: the maps are centred on a whole degree, and of the cards only a CC0 one
// (which names nobody) is pictured, by itself and with its place blanked.
import puppeteer from 'puppeteer-core';
import { writeFileSync } from 'node:fs';

const [base, dir] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const list = (await (await fetch(`${base}/api/globe`)).json()).sightings || [];
if (!list.length) throw new Error('no sightings to show');
const near = (a) => list.filter((b) => Math.abs(a.lat - b.lat) < 5 && Math.abs(a.lon - b.lon) < 7).length;
const pickOne = (ok) => list.filter(ok).sort((a, b) => near(b) - near(a))[0];
const free = pickOne((s) => s.license.startsWith('CC0'));
const by = pickOne((s) => !s.license.startsWith('CC0'));

const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
const page = await browser.newPage();
page.on('pageerror', (e) => console.log('page error:', e.message));
const row = '.lrow[data-key="wildlife"]';
async function open(v, look = '') {
  // A new hash alone does not reload the page, so leave it first.
  await page.goto('about:blank');
  await page.goto(`${base}/?setup=0${look}#v=${v},0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForSelector(row, { timeout: 30000 });
  await sleep(8000);
}
async function look(name) {
  writeFileSync(`${dir}/${name}.png`, Buffer.from(await page.screenshot({ encoding: 'base64' }), 'base64'));
  // Into the log here: the step prints its pictures only when nothing after this fails.
  console.log(`=====SHOT ${name} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 70, encoding: 'base64' })}\n=====SHOT END`);
}
const at = (s, zoom) => `${s.lat},${s.lon},${zoom}`;
const wide = (s, zoom) => `${Math.round(s.lat)},${Math.round(s.lon)},${zoom}`;
// Clicks the sighting in the middle of the view and returns its card's text.
async function card(s) {
  await open(at(s, '400.00'));
  await page.mouse.click(800, 450);
  await sleep(1500);
  const t = await page.evaluate(() => [...document.querySelectorAll('.card:not(.hidden)')].map((e) => e.innerText).join('\n'));
  if (!/WILDLIFE SIGHTING/i.test(t)) throw new Error('no wildlife card opened');
  if (!t.toUpperCase().includes(s.license.toUpperCase())) throw new Error('the card does not name its license');
  return t;
}

await open(wide(free, '12.00'));
if (await page.evaluate((r) => document.querySelector(r).classList.contains('on'), row)) throw new Error('the layer was on before anyone asked');
await page.evaluate((r) => {
  for (const x of document.querySelectorAll('.lrow.on')) if (!['borders', 'labels'].includes(x.dataset.key)) x.click();
  document.querySelector(r).click();
}, row);
await sleep(3000);
await look('live-wildlife');
await open(wide(free, '1.20'));
await look('live-wildlife-world');
await open(wide(free, '12.00'), '&look=atlas');
await look('live-wildlife-atlas');
if (by) {
  const t = await card(by);
  if (!by.credit || !t.toUpperCase().includes(by.credit.toUpperCase())) throw new Error('a CC BY card without its credit');
  console.log('wildlife: a card under', by.license, 'credits its person');
}
const t = await card(free);
if (/CREDIT/i.test(t.replace(/CREDITS/gi, ''))) throw new Error('a CC0 card names a person');
// The card alone, its place blanked: no map and no coordinates around it.
const box = await page.evaluateHandle(() => [...document.querySelectorAll('.card:not(.hidden)')].find((e) => /WILDLIFE SIGHTING/i.test(e.innerText)));
const blanked = await box.evaluate((e) => {
  const v = [...e.querySelectorAll('.fcell')].filter((c) => /POSITION/i.test(c.querySelector('.fk').textContent)).map((c) => c.querySelector('.fv'));
  for (const x of v) x.textContent = '(not shown here)';
  return v.length === 1 && !/\d°/.test(e.innerText);
});
if (!blanked) throw new Error('the card still shows its place');
writeFileSync(`${dir}/live-wildlife-card.png`, Buffer.from(await box.asElement().screenshot({ encoding: 'base64' }), 'base64'));
console.log(`=====SHOT live-wildlife-card BEGIN\n${await box.asElement().screenshot({ type: 'jpeg', quality: 80, encoding: 'base64' })}\n=====SHOT END`);
console.log('wildlife: a CC0 card names its license and nobody');
await browser.close();
