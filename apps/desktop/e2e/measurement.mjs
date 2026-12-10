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
//   overlays over the image.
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
    await page.waitFor(`${text(tid('inspector'))}.includes(${JSON.stringify(`${node} ·`)})`, `${node} in the inspector`);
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
    const state = await page
      .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, viewers: ${VIEWERS}.map((v) => ({ pane: v.pane, ready: v.ready, image: v.image, view: v.view, rasters: v.rasters, link: v.link, wheels: v.wheels, area: v.area, viewLog: v.viewLog, measurements: v.measurements })) })`)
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
