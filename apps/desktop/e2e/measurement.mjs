// End-to-end scenario: precision measurement with the M6-G find tools in
// the built application, on examples/precision-measurement with its burr
// image.
//
// It runs the workflow and checks, through the inspector and the read-only
// test interface:
//
// - the plate's dimensions and the hole's diameter as the CLI measures them
//   (ground truth within 0.1 px), the outcome good;
// - the burr rejected by RANSAC (one outlier);
// - the plate, the hole and the 32 calipers Find Rectangle placed drawn as
//   overlays over the image;
// - the caliper profile plots (ADR 0043): the slot's profile with its
//   intensity and gradient series and two accepted edges whose distance is
//   the slot width the workflow measured; one of Find Rectangle's 32
//   calipers chosen in the plot's selector, whose rejected candidate (the
//   burr) is told apart by word; a selected edge and the cursor highlighted
//   in the image at the caliper's position.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/measurement.mjs

import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { near, viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9370);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-measurement-'));
const example = join(root, 'examples', 'precision-measurement');
cpSync(join(example, 'precision_measurement.ovflow.json'), join(work, 'precision_measurement.ovflow.json'));
// The workflow's default image is nominal.pgm: here it is the burr image
// (ground truth in the example's README).
cpSync(join(example, 'burr.pgm'), join(work, 'nominal.pgm'));
const workflowPath = join(work, 'precision_measurement.ovflow.json');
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
const pane = (n) => `document.querySelectorAll('[data-testid="image-viewer"]')[${n}]`;

