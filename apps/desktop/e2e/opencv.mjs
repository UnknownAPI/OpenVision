// End-to-end scenario: an OpenCV-backed workflow in the built application,
// on examples/opencv-edges (ADR 0034, ADR 0035). Not part of `pnpm e2e`.
//
// It adapts to the build it drives:
//
// - Built with OpenCV: the Canny node is in the node library; the example
//   runs and gives the edge count the CLI and MCP give (122) and an edge
//   mask in the input's frame; editing a parameter in the inspector changes
//   the result; parameters OpenCV would reject fail the node with their
//   own code, shown in the application.
// - Built without OpenCV (the default): the workflow opens; the Canny node
//   is a placeholder that keeps its outputs and connections and says that
//   the capability `opencv` is missing; editing something else and saving
//   writes the file with everything of the node unchanged.
//
// Windows only (WebView2). With OpenCV (docs/opencv.md):
//
//   . native/opencv/env.sh
//   pnpm tauri build --debug --no-bundle --features opencv
//   node e2e/opencv.mjs
//
// Without: `pnpm tauri build --debug --no-bundle`, then the same command.
// `OV_E2E_EXPECT=opencv` or `OV_E2E_EXPECT=core` makes the scenario fail
// when the build is not the expected one.

import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const APP = process.env.OV_STUDIO ?? join(root, 'target', 'debug', 'openvision-studio.exe');
const PORT = Number(process.env.OV_E2E_PORT ?? 9371);
const EXPECT = process.env.OV_E2E_EXPECT ?? '';
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-opencv-'));
cpSync(join(root, 'examples', 'opencv-edges'), work, { recursive: true });
const workflowPath = join(work, 'opencv_edges.ovflow.json');
const original = JSON.parse(readFileSync(workflowPath, 'utf8'));
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: ['ignore', 'ignore', 'pipe'],
});

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}
const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const count = (selector) => `document.querySelectorAll(${JSON.stringify(selector)}).length`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const tid = (id) => `[data-testid="${id}"]`;
const value = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
const VIEWERS = `(window.__openvisionTest?.viewers() ?? [])`;

let page = null;

