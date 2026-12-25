// CI helper (not shipped): asks for directions the way a person does (Y, pick the end on the
// globe, GET ROUTE), checks nothing is asked before the press and one request after it, and
// saves a picture. One look only, so a CI run asks the shared server once here; the credit in
// the other looks is checked by feature_test.mjs. Usage: node directions_shot.mjs <base url> <folder>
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
try {
  for (const [look, name] of [['', 'live-directions']]) {
    const page = await browser.newPage();
    const asked = [];
    page.on('request', (r) => { if (r.url().includes('/api/directions')) asked.push(r.url()); });
    page.on('pageerror', (e) => console.log('page error:', e.message));
    await page.goto(`${base}/?setup=0${look}#v=40.7300,-73.9950,900.00,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
    await page.waitForSelector('.lrow[data-key="planes"]', { timeout: 30000 });
    await sleep(12000);
    const press = (act) => page.evaluate((a) => document.querySelector(`.drawer [data-route="${a}"]`).click(), act);
    await page.keyboard.press('y');
    await page.waitForSelector('.drawer:not(.hidden) [data-route="go"]', { timeout: 10000 });
    await press('pick-to');
    await page.mouse.click(820, 430);
    await page.waitForFunction(() => document.querySelector('.drawer:not(.hidden) [data-route="go"]:not([disabled])'), { timeout: 10000 });
    if (asked.length) throw new Error('directions were asked for before GET ROUTE was pressed');
    await press('go');
    await page.waitForFunction(() => document.querySelector('.drawer .cvalue, .drawer p.bad'), { timeout: 45000 });
    await sleep(25000);
    const said = await page.evaluate(() => ({
      route: document.querySelector('.drawer .cvalue')?.textContent || '',
      problem: document.querySelector('.drawer p.bad')?.textContent || '',
      steps: [...document.querySelectorAll('.drawer .crow .ttitle')].map((e) => e.textContent),
      onMap: [...document.querySelectorAll('.attrib:not(.hidden) .routecredit a')].map((e) => e.href),
      credit: [...document.querySelectorAll('.drawer .routetop a')].map((e) => `${e.textContent} ${e.href}`),
    }));
    console.log(`${name}: asked ${asked.length} time(s)`, JSON.stringify(said));
    const jpg = await page.screenshot({ type: 'jpeg', quality: 80, encoding: 'base64' });
    writeFileSync(`${dir}/${name}.png`, Buffer.from(await page.screenshot({ encoding: 'base64' }), 'base64'));
    console.log(`=====SHOT ${name} BEGIN\n${jpg}\n=====SHOT END`);
    if (asked.length !== 1) throw new Error('one press must be one request');
    if (!said.route && !/asked too much|didn't load/.test(said.problem)) throw new Error('no route shown');
    if (said.route && (!said.steps.length || !said.credit.some((c) => c.includes('fixthemap')) || !said.onMap.some((c) => c.includes('fixthemap')))) throw new Error('steps or credit missing');
    await page.close();
  }
} finally {
  await browser.close();
}
