// End-to-end scenario: the M6 industrial-inspection demonstration in the
// built application (examples/industrial-inspection), on the image with a
// missing screw. It checks, through the inspector and the read-only test
// interface:
//
// - the hole, the plate height, the slot and the label as `ov run --json`
//   reports them (and within 0.1 px of the ground truth), the outcome bad
//   because one screw is absent;
// - the node of the code extension (`codes.read`) drawn by the generic
//   renderer and its result in the inspector;
// - the inspected zone as a raster overlay (a mask), tinting the image only
//   inside the zone;
// - the overlays: three screw regions, the code outline, nine slot samples
//   and eighteen bead samples (how each is drawn, the absent screw crossed
//   out included, is tested headless in ov-std and ov-codes);
// - a diagnostic output tagged in the inspector (ADR 0045).
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/inspection.mjs

import { spawn, spawnSync } from 'node:child_process';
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
const PORT = Number(process.env.OV_E2E_PORT ?? 9372);
const OV = exe('ov');
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

if (!existsSync(OV)) {
  console.error(`missing ${OV} — build it first: cargo build -p ov-cli`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-inspection-'));
const example = join(root, 'examples', 'industrial-inspection');
cpSync(join(example, 'industrial_inspection.ovflow.json'), join(work, 'industrial_inspection.ovflow.json'));
cpSync(join(example, 'reference.pgm'), join(work, 'reference.pgm'));
// The workflow's default image is nominal.pgm: here it is the part with a
// missing screw (ground truth in the example's README).
cpSync(join(example, 'missing_screw.pgm'), join(work, 'nominal.pgm'));
const workflowPath = join(work, 'industrial_inspection.ovflow.json');
mkdirSync(output, { recursive: true });

// What the CLI computes for the same file.
const cli = spawnSync(OV, ['run', workflowPath, '--json'], { encoding: 'utf8' });
const reference = JSON.parse(cli.stdout);
const cliValue = (id) => reference.outputs[id].value;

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
  // Through the canvas's finder, which selects a node and zooms onto it:
  // the whole 35-node graph fits the canvas only at about 1/8 scale, where a
  // neighbour's identifier line could cover the one clicked (seen on the CI
  // runner, whose fonts differ). Enter moves on to the next match.
  const select = async (node) => {
    const chosen = `document.querySelector('.svelte-flow__node[data-id="${node}"]')?.classList.contains('selected') ?? false`;
    await page.fill(tid('find-node'), node);
    for (let i = 0; i < 10 && !(await page.evaluate(chosen)); i++) await page.key('Enter', { keyCode: 13, text: '\r' });
    await page.waitFor(`${text(tid('inspector'))}.includes(${JSON.stringify(`${node} ·`)})`, `${node} in the inspector`);
  };
  const layerOf = async (node, port) => {
    await select(node);
    await page.waitFor(`${q(tid(`overlay-toggle-${port}`))} !== null`, `the overlay toggle of ${node}.${port}`);
    await page.click(tid(`overlay-toggle-${port}`));
    // Its own wait: a click that did nothing is not taken for an overlay that was not drawn.
    await page.waitFor(`${q(tid(`overlay-toggle-${port}`))}?.getAttribute('aria-pressed') === 'true'`, `the overlay of ${node}.${port} to be switched on`);
  };
  const value = async (node, port = 'result') => {
    await select(node);
    await page.waitFor(`${q(tid(`inspector-output-${port}`))} !== null`, `the output ${node}.${port}`);
    return (await page.evaluate(text(tid(`inspector-output-${port}`)))).replace(/\s+/g, ' ').trim();
  };
  const viewer = viewerTools(page);
  const at = (v, x, y) => viewer.toScreen(v, x + 0.5, y + 0.5);
  const number = (shown) => Number((shown.match(/-?\d+(\.\d+)?/) ?? ['NaN'])[0]);

  check(reference.status === 'completed' && cliValue('outcome') === 'bad', `the CLI judges the part bad (${cliValue('outcome')})`);
  await page.waitFor(`document.querySelectorAll('.ov-node').length >= 25`, 'the workflow', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
  check(await page.evaluate(`${q(tid('node-codes'))} !== null`), 'the code extension\'s node is drawn by the generic renderer');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);
  await choose(0, `o.value === 'load:image'`);
  let v = await settled('primary', `v.image?.node === 'load'`, 'the loaded image');
  check(v.image.width === 640 && v.image.height === 480, 'the 640×480 part image is shown');

  console.log('measurements, label and outcome, as the CLI computes them');
  for (const [node, id, truth] of [
    ['hole_diameter', 'hole_diameter', 44],
    ['plate_height', 'plate_height', 260],
  ]) {
    const shown = number(await value(node));
    const cliShown = cliValue(id);
    check(Math.abs(shown - cliShown) < 0.01 && Math.abs(shown - truth) < 0.1, `${node} is ${shown} as in the CLI (${cliShown.toFixed(4)}; truth ${truth})`);
  }
  const serial = await value('serial');
  check(serial.includes('4006381333931') && cliValue('serial') === '4006381333931', `the label reads 4006381333931 (${serial})`);
  const digit = await value('check_digit');
  check(digit.includes('true'), `its GS1 check digit is valid (${digit})`);
  const absent = await value('screws_absent');
  check(number(absent) === 1 && cliValue('screws_absent') === 1, `one screw is absent (${absent})`);
  const outcome = await value('outcome');
  check(outcome.includes('bad'), `the part is bad (${outcome})`);

  console.log('what the tools drew');
  await layerOf('screws', 'items');
  await layerOf('codes', 'codes');
  await layerOf('slot', 'samples');
  await layerOf('bead', 'samples');
  v = await settled('primary', `v.layers.some((l) => l.key.includes('screws') && l.overlays === 3) && v.layers.some((l) => l.key.includes('codes') && l.overlays === 1)`, 'the screws and the code drawn');
  const layers = v.layers.map((l) => `${l.key}×${l.overlays}`).join(', ');
  check(true, `the three screw regions and the code outline are drawn (${layers})`);
  check(v.layers.some((l) => l.key.includes('slot') && l.overlays === 9), 'the nine slot samples are drawn');
  check(v.layers.some((l) => l.key.includes('bead') && l.overlays === 18), 'the eighteen bead samples are drawn');
  await shot('98-inspection-overlays');

  console.log('the inspected zone as a raster overlay');
  // The zone (part frame (−10, −22.5), 170 × 105) on the unmoved part:
  // image x 225–395, y 165–270. Inside and outside points of the image.
  const inside = { x: 310, y: 217 };
  const outside = { x: 310, y: 420 };
  const plainIn = await viewer.canvasPixel(at(v, inside.x, inside.y).x, at(v, inside.x, inside.y).y);
  const plainOut = await viewer.canvasPixel(at(v, outside.x, outside.y).x, at(v, outside.x, outside.y).y);
  await layerOf('zone_overlay', 'drawing');
  v = await settled('primary', `v.rasters.drawn.length === 1 && v.rasters.drawn[0].loaded`, 'the zone raster drawn');
  check(v.rasters.drawn[0].kind === 'mask' && v.rasters.problems.length === 0, 'the zone mask is a raster overlay the backend stored');
  const tintedIn = await viewer.canvasPixel(at(v, inside.x, inside.y).x, at(v, inside.x, inside.y).y);
  const tintedOut = await viewer.canvasPixel(at(v, outside.x, outside.y).x, at(v, outside.x, outside.y).y);
  check(tintedIn[2] > plainIn[2] + 10 && tintedIn[0] < plainIn[0], `inside the zone the image is tinted blue (${plainIn.slice(0, 3)} → ${tintedIn.slice(0, 3)})`);
  check(tintedOut.slice(0, 3).every((c, i) => Math.abs(c - plainOut[i]) <= 2), `outside it the image is unchanged (${plainOut.slice(0, 3)} → ${tintedOut.slice(0, 3)})`);
  await shot('98-inspection-zone-raster');

  console.log('diagnostic outputs');
  await select('hole');
  await page.waitFor(`${q(`${tid('inspector-output-profiles')} ${tid('diagnostic-tag')}`)} !== null`, 'the diagnostic tag on the profiles');
  check(true, 'the caliper profiles are tagged as a diagnostic output');
  check(await page.evaluate(`${q(`${tid('inspector-output-circle')} ${tid('diagnostic-tag')}`)} === null`), 'the fitted circle, a result, is not');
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
    writeFileSync(join(output, 'inspection-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    const state = await page
      .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, said: ${text(tid('image-info'))}, viewers: ${VIEWERS}.map((v) => ({ pane: v.pane, ready: v.ready, drawn: v.drawn, image: v.image, view: v.view, rasters: v.rasters, layers: v.layers, link: v.link, wheels: v.wheels, area: v.area, viewLog: v.viewLog, measurements: v.measurements })) })`)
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
