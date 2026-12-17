// Finds out what costs time in components of the application, alone in a page
// with answers of the test backend:
//
//   pnpm bench:build && node bench/bench.mjs [--json <file>] [--slower 4]
//
// Says why something is slow and whether a change helps, with nothing else in
// the way. How the application itself follows the hand is measured by
// `e2e/interaction.mjs` in CI: these numbers never stand for those.
import { writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inBrowser } from '../e2e/pages.mjs';

const option = (name, other) => { const i = process.argv.indexOf(`--${name}`); return i < 0 ? other : process.argv[i + 1]; };
const ROUNDS = Number(option('rounds', 5));
const slower = Number(option('slower', 4));
const RECORDER = `(() => {
  const pace = (window.pace = { frames: [], latency: [], long: 0, made: 0, empty: [] });
  let last = null;
  const tick = (now) => {
    if (last !== null) pace.frames.push(now - last);
    last = now;
    const list = document.querySelector('[data-testid="data-samples"]');
    if (list) {
      const r = list.getBoundingClientRect();
      const seen = [...list.querySelectorAll('[data-sample], [data-testid="data-sample"]')].filter((c) => { const b = c.getBoundingClientRect(); return b.bottom > r.top && b.top < r.bottom; });
      pace.empty.push(seen.length ? seen.filter((c) => { const i = c.querySelector('img'); return !i || !i.complete || !i.naturalWidth; }).length / seen.length : 1);
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  const after = new MessageChannel();
  let waiting = [];
  after.port1.onmessage = () => { const end = performance.now(); for (const t of waiting) pace.latency.push(end - t); waiting = []; };
  addEventListener('wheel', (e) => { const at = e.timeStamp; requestAnimationFrame(() => { waiting.push(at); after.port2.postMessage(0); }); }, { capture: true, passive: true });
  new PerformanceObserver((l) => { pace.long += l.getEntries().length; }).observe({ type: 'longtask' });
  new MutationObserver((l) => { for (const m of l) pace.made += m.addedNodes.length; }).observe(document.body, { childList: true, subtree: true });
})()`;
const round = (v) => Math.round(v * 10) / 10;
const at = (list, q) => { const s = [...list].sort((a, b) => a - b); return s.length ? s[Math.min(s.length - 1, Math.floor(q * s.length))] : 0; };
const median = (list) => at(list, 0.5);

const CASES = {
  'a turn of the wheel nobody uses': { url: 'page=nothing', where: 'canvas', by: (i) => (i % 20 < 10 ? -60 : 60), turns: 60, pace: 8 },
  'zoom, 50 nodes': { url: 'page=graph&nodes=50', where: '.svelte-flow__pane', by: (i) => (i % 20 < 10 ? -60 : 60), turns: 60, pace: 8 },
  'zoom, 500 nodes': { url: 'page=graph&nodes=500', where: '.svelte-flow__pane', by: (i) => (i % 20 < 10 ? -60 : 60), turns: 60, pace: 8 },
  '2000 samples, as fast as can be': { url: 'page=samples', where: '[data-testid="data-samples"]', by: (i) => (i % 40 < 30 ? 400 : -400), turns: 80, pace: 8 },
  'a still list, as one reads': { url: 'page=still', where: '[data-testid="still"]', by: () => 120, turns: 60, pace: 50 },
  '2000 samples, as one reads': { url: 'page=samples', where: '[data-testid="data-samples"]', by: () => 120, turns: 60, pace: 50 },
};

const results = await inBrowser(option('built', join(fileURLToPath(new URL('.', import.meta.url)), 'dist')), 9378, async (page, site) => {
  await page.send('Performance.enable');
  await page.send('Emulation.setCPUThrottlingRate', { rate: slower });
  const metrics = async () => Object.fromEntries((await page.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]));
  const all = {};
  const only = option('only', '');
  for (const [name, c] of Object.entries(CASES)) {
    if (!name.includes(only)) continue;
    const rounds = [];
    for (let r = 0; r < ROUNDS; r++) {
      await page.send('Page.navigate', { url: `${site}/?${c.url}&r=${r}` });
      await page.pause(150);
      await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector(${JSON.stringify(c.where)}) !== null`, name, 60_000);
      await page.pause(1200);
      // To try an idea without building: a style, or anything else.
      if (option('try', '')) await page.evaluate(option('try', ''));
      const p = await page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(c.where)}).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
      await page.mouse('mouseMoved', p.x, p.y, { buttons: 0 });
      await page.pause(100);
      await page.evaluate(RECORDER);
      const before = await metrics();
      for (let i = 0; i < c.turns; i++) {
        await page.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: p.x, y: p.y, deltaX: 0, deltaY: c.by(i), buttons: 0 });
        await page.pause(c.pace);
      }
      const end = await page.evaluate(`(() => { const p = window.pace; return { ...p, frames: [...p.frames], latency: [...p.latency], empty: [...p.empty], at: performance.now() }; })()`);
      const after = await metrics();
      // How long the pictures of what one has stopped at take to be there.
      const settled = c.url.startsWith('page=samples') ? await page.evaluate(`new Promise((done) => { const t = performance.now(); const look = () => { if (window.pace.empty.at(-1) === 0) done(performance.now() - t); else if (performance.now() - t > 10000) done(10000); else requestAnimationFrame(look); }; look(); })`) : null;
      const usual = Math.max(median(end.frames), 1000 / 60);
      const ms = (k) => 1000 * (after[k] - before[k]);
      rounds.push({
        latency_p50: median(end.latency), latency_p95: at(end.latency, 0.95), frame_p95: at(end.frames, 0.95), frame_max: Math.max(...end.frames), late: end.frames.filter((f) => f > 1.5 * usual).length, frames: end.frames.length,
        long_tasks: end.long, elements_made: end.made, script_ms: ms('ScriptDuration'), layout_ms: ms('LayoutDuration') + ms('RecalcStyleDuration'),
        ...(settled === null ? {} : { without_picture: 100 * (end.empty.reduce((a, b) => a + b, 0) / Math.max(1, end.empty.length)), pictures_after_ms: settled, asked: await page.evaluate('window.bench.thumbnails') }),
      });
    }
    all[name] = { median: Object.fromEntries(Object.keys(rounds[0]).map((k) => [k, round(median(rounds.map((r) => r[k])))])), rounds: rounds.map((r) => Object.fromEntries(Object.entries(r).map(([k, v]) => [k, round(v)]))) };
    console.log(name, JSON.stringify(all[name].median));
  }
  return { format: 'openvision.component_bench', taken: new Date().toISOString(), processor: cpus()[0]?.model, on_battery: option('battery', 'not said'), slowed_down: slower, browser: await page.evaluate('navigator.userAgent'), rounds: ROUNDS, number: 'median of the rounds', results: all };
});
const file = option('json', null);
if (file) writeFileSync(file, `${JSON.stringify(results, null, 1)}\n`);
