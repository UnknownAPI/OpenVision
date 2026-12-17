// End-to-end test of loops in the built desktop application.
//
// Opens the example `examples/width-tolerances` (a `for_each` that maps,
// filters and reduces), runs it, changes a run value, opens the body of the
// loop, adds a loop from the library, undoes it, saves, and compares the
// result with the `ov` CLI on the saved file.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/loops.mjs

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
const PORT = Number(process.env.OV_E2E_PORT ?? 9351);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-loop-'));
const workflowPath = join(work, 'width_tolerances.ovflow.json');
writeFileSync(workflowPath, readFileSync(join(root, 'examples', 'width-tolerances', 'width_tolerances.ovflow.json')));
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
  const ran = (node) =>
    page.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${tid(`node-${node}`)} [data-ran="true"]`)})].map((e) => e.getAttribute('data-open-subgraph')).join(',')`);

  console.log('open a workflow with a loop');
  await page.waitFor(`${count('.ov-node')} === 2`, 'the two nodes of the workflow');
  // Svelte Flow hides nodes until it has measured them; text is read after that.
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  check((await status()).includes('0 errors'), 'the document is valid');
  // The text of a node can be read once Svelte Flow has measured and shown it.
  await page.waitFor(`${text(tid('node-each'))}.includes('For Each')`, 'the loop is drawn by the generic node renderer');
  check(true, 'the loop is drawn by the generic node renderer');
  check(
    await page.evaluate(`${q(`${tid('node-each')} ${tid('input-items')}`)} !== null && ${q(`${tid('node-each')} ${tid('input-tolerance')}`)} !== null && ${q(`${tid('node-each')} ${tid('input-width')}`)} === null`),
    'its inputs are the list and what the body needs; the item is supplied by the loop',
  );
  check(
    await page.evaluate(`${q(`${tid('node-each')} ${tid('output-kept')}`)} !== null && ${q(`${tid('node-each')} ${tid('output-deviation')}`)} !== null && ${q(`${tid('node-each')} ${tid('output-worst')}`)} !== null`),
    'its outputs are the collected lists, the carried value and the kept items',
  );
  check(await page.evaluate(`${q(`${tid('node-each')} ${tid('iterations')}`)} === null`), 'no iteration count before a run');
  check(
    await page.evaluate(`${q(tid('library-operation-for_each'))} !== null && ${q(tid('library-operation-repeat'))} !== null`),
    'the library offers the loops of the backend',
  );

  console.log('run: one width is out of tolerance');
  await run();
  await page.waitFor(`${value('all_ok')} === 'false' && ${validity('all_ok')} === 'valid'`, 'the run to publish the verdict', 30_000);
  check((await page.evaluate(value('worst'))) === '1', 'the reduced value is published');
  check((await page.evaluate(text(`${tid('node-each')} ${tid('iterations')}`))).includes('3'), 'the node shows that three iterations ran');
  check((await page.evaluate(text(tid('results')))).includes('completed'), 'a rejected part is a completed run');
  await shot('14-loop-run');

  console.log('run with a wider tolerance');
  await page.fill('[aria-label="Run value of tolerance"]', '1');
  await run();
  await page.waitFor(`${value('all_ok')} === 'true'`, 'the run with tolerance 1', 30_000);
  check(true, 'every width is kept with the wider tolerance');

  console.log('open the body, add a loop from the library, undo');
  await page.click(`${tid('node-each')} [data-open-subgraph="check_width"]`);
  await page.waitFor(`${q(tid('crumb-check_width'))} !== null && ${count('.ov-node')} === 3`, 'the graph of the body');
  // The text of a node can be read once Svelte Flow has measured and shown it.
  await page.waitFor(`${text(tid('node-deviation'))}.includes('Absolute')`, 'the canvas shows the nodes one iteration runs');
  check(true, 'the canvas shows the nodes one iteration runs');
  await page.click(tid('crumb-root'));
  await page.waitFor(`${count('.ov-node')} === 2`, 'the workflow graph again');
  await page.click('[aria-label="Add For Each"]');
  await page.waitFor(`${count('.ov-node')} === 3 && ${q(tid('library-subgraph-for_each_body'))} !== null`, 'the new loop and its body');
  // The text of a node can be read once Svelte Flow has measured and shown it.
  await page.waitFor(`${text(tid('node-for_each'))}.includes('For Each')`, 'the new loop is on the canvas');
  check(true, 'the new loop is on the canvas');
  check((await status()).includes('1 error'), 'its unbound list is reported');
  await shot('15-loop-added');
  await page.click('[aria-label="Undo"]');
  await page.waitFor(`${count('.ov-node')} === 2 && ${q(tid('library-subgraph-for_each_body'))} === null`, 'the undo');
  check((await status()).includes('0 errors'), 'one undo step removes the loop and its body');

  console.log('save, then run the saved file with the CLI');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
  const saved = JSON.parse(readFileSync(workflowPath, 'utf8'));
  check(saved.nodes.each.for_each.body === 'check_width' && saved.nodes.each.for_each.max_iterations === 100, 'the saved workflow stores the loop with its bound');
  check(saved.subgraphs.for_each_body === undefined, 'nothing of the undone edit was saved');
  const cli = JSON.parse(execFileSync(CLI, ['run', workflowPath, '--input', 'tolerance=1', '--json'], { encoding: 'utf8' }));
  const each = cli.nodes.find((node) => node.node === 'each');
  check(cli.status === 'completed' && cli.outputs.all_ok.value === true && cli.outputs.worst.value === 1, 'the CLI result equals the one shown in the application');
  check(each.nested.length === 3 && each.nested[2].iteration === 2, 'the CLI report lists the iterations');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'loops-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