let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const viewers = async () => JSON.parse(await page.evaluate(`JSON.stringify(${VIEWERS})`));
  const of = async (which) => (await viewers()).find((v) => v.pane === which) ?? null;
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
  const select = async (node) => {
    await page.click(`${tid(`node-${node}`)} .truncate`);
    await page.waitFor(`${q(tid('inspector'))}?.dataset.node === ${JSON.stringify(node)}`, `${node} in the inspector`);
  };
  const layerOf = async (node, port) => {
    await select(node);
    await page.waitFor(`${q(tid(`overlay-toggle-${port}`))} !== null`, `the overlay toggle of ${node}.${port}`);
    await page.click(tid(`overlay-toggle-${port}`));
  };

  const value = async (node, port = 'result') => {
    await select(node);
    await page.waitFor(`${q(tid(`inspector-output-${port}`))} !== null`, `the output ${node}.${port}`);
    return (await page.evaluate(text(tid(`inspector-output-${port}`)))).replace(/\s+/g, ' ').trim();
  };
  const number = (shown) => Number((shown.match(/-?\d+(\.\d+)?/) ?? ['NaN'])[0]);

  await page.waitFor(`document.querySelectorAll('.ov-node').length >= 15`, 'the workflow', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);
  await choose(0, `o.value === 'load:image'`);
  let v = await settled('primary', `v.image?.node === 'load'`, 'the loaded image');
  check(v.image.width === 400 && v.image.height === 300, 'the 400×300 plate image is shown');

  console.log('dimensions, outliers and the outcome');
  const width = await value('plate_width');
  check(Math.abs(number(width) - 220) < 0.1, `the plate is 220 px long (${width})`);
  const height = await value('plate_height');
  check(Math.abs(number(height) - 140) < 0.1, `the plate is 140 px wide (${height})`);
  const hole = await value('hole_diameter');
  check(Math.abs(number(hole) - 40) < 0.1, `the hole is 40 px across (${hole})`);
  const slot = await value('slot_width');
  check(Math.abs(number(slot) - 16) < 0.1, `the slot is 16 px wide (${slot})`);
  const outliers = await value('outliers');
  check(number(outliers) === 1, `the burr is one rejected edge point (${outliers})`);
  const outcome = await value('outcome');
  check(outcome.includes('good'), `the plate is good (${outcome})`);

  console.log('what the find tools drew');
  await layerOf('plate', 'rectangle');
  await layerOf('plate', 'calipers');
  await layerOf('hole', 'circle');
  v = await settled('primary', `v.layers.some((l) => l.key.includes('calipers') && l.overlays === 32)`, 'the 32 calipers drawn');
  const layers = v.layers.map((l) => `${l.key}×${l.overlays}`).join(', ');
  check(v.layers.some((l) => l.key.includes('rectangle') && l.overlays === 1), `the plate found is drawn (${layers})`);
  check(v.layers.some((l) => l.key.includes('circle') && l.overlays === 1), 'the hole found is drawn');
  check(true, 'the 32 calipers Find Rectangle placed are drawn');
  await shot('95-measurement-find-tools');

  console.log('caliper profile plots');
  const panel = (port) => tid(`plot-panel-${port}`);
  const rows = (port) =>
    page.evaluate(`JSON.stringify([...document.querySelectorAll('${panel(port)} [data-testid^="plot-marker-row-"]')].map((r) => ({ state: r.dataset.state, text: r.innerText })))`).then(JSON.parse);
  const at = (row) => Number(row.text.match(/ at (-?\d+(\.\d+)?)/)?.[1] ?? NaN);
  await select('slot');
  await page.waitFor(`${q(tid('plot-toggle-profile'))} !== null`, 'the plot button of the slot profile');
  await page.click(tid('plot-toggle-profile'));
  await page.waitFor(`${q(`${panel('profile')} [data-testid="plot"]`)} !== null`, 'the slot profile plot');
  const legend = await page.evaluate(`[...document.querySelectorAll('${panel('profile')} [data-testid^="plot-legend-"]')].map((e) => e.dataset.testid).join(',')`);
  check(legend.includes('projected') && legend.includes('gradient') && legend.includes('smoothed'), `the profile has intensity and gradient series (${legend})`);
  check(await page.evaluate(`${q(`${panel('profile')} [data-testid="plot-series-gradient"]`)} !== null && ${q(`${panel('profile')} [data-testid="plot-series-projected"]`)} !== null`), 'the intensity and gradient curves are drawn');
  check(await page.evaluate(`${q(`${panel('profile')} [data-testid="plot-level-0"]`)} !== null`), 'the contrast threshold is drawn');
  let marks = await rows('profile');
  const pair = marks.filter((m) => m.state === 'accepted');
  check(pair.length === 2, `the slot's two edges are accepted (${marks.map((m) => m.text).join(' | ')})`);
  const plotted = Math.abs(at(pair[1]) - at(pair[0]));
  check(Math.abs(plotted - number(slot)) < 0.02, `the plotted edges are the measured slot width apart (${plotted.toFixed(3)} vs ${number(slot)})`);
  // Selecting the first edge highlights it in the image on the caliper's axis.
  await page.click(tid('plot-marker-row-0'));
  v = await settled('primary', `v.focus?.drawn === true`, 'the selected edge highlighted in the image');
  const ring = v.focus.shapes.find((s) => s.kind === 'circle');
  check(v.focus.frame === 'image' && ring && Math.abs(ring.y - 150) < 1e-6 && Math.abs(ring.x - (120 + at(pair[0]))) < 0.01, `the selected edge is marked on the slot caliper at x ${ring?.x?.toFixed(2)}`);
  check(v.focus.shapes.some((s) => s.kind === 'label' && s.text.includes('accepted')), 'the highlight names the edge accepted');
  // The cursor: a position under the pointer is shown in the image too.
  await page.click(tid('plot-marker-row-0'));
  await page.evaluate(`(() => {
    const svg = document.querySelector('${panel('profile')} svg[role="img"]');
    const box = svg.getBoundingClientRect();
    svg.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 }));
  })()`);
  await page.waitFor(`${text(`${panel('profile')} [data-testid="plot-readout"]`)}.includes('Gradient')`, 'the readout under the cursor');
  v = await settled('primary', `v.focus?.drawn === true && !v.focus.shapes.some((s) => s.kind === 'circle')`, 'the cursor position in the image');
  check(v.focus.shapes.length === 2, 'the cursor position is drawn across the caliper in the image');
  await shot('96-measurement-slot-profile');
  await page.click(tid('plot-toggle-profile'));

  // One caliper of a multi-caliper tool.
  await select('plate');
  await page.waitFor(`${q(tid('plot-toggle-profiles'))} !== null`, 'the plot button of the plate profiles');
  await page.click(tid('plot-toggle-profiles'));
  await page.waitFor(`${q(tid('plot-select'))} !== null`, 'the caliper selector');
  const options = await page.evaluate(`${q(tid('plot-select'))}.options.length`);
  check(options === 32, `each of the 32 calipers can be plotted (${options})`);
  await page.evaluate(`(() => { const s = ${q(tid('plot-select'))}; s.value = '3'; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  await page.waitFor(`[...document.querySelectorAll('${panel('profiles')} [data-testid^="plot-marker-row-"]')].some((r) => r.dataset.state === 'rejected')`, 'caliper 3 plotted');
  marks = await rows('profiles');
  const rejected = marks.find((m) => m.state === 'rejected');
  check(rejected && rejected.text.includes('rejected') && rejected.text.includes('another edge was chosen'), `the burr's candidate is rejected, said in words (${rejected?.text})`);
  check(marks.some((m) => m.state === 'accepted') && marks.some((m) => m.state === 'expected'), 'the plate edge is accepted and the expected position marked');
  await shot('97-measurement-caliper-profile');
  await page.click(tid('plot-toggle-profiles'));

  console.log('a caliper changed by hand');
  // The slot caliper (a rotated rectangle at (140, 150), 40 × 30): a handle for
  // its position, its size, its angle, and one each for its length and its width.
  const viewer = viewerTools(page);
  const shownVariable = `(${q(tid('edit-variable-in-image-slot_caliper'))}?.getBoundingClientRect().width ?? 0) > 0`;
  if (!(await page.evaluate(shownVariable))) await page.click(tid('view-variables'));
  await page.waitFor(shownVariable, 'the slot caliper among the variables');
  await page.click(tid('edit-variable-in-image-slot_caliper'));
  v = await viewer.settled('the handles of the slot caliper', `v.editing?.label === 'variable slot_caliper' && v.handles.length === 5`);
  check(['center', 'corner', 'rotate', 'width', 'height'].every((id) => v.handles.some((h) => h.id === id)), `the caliper has handles for position, size, angle, length and width (${v.handles.map((h) => h.id).join(', ')})`);
  const side = viewer.handle(v, 'height');
  check(near(side.x, 140, 1e-6) && near(side.y, 165, 1e-6), 'its width handle is on the middle of its long edge');
  const tol = 2 * viewer.pixel(v);
  // While the hand holds it, the caliper's dimensions are shown beside it.
  let shown = '';
  await page.drag(side.screen, viewer.toScreen(v, 140, 175), 12, async () => {
    await page.waitFor(`/^40 × (4[6-9]|5[0-4])(\\.\\d)? px/.test(${text(tid('live'))})`, 'the live dimensions while dragging');
    shown = await page.evaluate(text(tid('live')));
  });
  check(true, `the dimensions follow the hand while dragging (${shown})`);
  v = await viewer.settled('the wider caliper', viewer.handleAt('height', 140, 175, tol));
  check(near(viewer.handle(v, 'corner').y, 175, tol) && near(viewer.handle(v, 'corner').x, 160, 1e-6), 'dragging the width handle widens the caliper to 50 and keeps its length 40');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the undone widening', viewer.handleAt('height', 140, 165, 1e-6));
  check(near(viewer.handle(v, 'corner').y, 165, 1e-6), 'one undo restores the caliper as it was before the whole drag');
  // Shift keeps a size handle on its line through the centre, as in ROI editing.
  const back = viewer.handle(v, 'width');
  check(near(back.x, 120, 1e-6) && near(back.y, 150, 1e-6), 'its length handle is on the middle of its short edge');
  v = await viewer.dragHandle('width', 110, 158, 'the longer caliper', { modifiers: 8, until: `v.handles.find((h) => h.id === 'width').y === 150 && Math.abs(v.handles.find((h) => h.id === 'width').x - 110) <= ${tol}` });
  check(near(viewer.handle(v, 'corner').x, 170, tol) && near(viewer.handle(v, 'corner').y, 165, 1e-6), 'a length drag with Shift stays on the caliper axis and changes only its length');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the undone lengthening', viewer.handleAt('width', 120, 150, 1e-6));
  check(true, 'one undo restores the length');
  await shot('98-measurement-caliper-edited');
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
    writeFileSync(join(output, 'measurement-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    const state = await page
      .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, viewers: ${VIEWERS}.map((v) => ({ pane: v.pane, ready: v.ready, image: v.image, view: v.view, rasters: v.rasters, layers: v.layers, link: v.link, wheels: v.wheels, area: v.area, viewLog: v.viewLog, measurements: v.measurements })) })`)
      .catch((e) => `unavailable: ${e.message}`);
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
