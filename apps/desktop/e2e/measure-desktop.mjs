// Desktop measurements for docs/benchmark-results.md (Milestone 5): what
// only the built application can show. Not a test (`pnpm e2e` does not run
// it); it prints a Markdown section.
//
// 1. examples/raster-overlays on a generated 4096×3000 image: the run, the
//    time until a mask layer is drawn (raster transport and decode), the
//    cost of one zoom step and one pan step in the page (event handler and
//    canvas drawing, timed in the page with performance.now, not including
//    the GPU compositing of the frame), the frame interval while zooming
//    one step per animation frame, a click that hit-tests the overlays, a
//    zoom of linked views (both panes), and the memory of the processes.
// 2. examples/inspection-outcomes with its dataset: switching samples with
//    the arrow key, until the next sample is selected and its run finished.
//
// Windows only (WebView2). Build first: pnpm tauri build --debug --no-bundle
// (a debug build: the backend is unoptimised; the figures say so).

import { execFileSync, spawn } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, tmpdir, totalmem } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const APP = process.env.OV_STUDIO ?? join(root, 'target', 'debug', 'openvision-studio.exe');
if (process.platform !== 'win32' || !existsSync(APP)) {
  console.error('needs Windows and a debug build of the application');
  process.exit(2);
}

const VIEWERS = `(window.__openvisionTest?.viewers() ?? [])`;
const tid = (id) => `[data-testid="${id}"]`;
const text = (selector) => `(document.querySelector(${JSON.stringify(selector)})?.innerText ?? '')`;
const pane = (n) => `document.querySelectorAll('[data-testid="image-viewer"]')[${n}]`;
const stats = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (q) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
  return { median: at(0.5), p90: at(0.9), n: sorted.length };
};
const ms = (v) => (v < 1 ? `${(v * 1000).toFixed(0)} µs` : `${v.toFixed(1)} ms`);

function launch(args, port, work) {
  const app = spawn(APP, args, {
    env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, OV_E2E_DEVTOOLS_PORT: String(port) },
    stdio: ['ignore', 'ignore', 'ignore'],
  });
  return app;
}

/** Working set and private bytes of the application and its WebView2 processes. */
function memory(app, work) {
  const script = `
    $procs = Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -eq ${app.pid} -or ($_.CommandLine -and $_.CommandLine.Contains('${work.replaceAll("'", "''")}')) }
    $app = $procs | Where-Object { $_.ProcessId -eq ${app.pid} }
    $web = $procs | Where-Object { $_.ProcessId -ne ${app.pid} }
    "{0} {1} {2} {3} {4}" -f $app.WorkingSetSize, $app.PrivatePageCount, ($web | Measure-Object WorkingSetSize -Sum).Sum, ($web | Measure-Object PrivatePageCount -Sum).Sum, $web.Count`;
  const out = execFileSync('powershell.exe', ['-NoProfile', '-Command', script], { encoding: 'utf8' }).trim().split(/\s+/).map(Number);
  const mib = (b) => b / (1024 * 1024);
  return { appWs: mib(out[0]), appPrivate: mib(out[1]), webWs: mib(out[2]), webPrivate: mib(out[3]), webProcesses: out[4] };
}

