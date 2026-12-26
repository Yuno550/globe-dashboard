// CI helper (not shipped): opens the satellites over a place where it is evening now, checks that
// the answer comes from this program after one question, and prints a picture. The place is a
// round spot at 40 N on whichever meridian has 18:45 sun time, not anyone's.
// Usage: node sky_shot.mjs <base url>
import puppeteer from 'puppeteer-core';

const [base] = process.argv.slice(2);
const now = new Date();
const lon = Math.round(((18.75 - now.getUTCHours() - now.getUTCMinutes() / 60) * 15 + 540) % 360 - 180);
const browser = await puppeteer.launch({
  executablePath: '/usr/bin/google-chrome',
  headless: 'new',
  args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars'],
  defaultViewport: { width: 1600, height: 900 },
});
try {
  const page = await browser.newPage();
  let asked = 0;
  page.on('request', (r) => { if (r.url().includes('/api/passes')) asked += 1; });
  page.on('pageerror', (e) => console.log('page error:', e.message));
  await page.goto(`${base}/?setup=0#v=40.000,${lon.toFixed(3)},2.50,0,0.0,0.0`, { waitUntil: 'load', timeout: 60000 });
  await page.waitForFunction(() => /[1-9]/.test(document.querySelector('.lrow[data-key="sats"] .lcount')?.textContent || ''), { timeout: 30000 });
  await page.evaluate(() => document.querySelector('[data-key="passes"]').click());
  await page.waitForSelector('.drawer:not(.hidden) [data-sky="centre"]', { timeout: 10000 });
  const t0 = Date.now();
  await page.evaluate(() => document.querySelector('.drawer [data-sky="centre"]').click());
  const said = await (await page.waitForFunction(() => {
    const d = document.querySelector('.drawer:not(.hidden)');
    const lines = [...d.querySelectorAll('.cwhy')].map((e) => e.textContent);
    return lines.length > 1 && { lines, rows: [...d.querySelectorAll('.crow')].map((e) => [...e.children].map((c) => c.textContent).join(' | ')) };
  }, { timeout: 30000 })).jsonValue();
  console.log(`satellites over 40 N at 18:45 sun time: ${asked} question(s), ${Date.now() - t0} ms`, JSON.stringify(said.lines));
  for (const r of said.rows.slice(0, 5).concat(said.rows.slice(-4))) console.log('  ', r);
  // Headlines can name people, and the log is public.
  await page.evaluate(() => { for (const e of document.querySelectorAll('.toasts, .opsticker, .nlp-feed')) e.style.setProperty('display', 'none', 'important'); });
  console.log(`=====SHOT live-satellites BEGIN\n${await page.screenshot({ type: 'jpeg', quality: 80, encoding: 'base64' })}\n=====SHOT END`);
  if (asked !== 1) throw new Error('one press must be one question');
} finally {
  await browser.close();
}
