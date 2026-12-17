// End-to-end test of subgraphs in the built desktop application.
//
// Opens a workflow that calls one subgraph twice, runs it, opens the
// subgraph from a node that runs it, edits it there, creates a second
// subgraph, saves, and compares the result with the `ov` CLI on the saved
// file.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/subgraphs.mjs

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
const PORT = Number(process.env.OV_E2E_PORT ?? 9349);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-sub-'));
const workflowPath = join(work, 'scaled.ovflow.json');
writeFileSync(
  workflowPath,
  JSON.stringify(
    {
      format: 'openvision.workflow',
      format_version: 3,
      name: 'Scaled',
      inputs: { value: { type: 'core.float', default: 1.5 } },
      outputs: { result: { type: 'core.float', source: { node: 'again', port: 'y' } } },
      subgraphs: {
        scale: {
          name: 'Scale',
          description: 'Multiplies by a factor.',
          inputs: { x: { type: 'core.float' }, factor: { type: 'core.float', default: 2.0 } },
          outputs: { y: { type: 'core.float', source: { node: 'times', port: 'result' } } },
          nodes: {
            times: {
              type: 'std.math.multiply',
              type_version: 1,
              inputs: { a: { input: 'x' }, b: { input: 'factor' } },
            },
          },
        },
      },
      nodes: {
        first: { call: 'scale', inputs: { x: { input: 'value' } } },
        again: {
          call: 'scale',
          inputs: { x: { connection: { node: 'first', port: 'y' } }, factor: { const: 10.0 } },
        },
      },
    },
    null,
    2,
  ),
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
  const run = () => page.click('[title="Run the workflow (F5)"]');

  console.log('open a workflow with a subgraph');
  await page.waitFor(`${count('.ov-node')} === 2`, 'the two calls of the workflow');
  // Svelte Flow hides nodes until it has measured them; text is read after that.
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  check((await status()).includes('0 errors'), 'the document is valid');
  // The text of a node can be read once Svelte Flow has measured and shown it.
  await page.waitFor(`${text(tid('node-first'))}.includes('Scale')`, 'a call is titled after its subgraph');
  check(true, 'a call is titled after its subgraph');
  check(
    await page.evaluate(`${q(`${tid('node-first')} ${tid('input-x')}`)} !== null && ${q(`${tid('node-first')} ${tid('output-y')}`)} !== null`),
    'its ports are the interface of the subgraph',
  );
  check(await page.evaluate(`${q(tid('library-subgraph-scale'))} !== null`), 'the library lists the subgraph');

  console.log('run');
  await run();
  await page.waitFor(`${value('result')} === '30'`, 'the run to publish the result', 30_000);
  check(true, 'two nested calls produce 1.5 × 2 × 10');
  await shot('9-subgraphs-root');

  console.log('open the subgraph and edit it');
  await page.click(`${tid('node-first')} [data-open-subgraph="scale"]`);
  await page.waitFor(`${q(tid('crumb-scale'))} !== null && ${count('.ov-node')} === 1`, 'the graph of the subgraph');
  await page.waitFor(`${text(tid('node-times'))}.includes('times')`, 'the node inside the subgraph to be laid out');
  check(true, 'the canvas shows the node inside the subgraph');
  check((await page.evaluate(text(tid('workflow-panel')))).toLowerCase().includes('subgraph scale'), 'the explorer shows the interface of the subgraph');
  check(await page.evaluate(`${q(tid('workflow-input-factor'))} !== null && ${q(tid('workflow-input-value'))} === null`), 'its inputs are its own, not those of the workflow');
  await page.fill('[aria-label="Subgraph name"]', 'Scaling');
  await page.evaluate(`${q('[aria-label="Subgraph name"]')}.blur()`);
  await page.waitFor(`${text(tid('crumb-scale'))}.includes('Scaling')`, 'the rename to arrive');
  check((await status()).includes('Modified'), 'renaming the subgraph changes the document');
  await shot('10-subgraphs-inside');

  console.log('create a second subgraph, then go back');
  // Typed without Enter: Enter creates the subgraph as well, the list
  // grows, and a click that follows lands on whatever moved under it.
  await page.click('[aria-label="New subgraph id"]');
  await page.send('Input.insertText', { text: 'extra' });
  await page.waitFor(`${q('[aria-label="Create subgraph"]')}?.disabled === false`, 'the id to arrive');
  await page.click('[aria-label="Create subgraph"]');
  await page.waitFor(`${q(tid('crumb-extra'))} !== null && ${count('.ov-node')} === 0`, 'the new, empty subgraph to open');
  check(await page.evaluate(`${q(tid('library-subgraph-extra'))} !== null`), 'the library lists the new subgraph');
  await page.click(tid('crumb-root'));
  await page.waitFor(`${count('.ov-node')} === 2 && ${q(tid('crumb-extra'))} === null`, 'the workflow graph again');
  await page.waitFor(`${text(tid('node-first'))}.includes('Scaling')`, 'the calls to be laid out again');
  check(true, 'the calls show the new name of the subgraph');
  check((await status()).includes('0 errors'), 'the document is still valid');

  console.log('extract a selected node into a new subgraph, undo');
  await page.click(`${tid('node-again')} .truncate`);
  // Typed without Enter, which would create an empty subgraph.
  await page.click('[aria-label="New subgraph id"]');
  await page.send('Input.insertText', { text: 'wrapped' });
  await page.waitFor(`${q('[aria-label="Extract selection into subgraph"]')}?.disabled === false`, 'the selection to arrive');
  await page.click('[aria-label="Extract selection into subgraph"]');
  await page.waitFor(`${q(tid('node-wrapped'))} !== null && ${q(tid('node-again'))} === null`, 'the call that replaces the node');
  check(await page.evaluate(`${q(tid('library-subgraph-wrapped'))} !== null`), 'the selected node became a subgraph of its own');
  check((await status()).includes('0 errors'), 'the extracted workflow is valid');
  await run();
  await page.waitFor(`${value('result')} === '30' && !${text(tid('status-bar'))}.includes('out of date')`, 'the run after the extraction', 30_000);
  check(true, 'and computes the same result');
  await page.click('[aria-label="Undo"]');
  await page.waitFor(`${q(tid('node-again'))} !== null && ${q(tid('library-subgraph-wrapped'))} === null`, 'the undo');
  check((await status()).includes('0 errors'), 'one undo step takes the extraction back');

  console.log('save, then run the saved file with the CLI');
  await run();
  await page.waitFor(`${value('result')} === '30'`, 'the run after the edits', 30_000);
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
  const savedText = readFileSync(workflowPath, 'utf8');
  const saved = JSON.parse(savedText);
  check(saved.subgraphs.scale.name === 'Scaling' && saved.subgraphs.extra !== undefined, 'the saved workflow contains both subgraphs');
  check(saved.nodes.first.call === 'scale' && saved.nodes.first.type === undefined, 'a call is stored by the id of its subgraph');
  check(!savedText.includes('\r') && !savedText.includes('viewport'), 'the workflow file has LF line endings and no layout');
  const layout = JSON.parse(readFileSync(workflowPath.replace('.ovflow.json', '.ovflow.layout.json'), 'utf8'));
  check(layout.subgraphs?.scale?.nodes?.times !== undefined, 'the layout file places the nodes of the subgraph separately');
  const cli = JSON.parse(execFileSync(CLI, ['run', workflowPath, '--json'], { encoding: 'utf8' }));
  check(cli.status === 'completed' && cli.outputs.result.value === 30, 'the CLI result equals the one shown in the application');
  check(cli.nodes[0].nested[0].subgraph === 'scale' && cli.nodes[0].nested[0].nodes[0].node === 'times', 'the CLI report contains what ran inside the call');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'subgraphs-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
