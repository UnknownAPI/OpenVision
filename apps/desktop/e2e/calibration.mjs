// End-to-end scenario: the Calibration Studio in the built application, on
// simulated pictures with known truth (`ov calibration simulate`): a board on
// a plane, the board moved for validation, and parts. It checks
//
// - target, pictures, detection, calibration and validation through the
//   real interface, with the numbers `ov calibration` writes for the same
//   pictures;
// - leaving a feature out marks the calibration out of date, undo restores;
// - a distance clicked in the picture against the board's spacing, with its
//   uncertainty, the parts of it and what is not in it;
// - the corrected picture; the plots;
// - saving, approving and comparing calibration files;
// - the calibration used by a workflow, and a measurement in the ordinary
//   image viewer through it;
// - withdrawing a calibration stops the workflow that names it;
// - the height of a part, stated when a calibration is saved, makes the part
//   measure right: 10 mm on its top instead of 10.6 mm.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/calibration.mjs

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { diameter, prepare } from './thick-part.mjs';
import { viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9376);
const OV = exe('ov');
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
for (const file of [APP, OV]) {
  if (!existsSync(file)) {
    console.error(`missing ${file} — build it first (see the header of this file)`);
    process.exit(2);
  }
}
mkdirSync(output, { recursive: true });

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-calibration-'));
const file = (name) => join(work, name);
const simulated = spawnSync(OV, ['calibration', 'simulate', '--scene', 'plane', '--to', work, '--json'], { encoding: 'utf8' });
if (simulated.status !== 0) throw new Error(simulated.stderr);
const workflow = file('measure.ovflow.json');
writeFileSync(
  workflow,
  JSON.stringify({
    format: 'openvision.workflow', format_version: 3, name: 'Measure a part', inputs: {}, outputs: {},
    nodes: { image: { type: 'std.image.load', type_version: 1, inputs: { path: { const: 'part_good.png' } } } },
  }),
);
const answers = file('answers.json');
const answer = (...values) => writeFileSync(answers, JSON.stringify(values));
answer();