const choose = (selector, choice) =>
  page.evaluate(`(() => {
    const select = ${q(selector)};
    select.value = ${JSON.stringify(choice)};
    select.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);

async function showResults() {
  for (let attempt = 0; attempt < 5; attempt++) {
    await page.click(tid('tab-results'));
    if (await page.evaluate(`${q(tid('tab-results'))}?.getAttribute('aria-selected') === 'true'`)) return;
  }
}

async function run(expected) {
  // Counted: two runs may take the same time and read the same.
  const before = await page.evaluate(`${q(tid('status-bar'))}.dataset.runs`);
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(
    `(() => { const s = ${text(tid('status-bar'))}; return ${q(tid('status-bar'))}.dataset.runs !== ${JSON.stringify(before)} && s.includes('Last run: ${expected}'); })()`,
    `a ${expected} run`,
    60_000,
  );
}

/** Gives the Canny node's input `port` a constant in the inspector. */
async function setConstant(port, literal) {
  const row = tid(`inspector-input-${port}`);
  await page.waitFor(`${q(row)} !== null`, `the inspector row of ${port}`);
  if (!(await page.evaluate(`${q(`${row} input`)} !== null`))) {
    await choose(`${row} select`, 'const');
    await page.waitFor(`${q(`${row} input`)} !== null`, `a constant editor for ${port}`);
  }
  await page.fill(`${row} input`, literal);
  await page.waitFor(`${q(`${row} input`)}?.value === ${JSON.stringify(literal)}`, `${port} = ${literal}`);
}

async function withOpenCv() {
  console.log('a build with OpenCV');
  await page.click('[aria-label="Search nodes"]');
  await page.send('Input.insertText', { text: 'canny' });
  await page.waitFor(`${count('[data-testid^="library-"]')} === 1`, 'the search to find Canny');
  check(await page.evaluate(`${q(tid('library-opencv.imgproc.canny'))} !== null`), 'the node library lists the OpenCV Canny node, found by search');
  await page.evaluate(`(() => { const i = ${q('[aria-label="Search nodes"]')}; i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);

  const status = await page.evaluate(text(tid('status-bar')));
  check(status.includes('0 errors'), 'the workflow with the OpenCV node is valid');
  await page.fill('[aria-label="Run value of image_path"]', 'part.pgm');
  await run('completed');
  await showResults();
  await page.waitFor(`${value('edge_pixels')} !== ''`, 'the edge count');
  const count122 = await page.evaluate(value('edge_pixels'));
  check(/^122\b/.test(count122), `the edge count is 122, as in the CLI and MCP (${count122})`);
  await page.evaluate(`(() => {
    const select = document.querySelector('[data-testid="image-viewer"] select[aria-label="Image output"]');
    const option = [...select.options].find((o) => o.value === 'canny:edges');
    select.value = option.value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await page.waitFor(`(() => { const v = ${VIEWERS}.find((v) => v.pane === 'primary'); return !!(v && v.ready && v.drawn && v.image?.node === 'canny'); })()`, 'the edge mask in the viewer', 30_000);
  const shown = JSON.parse(await page.evaluate(`JSON.stringify(${VIEWERS}.find((v) => v.pane === 'primary').image)`));
  check(shown.width === 160 && shown.height === 120 && shown.frame === 'image', `the edge mask is shown, 160×120 in the frame of the input (${shown.frame})`);
  writeFileSync(join(output, '90-opencv-edges.png'), await page.screenshot());

  console.log('edit a parameter of the OpenCV node');
  await page.click(`${tid('node-canny')} .truncate`);
  await page.waitFor(`${q(tid('inspector'))}?.dataset.type === 'opencv.imgproc.canny'`, 'the inspector to show the Canny node');
  await page.click(tid('node-more'));
  check((await page.evaluate(text(tid('inspector')))).includes('openvision.opencv'), 'the inspector names the extension of the node');
  await setConstant('high_threshold', '1500');
  await run('completed');
  await showResults();
  await page.waitFor(`/^0\\b/.test(${value('edge_pixels')})`, 'the count at the new threshold');
  check(true, 'a high threshold of 1500 leaves no edge: the edited parameter reached OpenCV (0 edge pixels, as the CLI gives)');

  console.log('a parameter OpenCV would reject');
  await setConstant('low_threshold', '2000');
  await run('failed');
  const failed = await page.evaluate(text(tid('node-canny')));
  const titles = await page.evaluate(`[...document.querySelectorAll('${tid('node-canny')} [title]')].map((e) => e.getAttribute('title')).join('\\n')`);
  check(/invalid-threshold|above the high/i.test(`${failed}\n${titles}`), 'a low threshold above the high one fails the node with its own message, shown in the application');
}

async function withoutOpenCv() {
  console.log('a build without OpenCV');
  const status = await page.evaluate(text(tid('status-bar')));
  check(status.includes('1 error'), `the workflow opens with one error, on the OpenCV node (${status.trim()})`);
  check(await page.evaluate(`${q(`${tid('node-canny')} ${tid('unavailable-node')}`)} !== null`), 'the Canny node is drawn as a placeholder');
  const reason = await page.evaluate(`${q(`${tid('node-canny')} ${tid('unavailable-node')}`)}.getAttribute('title')`);
  check(/capability `opencv`/.test(reason) && reason.includes('openvision.opencv'), `the placeholder says which capability is missing (${reason.slice(0, 80)}…)`);
  check(await page.evaluate(`${q(`${tid('node-canny')} ${tid('output-edges')}`)} !== null`), 'the placeholder keeps its output, read by the count node and the published output');
  check(await page.evaluate(`${q(`${tid('node-canny')} ${tid('input-image')}`)} !== null`), 'the placeholder keeps its connected input');
  await page.click(`${tid('node-canny')} .truncate`);
  await page.waitFor(`${q(tid('unavailable-reason'))} !== null`, 'the inspector to say what is missing');
  const said = await page.evaluate(text(tid('unavailable-reason')));
  check(said.includes('opencv') && said.includes('kept'), 'the inspector says what the node needs and that it is kept');

  console.log('edit elsewhere and save');
  const revision = () => page.evaluate(`Number((${text(tid('status-bar'))}.match(/Revision (\\d+)/) ?? [0, -1])[1])`);
  const before = await revision();
  await page.click('[aria-label="Workflow description"]');
  await page.evaluate(`${q('[aria-label="Workflow description"]')}.select()`);
  await page.send('Input.insertText', { text: 'Edited without OpenCV.' });
  await page.click(`${tid('node-count')} .truncate`);
  await page.waitFor(`Number((${text(tid('status-bar'))}.match(/Revision (\\d+)/) ?? [0, -1])[1]) > ${before}`, 'the description edit');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save');
  const saved = JSON.parse(readFileSync(workflowPath, 'utf8'));
  check(saved.description === 'Edited without OpenCV.', 'the edit was saved');
  check(JSON.stringify(saved.nodes) === JSON.stringify(original.nodes), 'every node, binding and constant is saved as it was, the OpenCV node included');
  check(JSON.stringify(saved.outputs) === JSON.stringify(original.outputs) && JSON.stringify(saved.inputs) === JSON.stringify(original.inputs), 'the interface is saved unchanged');
  check(JSON.stringify(saved.requires?.['openvision.opencv']) === JSON.stringify(original.requires['openvision.opencv']), 'the requirement on openvision.opencv is kept');
  writeFileSync(join(output, '91-opencv-placeholder.png'), await page.screenshot());
}

async function main() {
  page = await connect(PORT);
  await page.waitFor(`document.querySelectorAll('.ov-node').length === 3`, 'the three nodes of the example', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
  await page.waitFor(`${text(tid('status-bar'))}.includes('error')`, 'the validation of the example');
  const known = await page.evaluate(`${q(`${tid('node-canny')} ${tid('unavailable-node')}`)} === null`);
  if (EXPECT === 'opencv' && !known) throw new Error('FAILED: expected a build with OpenCV');
  if (EXPECT === 'core' && known) throw new Error('FAILED: expected a build without OpenCV');
  if (known) await withOpenCv();
  else await withoutOpenCv();
}

try {
  await main();
  console.log(`\n${passed} checks passed`);
} catch (failure) {
  console.error(failure.message);
  if (page) writeFileSync(join(output, 'opencv-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
  console.error(`(${passed} checks passed before the failure)`);
  process.exitCode = 1;
} finally {
  page?.close();
  app.kill();
}
