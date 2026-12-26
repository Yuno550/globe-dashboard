// CI helper (not shipped): the round 9 tools in one live view: a drawing, a searched address with a
// pin on it, a route, and a drawing tool on. Checks the name tags and bars don't sit on each other
// and saves pictures on a desktop, in the Atlas look and on a phone.
// One address search per picture. The route is a real drive the routing server gave on December 24,
// 2026, handed to the page here: the server is volunteer-run, and this sends it nothing. Usage: node together_shot.mjs <base url>
import { readFileSync } from 'node:fs';
import puppeteer from 'puppeteer-core';

const [base] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
// Drawings a person could have made: a park's outline and a pin on the searched address.
const drawings = JSON.stringify({ type: 'FeatureCollection', features: [
  { type: 'Feature', properties: { name: 'Park' }, geometry: { type: 'Polygon', coordinates: [[[-73.9995, 40.7308], [-73.9959, 40.7291], [-73.9952, 40.7308], [-73.9984, 40.7323], [-73.9995, 40.7308]]] } },
  { type: 'Feature', properties: { name: 'My pin' }, geometry: { type: 'Point', coordinates: [-73.98566, 40.74844] } },
] });
const osrm = JSON.parse(readFileSync(new URL('../../crates/server/src/testdata/osrm-drive.json', import.meta.url), 'utf8')).routes[0];
const drive = JSON.stringify({
  mode: 'car', km: osrm.distance / 1000, min: osrm.duration / 60, off_m: [0, 0],
  line: osrm.geometry.coordinates.map(([lon, lat]) => [lat, lon]),
  steps: osrm.legs[0].steps.map((s) => ({ text: s.name || 'Start', km: s.distance / 1000, lat: s.maneuver.location[1], lon: s.maneuver.location[0] })),
});
const problems = [];
try {
  for (const [name, look, phone] of [['live-together', '', false], ['live-together-atlas-phone', '&look=atlas', true]]) {
    const page = await browser.newPage();
    if (phone) await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true });
    page.on('pageerror', (e) => problems.push('page error: ' + e.message));
    await page.evaluateOnNewDocument((answer) => {
      const real = window.fetch;
      window.fetch = (q, ...rest) => (q?.url || String(q)).includes('/api/directions')
        ? Promise.resolve(new Response(answer, { status: 200, headers: { 'content-type': 'application/json' } }))
        : real.call(window, q, ...rest);
    }, drive);
    const picture = async (n) => console.log(`=====SHOT ${n} BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 75, encoding: 'base64' })}\n=====SHOT END`);
    const press = (sel) => page.evaluate((s) => document.querySelector(s).click(), sel);
    await page.goto(`${base}/styles.css`);
    await page.evaluate((d) => localStorage.setItem('gd_draw', d), drawings);
    await page.goto(`${base}/?setup=0${look}#v=40.7300,-73.9950,900.00,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
    await page.waitForSelector('.lrow[data-key="planes"]', { timeout: 30000 });
    await sleep(8000);
    await page.evaluate(() => { const s = document.querySelector('input.search'); s.value = ''; s.focus(); });
    await page.keyboard.type('fly to 350 5th Ave, New York');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => /Found online/.test(document.querySelector('.answer')?.textContent || ''), { timeout: 45000 });
    await sleep(12000);
    // A drawing tool on top of the answer and its list.
    await page.evaluate(() => document.activeElement?.blur());
    await page.keyboard.press('k');
    await press('.drawpane [data-draw="line"]');
    await sleep(1500);
    await picture(`${name}-search`);
    const hit = await page.evaluate(() => {
      const box = (s) => document.querySelector(s)?.getBoundingClientRect();
      const a = box('.drawbar');
      return ['.answer', '.results', '.bar', '.mixhead', '.asstlaunch'].filter((s) => { const b = box(s); return b && b.width && a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top; }).join(' ');
    });
    if (hit) problems.push(`${name}: the drawing bar covers ${hit}`);
    if (await page.evaluate(() => document.querySelector('.results').children.length)) problems.push(`${name}: the matches stayed over the globe while drawing`);
    await page.keyboard.press('Escape');
    // The route from home to a place picked on the globe, from the drawer.
    await page.keyboard.press('Escape');
    await page.keyboard.press('y');
    await page.waitForSelector('.drawer:not(.hidden) [data-route="pick-to"]', { timeout: 10000 });
    await press('.drawer [data-route="pick-to"]');
    const vp = page.viewport();
    await page.mouse.click(vp.width / 2, vp.height * 0.4);
    await page.waitForFunction(() => document.querySelector('.drawer:not(.hidden) [data-route="go"]:not([disabled])'), { timeout: 10000 });
    await press('.drawer [data-route="go"]');
    await page.waitForFunction(() => document.querySelector('.drawer .cvalue, .drawer p.bad'), { timeout: 45000 });
    if (phone) await press('[data-act="close-drawer"]');
    await sleep(20000);
    const got = await page.evaluate(() => document.querySelector('.drawer .cvalue, .drawer p.bad')?.textContent);
    console.log(name, got);
    if (!/^2\.5 mi/.test(got)) problems.push(`${name}: not the drive handed to the page: ${got}`);
    await picture(`${name}-route`);
    await page.close();
    await sleep(2000);
  }
} finally {
  await browser.close();
}
if (problems.length) throw new Error(problems.join(' | '));
