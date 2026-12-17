// End-to-end scenario: raster overlays and linked views of derived images
// in the built application (ADR 0032, 0033), on examples/raster-overlays.
//
// With real mouse input it:
//
// - draws the threshold mask as a layer and checks on the canvas that the
//   mask's pixels are tinted red and the others are not (the mask is
//   computed from the image by the scenario itself, from the PGM);
// - reads the mask's exact value under the pointer, then the heat map's
//   (a field of the gray values) once that layer is drawn above it;
// - shows the image rendered by "Render Overlays into Image" and checks
//   that a mask pixel is red there too;
// - compares the image with its half-resolution copy: the views link as
//   one acquisition at half the zoom, and the pointer is a crosshair at
//   the mapped position.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/rasters.mjs

import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { viewerTools } from './viewer.mjs';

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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-rasters-'));
const example = join(root, 'examples', 'raster-overlays');
for (const file of ['raster_overlays.ovflow.json', 'part.pgm', 'debris.pgm']) cpSync(join(example, file), join(work, file));
const workflowPath = join(work, 'raster_overlays.ovflow.json');
mkdirSync(output, { recursive: true });

// The image, read here: the mask is every pixel above the threshold (128).
const pgm = readFileSync(join(example, 'part.pgm'));
const headerEnd = (() => {
  let fields = 0;
  let i = 0;
  while (fields < 4) {
    while (/\s/.test(String.fromCharCode(pgm[i]))) i++;
    while (!/\s/.test(String.fromCharCode(pgm[i]))) i++;
    fields++;
  }
  return i + 1;
})();
const [, W, H] = pgm.subarray(0, headerEnd).toString('ascii').split(/\s+/).map(Number);
const gray = (x, y) => pgm[headerEnd + y * W + x];
let inside = null;
let outside = null;
for (let y = 2; y < H - 2 && !(inside && outside); y++) {
  for (let x = 2; x < W - 2; x++) {
    // Pixels whose neighbours agree, so a half-pixel of rounding cannot matter.
    const around = [gray(x - 1, y), gray(x + 1, y), gray(x, y - 1), gray(x, y + 1), gray(x, y)];
    if (!inside && around.every((v) => v > 128)) inside = { x, y };
    if (!outside && around.every((v) => v <= 100) && x > 10 && y > 10) outside = { x, y };
  }
}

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
  check(inside !== null && outside !== null, `the image has mask pixels, e.g. (${inside?.x}, ${inside?.y}), and background, e.g. (${outside?.x}, ${outside?.y})`);
  page = await connect(PORT);
  const viewer = viewerTools(page);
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
  const layerOf = async (node) => {
    await page.click(`${tid(`node-${node}`)} .truncate`);
    await page.waitFor(`${q(tid('inspector'))}?.dataset.node === ${JSON.stringify(node)} && ${q(tid('overlay-toggle-drawing'))} !== null`, `the drawing of ${node} in the inspector`);
    await page.click(tid('overlay-toggle-drawing'));
  };
  const at = (v, x, y) => viewer.toScreen(v, x + 0.5, y + 0.5);
  // Two moves, as a hand makes: one synthetic move can arrive while the panel is laid out again.
  const hover = async ({ x, y }) => {
    await page.mouse('mouseMoved', x + 1, y, { buttons: 0 });
    await page.mouse('mouseMoved', x, y, { buttons: 0 });
  };

  await page.waitFor(`document.querySelectorAll('.ov-node').length === 15`, 'the workflow', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);
  await choose(0, `o.value === 'load:image'`);
  let v = await settled('primary', `v.image?.node === 'load'`, 'the loaded image');
  check(v.image.width === W && v.image.height === H, `the ${W}×${H} part image is shown`);
  const plainInside = await viewer.canvasPixel(at(v, inside.x, inside.y).x, at(v, inside.x, inside.y).y);

  console.log('a mask drawn as a raster layer');
  await layerOf('mask_overlay');
  v = await settled('primary', `v.rasters.drawn.length === 1 && v.rasters.drawn[0].loaded`, 'the mask raster drawn');
  check(v.rasters.drawn[0].kind === 'mask' && v.rasters.problems.length === 0, 'the mask is a raster overlay the backend stored');
  const tinted = await viewer.canvasPixel(at(v, inside.x, inside.y).x, at(v, inside.x, inside.y).y);
  const background = await viewer.canvasPixel(at(v, outside.x, outside.y).x, at(v, outside.x, outside.y).y);
  check(tinted[0] - tinted[1] > 40 && tinted[0] >= plainInside[0] - 2, `a mask pixel is tinted red (${tinted.slice(0, 3)}; without the layer ${plainInside.slice(0, 3)})`);
  check(Math.abs(background[0] - background[1]) <= 3 && Math.abs(background[1] - background[2]) <= 3, `a background pixel stays gray (${background.slice(0, 3)})`);
  await shot('80-raster-mask');

  console.log('the value under the pointer');
  const point = at(v, inside.x, inside.y);
  await hover(point);
  v = await settled('primary', `v.rasters.sample?.text != null`, 'the mask value under the pointer');
  check(v.rasters.sample.x === inside.x && v.rasters.sample.y === inside.y && v.rasters.sample.text === '255 (inside)', `the mask reads ${v.rasters.sample.text} at (${v.rasters.sample.x}, ${v.rasters.sample.y})`);
  check((await page.evaluate(text(tid('raster-value')))).includes('255 (inside)'), 'the status line shows it');

  console.log('a heat map above the mask reads the field');
  await layerOf('heat');
  v = await settled('primary', `v.rasters.drawn.length === 2 && v.rasters.drawn.every((r) => r.loaded)`, 'the heat map drawn');
  const away = at(v, outside.x, outside.y);
  await hover(away);
  v = await settled('primary', `v.rasters.sample?.x === ${outside.x} && v.rasters.sample?.text != null`, 'the field value under the pointer');
  check(v.rasters.sample.key.startsWith('heat') && v.rasters.sample.text === String(gray(outside.x, outside.y)), `the topmost raster (the heat map) reads the gray value ${v.rasters.sample.text}`);
  await shot('81-raster-heat');

  console.log('overlay presets');
  // How every layer looks, set in one gesture; a saved one belongs to the workflow in this window.
  const presetValue = `(${q(tid('overlay-preset'))}?.value ?? null)`;
  const setPreset = (name) =>
    page.evaluate(`(() => { const s = ${q(tid('overlay-preset'))}; s.value = ${JSON.stringify(name)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  await page.click(`${tid('image-viewer')} [aria-label="Overlay layers"]`);
  await page.waitFor(`${presetValue} === 'Everything'`, 'the presets, showing Everything');
  await page.click('[aria-label^="Show heat"]');
  v = await settled('primary', `v.rasters.drawn.length === 1`, 'the heat map hidden');
  check((await page.evaluate(presetValue)) === '', 'with a layer hidden the overlays match no preset');
  await page.click(tid('overlay-preset-save'));
  await page.fill(tid('overlay-preset-name'), 'Inspection');
  await page.waitFor(`${presetValue} === 'Inspection'`, 'the saved preset');
  check(true, 'how the layers look is saved as the preset Inspection');
  await setPreset('Everything');
  v = await settled('primary', `v.rasters.drawn.length === 2`, 'every layer drawn again');
  check(v.layers.length >= 2, 'one choice of Everything draws every layer again');
  await setPreset('Inspection');
  v = await settled('primary', `v.rasters.drawn.length === 1 && v.rasters.drawn[0].key.startsWith('mask')`, 'the Inspection preset again');
  check(true, 'one choice of Inspection hides the heat map again');
  await setPreset('Everything');
  await settled('primary', `v.rasters.drawn.length === 2`, 'every layer drawn for what follows');
  await page.click(`${tid('image-viewer')} [aria-label="Overlay layers"]`);

  console.log('rendered into an image by the workflow');
  await choose(0, `o.value === 'render:image'`);
  v = await settled('primary', `v.image?.node === 'render'`, 'the rendered image');
  // Its own pixels (the layers are still drawn over it on the canvas).
  const over = at(v, inside.x, inside.y);
  await hover(over);
  v = await settled('primary', `v.sample?.x === ${inside.x} && v.sample?.y === ${inside.y} && v.sample.values !== null`, 'the rendered pixel read');
  const rendered = v.sample.values;
  const g = gray(inside.x, inside.y);
  const blend = (c) => Math.round(g + (c - g) * 0.45);
  check(v.sample.channels === 3 && Math.abs(rendered[0] - blend(255)) <= 1 && Math.abs(rendered[1] - blend(48)) <= 1, `the rendered image has the mask burnt in: (${rendered}) is gray ${g} under #ff3030 at 45 %`);
  await shot('82-raster-rendered');

  console.log('linked views of a half-resolution copy');
  await choose(0, `o.value === 'load:image'`);
  await settled('primary', `v.image?.node === 'load'`, 'the loaded image again');
  await page.evaluate(`(() => { const b = ${pane(0)}.querySelector('[aria-label="Compare"]'); b.setAttribute('data-e2e-target', '1'); })()`);
  await page.click('[data-e2e-target="1"]');
  await page.waitFor(`${pane(1)} !== undefined`, 'the comparison pane');
  await choose(1, `o.value === 'half:image'`);
  let c = await settled('compare', `v.image?.node === 'half' && v.link?.kind === 'same_acquisition'`, 'the half-resolution image linked');
  check(c.image.width === W / 2 && c.link.exact && c.link.following, 'the half-resolution copy links as the same acquisition, exactly');
  let p = await of('primary');
  // About the pixel that is pointed at afterwards: it is in view in a pane of any width.
  const middle = at(p, inside.x, inside.y);
  // The wheel; when the hosted runner's real window is smaller than the
  // emulated page the browser drops it (as in compare.mjs): then the pane's
  // own "Zoom in" button, and the scenario says so. A wheel that arrived is
  // never repeated, so a viewer that ignores it still fails.
  const wheelsBefore = p.wheels.received;
  await page.wheel(middle.x, middle.y, -240);
  const arrived = await page
    .waitFor(`(${VIEWERS}.find((v) => v.pane === 'primary')?.wheels.received ?? 0) > ${wheelsBefore}`, 'the wheel event', 2_000)
    .then(() => true, () => false);
  if (!arrived) {
    console.log(`  (the wheel at (${Math.round(middle.x)}, ${Math.round(middle.y)}) did not reach the page, outside the real window; using the Zoom in button)`);
    await page.evaluate(`(() => { const b = ${pane(0)}.querySelector('[aria-label="Zoom in"]'); b.setAttribute('data-e2e-target', '1'); })()`);
    await page.click('[data-e2e-target="1"]');
    await page.evaluate(`document.querySelector('[data-e2e-target="1"]')?.removeAttribute('data-e2e-target')`);
  }
  p = await settled('primary', `v.view.scale > ${p.view.scale}`, 'the primary pane to zoom in');
  c = await settled('compare', `Math.abs(v.view.scale - ${p.view.scale * 2}) < 1e-6`, 'the half-resolution pane at twice the scale');
  check(true, `spatial zoom: the half-resolution pane shows its pixels twice as large (${p.view.scale.toFixed(3)} and ${c.view.scale.toFixed(3)})`);
  const target = at(p, inside.x, inside.y);
  await hover(target);
  c = await settled('compare', `v.crosshair !== null`, 'the crosshair in the comparison pane');
  check(Math.abs(c.crosshair.image[0] - (inside.x + 0.5) / 2) < 0.6 && Math.abs(c.crosshair.image[1] - (inside.y + 0.5) / 2) < 0.6, `the pointer at (${inside.x}, ${inside.y}) is the crosshair at (${c.crosshair.image.map((n) => n.toFixed(1))}) in the half-resolution image`);
  await shot('83-raster-linked');

  console.log('temporary measurements in the primary pane');
  await page.evaluate(`(() => { const b = ${pane(0)}.querySelector('[data-testid="measure-tool"]'); b.setAttribute('data-e2e-target', '2'); })()`);
  await page.click('[data-e2e-target="2"]');
  p = await settled('primary', `v.analysis.tool === 'measure'`, 'the measure tool');
  await page.waitFor(`${pane(0)}.querySelector('[data-testid="measurements"]') !== null`, 'the measurement panel');
  // Two panes beside the properties (there since a node was chosen) leave each pane so
  // narrow that the measurement panel and the zoom lie over the picture. Room is made as a
  // person would make it: the properties put away (Ctrl Shift B).
  if (await page.evaluate(`document.querySelector('[data-testid="inspector"]') !== null`)) {
    await page.key('B', { code: 'KeyB', keyCode: 66, modifiers: 10 });
    await page.waitFor(`document.querySelector('[data-testid="inspector"]') === null`, 'the properties put away');
    await page.pause(500);
  }
  p = await settled('primary', `v.analysis.tool === 'measure'`, 'the primary pane after the room changed');
  const ends = [at(p, 40, 45), at(p, 80, 45)];
  const onPicture = await page.evaluate(`${JSON.stringify(ends)}.map(({ x, y }) => { const e = document.elementFromPoint(x, y); return (e?.tagName === 'CANVAS' || e?.closest('svg')) && ${pane(0)}.contains(e) ? 'picture' : (e?.closest('[data-testid]')?.dataset.testid ?? e?.tagName ?? 'nothing'); })`);
  check(onPicture.every((s) => s === 'picture'), `both ends of the measurement are on the picture, under nothing else (${onPicture.join(', ')})`);
  await page.drag(ends[0], ends[1]);
  p = await settled('primary', `v.measurements.items.length === 1 && v.measurements.items[0].values !== null`, 'the measured segment');
  const m = p.measurements.items[0];
  const length = Math.hypot(m.shape.to[0] - m.shape.from[0], m.shape.to[1] - m.shape.from[1]);
  check(Math.abs(length - 40) < 0.2 && m.values[0].startsWith('length 40') && m.values[0].includes('px'), `a dragged segment measures ${m.values.join(', ')}`);
  check(p.measurements.calibration === 'uncalibrated' && m.limitation !== null, `without a calibration it is in pixels and says so: "${m.limitation}"`);
  await shot('84-measure-segment');
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: 2 });
  p = await settled('primary', `v.measurements.items.length === 0 && v.measurements.canRedo`, 'the measurement undone');
  await page.key('y', { code: 'KeyY', keyCode: 89, modifiers: 2 });
  p = await settled('primary', `v.measurements.items.length === 1`, 'the measurement redone');
  check(true, 'Ctrl+Z and Ctrl+Y undo and redo it');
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
    writeFileSync(join(output, 'rasters-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
