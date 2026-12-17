// End-to-end test of nested results in the built desktop application.
//
// Opens the example `examples/component-inspection` (a loop over
// components that calls a subgraph, a `try`, a `match`), runs it, reads the
// trace as a tree, shows the results of one iteration and of a call inside
// it on the canvas, edits the specification, saves, compares with the `ov`
// CLI, then makes a measurement invalid and goes from the problem to the
// node that failed inside the loop.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/components.mjs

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
const PORT = Number(process.env.OV_E2E_PORT ?? 9353);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-components-'));
const workflowPath = join(work, 'component_inspection.ovflow.json');
writeFileSync(workflowPath, readFileSync(join(root, 'examples', 'component-inspection', 'component_inspection.ovflow.json')));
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
  const ran = (node) =>
    page.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${tid(`node-${node}`)} [data-ran="true"]`)})].map((e) => e.getAttribute('data-open-subgraph')).join(',')`);

  const variable = (id, inner) => `${tid(`variable-${id}`)} ${inner}`;
  const shown = (node, port) => text(`${tid(`node-${node}`)} ${tid(`output-${port}`)}`);
  const laidOut = () =>
    page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');

  console.log('open the example');
  await page.waitFor(`${count('.ov-node')} === 7`, 'the seven nodes of the workflow');
  await laidOut();
  check((await status()).includes('0 errors'), 'the document is valid');

  console.log('run: every component is good');
  await run();
  await page.waitFor(`${value('accepted')} === 'true' && ${validity('accepted')} === 'valid'`, 'the run to publish the verdict', 30_000);
  check((await page.evaluate(value('defects'))) === '0', 'no defects are published');
  check((await page.evaluate(text(`${tid('node-each')} ${tid('iterations')}`))).includes('4'), 'the loop shows its four iterations');

  console.log('the trace as a tree');
  await page.click(tid('tab-timings'));
  await page.waitFor(`${count('[data-testid^="timing-"]')} === 7`, 'one row per node of the workflow');
  check((await page.evaluate(count('tr[data-testid^="trace-"]'))) === 0, 'nested runs are closed at first');
  await page.click(tid('toggle-each'));
  await page.waitFor(`${count('tr[data-testid^="trace-each["]')} === 4`, 'the four iterations');
  check((await page.evaluate(text(tid('trace-each[2]')))).includes('iteration 3'), 'an iteration is named and numbered');
  check(/\d (ns|µs|ms)/.test(await page.evaluate(text(tid('timing-each')))), 'the loop has a measured time and its own time');
  await page.click(tid('trace-expand'));
  await page.waitFor(`${q(tid('trace-each[1]/judge[judge]/ok'))} !== null`, 'the call inside an iteration');
  check((await page.evaluate(text(tid('trace-each[1]/judge[judge]/ok')))).includes('result = true'), 'a node inside a call inside an iteration shows its value');
  check((await page.evaluate(text(tid('trace-verdict[case every]')))).includes('every_within'), 'the branch that ran is in the trace');
  await shot('20-trace-tree');

  console.log('the results of one iteration on the canvas');
  await page.click(tid('trace-each[2]/measured'));
  await page.waitFor(`${q(tid('crumb-inspect_component'))} !== null && ${count('.ov-node')} === 3`, 'the graph of the component subgraph');
  await laidOut();
  await page.waitFor(`${text(tid('run-context'))}.includes('iteration 3')`, 'the run that is shown to be named');
  await page.waitFor(`${shown('measured', 'value')}.includes('9.9')`, 'the value of the third component');
  check(true, 'the canvas shows the values of the third iteration');
  await choose(tid('run-select'), '1');
  await page.waitFor(`${shown('measured', 'value')}.includes('10.1')`, 'the value of the second component');
  check((await page.evaluate(text(tid('run-context')))).includes('completed'), 'another iteration is chosen from the canvas');
  await page.click(`${tid('node-judge')} [data-open-subgraph="judge"]`);
  await page.waitFor(`${q(tid('crumb-judge'))} !== null && ${count('.ov-node')} === 2`, 'the graph of the called subgraph');
  await laidOut();
  await page.waitFor(`${shown('ok', 'result')}.includes('true')`, 'the result of the call in that iteration');
  check((await page.evaluate(`${q(tid('run-context'))} !== null`)), 'opening a call from the node that ran it shows that run');
  await shot('21-nested-run');
  await page.click(tid('crumb-root'));
  await page.waitFor(`${count('.ov-node')} === 7`, 'the workflow graph again');

  console.log('edit the specification: one component is rejected');
  await page.fill(variable('spec', '[aria-label="Plus"]'), '0.075');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the edit to mark the document as changed');
  check((await status()).includes('0 errors'), 'the edited workflow is valid');
  // What one looks at below the graph stays there when something runs: the trace was open.
  await page.click(tid('tab-results'));
  await run();
  await page.waitFor(`${value('accepted')} === 'false' && ${value('defects')} === '1'`, 'the run with the tighter specification', 30_000);
  check((await page.evaluate(validity('accepted'))) === 'valid', 'a rejected part is a valid result');

  console.log('save, then run the saved file with the CLI');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
  const saved = JSON.parse(readFileSync(workflowPath, 'utf8'));
  check(saved.variables.spec.value.plus === 0.075, 'the saved workflow has the edited specification');
  const cli = JSON.parse(execFileSync(CLI, ['run', workflowPath, '--json'], { encoding: 'utf8' }));
  check(cli.status === 'completed' && cli.outputs.accepted.value === false && cli.outputs.defects.value === 1, 'the CLI result equals the one shown in the application');
  const trace = JSON.parse(execFileSync(CLI, ['run', workflowPath, '--events', '--json'], { encoding: 'utf8' }));
  check(trace.events.some((event) => event.path === 'each[1]/judge[judge]/ok'), 'the CLI trace names the same executions');

  console.log('an invalid measurement: from the problem to the node that failed');
  await page.click('[aria-label="Add item to Run value of widths"]');
  await page.waitFor(`${q('[aria-label="Run value of widths 0"]')} !== null`, 'the first width');
  await page.fill('[aria-label="Run value of widths 0"]', '-1');
  await run();
  await page.waitFor(`${validity('accepted')}.includes('invalid')`, 'the failed run', 30_000);
  await page.click(tid('tab-problems'));
  await page.waitFor(`${count(tid('problem'))} > 0 && ${text(tid('problems'))}.includes('not a measurement')`, 'the failed run to be reported', 30_000);
  check((await page.evaluate(text(tid('problem-location')))).includes('each › iteration 1 › measured'), 'the problem says where in the run the node failed');
  await page.click(tid('problem'));
  await page.waitFor(`${q(tid('crumb-inspect_component'))} !== null && ${count('.ov-node')} === 3`, 'the graph of the failed iteration');
  await laidOut();
  await page.waitFor(`${text(tid('run-context'))}.includes('failed')`, 'the failed run to be shown');
  check((await page.evaluate(`${q(`${tid('node-measured')}`)}?.getAttribute('data-status')`)) === 'failed', 'the node that failed is marked on the canvas');
  await page.click(tid('tab-results'));
  check((await page.evaluate(validity('accepted'))).includes('invalid'), 'the outputs of the failed inspection are invalid, not a rejected part');
  await shot('22-nested-failure');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'components-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
