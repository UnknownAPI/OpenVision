// End-to-end test of two safety properties of the built desktop application:
//
// 1. A long run can be cancelled from the window. The workflow counts with
//    a bounded loop of 50 million iterations (minutes in a debug build);
//    the run is cancelled after it has visibly progressed, is reported as
//    cancelled with an invalid output, and the next run works.
// 2. A file changed by another program — here the real `ov patch` — is not
//    overwritten by an ordinary save: the window shows a banner, reloading
//    shows the patch, undo brings the unsaved local edit back.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/cancel-and-conflict.mjs

import { spawn, execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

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

const ITERATIONS = 50_000_000;
const work = mkdtempSync(join(tmpdir(), 'ov-e2e-cancel-'));
const workflowPath = join(work, 'long.ovflow.json');
writeFileSync(
  workflowPath,
  JSON.stringify(
    {
      format: 'openvision.workflow',
      format_version: 3,
      name: 'Long count',
      description: 'Adds one, many times, in a bounded loop: long enough to be cancelled.',
      inputs: { times: { type: 'core.int', default: ITERATIONS } },
      outputs: { total: { type: 'core.float', source: { node: 'count', port: 'x' } } },
      subgraphs: {
        step: {
          inputs: { x: { type: 'core.float' } },
          outputs: { x: { type: 'core.float', source: { node: 'plus', port: 'result' } } },
          nodes: { plus: { type: 'std.math.add', type_version: 1, inputs: { a: { input: 'x' }, b: { const: 1.0 } } } },
        },
      },
      nodes: {
        count: {
          repeat: { body: 'step', carry: ['x'], max_iterations: ITERATIONS },
          inputs: { count: { input: 'times' }, x: { const: 0.0 } },
        },
      },
    },
    null,
    2,
  ),
);
const patchPath = join(work, 'fewer.ovpatch.json');
writeFileSync(
  patchPath,
  JSON.stringify({
    format: 'openvision.patch',
    format_version: 1,
    policy: 'executable',
    description: 'Count to 1000 by default.',
    operations: [{ op: 'set_workflow_input', id: 'times', input: { type: 'core.int', default: 1000 } }],
  }),
);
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
  const iterations = () =>
    page.evaluate(`Number((${text(tid('run-progress'))}.match(/([0-9]+) iterations/) ?? [0, 0])[1])`);

  console.log('open a workflow that runs for minutes');
  await page.waitFor(`${count('.ov-node')} === 1`, 'the node of the workflow', 30_000);
  check((await status()).includes('0 errors'), 'the document is valid');

  console.log('run, watch it progress, cancel it');
  await run();
  await page.waitFor(`${q(tid('run-progress'))} !== null && /[0-9]+ iterations/.test(${text(tid('run-progress'))})`, 'progress of the run', 30_000);
  const first = await iterations();
  await page.waitFor(`Number((${text(tid('run-progress'))}.match(/([0-9]+) iterations/) ?? [0, 0])[1]) > ${first}`, 'the counts to grow', 10_000);
  check(true, 'the status bar counts iterations while the run is in progress');
  check(!(await page.evaluate(text(tid('run-progress')))).includes('%'), 'progress is counts, never a percentage');
  await shot('51-cancel-running');
  const started = Date.now();
  await page.click('[title="Cancel the run"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: cancelled')`, 'the run to end as cancelled', 30_000);
  const stoppedAfter = Date.now() - started;
  check(true, `the run ends as cancelled (${stoppedAfter} ms after the click)`);
  check(stoppedAfter < 10_000, 'it stops within seconds, not after the remaining iterations');
  check((await page.evaluate(validity('total'))) !== 'valid', 'the output of a cancelled run is not valid');
  const shown = await page.evaluate(text(tid('results')));
  check(shown.includes('cancelled'), 'the results name the cancellation');
  await shot('52-cancelled');

  console.log('the next run works');
  await page.fill('[aria-label="Run value of times"]', '1000');
  await run();
  await page.waitFor(`${value('total')} === '1000' && ${validity('total')} === 'valid'`, 'a short run after the cancelled one', 30_000);
  check(true, 'a run after the cancellation completes with the right result');

  console.log('an unsaved edit, then ov patch changes the file');
  await page.fill('[aria-label="Workflow name"]', 'Local name');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the local edit');
  const patched = JSON.parse(execFileSync(CLI, ['patch', workflowPath, patchPath, '--json'], { encoding: 'utf8' }));
  check(patched.applied === true && patched.changed === true, 'ov patch changed the file');
  const afterPatch = readFileSync(workflowPath, 'utf8');
  check(JSON.parse(afterPatch).inputs.times.default === 1000, 'the file holds the patch');

  // The window notices when it gets the focus.
  await page.evaluate(`window.dispatchEvent(new Event('focus'))`);
  await page.waitFor(`${q(tid('disk-conflict'))} !== null`, 'the conflict banner');
  check(true, 'with unsaved edits the window asks instead of reloading');
  await shot('53-conflict');
  await page.click(tid('disk-keep'));
  await page.waitFor(`${q(tid('disk-conflict'))} === null`, 'the banner to go');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${q(tid('disk-conflict'))} !== null`, 'the banner again on save');
  check(readFileSync(workflowPath, 'utf8') === afterPatch, 'an ordinary save does not overwrite the patched file');

  console.log('reload shows the patch; undo brings the local edit back');
  await page.click(tid('disk-reload'));
  await page.waitFor(`${q(tid('disk-conflict'))} === null && ${q('[aria-label="Workflow name"]')}.value === 'Long count'`, 'the reload');
  check(true, 'reloading shows the file as patched');
  await page.click('[aria-label="Undo"]');
  await page.waitFor(`${q('[aria-label="Workflow name"]')}.value === 'Local name'`, 'the undo of the reload');
  check((await status()).includes('Modified'), 'undo restores the unsaved local edit');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save after the decision');
  const saved = JSON.parse(readFileSync(workflowPath, 'utf8'));
  check(saved.name === 'Local name', 'saving after seeing both versions writes the chosen one');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'cancel-and-conflict-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
