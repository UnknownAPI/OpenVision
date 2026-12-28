// End-to-end scenario: training in the built application, with the backend
// of the example extension, which really learns and needs no Python. What
// was made is checked with `ov … --json`, not only on the screen:
//
// - the tasks a frozen version has labels for, an architecture, its
//   parameters, the check, and what a backend that cannot run here asks for;
// - an experiment trained to its end: progress, curves, checkpoints; the
//   locked part is not among what was sent;
// - a duplicate with another learning rate, compared with the first;
// - the model exported, proven, evaluated on the locked part and released
//   by a person, then opened as a workflow and run on a picture;
// - samples chosen because the model is unsure of them, its proposals, one
//   of them corrected by a person in the editor.
//
// Training with the PyTorch worker is tested without a window
// (`crates/ov-cli/tests/training.rs`).
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/training.mjs

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9378);
const OV = exe('ov');
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
for (const file of [APP, OV]) {
  if (!existsSync(file)) {
    console.error(`missing ${file} — build it first (see the header of this file)`);
    process.exit(2);
  }
}
mkdirSync(output, { recursive: true });

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-train-'));
const file = (name) => join(work, name);
const dataset = file('sides');

function run(...args) {
  const done = spawnSync(OV, [...args, '--json'], { encoding: 'utf8', maxBuffer: 1 << 26 });
  return { status: done.status, answer: JSON.parse(done.stdout || 'null'), said: done.stderr };
}
/** What `ov` says of the dataset: never what the page shows. */
function ov(...args) {
  const { status, answer, said } = run(...args);
  if (status !== 0 && status !== 1) throw new Error(`ov ${args.join(' ')}: ${said}\n${JSON.stringify(answer)}`);
  return answer;
}

// Pictures of 40 × 24, bright on the left or on the right, each with its own
// noise; 16 more that go from one to the other, which nobody has labelled.
function picture(name, share, i) {
  const pixels = Buffer.alloc(40 * 24 * 3);
  for (let y = 0; y < 24; y++)
    for (let x = 0; x < 40; x++) {
      const v = Math.round(60 + 110 * (x < 20 ? share : 1 - share) + ((x * 7 + y * 13 + i * 29) % 37));
      pixels.set([v, (v >> 1) + 20, 255 - v], (y * 40 + x) * 3);
    }
  writeFileSync(file(name), Buffer.concat([Buffer.from('P6\n40 24\n255\n'), pixels]));
}
mkdirSync(file('labelled'));
mkdirSync(file('pool'));
const known = Array.from({ length: 60 }, (_, i) => (i % 2 === 0 ? 'left' : 'right'));
known.forEach((side, i) => picture(`labelled/${String(i).padStart(2, '0')}-${side}.ppm`, side === 'left' ? 1 : 0, i));
for (let i = 0; i < 16; i++) picture(`pool/p${String(i).padStart(2, '0')}.ppm`, 1 - (i + 0.5) / 16, 100 + i);
ov('data', 'create', dataset, '--name', 'Sides');
ov('data', 'import', dataset, file('labelled'));
const ids = ov('data', 'query', dataset, '--limit', '100').rows.sort((a, b) => a.name.localeCompare(b.name)).map((r) => r.id);
const part = (i) => (i < 36 ? 'training' : i < 48 ? 'validation' : 'test');
const edits = [
  {
    edit: 'set_schema',
    schema: { version: 1, single_label: true, classes: [
      { id: 'left', name: 'Left', role: 'label', acceptance: 'accept' },
      { id: 'right', name: 'Right', role: 'label', acceptance: 'reject' },
    ] },
  },
  ...['training', 'validation', 'test'].map((role) => ({ edit: 'define_partition', partition: { id: role, name: role, role } })),
  ...ids.flatMap((id, i) => [
    { edit: 'label', samples: [id], class: known[i], present: true },
    { edit: 'set_partition', samples: [id], partition: part(i) },
  ]),
  { edit: 'lock_partition', partition: 'test', locked: true, reason: 'for the last test' },
];
writeFileSync(file('edits.json'), JSON.stringify({ edit: 'batch', summary: 'labelled', edits }));
ov('data', 'edit', dataset, `@${file('edits.json')}`);
ov('data', 'freeze', dataset, '-m', 'first', '--allow-errors');
ov('data', 'import', dataset, file('pool'));

