// End-to-end demonstration of Milestone 5 in the built desktop application
// (`examples/vision-studio`): the workflow and its dataset open together;
// samples are played back by clicking and with the arrow key; the three
// drawing layers are shown over the image; histogram and profile come from
// the source pixels; two images are compared; the part-frame block region is
// dragged over the image through the fixture and undone; a batch keeps
// accepted, rejected and invalid samples apart with their reasons; and a
// debug run pauses inside the reusable measuring function, once per call.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/vision-studio.mjs

import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { layoutProblems, viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9358);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-studio-'));
const example = join(root, 'examples', 'vision-studio');
for (const file of readdirSync(example)) {
  if (file.endsWith('.pgm') || file.endsWith('.json')) cpSync(join(example, file), join(work, file));
}
const workflowPath = join(work, 'part_check.ovflow.json');
const datasetPath = join(work, 'parts.ovdata.json');
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath, datasetPath], {
  // Its own WebView2 profile: with a shared one, a running instance of the
  // application would make WebView2 ignore the debugging port.
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  // The application's own error output (a panic) is kept for a failure report.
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
const count = (selector) => `document.querySelectorAll(${JSON.stringify(selector)}).length`;
const tid = (id) => `[data-testid="${id}"]`;

// Sample ids of `parts.ovdata.json`.
const SAMPLE = {
  at_edge: 's000001',
  debris: 's000002',
  gone: 's000003',
  missing: 's000004',
  nominal: 's000005',
  rotated: 's000006',
  round: 's000007',
  short_block: 's000008',
};

let page = null;

async function main() {
  page = await connect(PORT);
  const viewer = viewerTools(page);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const status = () => page.evaluate(text(tid('status-bar')));
  const value = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
  const validity = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(4)`)}?.innerText.trim() ?? '')`;
  const run = () => page.click('[title="Run the workflow (F5)"]');
  const choose = (selector, chosen) =>
    page.evaluate(`(() => {
      const select = ${q(selector)};
      select.value = ${JSON.stringify(chosen)};
      select.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
  /**
   * Switches the bottom panel to a tab. Showing a sample switches back to
   * the tab it was started from once its run is done, so the switch is
   * repeated until it holds.
   */
  const tab = async (id) => {
    const selected = `${q(tid(`tab-${id}`))}?.getAttribute('aria-selected') === 'true'`;
    for (let attempt = 0; attempt < 5; attempt++) {
      await page.click(tid(`tab-${id}`));
      await page.waitFor(selected, `the ${id} tab`);
      await page.pause(300);
      if (await page.evaluate(selected)) return;
    }
    throw new Error(`the ${id} tab does not stay selected`);
  };
  // Counted: two samples may take the same time, and then the text is the same.
  const runs = () => page.evaluate(`${q(tid('status-bar'))}.dataset.runs`);
  /** Shows a sample and waits until its run is over and the panel has settled. */
  const showSample = async (name, how = null) => {
    await tab('dataset');
    const before = await runs();
    if (how) await how();
    else await page.click(`[aria-label="Show sample ${name}"]`);
    await page.waitFor(`${q(tid(`sample-${SAMPLE[name]}`))}?.classList.contains('bg-accent')`, `sample ${name} to be selected`, 30_000);
    await page.waitFor(
      `!${text(tid('status-bar'))}.includes('Running') && ${q(tid('status-bar'))}.dataset.runs !== ${JSON.stringify(before)}`,
      `the run of ${name}`,
      60_000,
    );
    await page.waitFor(`${q(tid('tab-dataset'))}?.getAttribute('aria-selected') === 'true'`, 'the dataset tab after the run');
    const input = await page.evaluate(`${q('[aria-label="Run value of image_path"]')}?.value ?? ''`);
    check(input.replaceAll('\\', '/').endsWith(`/${name}.pgm`), `the run input of the workflow is the file of sample ${name}`);
  };
  const saved = async () => {
    // An edit (a drag, an undo) reaches the backend asynchronously: save
    // only once it shows as an unsaved change, or the save writes the
    // document as it was before it.
    await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the change to reach the document');
    await page.click('[aria-label="Save"]');
    // "Saved" may still be shown from an earlier save: wait for the change
    // to be written, i.e. for "Modified" to go.
    await page.waitFor(`${text(tid('status-bar'))}.includes('Saved') && !${text(tid('status-bar'))}.includes('Modified')`, 'the save to finish');
    return JSON.parse(readFileSync(workflowPath, 'utf8'));
  };

  console.log('open the demonstration workspace with its dataset');
  await page.waitFor(`${count('.ov-node')} === 9`, 'the nine nodes of the workflow');
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface of the debug build');
  check((await status()).includes('0 errors'), 'the workflow is valid');
  await tab('dataset');
  await page.waitFor(`${text(tid('dataset-name'))}.includes('Demonstration parts')`, 'the dataset given at start');
  check((await page.evaluate(count('[data-testid^="sample-s"]'))) === 9, 'the dataset opened at start lists its nine samples');
  check((await page.evaluate(text(tid(`sample-${SAMPLE.gone}`)))).includes('missing'), 'the sample whose file does not exist is marked missing');

  console.log('dataset playback');
  await showSample('nominal');
  await tab('results');
  await page.waitFor(`${value('pass')} === 'true' && ${validity('pass')} === 'valid'`, 'the nominal part to pass', 30_000);
  check(true, 'showing a sample runs the workflow on it: the nominal part passes');
  // The panel takes the arrow keys: focus it (not a sample) first.
  await showSample('rotated', async () => {
    await page.click(tid('dataset-name'));
    await page.key('ArrowDown', { code: 'ArrowDown', keyCode: 40 });
  });
  await tab('results');
  await page.waitFor(`${value('pass')} === 'true'`, 'the rotated part to pass', 30_000);
  check(true, 'the down arrow steps to the next sample, the rotated part, which passes');
  await showSample('short_block');
  await tab('results');
  await page.waitFor(`${value('pass')} === 'false' && ${validity('pass')} === 'valid'`, 'the short block to be rejected', 30_000);
  check(true, 'a defective part is rejected by a valid inspection');
  await showSample('round');
  await tab('results');
  await page.waitFor(`${validity('pass')} !== 'valid' && ${validity('pass')} !== ''`, 'the round blob to be invalid', 30_000);
  check((await status()).includes('failed'), 'a part without orientation is an invalid inspection, not a rejection');
  await shot('70-studio-playback');

  console.log('drawing layers over the image');
  await showSample('debris');
  await tab('results');
  await page.waitFor(`${value('ring_ok')} === 'false'`, 'the debris to be found', 30_000);
  await choose('[aria-label="Image output"]', 'load:image');
  await page.waitFor(`${text(tid('image-frame'))}.includes('image')`, 'the loaded image in frame image');
  for (const node of ['draw_part', 'draw_block', 'draw_ring']) {
    await page.click(`${tid(`node-${node}`)} .truncate`);
    // The toggle of the node before is still there until the inspector shows this one.
    await page.waitFor(
      `${text(tid('inspector'))}.includes(${JSON.stringify(`${node} ·`)}) && ${q(tid('overlay-toggle-drawing'))} !== null`,
      `the drawing of ${node} in the inspector`,
    );
    await page.click(tid('overlay-toggle-drawing'));
    await viewer.settled(`the layer of ${node}`, `v.layers.some((l) => l.key.includes(${JSON.stringify(node)}))`);
  }
  let v = await viewer.settled('three layers', `['draw_part', 'draw_block', 'draw_ring'].every((n) => v.layers.some((l) => l.key.includes(n) && l.overlays > 0))`);
  check(v.image.width === 160 && v.image.height === 120, 'the 160×120 sample is shown');
  check(v.layers.filter((l) => l.key.includes('draw_')).length === 3, 'the part, block and ring drawings are three layers over the image');
  await shot('71-studio-layers');

  console.log('grouping, styling, locking and picking layers');
  const three = `['draw_part', 'draw_block', 'draw_ring'].every((n) => v.layers.some((l) => l.key === n + ':drawing'))`;
  const revisionShown = `document.querySelector('[data-testid="status-bar"]').innerText.match(/Revision (\\d+)/)[1]`;
  const revisionBefore = await page.evaluate(revisionShown);
  await page.click('[aria-label="Overlay layers"]');
  for (const node of ['draw_block', 'draw_ring']) {
    await page.click(`[aria-label="More about ${node}:drawing"]`);
    await page.fill(`[aria-label="Group of ${node}:drawing"]`, 'results');
  }
  await page.waitFor(`${q(tid('group-results'))} !== null`, 'the group results');
  await page.click(tid('group-results'));
  v = await viewer.settled('the results group hidden', `v.layers.filter((l) => l.key.startsWith('draw_')).map((l) => l.key).join() === 'draw_part:drawing'`);
  check(true, 'hiding the group results hides its two layers and keeps the third');
  await page.click(tid('group-results'));
  v = await viewer.settled('the group shown again', three);
  check(true, 'showing the group draws all three layers again');
  await page.click('[aria-label="More about draw_part:drawing"]');
  await choose('[aria-label="Line style of draw_part:drawing"]', 'dashed');
  await page.click('[aria-label="Fill draw_part:drawing"]');
  v = await viewer.settled('the dashed, filled part', `v.layers.some((l) => l.key === 'draw_part:drawing' && l.style.line === 'dashed' && l.style.fill === true)`);
  check(true, 'a layer is drawn dashed and filled');
  await shot('77-studio-layer-styles');
  const clickAt = async (point, modifiers = 0) => {
    await page.mouse('mouseMoved', point.x - 4, point.y - 4, { buttons: 0 });
    await page.mouse('mouseMoved', point.x, point.y, { buttons: 0 });
    await page.mouse('mousePressed', point.x, point.y, { modifiers });
    await page.mouse('mouseReleased', point.x, point.y, { modifiers });
  };
  const layerOf = (key) => v.layers.find((l) => l.key === key);
  // The panel takes room from the image: close it before clicking overlays.
  const panel = async (open) => {
    await page.click('[aria-label="Overlay layers"]');
    await page.waitFor(`(${q(tid('overlay-layers'))} !== null) === ${open}`, open ? 'the layer panel' : 'the layer panel to close');
    v = await viewer.settled('the viewer at its size', 'true');
  };
  await panel(false);
  // The ring is the top layer: a click on its circle picks it.
  await clickAt(layerOf('draw_ring:drawing').at);
  v = await viewer.settled('the ring picked', `v.picked === 'draw_ring:drawing'`);
  check(v.pickedAll.length === 1, 'a click on the ring picks its layer alone');
  await clickAt(layerOf('draw_part:drawing').at, 2);
  v = await viewer.settled('a second layer picked', 'v.pickedAll.length === 2');
  check(v.pickedAll[0] === 'draw_ring:drawing', 'Ctrl+click adds the layer under the pointer to the picked ones');
  await panel(true);
  await page.click('[aria-label="Lock draw_ring:drawing"]');
  v = await viewer.settled('the ring locked', `v.layers.some((l) => l.key === 'draw_ring:drawing' && l.locked)`);
  await panel(false);
  await clickAt(layerOf('draw_ring:drawing').at);
  v = await viewer.settled('a click on the locked ring', `!v.pickedAll.includes('draw_ring:drawing')`);
  check(true, 'a click on a locked layer never picks it');
  check((await page.evaluate(revisionShown)) === revisionBefore, 'grouping, styling, locking and picking layers change nothing in the workflow');
  await panel(true);
  await page.click('[aria-label="Unlock draw_ring:drawing"]');
  await panel(false);

  console.log('histogram and profile from the source pixels');
  await page.click('[aria-label="Histogram"]');
  v = await viewer.settled('the histogram', 'v.analysis.histogram !== null', 30_000);
  const histogram = v.analysis.histogram;
  check(histogram.pixels === histogram.region.width * histogram.region.height, `the histogram counts the ${histogram.region.width}×${histogram.region.height} visible pixels once each`);
  check(histogram.channels[0].min === 40 && histogram.channels[0].max === 210, 'its minimum and maximum are the background (40) and the part (210)');
  await page.click('[aria-label="Profile tool"]');
  // Across the bar of the debris image's part (centre (60, 50), 0°).
  const from = viewer.toScreen(v, 30.5, 50.5);
  const to = viewer.toScreen(v, 90.5, 50.5);
  await page.drag({ x: Math.round(from.x), y: Math.round(from.y) }, { x: Math.round(to.x), y: Math.round(to.y) }, 10);
  v = await viewer.settled('the profile across the part', 'v.analysis.profile !== null', 30_000);
  const values = v.analysis.profile.values;
  check(values[0] === 40 && values.includes(210) && values.at(-1) === 40, 'the profile runs from background across the part to background');
  await shot('72-studio-analysis');
  await page.click('[aria-label="Profile tool"]');
  await page.click('[aria-label="Histogram"]');

  console.log('comparing two intermediate images');
  await page.click('[aria-label="Compare"]');
  await page.waitFor(`(window.__openvisionTest?.viewers() ?? []).filter((v) => v.image).length === 2`, 'a second pane with an image', 30_000);
  check(true, 'the comparison shows a second image beside the first');
  const narrow = await page.evaluate(layoutProblems);
  check(narrow.length === 0, `in the two narrow panes nothing is clipped or wraps inside an item${narrow.length ? `: ${narrow.join('; ')}` : ''}`);
  await shot('73-studio-compare');
  await page.click('[aria-label="Close comparison"]');
  await page.waitFor(`(window.__openvisionTest?.viewers() ?? []).filter((v) => v.image).length === 1`, 'the comparison to close');

  console.log('the block region adjusted over the image through the fixture');
  await showSample('nominal');
  await tab('results');
  await page.waitFor(`${value('pass')} === 'true'`, 'the nominal part to pass again', 30_000);
  const original = JSON.parse(readFileSync(workflowPath, 'utf8')).variables.block_roi.value;
  await page.click(tid('edit-variable-in-image-block_roi'));
  await page.waitFor(`${q(tid('overlay-placement'))} !== null && ${text(tid('overlay-placement'))}.includes('through locate.fixture')`, 'the placement the run found', 30_000);
  v = await viewer.settled('the placed handles', `v.editing?.placement === 'locate.fixture' && v.editing?.frame === 'part' && v.handles.length > 0`);
  const start = viewer.handle(v, 'center');
  // Off the block, onto the background beside the part.
  const target = viewer.toImage(v, start.screen.x, start.screen.y - 30 * (v.view.scale || 1));
  v = await viewer.dragHandle('center', target.x, target.y, 'the block region dragged off the block');
  const moved = (await saved()).variables.block_roi.value;
  check(moved.center.frame === 'part' && (moved.center.x !== original.center.x || moved.center.y !== original.center.y), 'the dragged region is saved in frame part at its new place');
  await run();
  await tab('results');
  await page.waitFor(`${value('block_ok')} === 'false'`, 'the moved region to miss the block', 30_000);
  check(true, 'with the region moved off the block, the block is no longer within tolerance');
  await shot('74-studio-roi');
  await page.click('[aria-label="Undo"]');
  const restored = (await saved()).variables.block_roi.value;
  check(JSON.stringify(restored.center) === JSON.stringify(original.center), 'one undo restores the region');
  await run();
  await page.waitFor(`${value('pass')} === 'true'`, 'the nominal part to pass after the undo', 30_000);
  check(true, 'and the part passes again');
  await page.click(tid('edit-variable-in-image-block_roi'));
  await page.waitFor(`${q(tid('overlay-editing'))} === null`, 'editing in the image to end');

  console.log('a batch over the dataset');
  await tab('dataset');
  await choose(tid('dataset-verdict'), 'pass');
  await page.waitFor(`!${q(tid('batch-run'))}?.disabled`, 'the batch to be possible');
  await page.click(tid('batch-run'));
  await page.waitFor(`${text(tid('batch-counts'))}.includes('accepted') && ${q(tid('batch-cancel'))} === null`, 'the batch to finish', 120_000);
  const counts = await page.evaluate(text(tid('batch-counts')));
  check(counts.includes('3 accepted') && counts.includes('2 rejected') && counts.includes('4 invalid'), `the batch keeps them apart: ${counts.replace(/\s+/g, ' ')}`);
  check(!counts.includes('disagree'), 'every judged sample agrees with its expected classification');
  for (const [name, outcome, why] of [
    ['debris', 'rejected', ''],
    ['missing', 'invalid', 'localization-failed'],
    ['round', 'invalid', 'localization-ambiguous'],
    ['at_edge', 'invalid', 'roi-outside-image'],
    ['gone', 'invalid', 'missing'],
  ]) {
    const shown = await page.evaluate(text(tid(`outcome-${SAMPLE[name]}`)));
    check(shown.includes(outcome) && shown.includes(why), `${name}: ${shown.replace(/\s+/g, ' ').trim()}`);
  }
  await shot('75-studio-batch');

  console.log('debugging inside the reusable function');
  await page.click('[aria-label="Open subgraph measure"]');
  await page.waitFor(`${count('.ov-node')} === 4`, 'the four nodes of the function');
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the function to be laid out');
  await page.click(`${tid('node-check')} .truncate`);
  await page.waitFor(`${q(tid('breakpoint-before'))} !== null`, 'the inspector of the check node');
  await page.click(tid('breakpoint-before'));
  await page.waitFor(`${q(`${tid('node-check')} ${tid('breakpoint-marker')}`)} !== null`, 'the breakpoint marker');
  await page.click(tid('debug-run'));
  await page.waitFor(`${text(tid('debug-paused'))}.includes('check')`, 'the first pause in the function', 60_000);
  check((await page.evaluate(text(tid('debug-frames')))).includes('block'), 'the run pauses inside the call of the block region');
  await shot('76-studio-debug');
  await page.click(tid('debug-continue'));
  await page.waitFor(`${text(tid('debug-frames'))}.includes('ring')`, 'the second pause, in the ring call', 60_000);
  check(true, 'continuing pauses at the same node in the call for the ring');
  await page.click(tid('debug-continue'));
  await page.waitFor(`${q(tid('debug-controls'))} === null && ${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run to complete', 60_000);
  check(true, 'continuing again finishes the run');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  failure.message += `
application: ${app.exitCode === null && app.signalCode === null ? 'running' : `exited (code ${app.exitCode}, signal ${app.signalCode})`}`;
  if (appErrors) failure.message += `
application errors:
${appErrors}`;
  if (page) {
    writeFileSync(join(output, 'vision-studio-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    // What the window showed, since the screenshot is not always at hand.
    const state = await page
      .evaluate(`JSON.stringify({
        status: ${text(tid('status-bar'))},
        tab: document.querySelector('[role="tab"][aria-selected="true"]')?.innerText ?? null,
        bottom: ${text(tid('bottom-panel'))}.slice(0, 1500),
        runInput: document.querySelector('[aria-label="Run value of image_path"]')?.value ?? null,
        error: document.querySelector('[role="alert"]')?.innerText ?? null,
      })`)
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