async function rasterPhase(lines) {
  const work = mkdtempSync(join(tmpdir(), 'ov-measure-'));
  const example = join(root, 'examples', 'raster-overlays');
  cpSync(join(example, 'raster_overlays.ovflow.json'), join(work, 'raster_overlays.ovflow.json'));
  // The example's part, resampled to 4096×3000 (nearest), as part.pgm.
  const small = readFileSync(join(example, 'part.pgm'));
  const header = Buffer.from('P5\n160 120\n255\n');
  const [W, H] = [4096, 3000];
  const big = Buffer.alloc(W * H);
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) big[y * W + x] = small[header.length + Math.floor((y * 120) / H) * 160 + Math.floor((x * 160) / W)];
  writeFileSync(join(work, 'part.pgm'), Buffer.concat([Buffer.from(`P5\n${W} ${H}\n255\n`), big]));
  const port = 9380;
  const app = launch([join(work, 'raster_overlays.ovflow.json')], port, work);
  const page = await connect(port);
  try {
    const choose = (n, value) =>
      page.evaluate(`(() => { const s = ${pane(n)}.querySelector('select[aria-label="Image output"]'); s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
    const settled = (which, condition, what) =>
      page.waitFor(`(() => { const v = ${VIEWERS}.find((v) => v.pane === '${which}'); return !!(v && v.ready && v.drawn && (${condition})); })()`, what, 120_000);
    await page.waitFor(`document.querySelectorAll('.ov-node').length === 15`, 'the workflow', 60_000);
    await page.waitFor(`window.__openvisionTest?.version === 1`, 'the test interface');
    const started = Date.now();
    await page.click('[title="Run the workflow (F5)"]');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 120_000);
    const wall = Date.now() - started;
    const reported = (await page.evaluate(text(tid('status-bar')))).match(/Last run: completed, ([\d.]+) ms/)?.[1];
    lines.push(`| Run of \`raster_overlays\` on 4096×3000 (3 rasters stored), click to "completed" | ${wall} ms (engine ${reported} ms) |`);
    await choose(0, 'load:image');
    await settled('primary', `v.image?.node === 'load'`, 'the image');

    // A mask layer: from the toggle to its bitmap drawn.
    await page.click(`${tid('node-mask_overlay')} .truncate`);
    await page.waitFor(`document.querySelector(${JSON.stringify(tid('overlay-toggle-drawing'))}) !== null`, 'the layer toggle');
    const t0 = Date.now();
    await page.click(tid('overlay-toggle-drawing'));
    await settled('primary', `v.rasters.drawn.length === 1 && v.rasters.drawn.every((r) => r.loaded)`, 'the mask bitmap');
    lines.push(`| Mask layer of 4096×3000 shown: toggle to bitmap drawn (preview ≤ 2048 px fetched and decoded) | ${Date.now() - t0} ms |`);

    // Zoom and pan steps, timed in the page.
    const steps = await page.evaluate(`(async () => {
      const box = ${pane(0)}.querySelector('[role="application"]');
      box.setPointerCapture = () => {};
      const r = box.getBoundingClientRect();
      const [cx, cy] = [r.left + r.width / 2, r.top + r.height / 2];
      const paints = () => ${VIEWERS}.find((v) => v.pane === 'primary').paints;
      const settle = () => new Promise((done) => setTimeout(done, 0));
      const zoom = [];
      for (let i = 0; i < 30; i++) {
        const before = paints();
        const t = performance.now();
        box.dispatchEvent(new WheelEvent('wheel', { deltaY: i % 2 ? 120 : -120, clientX: cx, clientY: cy, bubbles: true, cancelable: true }));
        await settle();
        if (paints() > before) zoom.push(performance.now() - t);
        await new Promise(requestAnimationFrame);
      }
      const pan = [];
      box.dispatchEvent(new PointerEvent('pointerdown', { pointerId: 7, clientX: cx, clientY: cy, button: 0, buttons: 1, bubbles: true }));
      for (let i = 1; i <= 30; i++) {
        const before = paints();
        const t = performance.now();
        box.dispatchEvent(new PointerEvent('pointermove', { pointerId: 7, clientX: cx + i * 3, clientY: cy + i * 2, buttons: 1, bubbles: true }));
        await settle();
        if (paints() > before) pan.push(performance.now() - t);
        await new Promise(requestAnimationFrame);
      }
      box.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7, clientX: cx + 200, clientY: cy + 200, bubbles: true }));
      // One zoom step per animation frame for 60 frames: the frame interval.
      const frames = [];
      let last = await new Promise(requestAnimationFrame);
      for (let i = 0; i < 60; i++) {
        box.dispatchEvent(new WheelEvent('wheel', { deltaY: i % 2 ? 120 : -120, clientX: cx, clientY: cy, bubbles: true, cancelable: true }));
        const now = await new Promise(requestAnimationFrame);
        frames.push(now - last);
        last = now;
      }
      // A click (press and release in place) hit-tests the overlays.
      const clicks = [];
      for (let i = 0; i < 20; i++) {
        box.dispatchEvent(new PointerEvent('pointerdown', { pointerId: 8, clientX: cx, clientY: cy, button: 0, buttons: 1, bubbles: true }));
        const t = performance.now();
        box.dispatchEvent(new PointerEvent('pointerup', { pointerId: 8, clientX: cx, clientY: cy, bubbles: true }));
        clicks.push(performance.now() - t);
        await new Promise(requestAnimationFrame);
      }
      return { zoom, pan, frames, clicks };
    })()`);
    const z = stats(steps.zoom);
    const p = stats(steps.pan);
    const f = stats(steps.frames);
    const c = stats(steps.clicks);
    lines.push(`| One zoom step with the mask layer, in the page (median / p90 of ${z.n}) | ${ms(z.median)} / ${ms(z.p90)} |`);
    lines.push(`| One pan step, in the page (median / p90 of ${p.n}) | ${ms(p.median)} / ${ms(p.p90)} |`);
    lines.push(`| Frame interval, one zoom step per frame (median / p90 of ${f.n}; ${(1000 / f.median).toFixed(0)} frames/s) | ${ms(f.median)} / ${ms(f.p90)} |`);
    lines.push(`| Click hit-testing the overlays (pointer release handler; median / p90 of ${c.n}) | ${ms(c.median)} / ${ms(c.p90)} |`);

    // Linked views: the reduced copy beside it; a zoom moves both panes.
    await page.evaluate(`(() => { const b = ${pane(0)}.querySelector('[aria-label="Compare"]'); b.click(); })()`);
    await page.waitFor(`${pane(1)} !== undefined`, 'the comparison pane');
    await choose(1, 'half:image');
    await settled('compare', `v.image?.node === 'half' && v.link?.kind === 'same_acquisition'`, 'the linked copy');
    const linked = await page.evaluate(`(async () => {
      const box = ${pane(0)}.querySelector('[role="application"]');
      const r = box.getBoundingClientRect();
      const of = (p) => ${VIEWERS}.find((v) => v.pane === p);
      const times = [];
      for (let i = 0; i < 20; i++) {
        const [a, b] = [of('primary').paints, of('compare').paints];
        const t = performance.now();
        box.dispatchEvent(new WheelEvent('wheel', { deltaY: i % 2 ? 120 : -120, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, bubbles: true, cancelable: true }));
        for (let k = 0; k < 100 && !(of('primary').paints > a && of('compare').paints > b); k++) await new Promise((done) => setTimeout(done, 0));
        times.push(performance.now() - t);
        await new Promise(requestAnimationFrame);
      }
      return times;
    })()`);
    const l = stats(linked);
    lines.push(`| One zoom step of two linked panes, both repainted (median / p90 of ${l.n}) | ${ms(l.median)} / ${ms(l.p90)} |`);
    const heap = await page.send('Runtime.getHeapUsage', {});
    const m = memory(app, work);
    lines.push(`| Memory after this: application process (working set / private) | ${m.appWs.toFixed(0)} / ${m.appPrivate.toFixed(0)} MiB |`);
    lines.push(`| Memory after this: ${m.webProcesses} WebView2 processes (working set / private) | ${m.webWs.toFixed(0)} / ${m.webPrivate.toFixed(0)} MiB |`);
    lines.push(`| JavaScript heap of the page (used / total) | ${(heap.usedSize / 1048576).toFixed(0)} / ${(heap.totalSize / 1048576).toFixed(0)} MiB |`);
  } finally {
    page.close();
    app.kill();
    await new Promise((done) => setTimeout(done, 500));
    try {
      rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    } catch {}
  }
}

