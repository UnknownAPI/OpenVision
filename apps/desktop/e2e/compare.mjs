// End-to-end test of pinned images and the comparison pane in the built
// application: an image of a run is pinned, survives the next run and is
// shown again; a second pane compares it, linked views pan and zoom
// together while the images have the same geometry, and stop when
// unlinked; the pin is released. Finally, with "on change", changing a run
// input runs the workflow again by itself.
//
// Run from apps/desktop after `pnpm tauri build --debug --no-bundle`:
//   node e2e/compare.mjs
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9362);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-compare-'));
const example = join(root, 'examples', 'foreground-ratio');
for (const file of ['foreground_ratio.ovflow.json', 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) cpSync(join(example, file), join(work, file));
const workflowPath = join(work, 'foreground_ratio.ovflow.json');
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: ['ignore', 'ignore', 'pipe'],
});
let appErrors = '';
app.stderr.on('data', (chunk) => (appErrors = (appErrors + chunk).slice(-4000)));

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}

const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const tid = (id) => `[data-testid="${id}"]`;
const VIEWERS = `(window.__openvisionTest?.viewers() ?? [])`;
// The panes in document order: the primary viewer, then the comparison.
const pane = (n) => `document.querySelectorAll('[data-testid="image-viewer"]')[${n}]`;

let page = null;

