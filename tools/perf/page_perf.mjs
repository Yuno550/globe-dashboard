// CI helper (not shipped): opens the page in headless Chrome or Edge and
// measures it in three places: the start view, zoomed in over a busy part of
// Europe, and a 3D city close-up (then back out to the globe, to see what the
// close-up leaves behind). For each it reports the JS heap, the WebAssembly
// memory, an estimate of what the page put on the GPU (textures and buffers,
// counted as the page uploads them), each browser process's memory and CPU,
// and the frame time. Writes <out>/page.json.
//
// Usage: node page_perf.mjs <base url> <out folder> [browser path]
// The numbers never fail the run; a page that crashes or never starts does.
import puppeteer from 'puppeteer-core';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const base = (process.argv[2] || 'http://127.0.0.1:8796').replace(/\/$/, '');
const out = process.argv[3] || 'perf-out';
const win = process.platform === 'win32';
const candidates = [
  process.argv[4],
  process.env.PERF_BROWSER,
  '/usr/bin/google-chrome',
  'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
].filter(Boolean);
const browserPath = candidates.find((p) => existsSync(p));
if (!browserPath) throw new Error('no Chrome or Edge found');
mkdirSync(out, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const MB = (b) => Math.round((b / 1048576) * 10) / 10;

// Runs before the page's own scripts: counts what goes to the GPU and keeps
// hold of the WebAssembly memory so its size can be read.
function inject() {
  const st = (window.__perf = { tex: 0, buf: 0, rb: 0, ntex: 0, nbuf: 0, draws: 0, wasm: [] });
  const bpp = (f) => {
    switch (f) {
      case 0x1903: case 0x1909: case 0x8229: case 0x1906: return 1; // RED, LUMINANCE, R8, ALPHA
      case 0x190a: case 0x822b: return 2; // LUMINANCE_ALPHA, RG8
      case 0x881a: return 8; // RGBA16F
      case 0x8814: return 16; // RGBA32F
      case 0x822e: return 4; // R32F
      default: return 4; // RGB is stored as RGBA on most GPUs
    }
  };
  const texSize = new WeakMap(); // texture -> {levels: Map(key -> bytes)}
  const bufSize = new WeakMap();
  const state = new WeakMap(); // context -> {unit, tex: Map(unit:target -> tex), buf: Map(target -> buf)}
  const S = (gl) => {
    let s = state.get(gl);
    if (!s) state.set(gl, (s = { unit: 0x84c0, tex: new Map(), buf: new Map() }));
    return s;
  };
  const addTex = (gl, target, key, bytes) => {
    const s = S(gl);
    const t = s.tex.get(s.unit + ':' + (target >= 0x8515 && target <= 0x851a ? 0x8513 : target));
    if (!t) return;
    let m = texSize.get(t);
    if (!m) texSize.set(t, (m = new Map()));
    const old = m.get(key) || 0;
    m.set(key, bytes);
    st.tex += bytes - old;
  };
  const dims = (src) => {
    if (!src) return [0, 0];
    return [src.naturalWidth || src.videoWidth || src.displayWidth || src.width || 0, src.naturalHeight || src.videoHeight || src.displayHeight || src.height || 0];
  };
  for (const C of [window.WebGL2RenderingContext, window.WebGLRenderingContext]) {
    if (!C) continue;
    const P = C.prototype;
    const wrap = (name, f) => {
      const orig = P[name];
      if (!orig) return;
      P[name] = function (...args) {
        try { f.call(this, args); } catch (e) { /* counting never breaks drawing */ }
        return orig.apply(this, args);
      };
    };
    wrap('activeTexture', function ([u]) { S(this).unit = u; });
    wrap('bindTexture', function ([target, t]) { S(this).tex.set(S(this).unit + ':' + target, t); if (t && !texSize.has(t)) { texSize.set(t, new Map()); st.ntex++; } });
    wrap('texImage2D', function (a) {
      let w, h, fmt;
      if (a.length >= 8 && typeof a[3] === 'number' && typeof a[4] === 'number' && typeof a[5] === 'number') [w, h, fmt] = [a[3], a[4], a[2]];
      else { [w, h] = dims(a[5]); fmt = a[2]; }
      addTex(this, a[0], a[0] + ':' + a[1], w * h * bpp(fmt));
    });
    wrap('texStorage2D', function ([target, levels, fmt, w, h]) {
      let b = 0;
      for (let i = 0; i < levels; i++) b += Math.max(1, w >> i) * Math.max(1, h >> i) * bpp(fmt);
      addTex(this, target, target + ':storage', b);
    });
    wrap('generateMipmap', function ([target]) {
      const s = S(this);
      const t = s.tex.get(s.unit + ':' + target);
      const m = t && texSize.get(t);
      if (!m) return;
      const l0 = m.get(target + ':0') || 0;
      addTex(this, target, target + ':mips', Math.round(l0 / 3));
    });
    wrap('deleteTexture', function ([t]) {
      const m = t && texSize.get(t);
      if (!m) return;
      for (const v of m.values()) st.tex -= v;
      texSize.delete(t);
      st.ntex--;
    });
    wrap('bindBuffer', function ([target, b]) { S(this).buf.set(target, b); if (b && !bufSize.has(b)) { bufSize.set(b, 0); st.nbuf++; } });
    wrap('bufferData', function (a) {
      const b = S(this).buf.get(a[0]);
      if (!b) return;
      let n = typeof a[1] === 'number' ? a[1] : a[1] ? a[1].byteLength : 0;
      if (a.length >= 5 && typeof a[4] === 'number' && a[4] > 0) n = a[4] * (a[1].BYTES_PER_ELEMENT || 1);
      st.buf += n - (bufSize.get(b) || 0);
      bufSize.set(b, n);
    });
    wrap('deleteBuffer', function ([b]) {
      if (!b || !bufSize.has(b)) return;
      st.buf -= bufSize.get(b);
      bufSize.delete(b);
      st.nbuf--;
    });
    wrap('renderbufferStorage', function ([, fmt, w, h]) { st.rb += w * h * bpp(fmt); });
    for (const d of ['drawArrays', 'drawElements', 'drawArraysInstanced', 'drawElementsInstanced']) wrap(d, function () { st.draws++; });
  }
  // The page's WebAssembly memory.
  const keep = (r) => {
    try {
      const inst = r && (r.instance || r);
      const ex = inst && inst.exports;
      if (ex) for (const v of Object.values(ex)) if (v instanceof WebAssembly.Memory) st.wasm.push(v);
    } catch (e) { /* ignore */ }
    return r;
  };
  for (const name of ['instantiate', 'instantiateStreaming']) {
    const orig = WebAssembly[name];
    if (orig) WebAssembly[name] = function (...args) { return orig.apply(this, args).then(keep); };
  }
  // The first-run setup stays closed; the start-up screen still plays once.
  try { localStorage.setItem('globe.setup.v1', JSON.stringify({ done: true })); } catch (e) { /* private mode */ }
}

// Memory of each browser process, read by the operating system.
function osMemory(pids) {
  if (!pids.length) return {};
  try {
    const py = win ? 'python' : 'python3';
    return JSON.parse(execFileSync(py, [join(here, 'procstat.py'), ...pids.map(String)], { encoding: 'utf8' }));
  } catch (e) {
    return { error: String(e).slice(0, 200) };
  }
}

async function processes(browser) {
  const s = await browser.target().createCDPSession();
  const { processInfo } = await s.send('SystemInfo.getProcessInfo');
  await s.detach();
  return processInfo; // [{type, id, cpuTime}]
}

async function measure(browser, page, cdp, label, frameMs = 8000) {
  const p0 = await processes(browser);
  const d0 = await page.evaluate(() => window.__perf.draws);
  const frames = await page.evaluate(async (ms) => {
    const dt = [];
    let last = performance.now();
    const t0 = last;
    await new Promise((done) => {
      const step = (t) => {
        dt.push(t - last);
        last = t;
        if (t - t0 < ms) requestAnimationFrame(step);
        else done();
      };
      requestAnimationFrame(step);
    });
    dt.shift();
    dt.sort((a, b) => a - b);
    const q = (k) => dt[Math.min(dt.length - 1, Math.floor(dt.length * k))] || 0;
    const mean = dt.reduce((s, x) => s + x, 0) / Math.max(dt.length, 1);
    return { n: dt.length, mean: Math.round(mean * 10) / 10, p50: Math.round(q(0.5) * 10) / 10, p95: Math.round(q(0.95) * 10) / 10, max: Math.round((dt[dt.length - 1] || 0) * 10) / 10, slow: dt.filter((x) => x > 50).length };
  }, frameMs);
  const p1 = await processes(browser);
  const d1 = await page.evaluate(() => window.__perf.draws);
  const { metrics } = await cdp.send('Performance.getMetrics');
  const m = Object.fromEntries(metrics.map((x) => [x.name, x.value]));
  const gl = await page.evaluate(() => {
    const p = window.__perf;
    const wasm = p.wasm.reduce((s, m) => s + m.buffer.byteLength, 0);
    const c = document.querySelector('canvas');
    const canv = [...document.querySelectorAll('canvas')].reduce((s, x) => s + x.width * x.height * 4, 0);
    return { tex: p.tex, buf: p.buf, rb: p.rb, ntex: p.ntex, nbuf: p.nbuf, wasm, canvases: canv, w: c ? c.width : 0, h: c ? c.height : 0, dom: document.getElementsByTagName('*').length };
  });
  const byId = new Map(p0.map((x) => [x.id, x]));
  const secs = frameMs / 1000;
  const procs = p1.map((x) => ({ type: x.type, id: x.id, cpu_pct: Math.round(((x.cpuTime - (byId.get(x.id)?.cpuTime || 0)) / secs) * 1000) / 10 }));
  const mem = osMemory(procs.map((x) => x.id));
  let total = 0;
  for (const pr of procs) {
    const o = mem[String(pr.id)] || {};
    // Linux: proportional share (PSS), so shared pages aren't counted twice. Windows: private bytes.
    pr.mem_mb = MB(win ? o.private || 0 : o.pss || o.rss || 0);
    pr.rss_mb = MB(o.rss || 0);
    total += pr.mem_mb;
  }
  const kind = (t) => procs.filter((p) => p.type === t);
  const sum = (arr, k) => Math.round(arr.reduce((s, p) => s + p[k], 0) * 10) / 10;
  const r = {
    label,
    js_heap_used_mb: MB(m.JSHeapUsedSize || 0),
    js_heap_total_mb: MB(m.JSHeapTotalSize || 0),
    wasm_mb: MB(gl.wasm),
    gpu_textures_mb: MB(gl.tex),
    gpu_buffers_mb: MB(gl.buf),
    gpu_renderbuffers_mb: MB(gl.rb),
    textures: gl.ntex,
    buffers: gl.nbuf,
    canvas_px: `${gl.w}x${gl.h}`,
    canvases_mb: MB(gl.canvases),
    dom_nodes: gl.dom,
    total_mb: Math.round(total * 10) / 10,
    renderer_mb: sum(kind('renderer'), 'mem_mb'),
    gpu_process_mb: sum(kind('GPU'), 'mem_mb'),
    browser_mb: sum(kind('browser'), 'mem_mb'),
    renderer_cpu_pct: sum(kind('renderer'), 'cpu_pct'),
    gpu_cpu_pct: sum(kind('GPU'), 'cpu_pct'),
    total_cpu_pct: sum(procs, 'cpu_pct'),
    frame_ms_mean: frames.mean,
    frame_ms_p50: frames.p50,
    frame_ms_p95: frames.p95,
    frame_ms_max: frames.max,
    slow_frames: frames.slow,
    fps: frames.mean ? Math.round((1000 / frames.mean) * 10) / 10 : 0,
    draws_per_frame: frames.n ? Math.round((d1 - d0) / frames.n) : 0,
    processes: procs,
    os_memory_error: mem.error,
  };
  console.log(`${label}: total ${r.total_mb} MB (renderer ${r.renderer_mb}, GPU process ${r.gpu_process_mb}), JS heap ${r.js_heap_used_mb} MB, wasm ${r.wasm_mb} MB, GPU textures ~${r.gpu_textures_mb} MB in ${r.textures}, buffers ~${r.gpu_buffers_mb} MB in ${r.buffers}, frame ${r.frame_ms_mean} ms (p95 ${r.frame_ms_p95}), ${r.draws_per_frame} draws/frame, CPU ${r.total_cpu_pct}%`);
  return r;
}

async function open(url) {
  const browser = await puppeteer.launch({
    executablePath: browserPath,
    headless: 'new',
    args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars', '--no-first-run', '--no-default-browser-check'],
    defaultViewport: { width: 1600, height: 900 },
  });
  const page = await browser.newPage();
  const errors = [];
  const log = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => {
    const t = m.text();
    log.push(t);
    if (m.type() === 'error' && !/favicon|Failed to load resource/.test(t)) errors.push('console: ' + t);
  });
  await page.evaluateOnNewDocument(inject);
  const cdp = await page.createCDPSession();
  await cdp.send('Performance.enable');
  await page.goto(url, { waitUntil: 'load', timeout: 90000 });
  const t0 = Date.now();
  while (Date.now() - t0 < 60000) {
    if (await page.evaluate(() => !!document.querySelector('.hud-root.calm')).catch(() => false)) break;
    await sleep(500);
  }
  return { browser, page, cdp, errors, log, startMs: Date.now() - t0 };
}

