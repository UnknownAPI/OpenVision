// End-to-end test of state, effects and handled failures in the built
// desktop application.
//
// Opens the example `examples/guarded-log` (a `try` with a fallback, a state
// variable written by `set` nodes, journal entries as effects), runs it so
// that the body succeeds and so that the fallback takes over, adds a `set`
// node from the variable and a `try` from the library, undoes both, saves,
// and compares the result with the `ov` CLI on the saved file.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/effects.mjs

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
const PORT = Number(process.env.OV_E2E_PORT ?? 9352);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-effects-'));
const workflowPath = join(work, 'guarded_log.ovflow.json');
writeFileSync(workflowPath, readFileSync(join(root, 'examples', 'guarded-log', 'guarded_log.ovflow.json')));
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

  console.log('open a workflow with a try, state and effects');
  await page.waitFor(`${count('.ov-node')} === 5`, 'the five nodes of the workflow');
  // Svelte Flow hides nodes until it has measured them; text is read after that.
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  check((await status()).includes('0 errors, 0 warnings'), 'the document is valid and its effects are ordered');
  // The text of a node can be read once Svelte Flow has measured and shown it.
  await page.waitFor(`${text(tid('node-guard'))}.includes('Try')`, 'the try is drawn by the generic node renderer');
  check(true, 'the try is drawn by the generic node renderer');
  const bodies = await page.evaluate(text(`${tid('node-guard')} ${tid('bodies')}`));
  check(bodies.includes('body') && bodies.includes('root') && bodies.includes('fallback') && bodies.includes('zero'), 'it lists its body and its fallback');
  check(
    await page.evaluate(`${q(`${tid('node-guard')} ${tid('input-value')}`)} !== null && ${q(`${tid('node-guard')} ${tid('input-error')}`)} === null && ${q(`${tid('node-guard')} ${tid('output-recovered')}`)} !== null`),
    'its ports: what the subgraphs need, without the failure the node supplies, and whether it recovered',
  );
  // The text of a node can be read once Svelte Flow has measured and shown it.
  await page.waitFor(`${text(tid('node-count_end'))}.includes('Set')`, 'a node that writes state is drawn like every other');
  check(true, 'a node that writes state is drawn like every other');
  check((await page.evaluate(`${q('[aria-label="Scope of steps"]')}?.value`)) === 'state', 'the variable is shown as state');

  console.log('run: the body succeeds');
  await run();
  await page.waitFor(`${value('recovered')} === 'false' && ${validity('recovered')} === 'valid'`, 'the run to publish its result', 30_000);
  check((await page.evaluate(value('steps'))) === '2', 'the state was written twice, in the stated order');
  check((await ran('guard')) === 'root', 'the node marks that only its body ran');

  console.log('run: the body fails and the fallback takes over');
  await page.fill('[aria-label="Run value of value"]', '-4');
  await run();
  await page.waitFor(`${value('recovered')} === 'true'`, 'the run with a negative value', 30_000);
  check((await page.evaluate(value('result'))) === '0', 'the fallback produced the result');
  check((await page.evaluate(text(tid('results')))).includes('completed'), 'a handled failure is a completed run');
  check((await ran('guard')) === 'root,zero', 'the node marks the body and the fallback');
  await shot('16-effects-recovered');

  console.log('add a set node from the variable');
  await page.click('[aria-label="Add a node that sets steps"]');
  await page.waitFor(`${count('.ov-node')} === 6 && ${q(tid('node-set_steps'))} !== null`, 'the new set node');
  await page.click(tid('tab-problems'));
  await page.waitFor(`document.body.innerText.includes('missing-input')`, 'the problems of the new node');
  check((await status()).includes('1 error'), 'the value the new node writes must be bound first');
  await shot('17-effects-set-added');
  await page.click('[aria-label="Undo"]');
  await page.waitFor(`${count('.ov-node')} === 5`, 'the undo');
  check((await status()).includes('0 errors'), 'the document is valid again');
  await page.click(tid('tab-results'));

  console.log('add a try from the library, undo');
  await page.click('[aria-label="Add Try"]');
  await page.waitFor(`${count('.ov-node')} === 6 && ${q(tid('library-subgraph-try_body'))} !== null`, 'the new try and its subgraphs');
  check(await page.evaluate(`${q(tid('library-subgraph-try_fallback'))} !== null`), 'a body and a fallback were created with it');
  await page.click('[aria-label="Undo"]');
  await page.waitFor(`${count('.ov-node')} === 5 && ${q(tid('library-subgraph-try_body'))} === null`, 'the undo');
  check((await status()).includes('0 errors'), 'one undo step removes the node and its subgraphs');

  console.log('save, then run the saved file with the CLI');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
  const saved = JSON.parse(readFileSync(workflowPath, 'utf8'));
  check(saved.nodes.guard.try.body === 'root' && saved.nodes.guard.try.fallback === 'zero', 'the saved workflow stores the try by the ids of its subgraphs');
  check(saved.nodes.count_end.set === 'steps' && saved.variables.steps.scope === 'state' && saved.nodes.set_steps === undefined, 'and the state with the nodes that write it; nothing of the undone edits');
  const cli = JSON.parse(execFileSync(CLI, ['run', workflowPath, '--input', 'value=-4', '--json'], { encoding: 'utf8' }));
  const guard = cli.nodes.find((node) => node.node === 'guard');
  check(cli.status === 'completed' && cli.outputs.recovered.value === true && cli.outputs.result.value === 0 && cli.outputs.steps.value === 2, 'the CLI result equals the one shown in the application');
  check(guard.nested.length === 2 && guard.nested[0].status === 'failed' && guard.nested[1].label === 'fallback', 'the CLI report shows the failed attempt and the fallback');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'effects-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
