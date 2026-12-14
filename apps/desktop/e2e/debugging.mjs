// End-to-end test of the debugger in the built desktop application
// (docs/debugging.md): a breakpoint set in the inspector pauses the one
// real run, the paused node and the values computed so far are shown, a
// step moves to the next node, continue finishes the run, and a paused run
// can be cancelled.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/debugging.mjs

import { spawn, execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const CLI = process.env.OV_CLI ?? exe('ov');
const PORT = Number(process.env.OV_E2E_PORT ?? 9357);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-debug-'));
const example = join(root, 'examples', 'foreground-ratio');
for (const file of ['foreground_ratio.ovflow.json', 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) {
  cpSync(join(example, file), join(work, file));
}
const workflowPath = join(work, 'foreground_ratio.ovflow.json');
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
  const pausedText = () => page.evaluate(text(tid('debug-paused')));

  console.log('open the example and set a breakpoint');
  await page.waitFor(`${count('.ov-node')} === 7`, 'the seven nodes of the example');
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  await page.click(`${tid('node-threshold')} .truncate`);
  await page.waitFor(`${q(tid('breakpoint-before'))} !== null`, 'the inspector of the threshold node');
  await page.click(tid('breakpoint-before'));
  await page.waitFor(`${q(`${tid('node-threshold')} ${tid('breakpoint-marker')}`)} !== null`, 'the breakpoint marker');
  check(true, 'a breakpoint set in the inspector is marked on the node');

  console.log('debug: the run pauses before the node');
  await page.click(tid('debug-run'));
  await page.waitFor(`${text(tid('debug-paused'))}.includes('threshold')`, 'the pause before threshold', 60_000);
  check((await pausedText()).includes('before'), 'the debug panel says where the run waits');
  check(await page.evaluate(`${q(tid('node-threshold'))}.dataset.paused === 'before'`), 'the paused node is highlighted on the canvas');
  check(await page.evaluate(`${q(tid('debug-value-gray-image'))} !== null`), 'values computed before the pause are shown');
  check(await page.evaluate(`${q(tid('debug-value-threshold-image'))} === null`), 'the paused node has not run');
  check(await page.evaluate(`${q(tid('debug-controls'))} !== null`), 'step controls are shown while debugging');
  await shot('60-debug-paused');

  console.log('step over, then continue');
  await page.click(tid('debug-step-over'));
  await page.waitFor(`${q(tid('debug-paused'))} !== null && !${text(tid('debug-paused'))}.includes('threshold')`, 'the next pause', 30_000);
  check(await page.evaluate(`${q(tid('debug-value-threshold-image'))} !== null`), 'after a step the stepped-over node has its output');
  await shot('61-debug-stepped');
  await page.click(tid('debug-continue'));
  await page.waitFor(`${q(tid('debug-controls'))} === null && ${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run to complete', 60_000);
  check(true, 'continue finishes the paused run, which completes');

  console.log('a paused run can be cancelled');
  await page.click(tid('debug-run'));
  await page.waitFor(`${text(tid('debug-paused'))}.includes('threshold')`, 'the pause again', 60_000);
  await page.click(tid('run-cancel'));
  await page.waitFor(`${q(tid('debug-controls'))} === null && ${text(tid('status-bar'))}.includes('Last run: cancelled')`, 'the run to end as cancelled', 30_000);
  check(true, 'cancelling ends the pause and the run, reported as cancelled');
  await shot('62-debug-cancelled');

  console.log('run to a node; paused images in the viewer without pinning');
  await page.click(`${tid('node-threshold')} .truncate`);
  await page.waitFor(`${q(tid('breakpoint-before'))}?.checked === true`, 'the inspector of the threshold node');
  await page.click(tid('breakpoint-before'));
  await page.waitFor(`${q(`${tid('node-threshold')} ${tid('breakpoint-marker')}`)} === null`, 'the breakpoints to be cleared');
  await page.click(`${tid('node-count')} .truncate`);
  await page.waitFor(`${q(tid('run-to-node'))} !== null && ${text(tid('inspector'))}.includes('count')`, 'the inspector of the count node');
  await page.click(tid('run-to-node'));
  await page.waitFor(`${text(tid('debug-paused'))}.includes('count') && ${text(tid('debug-paused'))}.includes('run to')`, 'the pause at count', 60_000);
  check(true, 'run to here starts a debug run that pauses before the node, with no breakpoint');
  check(await page.evaluate(`${q(tid('debug-value-threshold-image'))} !== null`), 'the nodes before it have run');
  const pausedOptions = `[...document.querySelectorAll('select[aria-label="Image output"] option')].filter((o) => o.textContent.includes('⏸')).length`;
  check((await page.evaluate(pausedOptions)) > 0, 'the viewer lists the images of the paused run');
  await page.click(`${tid('debug-value-threshold-image')} button`);
  const shown = `((window.__openvisionTest?.viewers() ?? []).find((v) => v.image?.node === 'threshold' && v.image.port === 'image') ?? null)`;
  await page.waitFor(`${shown} !== null`, 'the viewer to show the paused image', 15_000);
  check(await page.evaluate(`${shown}.image.pinned === false && document.querySelector('optgroup[label="Pinned"]') === null`), 'a paused image is viewed without pinning it');
  await shot('63-debug-run-to');
  await page.click(tid('debug-continue'));
  await page.waitFor(`${q(tid('debug-controls'))} === null && ${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run to complete', 60_000);
  check((await page.evaluate(pausedOptions)) === 0, 'the paused images go when the run ends');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'debugging-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