writeFileSync(file('empty.ovflow.json'), JSON.stringify({ format: 'openvision.workflow', format_version: 5, name: 'Empty', nodes: {} }));
const answers = file('answers.json');
const answer = (...values) => writeFileSync(answers, JSON.stringify(values));
answer();
const app = spawn(APP, [file('empty.ovflow.json')], {
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: file('webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    OV_E2E_DEVTOOLS_PORT: String(PORT),
    OV_E2E_DIALOG_ANSWERS: answers,
  },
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
const tid = (id) => `[data-testid="${id}"]`;
const q = (id) => `document.querySelector(${JSON.stringify(tid(id))})`;
let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const text = (id) => page.evaluate(`(${q(id)}?.innerText ?? '').replace(/\\s+/g, ' ').trim()`);
  const there = (id, waitMs = 20_000) => page.waitFor(`${q(id)} !== null`, id, waitMs);
  const has = (id, wanted, waitMs = 30_000) =>
    page.waitFor(`(${q(id)}?.innerText ?? '').replace(/\\s+/g, ' ').includes(${JSON.stringify(wanted)})`, `${id}: ${wanted}`, waitMs);
  // Some of these lie below the fold of a long form.
  const click = async (id) => {
    await page.waitFor(`${q(id)} !== null && !${q(id)}.disabled`, `${id} to be usable`, 30_000);
    await page.evaluate(`${q(id)}.scrollIntoView({ block: 'center' })`);
    await page.click(tid(id));
  };
  const choose = async (id, value) => {
    await page.waitFor(`[...(${q(id)}?.options ?? [])].some((o) => o.value === ${JSON.stringify(value)})`, `${id} to offer ${value}`, 20_000);
    await page.evaluate(`(() => { const s = ${q(id)}; s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  };
  const put = async (id, value) => {
    await click(id);
    await page.evaluate(`${q(id)}.select()`);
    await page.send('Input.insertText', { text: value });
    await page.evaluate(`${q(id)}.dispatchEvent(new Event('change', { bubbles: true }))`);
  };
  const ended = async (id) => {
    const end = Date.now() + 60_000;
    for (;;) {
      const { state } = ov('train', 'show', dataset, id);
      if (['completed', 'failed', 'cancelled', 'interrupted'].includes(state.status)) return state;
      if (Date.now() > end) throw new Error(`${id} does not end: ${state.status}; the studio says ${await text('data-error')}`);
      await page.pause(200);
    }
  };

  console.log('an experiment');
  await click('open-data');
  await there('dataset-studio');
  answer(dataset);
  await click('data-open');
  await click('data-tab-samples');
  await has('data-total', '76');
  await click('data-tab-train');
  await has('train-fits', 'Classification');
  const tasks = await page.evaluate(`[...${q('train-fits')}.querySelectorAll('button:not(:disabled)')].map((o) => o.dataset.testid.slice('train-task-'.length))`);
  check(tasks.includes('classification') && !tasks.includes('detection'), 'only the tasks this version has labels for can be chosen');
  await click('train-task-classification');
  await choose('train-architecture', 'example.linear');
  await click('train-about');
  await has('train-form', 'One weight per pixel and class');
  check((await text('train-kept')).includes('never used for training'), 'the locked part is said to stay out');
  await put('train-name', 'Sides');
  await put('parameter-epochs', '60');
  await shot('170-train-new');
  await click('train-check');
  await has('train-review', '36 samples');
  check(ov('train', 'list', dataset).answer.length === 0, 'a check writes no experiment down');
  await click('train-start');
  await there('experiment');
  const state = await ended('t0001');
  check(state.status === 'completed', 'it trains to its end');
  check(state.data.training === 36 && state.data.validation === 12, 'it got the pictures to learn from and to validate with, and no other');
  check(state.metrics.training.loss < 0.4, `the loss falls: ${state.metrics.training.loss}`);
  await has('experiment-status', 'completed');
  await there('experiment-curves');
  await has('experiment-checkpoints', 'best');
  await shot('171-train-experiment');

  console.log('another one');
  await click('experiment-copy');
  await there('train-original');
  await there('parameter-learning_rate');
  await put('parameter-learning_rate', '0.02');
  await put('train-name', 'Sides, slower');
  await click('train-start');
  // It is written down before it begins; until then there is nothing to ask `ov` about.
  await there('train-mark-t0002');
  check((await ended('t0002')).status === 'completed', 'a duplicate trains as well');
  const second = ov('train', 'show', dataset, 't0002').experiment;
  check(second.origin.experiment === 't0001' && second.origin.changed.includes('parameters.learning_rate'), 'it says of which one it is a copy and what was changed');
  await click('train-mark-t0001');
  await click('train-mark-t0002');
  await click('train-compare');
  await has('comparison-differences', 'learning_rate');
  await has('comparison-numbers', 'accuracy');
  await shot('172-train-comparison');

  console.log('a model');
  await click('experiment-t0001');
  await click('export-do');
  await there('model', 60_000);
  const model = () => ov('train', 'models', dataset).answer.find((m) => m.id === 'm0001');
  check(model().stage === 'compatible' && model().verification.passed, 'OpenVision says what the trained network said');
  await has('model-proof', 'Passed');
  await choose('model-partition', 'test');
  await click('model-evaluate');
  await there('evidence-e0001', 60_000);
  const [evidence] = model().evidence;
  check(evidence.trained_with === 0 && evidence.chosen_with === 0 && evidence.samples === 12, 'the study is of samples it never saw');
  const accuracy = ov('eval', 'show', dataset, 'e0001').summary.levels[0].metrics.find((m) => m.id === 'labels.accuracy').value.value;
  check(accuracy === 1, `it tells the sides apart: ${accuracy}`);
  await shot('173-train-model');
  await click('model-open');
  await page.waitFor(`document.querySelectorAll('.svelte-flow__node').length > 2`, 'its workflow in the graph', 30_000);
  check(true, 'its workflow opens as any other');
  await shot('174-train-workflow');

  console.log('what to look at next');
  await click('open-data');
  await there('dataset-studio');
  await click('data-tab-train');
  await click('select-new');
  await put('select-budget', '4');
  await choose('select-by', 'openvision.margin');
  await choose('select-model', 'm0001');
  await click('select-do');
  await has('queue-open', '4 of 4 to review', 60_000);
  const queue = () => ov('train', 'queue', dataset, 's0001');
  const chosen = queue().selection.chosen;
  const name = new Map(ov('data', 'query', dataset, '--limit', '100').rows.map((r) => [r.id, r.name]));
  const places = chosen.map((c) => Number(/p(\d+)/.exec(name.get(c.sample))?.[1]));
  check(places.every((p) => p >= 3 && p <= 12), `the undecided ones are chosen: ${places}`);
  check(queue().selection.population.locked === 12, 'the locked part is not looked at');
  await click('queue-propose');
  await has('queue-population', 'proposed');
  const first = chosen[0].sample;
  const labels = () => ov('data', 'show', dataset, first).annotations ?? [];
  check(labels().length > 0 && labels().every((a) => a.state === 'proposed' && a.source === 'model'), 'what the model says of them are proposals');
  await shot('175-train-queue');
  await click(`queue-annotate-${first}`);
  await page.waitFor(`${q('annotate-sample')}?.dataset.sample === '${first}'`, 'the sample in the editor');
  await click('label-right');
  const end = Date.now() + 20_000;
  while (queue().open !== 3) {
    if (Date.now() > end) throw new Error(`the review is not counted: ${JSON.stringify(labels())}`);
    await page.pause(200);
  }
  check(true, 'what a person decides in the editor is done in the queue');
  await click('data-back');
  await has('queue-open', '3 of 4 to review');
  check(true, 'the way back leads to the queue, as it is now');
  await click('data-tab-train');
  await click('selection-s0001');
  await has('queue-open', '3 of 4 to review');
  await shot('176-train-reviewed');
  check((await text('data-error')) === '', 'the studio reports no problem');
}

let failed = false;
try {
  await main();
  console.log(`\n${passed} checks passed`);
} catch (error) {
  failed = true;
  console.error(`\n${error.stack ?? error}`);
  try {
    writeFileSync(join(output, 'training-failed.png'), await page.screenshot());
    console.error(await page.evaluate(`document.body.innerText.slice(0, 3000)`));
  } catch {
    // The application is gone; what it printed follows.
  }
  if (appErrors) console.error(`the application said:\n${appErrors}`);
} finally {
  page?.close();
  app.kill();
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  } catch {
    // The web view may still hold its folder.
  }
}
process.exit(failed ? 1 : 0);