async function samplePhase(lines) {
  const work = mkdtempSync(join(tmpdir(), 'ov-measure-'));
  const example = join(root, 'examples', 'inspection-outcomes');
  cpSync(example, work, { recursive: true });
  const port = 9381;
  const app = launch([join(work, 'inspection_outcomes.ovflow.json'), join(work, 'parts.ovdata.json')], port, work);
  const page = await connect(port);
  try {
    await page.waitFor(`window.__openvisionTest?.version === 1 && document.querySelectorAll('.ov-node').length > 0`, 'the workflow', 60_000);
    for (let attempt = 0; attempt < 10; attempt++) {
      await page.click(tid('tab-dataset'));
      if (await page.evaluate(`document.querySelectorAll('[data-testid^="sample-s"]').length > 0`)) break;
      await new Promise((done) => setTimeout(done, 500));
    }
    await page.waitFor(`document.querySelectorAll('[data-testid^="sample-s"]').length >= 8`, 'the dataset').catch(async (error) => {
      error.state = await page.evaluate(`JSON.stringify({ tab: document.querySelector('[data-testid="tab-dataset"]')?.outerHTML?.slice(0, 200), panel: (document.querySelector('[data-testid="dataset-panel"]')?.innerText ?? 'none').slice(0, 400), status: document.querySelector('[data-testid="status-bar"]')?.innerText })`);
      throw error;
    });
    await page.click('[aria-label="Show sample nominal"]');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the first run', 60_000);
    const times = await page.evaluate(`(async () => {
      const selected = () => document.querySelector('[data-testid^="sample-s"].bg-accent')?.dataset.testid;
      const status = () => document.querySelector('[data-testid="status-bar"]')?.innerText ?? '';
      const lastRun = () => document.querySelector('[data-testid="status-bar"]')?.dataset.runs;
      const times = [];
      for (let i = 0; i < 12; i++) {
        const rows = [...document.querySelectorAll('[data-testid^="sample-s"]')].map((r) => r.dataset.testid);
        const at = rows.indexOf(selected());
        const key = at < rows.length - 1 && (at <= 0 || i % 2 === 0) ? 'ArrowDown' : 'ArrowUp';
        const [was, run] = [selected(), lastRun()];
        const t = performance.now();
        document.querySelector('[data-testid="dataset-panel"]').dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
        for (let k = 0; k < 600; k++) {
          if (selected() !== was && !status().includes('Running') && lastRun() !== run) break;
          await new Promise((done) => setTimeout(done, 1));
        }
        times.push(performance.now() - t);
        if (performance.now() - t > 2000) return { stuck: [was, selected(), run, lastRun(), status()] };
        for (let k = 0; k < 200 && !document.querySelector('[data-testid="dataset-panel"]'); k++) await new Promise((done) => setTimeout(done, 5));
        await new Promise((done) => setTimeout(done, 200));
      }
      return times;
    })()`);
    if (times.stuck) throw new Error(JSON.stringify(times.stuck));
    const s = stats(times);
    lines.push(`| Switching samples (arrow key to the next sample selected and its run finished, 160×120; median / p90 of ${s.n}) | ${ms(s.median)} / ${ms(s.p90)} |`);
  } finally {
    page.close();
    app.kill();
    await new Promise((done) => setTimeout(done, 500));
    try {
      rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    } catch {}
  }
}

const lines = [];
if (process.env.OV_MEASURE !== "samples") await rasterPhase(lines);
try {
  await samplePhase(lines);
} catch (error) {
  lines.push(`| Switching samples | not measured: ${error.message} |`);
  console.error(error.state ?? "");
}
console.log(`Machine: ${cpus()[0]?.model.trim()} (${cpus().length} logical processors), ${(totalmem() / 2 ** 30).toFixed(0)} GiB, Windows; debug build of the application; ${new Date().toISOString().slice(0, 10)}\n`);
console.log('| Desktop measurement | Value |');
console.log('| --- | ---: |');
for (const line of lines) console.log(line);