async function shot(page, name) {
  try {
    writeFileSync(join(out, `page-${name}.jpg`), Buffer.from(await page.screenshot({ type: 'jpeg', quality: 60, encoding: 'base64' }), 'base64'));
  } catch (e) { /* a missing picture isn't a failure */ }
}

const result = { browser: browserPath, platform: process.platform, scenes: {} };
let failed = '';
const scenes = [
  // The globe as it opens, turning slowly, with every default layer on.
  { key: 'start', url: '/?setup=0', settle: 25000 },
  // Over Europe, close enough for planes, Baltic and Norwegian ships, Finnish trains and Norwegian buses.
  { key: 'busy', url: '/#v=57.500,12.000,5.50,0,0.0,20.0', settle: 25000 },
  // A 3D city close-up (Lower Manhattan), then back out to the globe.
  { key: 'city3d', url: '/#v=40.706,-74.011,8000.00,0,30.0,70.0', settle: 5000, tiles: 90000, back: true },
];
for (const sc of scenes) {
  let s;
  try {
    s = await open(base + sc.url);
    await sleep(sc.settle);
    if (sc.tiles) {
      // Wait for the 3D tiles, as tools/ci/shoot.mjs does.
      const t0 = Date.now();
      let ready = false;
      while (!ready && Date.now() - t0 < sc.tiles) {
        const g = s.log.filter((t) => /3D view: \d+ of \d+ tiles drawn/.test(t)).pop();
        const m = g && g.match(/3D view: (\d+) of (\d+) tiles drawn, \d+ kept, (\d+) loading/);
        ready = !!m && +m[2] > 0 && +m[1] >= +m[2] * 0.9 && +m[3] === 0;
        if (!ready) await sleep(1000);
      }
      console.log(`${sc.key}: 3D tiles ${ready ? 'ready' : 'still loading'} after ${Math.round((Date.now() - t0) / 1000)} s`);
    }
    const r = await measure(s.browser, s.page, s.cdp, sc.key);
    r.start_ms = s.startMs;
    await shot(s.page, sc.key);
    if (sc.back) {
      // Back out to the whole globe: what the close-up still holds afterwards.
      await s.page.evaluate(() => document.activeElement && document.activeElement.blur && document.activeElement.blur());
      const zoomNow = () => s.page.evaluate(() => {
        for (const c of document.querySelectorAll('.tcell')) if (c.querySelector('.tk')?.textContent.trim().toUpperCase() === 'ZOOM') return c.querySelector('.tv')?.textContent.trim();
        return '?';
      });
      const focus = await s.page.evaluate(() => (document.activeElement ? document.activeElement.tagName : 'none'));
      await s.page.keyboard.press('r'); // reset: the whole globe again
      // The page lets 3D tiles go 20 s after leaving the close-up; note where the view is meanwhile.
      let how = 'reset key';
      for (let i = 0; i < 8; i++) {
        await sleep(5000);
        const z = await zoomNow();
        const where = await s.page.evaluate(() => location.hash);
        console.log(`city3d: ${(i + 1) * 5} s after the ${how} (focus was ${focus}): zoom ${z}, view ${where}`);
        if (i === 0 && parseFloat(String(z).replace(/,/g, '')) > 60) {
          // Still close up: zoom out with the mouse wheel instead.
          how = 'mouse wheel';
          await s.page.mouse.move(800, 450);
          for (let k = 0; k < 40; k++) {
            await s.page.mouse.wheel({ deltaY: 400 });
            await sleep(150);
          }
        }
      }
      result.scenes['city3d_then_globe'] = await measure(s.browser, s.page, s.cdp, 'city3d_then_globe');
      await shot(s.page, 'city3d-then-globe');
    }
    r.errors = s.errors.slice(0, 10);
    if (s.errors.some((e) => /panicked|RuntimeError|unreachable/i.test(e))) failed += `${sc.key}: ${s.errors[0]}\n`;
    result.scenes[sc.key] = r;
  } catch (e) {
    failed += `${sc.key}: ${e.message}\n`;
    console.log(`${sc.key}: FAILED ${e.message}`);
  } finally {
    if (s) await s.browser.close().catch(() => {});
  }
}
writeFileSync(join(out, 'page.json'), JSON.stringify(result, null, 1));
if (failed) {
  console.log('The page crashed or never started:\n' + failed);
  process.exit(1);
}
