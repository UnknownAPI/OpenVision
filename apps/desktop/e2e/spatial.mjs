// End-to-end test of spatial results in the built desktop application.
//
// Opens the example `examples/fixtured-inspection`, runs it, draws the
// fixture and the placed regions over the image, runs it on a moved and
// rotated part, a rejected part and an image without a part, and compares
// each verdict with the `ov` CLI.
//
// It also drags the part-frame region `block_roi` over the image through
// the fixture the run found, checks the backend value against the inverse
// placement, undoes it, and shows the region following a rotated part.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/spatial.mjs

import { spawn, execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { near, viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const CLI = process.env.OV_CLI ?? exe('ov');
const PORT = Number(process.env.OV_E2E_PORT ?? 9354);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
for (const file of [APP, CLI]) {
  if (!existsSync(file)) {
    console.error(`missing ${file} — build it first (see the header of this file)`);
    process.exit(2);
  }
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-spatial-'));
const example = join(root, 'examples', 'fixtured-inspection');
const workflowPath = join(work, 'fixtured_inspection.ovflow.json');
writeFileSync(workflowPath, readFileSync(join(example, 'fixtured_inspection.ovflow.json')));
for (const image of ['nominal', 'translated', 'rotated', 'short_block', 'debris', 'missing', 'at_edge']) {
  writeFileSync(join(work, `${image}.pgm`), readFileSync(join(example, `${image}.pgm`)));
}
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  // Its own WebView2 profile: with a shared one, a running instance of the
  // application would make WebView2 ignore the debugging port.
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: 'ignore',
});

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

let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const status = () => page.evaluate(text(tid('status-bar')));
  const value = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
  const validity = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(4)`)}?.innerText.trim() ?? '')`;
  const run = () => page.click('[title="Run the workflow (F5)"]');
  const choose = (selector, value) =>
    page.evaluate(`(() => {
      const select = ${q(selector)};
      select.value = ${JSON.stringify(value)};
      select.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
  const laidOut = () =>
    page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  // `ov run --json` prints its report also when it exits non-zero (1: the
  // run failed), so the report is read from a thrown error as well.
  const cli = (image) => {
    let stdout;
    try {
      stdout = execFileSync(CLI, ['run', workflowPath, '-i', `image_path=${image}`, '--json'], { encoding: 'utf8' });
    } catch (error) {
      if (typeof error.stdout !== 'string' || error.stdout === '') throw error;
      stdout = error.stdout;
    }
    return JSON.parse(stdout);
  };
  const runOn = async (image) => {
    await page.fill('[aria-label="Run value of image_path"]', image);
    await run();
  };

  console.log('open the example');
  await page.waitFor(`${count('.ov-node')} === 6`, 'the six nodes of the workflow');
  await laidOut();
  check((await status()).includes('0 errors'), 'the document is valid');

  console.log('run on the nominal part');
  await run();
  await page.waitFor(`${value('pass')} === 'true' && ${validity('pass')} === 'valid'`, 'the run to publish the verdict', 30_000);
  check((await page.evaluate(value('block_area'))).startsWith('1'), 'the block area is about 1 mm²');

  console.log('the fixture and the placed regions over the image');
  await choose('[aria-label="Image output"]', 'load:image');
  await page.waitFor(`${text(tid('image-frame'))}.includes('image')`, 'the loaded image in frame image');
  await page.click(`${tid('node-locate')} .truncate`);
  await page.waitFor(`/[1-9]\\d* overlays?/.test(${text(tid('overlay-count'))})`, 'the fixture to be drawn');
  check(true, 'the fixture is drawn as axes over the image');
  await page.click(`${tid('node-ring')} .truncate`);
  await page.waitFor(`${q(tid('overlay-toggle-placed'))} !== null`, 'the placed ring in the inspector');
  await page.click(tid('overlay-toggle-placed'));
  await page.click(`${tid('node-block')} .truncate`);
  await page.waitFor(`/[2-9]\\d* overlays/.test(${text(tid('overlay-count'))})`, 'the block and the ring to be drawn');
  check(true, 'the placed block and ring are drawn in the image frame');
  await shot('30-fixtured-overlays');

  console.log('a part-frame region edited over the image through the fixture');
  await page.click(tid('edit-variable-in-image-block_roi'));
  await page.waitFor(`${text(tid('overlay-editing'))}.includes('variable block_roi')`, 'the block region to be edited in the image');
  await page.waitFor(`${q(tid('overlay-placement'))} !== null && ${text(tid('overlay-placement'))}.includes('through locate.fixture')`, 'the placement the run found', 30_000);
  check((await page.evaluate(text(tid('overlay-placement')))).includes('part→image'), 'the region of frame part is mapped into the image through locate.fixture');
  check((await page.evaluate(`${q(tid('overlay-hidden'))} === null`)), 'nothing is left undrawn for being in another frame');
  await shot('30b-placed-editing');

  // The placement as the viewer shows it: `part→image: (x, y) θ° ×s`.
  const placementShown = async () => {
    const shown = await page.evaluate(text(tid('overlay-placement')));
    const match = /part→image: \((-?[\d.]+), (-?[\d.]+)\) (-?[\d.]+)° ×([\d.]+)/.exec(shown);
    if (!match) throw new Error(`no placement in "${shown}"`);
    const [x, y, degrees, scale] = match.slice(1).map(Number);
    return { x, y, angle: (degrees * Math.PI) / 180, scale };
  };
  const toPart = (p, point) => {
    const [dx, dy] = [(point.x - p.x) / p.scale, (point.y - p.y) / p.scale];
    return { x: Math.cos(p.angle) * dx + Math.sin(p.angle) * dy, y: -Math.sin(p.angle) * dx + Math.cos(p.angle) * dy };
  };
  const toImageFrame = (p, point) => ({
    x: p.x + p.scale * (Math.cos(p.angle) * point.x - Math.sin(p.angle) * point.y),
    y: p.y + p.scale * (Math.sin(p.angle) * point.x + Math.cos(p.angle) * point.y),
  });
  const saved = async () => {
    await page.click('[aria-label="Save"]');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
    return JSON.parse(readFileSync(workflowPath, 'utf8'));
  };
  const viewer = viewerTools(page);
  // JSON with sorted keys: the saved file need not keep the example's key order.
  const canonical = (value) =>
    JSON.stringify(value, (_, v) => (v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => a.localeCompare(b))) : v));
  const original = JSON.parse(readFileSync(workflowPath, 'utf8')).variables.block_roi.value;
  let v = await viewer.settled('the placed handles', `v.editing?.placement === 'locate.fixture' && v.editing?.frame === 'part' && v.handles.length > 0`);
  let placement = await placementShown();
  // Rounded to two decimals in the status line, hence the tolerance.
  const start = viewer.handle(v, 'center');
  const expectedStart = toImageFrame(placement, original.center);
  check(near(start.x, expectedStart.x, 0.1) && near(start.y, expectedStart.y, 0.1), 'the part-frame centre is drawn at its image position through the fixture');
  const target = viewer.toImage(v, start.screen.x + 24, start.screen.y + 16);
  v = await viewer.dragHandle('center', target.x, target.y, 'the region dragged through the fixture');
  const moved = (await saved()).variables.block_roi.value;
  const expectedPart = toPart(placement, target);
  const tolerance = 2 * viewer.pixel(v) / placement.scale + 0.1;
  check(moved.center.frame === 'part', 'the dragged region keeps its frame part');
  check(near(moved.center.x, expectedPart.x, tolerance) && near(moved.center.y, expectedPart.y, tolerance), `the drop point is mapped back into the part frame by the inverse placement (expected (${expectedPart.x.toFixed(3)}, ${expectedPart.y.toFixed(3)}) ±${tolerance.toFixed(3)}, saved (${moved.center.x}, ${moved.center.y}))`);
  check(moved.width === original.width && moved.height === original.height && canonical(moved.angle) === canonical(original.angle), 'moving the centre keeps size and angle');
  check(await viewer.editColourAt(viewer.handle(v, 'center').screen), 'the moved handle is drawn where it was dropped');
  await shot('30c-placed-drag');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the undone drag', viewer.handleAt('center', start.x, start.y, 0.05));
  const restored = (await saved()).variables.block_roi.value;
  check(canonical(restored) === canonical(original), 'one undo restores the part-frame value exactly');

  // Another sample: the region follows the part's new pose.
  await runOn('rotated.pgm');
  await page.waitFor(`${value('pass')} === 'true' && ${text(tid('overlay-placement'))}.includes('through locate.fixture')`, 'the run on the rotated part', 30_000);
  v = await viewer.settled('the region over the rotated part', `!(${viewer.handleAt('center', start.x, start.y, 0.5)})`);
  placement = await placementShown();
  const followed = toImageFrame(placement, original.center);
  check(near(viewer.handle(v, 'center').x, followed.x, 0.1) && near(viewer.handle(v, 'center').y, followed.y, 0.1), 'on a rotated part the region is drawn through the new fixture');
  await shot('30d-placed-rotated');
  await page.click(tid('edit-variable-in-image-block_roi'));
  await page.waitFor(`${q(tid('overlay-editing'))} === null`, 'editing in the image to end');

  console.log('a translated and rotated part, a rejected part, no part');
  // Each verdict differs from the one before, so a result shown is the new one.
  for (const [image, verdict] of [['short_block.pgm', 'false'], ['rotated.pgm', 'true'], ['debris.pgm', 'false']]) {
    await page.waitFor(`${q('[aria-label="Run value of image_path"]')} !== null`, 'the run value of the image path');
    await runOn(image);
    await page.waitFor(`${value('pass')} === '${verdict}'`, `the verdict for ${image}`, 30_000);
    check((await page.evaluate(validity('pass'))) === 'valid', `${image}: a valid inspection`);
    const expected = cli(image);
    check(expected.status === 'completed' && String(expected.outputs.pass.value) === verdict, `${image}: the CLI gives the same verdict`);
  }
  await shot('31-rejected-part');
  await runOn('missing.pgm');
  await page.waitFor(`${validity('pass')}.includes('invalid')`, 'the failed run', 30_000);
  check(cli('missing.pgm').status === 'failed', 'missing.pgm: the CLI run fails too');
  await page.click(tid('tab-problems'));
  await page.waitFor(`${text(tid('problems'))}.includes('no part found')`, 'the localization failure to be reported', 30_000);
  check(true, 'no part is an invalid inspection, not a rejected part');
  await shot('32-no-part');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'spatial-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
