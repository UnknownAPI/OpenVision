// End-to-end test of the dimensional-inspection example in the built
// desktop application.
//
// The example uses what Milestone 2 added: structures, an enum, a list,
// variables of every scope, expressions, generic nodes and an opaque value —
// most of them contributed by the example extension. The scenario opens the
// workflow, runs it accepted, rejected and invalid, edits the specification,
// saves, and compares the result with the `ov` CLI on the saved file.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/dimensional-inspection.mjs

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
const PORT = Number(process.env.OV_E2E_PORT ?? 9348);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-dim-'));
const example = join(root, 'examples', 'dimensional-inspection');
const files = ['dimensional_inspection.ovflow.json', 'dimensional_inspection.ovflow.layout.json', 'dimensional_inspection.ovtest.json'];
for (const file of files) cpSync(join(example, file), join(work, file));
const workflowPath = join(work, files[0]);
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
  const choose = (selector, value) =>
    page.evaluate(`(() => {
      const select = ${q(selector)};
      select.value = ${JSON.stringify(value)};
      select.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
  const status = () => page.evaluate(text(tid('status-bar')));
  const value = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
  const validity = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(4)`)}?.innerText.trim() ?? '')`;
  const run = () => page.click('[title="Run the workflow (F5)"]');
  const variable = (id, inner) => `${tid(`variable-${id}`)} ${inner}`;

  console.log('open the example');
  await page.waitFor(`${count('.ov-node')} === 9`, 'the nine nodes of the example');
  // Svelte Flow hides nodes until it has measured them; text is read after that.
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  check((await status()).includes('Saved') && (await status()).includes('0 errors'), 'the document is saved and valid');
  check(
    await page.evaluate(`${q(tid('library-example.list.distinct'))} !== null && ${q(tid('library-example.tolerance.make'))} !== null`),
    'the library lists the generic node and the generated structure node of the example extension',
  );
  check((await page.evaluate(text(`${tid('node-pass')} ${tid('input-value')}`))).includes('example.within'), 'an expression binding is shown on its port');
  check((await page.evaluate(`${q('[aria-label="Type of spec"]')}.value`)) === 'example.tolerance', 'a constant of an extension structure type is declared');
  check((await page.evaluate(`${q(variable('spec', '[aria-label="Minus"]'))}.value`)) === '0.25', 'its fields are edited with the generated structure editor');
  check((await page.evaluate(`${q('[aria-label="Default of mode"]')}.value`)) === 'every', 'a configuration variable of an extension enum shows its variant');
  check((await page.evaluate(`${q('[aria-label="Source of limits"]')}.value`)) === 'expression', 'an execution variable is computed by an expression');
  await page.waitFor(`${text(variable('limits', tid('expression-type')))}.includes('Limits')`, 'the backend to type the expression');
  check(true, 'the expression is typed as the opaque extension type');

  console.log('run: accepted');
  await run();
  await page.waitFor(`${value('pass')} === 'true'`, 'the run to publish the verdict', 30_000);
  check((await page.evaluate(value('reason'))).includes('within limits'), 'the reason is published');
  const report = await page.evaluate(text(`${tid('result-report')} ${tid('value-struct')}`));
  check(['count', 'mean', 'smallest', 'largest', 'worst_deviation'].every((f) => report.includes(f)) && report.includes('-0.25'), 'the published structure is shown field by field');
  const limits = await page.evaluate(text(`${tid('result-limits')} ${tid('value-opaque')}`));
  check(limits.includes('[9.75, 10.25]') && limits.includes('width'), 'the opaque extension value shows its display text and inspectable parts');
  await page.click(`${tid('node-smallest')} .truncate`);
  await page.waitFor(`${q(tid('inspector-output-item'))} !== null`, 'the inspector to show the node');
  check((await page.evaluate(text(tid('inspector-output-item')))).includes('9.75'), 'an optional output of a generic collection node is inspected');
  check((await page.evaluate(text(`${tid('inspector-output-item')} ${tid('port-type')}`))).includes('Float'), 'its type parameter was inferred from the list');
  await shot('7-dimensional-accepted');

  console.log('edit the specification: rejected, then accepted by the mean');
  await page.fill(variable('spec', '[aria-label="Minus"]'), '0.125');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the edit to mark the document as changed');
  await run();
  await page.waitFor(`${value('pass')} === 'false'`, 'the run with the tighter specification', 30_000);
  check((await page.evaluate(value('reason'))).includes('below lower limit'), 'editing the specification rejects the part, with the reason');
  check((await page.evaluate(validity('pass'))) === 'valid', 'a rejected part is a valid result');
  await choose('[aria-label="Run value of mode"]', 'mean');
  await run();
  await page.waitFor(`${value('pass')} === 'true'`, 'the run judged by the mean', 30_000);
  check(true, 'a run value of an enum variable changes how the part is judged');

  console.log('run: invalid');
  await page.fill('[aria-label="Run value of guard_band"]', '0.5');
  await run();
  await page.waitFor(`${validity('pass')}.includes('invalid')`, 'the failed run', 30_000);
  check((await page.evaluate(text(tid('results')))).includes('failed'), 'a guard band wider than the tolerance fails the run');
  check((await page.evaluate(validity('limits'))).includes('invalid') && (await page.evaluate(value('pass'))) !== 'false', 'the verdict is invalid, not rejected');
  await shot('8-dimensional-invalid');

  console.log('save, then run the saved file with the CLI');
  for (const id of ['guard_band', 'mode']) {
    await page.click(variable(id, '[data-testid^="variable-reset-"]'));
  }
  await run();
  await page.waitFor(`${value('pass')} === 'false' && ${validity('pass')} === 'valid'`, 'the run with the defaults again', 30_000);
  const shown = { pass: await page.evaluate(value('pass')), reason: await page.evaluate(value('reason')) };
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
  const savedText = readFileSync(workflowPath, 'utf8');
  const saved = JSON.parse(savedText);
  check(saved.variables.spec.value.minus === 0.125 && saved.variables.spec.value.plus === 0.25, 'the saved workflow contains the edited structure constant');
  check(saved.variables.mode.value === 'every' && saved.variables.guard_band.value === 0, 'run values are not written into the workflow');
  check(!savedText.includes('\r') && !savedText.includes('viewport'), 'the workflow file has LF line endings and no layout');
  const cli = JSON.parse(execFileSync(CLI, ['run', workflowPath, '--json'], { encoding: 'utf8' }));
  check(
    cli.status === 'completed' && String(cli.outputs.pass.value) === shown.pass && shown.reason.includes(cli.outputs.reason.value),
    `the CLI results equal those shown in the application (pass ${shown.pass}, ${cli.outputs.reason.value})`,
  );
  let suite = '';
  try {
    execFileSync(CLI, ['test', join(work, files[2])], { encoding: 'utf8' });
  } catch (error) {
    suite = String(error.stdout);
  }
  check(suite.includes('FAIL accepts measurements within the limits'), 'the test suite notices that the edited specification no longer accepts the reference part');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'dimensional-inspection-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
