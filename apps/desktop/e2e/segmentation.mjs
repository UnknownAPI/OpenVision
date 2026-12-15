// End-to-end scenario: classical segmentation in the built application
// (ADR 0038), on examples/multi-component with its defects image.
//
// It runs the workflow and checks, through the inspector and the read-only
// test interface:
//
// - one outcome per component (good, bad, to_clean, unknown) and the
//   carrier's outcome;
// - the four blobs drawn as overlays over the image;
// - the label image drawn as a raster overlay of kind labels: a plate pixel
//   reads "label n" under the pointer and is tinted, the background reads
//   "0 (background)" and stays gray.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/segmentation.mjs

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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-segmentation-'));
const example = join(root, 'examples', 'multi-component');
for (const file of ['multi_component.ovflow.json', 'defects.pgm']) cpSync(join(example, file), join(work, file));
// The workflow's default image is nominal.pgm: here it is the defects image.
cpSync(join(example, 'defects.pgm'), join(work, 'nominal.pgm'));
const workflowPath = join(work, 'multi_component.ovflow.json');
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
  const select = async (node) => {
    await page.click(`${tid(`node-${node}`)} .truncate`);
    await page.waitFor(`${q(tid('inspector'))}?.dataset.node === ${JSON.stringify(node)}`, `${node} in the inspector`);
  };
  const layerOf = async (node, port) => {
    await select(node);
    await page.waitFor(`${q(tid(`overlay-toggle-${port}`))} !== null`, `the overlay toggle of ${node}.${port}`);
    await page.click(tid(`overlay-toggle-${port}`));
  };
  const at = (v, x, y) => viewer.toScreen(v, x + 0.5, y + 0.5);
  const hover = async ({ x, y }) => {
    await page.mouse('mouseMoved', x + 1, y, { buttons: 0 });
    await page.mouse('mouseMoved', x, y, { buttons: 0 });
  };

  await page.waitFor(`document.querySelectorAll('.ov-node').length >= 7`, 'the workflow', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);
  await choose(0, `o.value === 'load:image'`);
  let v = await settled('primary', `v.image?.node === 'load'`, 'the loaded image');
  check(v.image.width === 360 && v.image.height === 140, 'the 360×140 carrier image is shown');

  console.log('one outcome per component, and the carrier outcome');
  await select('each');
  await page.waitFor(`${q(tid('inspector-output-outcome'))} !== null`, 'the outcomes of the loop');
  const outcomes = await page.evaluate(text(tid('inspector-output-outcome')));
  check(['good', 'bad', 'to_clean', 'unknown'].every((o) => outcomes.includes(o)), `the loop lists every component's outcome (${outcomes.replace(/\s+/g, ' ').trim()})`);
  await select('part_outcome');
  const carrier = await page.evaluate(text(tid('inspector-output-result')));
  check(carrier.includes('bad'), `the carrier is bad (${carrier.replace(/\s+/g, ' ').trim()})`);

  console.log('blob overlays');
  await layerOf('blobs', 'blobs');
  v = await settled('primary', `v.layers.some((l) => l.key.includes('blobs') && l.overlays === 4)`, 'the four blobs drawn');
  check(true, `the four components are drawn as overlays (layers: ${v.layers.map((l) => `${l.key}×${l.overlays}`).join(', ')})`);
  await shot('90-segmentation-blobs');

  console.log('an instance chosen in the image and in the results');
  // A click on a blob: it is emphasised, its card says which and its values, its row is selected.
  const blobs = v.layers.find((l) => l.key.includes('blobs') && l.overlays === 4);
  check(blobs?.at != null, 'a point on a blob is known');
  await page.mouse('mouseMoved', blobs.at.x, blobs.at.y, { buttons: 0 });
  await page.mouse('mousePressed', blobs.at.x, blobs.at.y);
  await page.mouse('mouseReleased', blobs.at.x, blobs.at.y);
  v = await settled('primary', `v.instance !== null && v.instance.key.includes('blobs')`, 'the blob chosen');
  check(v.instance.of === 4 && v.instance.facts.length > 0, `the chosen blob is item ${v.instance.item + 1} of 4, with its values (${v.instance.facts.map((f) => `${f.name} ${f.text}`).join(', ')})`);
  check((await page.evaluate(text(tid('instance-card')))).includes(`Item ${v.instance.item + 1} of 4`), 'the viewer shows its card');
  const row = (item) => `${tid('inspector-output-blobs')} ${tid(`value-item-${item}`)}`;
  await page.waitFor(`${q(row(v.instance.item))}?.getAttribute('aria-selected') === 'true'`, 'its row selected in the results');
  check(true, 'its row in the results is selected with it');
  const other = (v.instance.item + 1) % 4;
  await page.click(row(other));
  v = await settled('primary', `v.instance?.item === ${other}`, 'the blob chosen by its row');
  check((await page.evaluate(text(tid('instance-card')))).includes(`Item ${other + 1} of 4`), 'a row of the results chooses its blob in the image');
  await shot('90b-segmentation-instance');

  console.log('the label image as a raster overlay');
  await layerOf('label_overlay', 'drawing');
  v = await settled('primary', `v.rasters.drawn.length === 1 && v.rasters.drawn[0].loaded`, 'the label raster drawn');
  check(v.rasters.drawn[0].kind === 'labels' && v.rasters.problems.length === 0, 'the labels are a raster overlay of kind labels');
  // A plate pixel (left plate, away from its hole) and a background pixel.
  await hover(at(v, 30, 70));
  v = await settled('primary', `v.rasters.sample?.x === 30 && v.rasters.sample?.text != null`, 'the label under the pointer');
  check(/^label \d+$/.test(v.rasters.sample.text), `a plate pixel reads "${v.rasters.sample.text}"`);
  const plate = await viewer.canvasPixel(at(v, 30, 70).x, at(v, 30, 70).y);
  await hover(at(v, 5, 130));
  v = await settled('primary', `v.rasters.sample?.x === 5 && v.rasters.sample?.text != null`, 'the background under the pointer');
  check(v.rasters.sample.text === '0 (background)', 'a background pixel reads "0 (background)"');
  const background = await viewer.canvasPixel(at(v, 5, 130).x, at(v, 5, 130).y);
  check(Math.max(...plate.slice(0, 3)) - Math.min(...plate.slice(0, 3)) > 30, `the plate is tinted by its label colour (${plate.slice(0, 3)})`);
  check(Math.abs(background[0] - background[1]) <= 3 && Math.abs(background[1] - background[2]) <= 3, `the background stays gray (${background.slice(0, 3)})`);
  await shot('91-segmentation-labels');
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
    writeFileSync(join(output, 'segmentation-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