async function main() {
  page = await connect(PORT);
  const viewers = async () => JSON.parse(await page.evaluate(`JSON.stringify(${VIEWERS})`));
  const of = async (which) => (await viewers()).find((v) => v.pane === which) ?? null;
  // The hosted runner now and then drops a wheel event before the page
  // gets it (the pane's probe counts none received): send it again then.
  // A wheel the page received is never repeated, so a viewer that ignores
  // it still fails.
  const wheelInto = async (which, x, y, deltaY) => {
    const before = (await of(which)).wheels.received;
    for (let attempt = 0; attempt < 3; attempt++) {
      await page.wheel(x, y, deltaY);
      const arrived = await page
        .waitFor(`(${VIEWERS}.find((v) => v.pane === '${which}')?.wheels.received ?? 0) > ${before}`, 'the wheel event', 2_000)
        .then(() => true, () => false);
      if (arrived) return;
      const target = await page.evaluate(`(() => { const e = document.elementFromPoint(${x}, ${y}); return e ? e.tagName + '.' + String(e.className).slice(0, 80) : 'nothing'; })()`);
      console.log(`  (the wheel event did not arrive, attempt ${attempt + 1}, at (${Math.round(x)}, ${Math.round(y)}) over ${target}; sending it again)`);
    }
    throw new Error(`no wheel event reached the ${which} pane in three attempts`);
  };
  const settled = async (which, condition, description, waitMs = 20_000) => {
    await page.waitFor(`(() => { const v = ${VIEWERS}.find((v) => v.pane === '${which}'); return !!(v && v.ready && v.drawn && (${condition})); })()`, description, waitMs);
    return of(which);
  };
  const choose = (n, predicate) =>
    page.evaluate(`(() => {
      const select = ${pane(n)}.querySelector('select[aria-label="Image output"]');
      const option = [...select.options].find((o) => ${predicate});
      if (!option) return null;
      select.value = option.value;
      select.dispatchEvent(new Event('change', { bubbles: true }));
      return option.textContent;
    })()`);
  const clickIn = async (n, label) => {
    const marked = await page.evaluate(`(() => { const b = ${pane(n)}.querySelector('[aria-label="${label}"]'); if (!b) return false; b.setAttribute('data-e2e-target', '1'); return true; })()`);
    if (!marked) throw new Error(`no ${label} button in pane ${n}`);
    await page.click('[data-e2e-target="1"]');
    await page.evaluate(`document.querySelector('[data-e2e-target="1"]')?.removeAttribute('data-e2e-target')`);
  };
  const run = async () => {
    await page.click('[title="Run the workflow (F5)"]');
    await page.waitFor(`!${text(tid('status-bar'))}.includes('Running') && ${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);
  };

  await page.waitFor(`document.querySelectorAll('.ov-node').length === 7`, 'the workflow', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');

  console.log('pin an image of a run');
  await run();
  await choose(0, `o.textContent.startsWith('threshold.')`);
  let v = await settled('primary', `v.image?.node === 'threshold'`, 'the threshold image');
  const first = v.image;
  await clickIn(0, 'Pin');
  await page.waitFor(`${pane(0)}.querySelectorAll('optgroup[label="Pinned"] option').length === 1`, 'the pinned entry');
  check(true, 'Pin adds the image to the Pinned group');

  console.log('the pin survives the next run');
  await run();
  check((await page.evaluate(`${pane(0)}.querySelectorAll('optgroup[label="Pinned"] option').length`)) === 1, 'the pinned entry is still there after another run');
  await choose(0, `o.parentElement?.label === 'Pinned'`);
  v = await settled('primary', `v.image?.pinned === true`, 'the pinned image shown');
  check(v.image.width === first.width && v.image.height === first.height && v.image.node.startsWith('threshold.image (revision'), `the pinned image is shown with its geometry and label (${v.image.node})`);
  check(v.image.handle !== first.handle, `it is served under its own handle (${v.image.handle}, the run's was ${first.handle})`);

  console.log('compare and link views');
  await choose(0, `o.textContent.startsWith('threshold.')`);
  await settled('primary', `v.image?.pinned === false && v.image.node === 'threshold'`, 'the current threshold image');
  await clickIn(0, 'Compare');
  await page.waitFor(`${pane(1)} !== undefined`, 'the comparison pane');
  await choose(1, `o.parentElement?.label === 'Pinned'`);
  let c = await settled('compare', `v.image?.pinned === true`, 'the pinned image in the comparison pane');
  check(c.image.width === first.width, 'the comparison pane shows the pinned image beside the current one');
  const linked = await page.evaluate(`${pane(0)}.querySelector('[aria-label="Link views"]')?.getAttribute('aria-pressed')`);
  check(linked === 'true', 'views are linked by default while comparing');
  let p = await of('primary');
  // A point over the image itself: in a narrow pane something may be drawn
  // over its middle (reported, then a free point of the image is taken).
  const middle = await page.evaluate(`(() => {
    const box = ${pane(0)}.querySelector('[role="application"]');
    const r = box.getBoundingClientRect();
    const free = (x, y) => box.contains(document.elementFromPoint(x, y));
    const at = (x, y) => { const e = document.elementFromPoint(x, y); return e ? e.tagName.toLowerCase() + (e.getAttribute('data-testid') ? '[' + e.getAttribute('data-testid') + ']' : '') + '.' + String(e.className).slice(0, 60) : 'nothing'; };
    const [mx, my] = [r.left + r.width / 2, r.top + r.height / 2];
    if (free(mx, my)) return { x: mx, y: my };
    for (let fy = 0.5; fy > 0.05; fy -= 0.05)
      for (const fx of [0.5, 0.35, 0.65, 0.2, 0.8])
        if (free(r.left + r.width * fx, r.top + r.height * fy)) return { x: r.left + r.width * fx, y: r.top + r.height * fy, covered: at(mx, my) };
    return { x: mx, y: my, covered: at(mx, my), none: true };
  })()`);
  if (middle.covered) console.log(`  (the middle of the pane is covered by ${middle.covered}; using (${Math.round(middle.x)}, ${Math.round(middle.y)}))`);
  await wheelInto('primary', middle.x, middle.y, -240);
  p = await settled('primary', `v.view.scale > ${p.view.scale}`, 'the primary pane to zoom in');
  c = await settled('compare', `Math.abs(v.view.scale - ${p.view.scale}) < 1e-9`, 'the linked pane to follow the zoom');
  check(Math.abs(c.view.scale - p.view.scale) < 1e-9, `linked, the comparison zooms with the primary pane (scale ${p.view.scale.toFixed(3)})`);
  const p0 = (await of('primary')).view;
  const c0 = (await of('compare')).view;
  await page.drag({ x: middle.x, y: middle.y }, { x: middle.x + 40, y: middle.y + 25 }, 6);
  p = await settled('primary', `Math.abs(v.view.x - ${p0.x}) > 10`, 'the pan');
  c = await settled(
    'compare',
    `Math.abs((v.view.x - ${c0.x}) - (${p.view.x} - ${p0.x})) < 1 && Math.abs((v.view.y - ${c0.y}) - (${p.view.y} - ${p0.y})) < 1`,
    'the linked pane to follow the pan',
  );
  check(true, `linked, the comparison pans with the primary pane (by ${Math.round(p.view.x - p0.x)}, ${Math.round(p.view.y - p0.y)})`);
  const before = { p: p.view, c: c.view };
  await clickIn(0, 'Link views');
  await wheelInto('primary', middle.x, middle.y, -240);
  p = await settled('primary', `v.view.scale > ${before.p.scale}`, 'the primary pane to zoom again');
  await page.pause(300);
  c = await of('compare');
  check(Math.abs(c.view.scale - before.c.scale) < 1e-9 && c.view.scale !== p.view.scale, 'unlinked, the comparison keeps its view');
  writeFileSync(join(output, 'compare.png'), await page.screenshot());

  console.log('unpin');
  await clickIn(1, 'Unpin');
  await page.waitFor(`${pane(0)}.querySelectorAll('optgroup[label="Pinned"] option').length === 0`, 'the pinned entry to go');
  check(true, 'Unpin releases the image');

  console.log('automatic recomputation');
  await clickIn(1, 'Close comparison');
  const handleBefore = (await of('primary')).image.handle;
  await page.click(tid('auto-run'));
  await page.waitFor(`${q(tid('auto-run'))}.checked`, 'the on-change switch');
  await page.fill('[aria-label="Run value of threshold"]', '60');
  const after = await settled('primary', `v.image && v.image.handle !== ${handleBefore}`, 'a run started by the change', 30_000);
  check(after.image.handle !== handleBefore, 'with "on change", changing a run input runs the workflow again');
  check((await page.evaluate(text(tid('status-bar')))).includes('Last run: completed'), 'the new run completed');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  failure.message += `\napplication: ${app.exitCode === null && app.signalCode === null ? 'running' : `exited (code ${app.exitCode})`}`;
  if (appErrors) failure.message += `\napplication errors:\n${appErrors}`;
  if (page) {
    writeFileSync(join(output, 'failure.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    const state = await page.evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, error: document.querySelector('[role="alert"]')?.innerText ?? null, viewers: ${VIEWERS}.map((v) => ({ pane: v.pane, ready: v.ready, image: v.image, view: v.view, wheels: v.wheels, link: v.link, area: v.area })) })`).catch((e) => `unavailable: ${e.message}`);
    failure.message += `\nwindow: ${state}`;
  }
}
app.kill();
await new Promise((resolve) => setTimeout(resolve, 300));
try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // The profile can stay locked for a moment after the application exits.
}
if (failure) {
  console.error(`\n${failure.message}\n(${passed} checks passed before the failure)`);
  process.exit(1);
}
console.log(`\n${passed} checks passed`);
