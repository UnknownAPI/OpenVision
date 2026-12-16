// End-to-end scenario: inference in the built application (M6.5-K,
// ADR 0056), on examples/inference with the example reference backend
// (no native runtime needed).
//
// It runs the workflow and checks, through the inspector:
//
// - the inference node reports the backend and device that ran the model
//   with the policy that was asked for, and that no fallback happened;
// - a tensor output offers its elements: the window shows the statistics
//   of the tensor and its values, computed by hand (y = x · scale + 0.5 for
//   x = [[1, 2, 3], [4, 5, 6]] and scale (1, 10, 100));
// - the window is bounded: it shows the element count and never more than
//   the backend returned;
// - a postprocessing value tried after the model reuses the model's output,
//   and the window says so (M9.25 E83).
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/inference.mjs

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
const PORT = Number(process.env.OV_E2E_PORT ?? 9371);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-inference-'));
const example = join(root, 'examples', 'inference');
for (const file of ['reference_inference.ovflow.json', 'affine.exmodel.json', 'bias.npy']) cpSync(join(example, file), join(work, file));
const workflowPath = join(work, 'reference_inference.ovflow.json');
// A step of postprocessing after the model: its bounds are tried below.
const flow = JSON.parse(readFileSync(workflowPath, 'utf8'));
flow.nodes.clip = { type: 'std.tensor.clamp', type_version: 1, inputs: { tensor: { connection: { node: 'y', port: 'tensor' } }, min: { const: 0 }, max: { const: 100 } } };
writeFileSync(workflowPath, JSON.stringify(flow, null, 2));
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

let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const select = async (node) => {
    await page.click(`${tid(`node-${node}`)} .truncate`);
    await page.waitFor(`${q(tid('inspector'))}?.dataset.node === ${JSON.stringify(node)}`, `${node} in the inspector`);
  };
  const outputText = (port) => page.evaluate(text(tid(`inspector-output-${port}`)));

  await page.waitFor(`document.querySelectorAll('.ov-node').length >= 10`, 'the workflow', 30_000);
  // Incremental execution (Timings): the run keeps its results, and what is
  // tried later takes the model's output from there.
  await page.click(tid('tab-timings'));
  await page.waitFor(`${q(tid('reuse'))} !== null`, 'incremental execution');
  await page.click(tid('reuse'));
  await page.waitFor(`${q(tid('reuse'))}.checked`, 'incremental execution on');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);

  console.log('the inference node says what ran the model');
  await select('infer');
  await page.waitFor(`${q(tid('inspector-output-backend'))} !== null`, 'the outputs of the inference node');
  check((await outputText('backend')).includes('example.reference'), 'the backend that ran the model is shown');
  check((await outputText('device')).includes('cpu'), 'the device it ran on is shown');
  check((await outputText('requested')).includes('exact cpu'), 'the requested policy is shown in words');
  check((await outputText('fallback')).includes('""'), 'no fallback happened (an empty reason)');

  console.log('a bounded window of a tensor output');
  await select('y');
  await page.waitFor(`${q(tid('tensor-toggle-tensor'))} !== null`, 'the elements button of the tensor');
  check((await outputText('tensor')).includes('[2, 3]') || (await outputText('tensor')).includes('2×3'), `the tensor is summarised (${(await outputText('tensor')).replace(/\s+/g, ' ').trim()})`);
  await page.click(tid('tensor-toggle-tensor'));
  await page.waitFor(`${text(tid('tensor-stats'))}.includes('max 600.5')`, 'the statistics of the tensor');
  const stats = await page.evaluate(text(tid('tensor-stats')));
  // Elements 1.5, 20.5, 300.5, 4.5, 50.5, 600.5: min 1.5, sum 978, mean 163.
  check(stats.includes('6 elements') && stats.includes('min 1.5') && stats.includes('mean 163'), `statistics by hand (${stats.trim()})`);
  const rows = JSON.parse(await page.evaluate(`JSON.stringify([...${q(tid('tensor-values'))}.querySelectorAll('tr')].map((r) => [...r.querySelectorAll('td')].map((d) => d.innerText.trim())))`));
  check(JSON.stringify(rows) === JSON.stringify([['0', '1.5', '20.5', '300.5'], ['3', '4.5', '50.5', '600.5']]), `values in rows of the last axis (${JSON.stringify(rows)})`);
  check((await page.evaluate(text(tid('tensor-range')))).includes('of 6'), 'the window says how many elements there are');
  await shot('95-inference-tensor-window');

  console.log('a postprocessing value tried reuses what the model computed');
  const stored = readFileSync(workflowPath, 'utf8');
  await select('clip');
  await page.waitFor(`${q(tid('try-values'))} !== null && !${q(tid('try-values'))}.disabled`, 'try values');
  await page.click(tid('try-values'));
  await page.waitFor(`${q(tid('try-max'))} !== null`, 'the bound to try');
  for (const step of [0.25, 0.5, 0.75]) {
    await page.evaluate(`(() => { const s = ${q(tid('try-max'))}; s.value = String(Number(s.min) + (Number(s.max) - Number(s.min)) * ${step}); s.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await page.pause(150);
  }
  // A tensor, not a picture: the properties say which answer is shown.
  await page.waitFor(`['exact', 'downstream'].includes(${q(tid('trying'))}?.dataset.level)`, 'the exact preview', 60_000);
  await page.waitFor(`${text(tid('try-reused'))}.includes('infer')`, 'the model output said to be reused', 30_000);
  const reused = (await page.evaluate(text(tid('try-reused')))).replace(/\s+/g, ' ').trim();
  check(reused.includes('infer'), `the model is not run again for a postprocessing value, and the window says so (${reused})`);
  check(readFileSync(workflowPath, 'utf8') === stored, 'trying changed nothing in the workflow file');
  await shot('96-inference-reused');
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
    writeFileSync(join(output, 'inference-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    const state = await page
      .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, inspector: ${text(tid('inspector'))} })`)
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