const app = spawn(APP, [workflow], {
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: file('webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    OV_E2E_DEVTOOLS_PORT: String(PORT),
    OV_E2E_DIALOG_ANSWERS: answers,
  },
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
const tid = (id) => `[data-testid="${id}"]`;
const q = (id) => `document.querySelector(${JSON.stringify(tid(id))})`;
let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const text = (id) => page.evaluate(`(${q(id)}?.innerText ?? '')`);
  const click = (id) => page.click(tid(id));
  const has = (id, wanted, waitMs = 20_000) => page.waitFor(`(${q(id)}?.innerText ?? '').includes(${JSON.stringify(wanted)})`, `${id}: ${wanted}`, waitMs);
  const idle = () => page.waitFor(`${q('studio-busy')} === null`, 'the task to end', 60_000);
  const choose = (id, value) =>
    page.evaluate(`(() => { const s = ${q(id)}; s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  const problem = () => text('studio-error');
  /** The canvas's place and view, to point at a position of the picture. */
  const at = async ([x, y]) => {
    await page.waitFor(`${q('studio-canvas')}?.dataset.ready === 'true'`, 'the picture');
    const c = await page.evaluate(`(() => { const c = ${q('studio-canvas')}, r = c.getBoundingClientRect(); return { left: r.left, top: r.top, scale: +c.dataset.scale, x: +c.dataset.x, y: +c.dataset.y }; })()`);
    return [c.left + c.x + x * c.scale, c.top + c.y + y * c.scale];
  };
  const press = async (p) => {
    const [x, y] = await at(p);
    await page.mouse('mouseMoved', x, y);
    await page.mouse('mousePressed', x, y, { button: 'left', clickCount: 1 });
    await page.mouse('mouseReleased', x, y, { button: 'left', clickCount: 1 });
  };

  console.log('target and pictures');
  await page.waitFor(`${q('open-studio')} !== null`, 'the toolbar');
  await click('open-studio');
  await page.waitFor(`${q('calibration-studio')} !== null`, 'the studio');
  await shot('140-studio-empty');
  answer(file('board.ovtarget.json'));
  await click('studio-load-target');
  // Said on the step itself, which is folded once the target is there.
  await has('studio-step-target', '63 features');
  answer([file('plane.png')]);
  await click('studio-add-views');
  await has('studio-view-plane', '63 of 63');
  await idle();
  answer([file('plane_check.png')]);
  await click('studio-add-validation');
  await has('studio-view-plane_check', '63 of 63');
  await idle();
  check((await problem()) === '', 'the target is found in both pictures');
  // The board was moved for the validation picture.
  await page.waitFor(`(() => { const s = document.querySelector('${tid('studio-validator-placement')} select'); if (!s) return false; const o = [...s.options].find((o) => /moved on/i.test(o.textContent)); s.value = o.value; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`, 'the validator asks where the target was');

  console.log('calibration');
  await page.waitFor(`!${q('studio-estimate')}?.disabled`, 'Calibrate');
  await click('studio-estimate');
  await page.waitFor(`${q('studio-rms')} !== null`, 'the results', 60_000);
  const rms = Number.parseFloat(await text('studio-rms'));
  const judged = Number.parseFloat(await text('studio-validation-rms'));
  check(rms > 0 && rms < 0.1 && judged > 0 && judged < 0.1, `fitted at ${rms} px, validated at ${judged} px`);
  check((await text('studio-status')) === 'validated', 'its status says validated');
  await shot('141-studio-results');

  console.log('a feature left out');
  await click('studio-view-plane');
  // Where the detector found the first corners: from the observations the CLI writes.
  const detected = spawnSync(OV, ['calibration', 'detect', file('cli.ovobservations.json'), file('plane.png'), '--target', file('board.ovtarget.json'), '--json'], { encoding: 'utf8' });
  const found = detected.status === 0 ? JSON.parse(detected.stdout) : null;
  if (!found) throw new Error(`ov calibration detect: ${detected.stderr}`);
  const { features, positions } = found.views[0];
  const corner = (id) => positions[features.indexOf(id)];
  await press(corner(0));
  await has('studio-feature', 'feature 0');
  await click('studio-exclude-feature');
  await has('studio-view-plane-status', '62 of 63');
  await has('studio-stale', 'out of date');
  check(true, 'a corner picked in the picture and left out makes the calibration out of date');
  await click('studio-undo');
  await has('studio-view-plane-status', '63 of 63');
  await page.waitFor(`${q('studio-stale')} === null`, 'the calibration current again');
  check(true, 'undo restores it');

  console.log('measuring in the picture');
  await click('studio-tab-measure');
  await page.fill(tid('studio-sigma'), '0.5');
  await page.fill(tid('studio-lower'), '63');
  await page.fill(tid('studio-upper'), '65');
  await click('studio-measure-distance');
  await press(corner(0));
  await press(corner(8));
  await page.waitFor(`${q('studio-tried-1')} !== null`, 'the measurement');
  const measured = await text('studio-tried-1-value');
  const [, value, u] = measured.match(/^([\d.]+) ± ([\d.]+) mm$/) ?? [];
  check(Math.abs(Number(value) - 64) < 0.4, `corners 0 and 8 are 64 mm apart; clicked: ${measured}`);
  check(Number(u) > 0.05 && Number(u) < 0.5, 'its uncertainty follows how well a person points');
  check((await text('studio-tried-1-outcome')) === 'pass', 'it passes 63 to 65 mm');
  await page.evaluate(`document.querySelector('${tid('studio-tried-1')} details').open = true`);
  check((await text('studio-tried-1')).includes('dimensions of the calibration target'), 'it says that nobody stated how exact the board is');
  await shot('142-studio-measure');

  console.log('seen straight');
  await choose('studio-correction', 'plane');
  await page.waitFor(`${q('studio-canvas')}?.dataset.ready === 'true' && ${q('studio-correction')}.value === 'plane'`, 'the corrected picture');
  await new Promise((r) => setTimeout(r, 400));
  await shot('143-studio-plane');
  await choose('studio-correction', '');

  console.log('files');
  await click('studio-tab-results');
  await page.fill(tid('studio-about-name'), 'Bench A');
  answer(file('bench.ovcalib.json'));
  await click('studio-save-calibration');
  await page.waitFor(`${q('studio-use')} !== null`, 'the calibration saved');
  const saved = JSON.parse(readFileSync(file('bench.ovcalib.json'), 'utf8'));
  check(saved.format === 'openvision.calibration', 'a calibration file is written');
  answer(file('project.ovobservations.json'));
  await click('studio-save');
  await has('studio-file', 'project.ovobservations.json');
  // The CLI, from the project the studio saved, gets the same calibration.
  const cli = spawnSync(OV, ['calibration', 'fit', file('project.ovobservations.json'), '--to', file('cli.ovcalib.json'), '--json'], { encoding: 'utf8' });
  if (cli.status !== 0) throw new Error(`ov calibration fit: ${cli.stderr}`);
  await click('studio-tab-files');
  answer(file('cli.ovcalib.json'));
  await click('studio-files-open');
  await page.waitFor(`${q('studio-file-cli.ovcalib.json')} !== null && ${q('studio-compare')} !== null`, 'two calibration files');
  for (const [which, name] of [['first', 'bench'], ['second', 'cli']]) {
    await page.evaluate(`(() => { const s = ${q(`studio-compare-${which}`)}; s.value = [...s.options].find((o) => o.textContent.startsWith('${name}.')).value; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  }
  await page.waitFor(`!${q('studio-compare')}.disabled`, 'Compare');
  await click('studio-compare');
  await has('studio-comparison', 'apart');
  const comparison = await text('studio-comparison');
  const apart = Number(comparison.match(/positions ([\d.e+-]+) mm apart/)?.[1]);
  check(apart < 1e-9, `the studio and the command line agree to ${apart} mm over the whole region`);
  await click('studio-file-bench.ovcalib.json-details');
  await page.fill(tid('studio-mark-note'), 'reviewed');
  await click('studio-mark-approved');
  await has('studio-file-bench.ovcalib.json-status', 'approved');
  check(true, 'a person approves it, with a note');
  await shot('144-studio-files');

  console.log('in the workflow');
  await click('studio-file-bench.ovcalib.json-use');
  await has('studio-notice', 'The workflow reads');
  await click('studio-leave');
  await page.waitFor(`${q('calibration-studio')} === null`, 'the workflow');
  check(await page.evaluate(`document.querySelectorAll('.svelte-flow__node').length === 2`), 'the workflow has a node that loads exactly this calibration');
  await page.evaluate(`document.activeElement?.blur()`);
  await page.click('[title="Run the workflow (F5)"]');
  const tools = viewerTools(page);
  await page.waitFor(`(window.__openvisionTest?.viewers() ?? []).length > 0`, 'the viewer');
  await page.evaluate(`document.querySelector('.svelte-flow__node[data-id="image"]') !== null`);
  await page.click('.svelte-flow__node[data-id="image"]');
  let v = await tools.settled('the part', `v.image && v.image.node === 'image'`);
  await click('measure-tool');
  await page.waitFor(`${q('measure-through')} !== null`, 'the calibration offered');
  const status = await text('measure-calibration');
  check(status.includes('through') && status.includes('mm'), `the viewer says what it measures through: ${status}`);
  v = await tools.settled('the tool', `v.analysis.tool === 'measure'`);
  const [a, b] = [corner(0), corner(8)].map((p) => tools.toScreen(v, p[0], p[1]));
  await page.drag(a, b);
  v = await tools.settled('the measured segment', `v.measurements.items.length === 1 && v.measurements.items[0].values !== null`);
  const line = v.measurements.items[0].values[0];
  check(Math.abs(Number.parseFloat(line.split(' ')[1]) - 64) < 0.5 && line.includes('mm'), `the same 64 mm in the ordinary viewer: ${line}`);
  await shot('145-viewer-through-calibration');

  console.log('withdrawn');
  await click('open-studio');
  await click('studio-tab-files');
  await page.waitFor(`${q('studio-file-bench.ovcalib.json-details')} !== null`, 'the file');
  await click('studio-file-bench.ovcalib.json-details');
  await page.fill(tid('studio-mark-note'), 'camera dropped');
  await click('studio-mark-invalidated');
  await has('studio-file-bench.ovcalib.json-status', 'invalidated');
  await click('studio-leave');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`(${q('run-why')}?.innerText ?? '').includes('calibration-invalidated')`, 'the run refused');
  check(true, 'a workflow refuses the withdrawn calibration');
  await shot('146-calibration-withdrawn');

  console.log('the height of a part');
  const thick = file('thick');
  answer(prepare(OV, thick));
  await click('open-studio');
  await click('studio-open');
  await has('studio-file', 'table.ovobservations.json');
  await page.waitFor(`!${q('studio-estimate')}?.disabled`, 'Calibrate');
  await click('studio-estimate');
  await idle();
  await click('studio-tab-results');
  await page.waitFor(`${q('studio-rms')} !== null && !${q('studio-save-calibration')}?.disabled`, 'the plane of the table', 60_000);
  answer(join(thick, 'flat.ovcalib.json'));
  await click('studio-save-calibration');
  await has('studio-use', 'plane@1');
  // A height without its uncertainty is refused, and nothing is written.
  await page.fill(tid('studio-about-height'), '8 mm');
  await page.waitFor(`${q('studio-about-height-uncertainty')} !== null`, 'the question how well it is known');
  answer(join(thick, 'top.ovcalib.json'));
  await click('studio-save-calibration');
  await has('studio-error', 'incomplete-height');
  check(!existsSync(join(thick, 'top.ovcalib.json')), 'a height needs its uncertainty');
  await page.fill(tid('studio-about-height-uncertainty'), '0.05 mm');
  answer(join(thick, 'top.ovcalib.json'));
  await click('studio-save-calibration');
  await has('studio-use', 'plane.up_8mm@1');
  await shot('147-studio-part-height');
  const [flat, top] = ['flat', 'top'].map((name) => diameter(OV, root, thick, `${name}.ovcalib.json`).outputs.diameter.value);
  check(Math.abs(top - 10) < 0.01, `through the saved file, the hole on top of the part is ${top.toFixed(3)} mm of 10 mm`);
  check(flat > 10.4, `through the plane of the table it would be ${flat.toFixed(3)} mm`);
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
    writeFileSync(join(output, 'calibration-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    failure.message += `\nstudio: ${await page.evaluate(`(${q('studio-error')}?.innerText ?? '') + ' | ' + (${q('status-bar')}?.innerText ?? '')`).catch((e) => e.message)}`;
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
