// End-to-end scenarios: ONNX Runtime inference in the built application
// (M6.5, ADR 0048, ADR 0057, ADR 0058). Not part of `pnpm e2e`: run with
// `pnpm e2e:onnx` on a build with ONNX Runtime.
//
// 1. Model management without the CLI: the Model Manager (Resources tab)
//    imports an ONNX file, its form (generated from the options schema)
//    takes identity, labels, preprocessing and postprocessing, the preview
//    shows the model's schema, the resource is saved, and "Test in a new
//    workflow" writes and opens the starter workflow, which runs and gives
//    what `ov run` gives for the same file. The Resources tab says the model
//    is verified at version 1.0.0.
// 2. Close and reopen: the saved workflow opens in a new application,
//    still reads version 1.0.0 (pinned with its checksum) and gives the
//    same result; replacing the file with version 2.0.0 is one explicit,
//    undoable change; undo returns to 1.0.0.
// 3. Classification, detection, segmentation and anomaly examples: each
//    runs in the application and publishes the values `ov run --json`
//    publishes (scalars compared exactly; lists by length and content).
// 4. A dataset: the hybrid AI example's carriers classified by a batch in
//    the application give the counts `ov batch` gives; the missing image is
//    an invalid run, apart from the outcomes.
// 5. With the pretrained cache (fixtures/pretrained, `node fetch.mjs`):
//    SqueezeNet created from its preset in the Model Manager and tested in
//    its starter workflow names the verified top class of a photo.
//
// Windows only (WebView2). Build with ONNX Runtime (docs/onnxruntime.md):
//
//   . native/onnxruntime/env.sh
//   cargo build -p ov-cli --features onnx
//   pnpm tauri build --debug --no-bundle --features onnx
//   pnpm e2e:onnx

import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const OV = process.env.OV_CLI ?? exe('ov');
const BASE_PORT = Number(process.env.OV_E2E_PORT ?? 9371);
const output = join(here, 'output');
const pretrained = join(root, 'fixtures', 'pretrained', 'cache');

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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-onnx-'));
mkdirSync(output, { recursive: true });
const examples = join(work, 'examples');
cpSync(join(root, 'examples', 'onnx-inference'), join(examples, 'onnx-inference'), { recursive: true });
cpSync(join(root, 'examples', 'hybrid-ai'), join(examples, 'hybrid-ai'), { recursive: true });
cpSync(join(root, 'examples', 'extension-decoder'), join(examples, 'extension-decoder'), { recursive: true });
// A save dialog chooses a folder that exists.
for (const version of ['1.0.0', '2.0.0']) mkdirSync(join(work, 'models', version), { recursive: true });

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}

const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const tid = (id) => `[data-testid="${id}"]`;

/** `ov <args> --json`, parsed; the exit code is kept. */
function ov(args) {
  const result = spawnSync(OV, [...args, '--json'], { encoding: 'utf8', maxBuffer: 1 << 26 });
  const json = JSON.parse(result.stdout);
  return { status: result.status, json };
}

/** A published value as plain JSON, whichever program published it. */
function plain(output) {
  return output?.value ?? null;
}

/** Whether anything still answers on a debugging port. */
const listening = (port) =>
  fetch(`http://127.0.0.1:${port}/json/version`, { signal: AbortSignal.timeout(1000) }).then(
    () => true,
    () => false,
  );

let sessions = 0;

/** One application started on `args`, answering file dialogs with `answers`. */
async function session(name, args, answers, body) {
  const answersFile = join(work, `${name}-answers.json`);
  writeFileSync(answersFile, JSON.stringify(answers));
  // A port of its own: what is left of an application before (WebView2 runs in
  // processes of its own) can never be taken for this one.
  const PORT = BASE_PORT + sessions++;
  check(!(await listening(PORT)), `${name}: nothing answers on port ${PORT} before the application starts`);
  const app = spawn(APP, args, {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: join(work, `webview-${name}`),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
      OV_E2E_DEVTOOLS_PORT: String(PORT),
      OV_E2E_DIALOG_ANSWERS: answersFile,
    },
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  let appErrors = '';
  app.stderr.on('data', (chunk) => (appErrors = (appErrors + chunk).slice(-4000)));
  let page = null;
  try {
    page = await connect(PORT);
    await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface of the debug build', 30_000);
    await body(page);
    const left = JSON.parse(readFileSync(answersFile, 'utf8'));
    check(left.length === 0, `${name}: every scripted dialog was answered (${left.length} left)`);
  } catch (error) {
    error.message += `\napplication: ${app.exitCode === null && app.signalCode === null ? 'running' : `exited (code ${app.exitCode})`}`;
    if (appErrors) error.message += `\napplication errors:\n${appErrors}`;
    error.message += `\nunanswered dialogs: ${readFileSync(answersFile, 'utf8')}`;
    if (page) {
      writeFileSync(join(output, `failure-onnx-${name}.png`), await page.screenshot().catch(() => Buffer.alloc(0)));
      const state = await page
        .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, error: ${text('[role="alert"]')}, bottom: ${text(tid('resources-panel'))}.slice(0, 1500) })`)
        .catch((e) => `unavailable: ${e.message}`);
      error.message += `\nwindow: ${state}`;
    }
    throw error;
  } finally {
    // Closed as its own cross closes it (as app.mjs does): a process that is only killed
    // leaves WebView2's browser processes behind, and the next start waited on them
    // (4.8 s, then 25 s, then no web view in 90 s in CI run 49527760050).
    page?.close();
    const exited = app.exitCode !== null || app.signalCode !== null ? Promise.resolve() : new Promise((done) => app.once('exit', done));
    spawnSync('taskkill', ['/PID', String(app.pid)]);
    const late = setTimeout(() => app.kill(), 15_000);
    await exited;
    clearTimeout(late);
    for (let i = 0; i < 30 && (await listening(PORT)); i++) await new Promise((r) => setTimeout(r, 500));
    if (await listening(PORT)) console.log(`  note: port ${PORT} still answers 15 s after ${name} closed`);
  }
}

async function run(page) {
  await page.waitFor(`!${q('[title="Run the workflow (F5)"]')}?.disabled`, 'the run button');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed') || ${text(tid('status-bar'))}.includes('Last run: failed')`, 'the run', 120_000);
  const status = await page.evaluate(text(tid('status-bar')));
  check(status.includes('Last run: completed'), `the run completed (${status.replace(/\s+/g, ' ').trim().slice(0, 120)})`);
}

/** The outputs of the application's last run, read from its backend. */
async function appOutputs(page) {
  // The workflow that is shown: each open one has runs of its own.
  const json = await page.evaluate(`window.__TAURI_INTERNALS__.invoke('document_of', { path: ${q(tid('document-path'))}.innerText.trim() }).then((document) => window.__TAURI_INTERNALS__.invoke('get_last_run', document === null ? {} : { document })).then((r) => JSON.stringify(r?.report?.outputs ?? null))`);
  return JSON.parse(json);
}

const choose = (page, selector, choice) =>
  page.evaluate(`(() => {
    const select = ${q(selector)};
    select.value = ${JSON.stringify(choice)};
    select.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);

/** Types into a form field of the Model Manager (input or textarea). */
const field = (page, key, value) =>
  page.evaluate(`(() => {
    const el = ${q(tid(`resource-option-${key}`))};
    el.value = ${JSON.stringify(value)};
    el.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);

async function selectNode(page, node) {
  await page.click(`${tid(`node-${node}`)} .truncate`);
  await page.waitFor(`${q(tid('inspector'))}?.dataset.node === ${JSON.stringify(node)}`, `${node} in the inspector`);
}

async function openResources(page) {
  await page.click(tid('tab-resources'));
  await page.waitFor(`${q(tid('resources-panel'))} !== null`, 'the Resources tab');
}

// ---------------------------------------------------------------------------
// 1. Model management without the CLI.

const classifier = join(examples, 'onnx-inference', 'brightness_classifier.onnx');
const v1 = join(work, 'models', '1.0.0', 'brightness.ovmodel.json');
const starter = join(work, 'try_brightness.ovflow.json');
const parts = join(examples, 'onnx-inference', 'parts.pgm');
const OPTIONS = {
  preprocessing: { input: 'image', element: 'f32', layout: 'nchw', channels: 'gray', scale: String(1 / 255) },
  postprocessing: { decoder: 'ai.classify', outputs: '{"scores": "logits"}', parameters: '{"labels": {"model": "labels"}, "activation": "softmax", "threshold": 0.5}', publish: 'label\nscore\nunknown' },
};
let cliFirst = null;

async function manage() {
  console.log('1. the Model Manager imports, configures, saves and tests a model');
  await session('manage', [], [classifier, v1, starter], async (page) => {
    await page.waitFor(`${q('[title="Run the workflow (F5)"]')} !== null`, 'the editor', 30_000);
    await openResources(page);
    await choose(page, tid('resource-create-format'), 'openvision.model');
    await page.waitFor(`${q(tid('resource-option-preprocessing.input'))} !== null`, 'the form generated from the schema');
    check(
      (await page.evaluate(`${q(tid('resource-option-preprocessing.resize.interpolation'))}?.tagName`)) === 'SELECT',
      'nested configuration (preprocessing.resize.interpolation) is a field of its own, with its choices',
    );
    check((await page.evaluate(`${q(tid('resource-create-preset'))}.options.length`)) >= 6, 'the presets are offered');
    await page.click(tid('resource-create-source'));
    await page.waitFor(`${text(tid('resource-create-source-path'))}.includes('brightness_classifier.onnx')`, 'the source file');
    await field(page, 'id', 'example.brightness');
    await field(page, 'version', '1.0.0');
    await choose(page, tid('resource-option-task'), 'classification');
    await field(page, 'labels', 'dark\nmedium\nbright');
    await field(page, 'preprocessing.input', OPTIONS.preprocessing.input);
    await choose(page, tid('resource-option-preprocessing.element'), 'f32');
    await choose(page, tid('resource-option-preprocessing.layout'), 'nchw');
    await choose(page, tid('resource-option-preprocessing.channels'), 'gray');
    await field(page, 'preprocessing.scale', OPTIONS.preprocessing.scale);
    await field(page, 'postprocessing.decoder', OPTIONS.postprocessing.decoder);
    await field(page, 'postprocessing.outputs', OPTIONS.postprocessing.outputs);
    await field(page, 'postprocessing.parameters', OPTIONS.postprocessing.parameters);
    await field(page, 'postprocessing.publish', OPTIONS.postprocessing.publish);
    await page.click(tid('resource-create-preview'));
    await page.waitFor(`${q(tid('resource-preview-table-Inputs'))} !== null`, 'the preview', 30_000);
    const inputs = await page.evaluate(text(tid('resource-preview-table-Inputs')));
    check(inputs.includes('image') && inputs.includes('height') && inputs.includes('width'), `the preview shows the model's input with its symbolic dimensions (${inputs.replace(/\s+/g, ' ').trim()})`);
    check(!existsSync(v1), 'previewing writes nothing');
    await page.click(tid('resource-create-save'));
    await page.waitFor(`${q(tid('resource-created'))} !== null`, 'the resource to be created', 30_000);
    check(existsSync(v1), 'the model resource is saved where the person chose');
    const record = JSON.parse(readFileSync(v1, 'utf8'));
    check(JSON.stringify(record).includes('"layout":"nchw"') || JSON.stringify(record).includes('"layout": "nchw"'), 'the configuration is saved in the resource');

    await page.click(tid('resource-created-starter'));
    await page.waitFor(`${q('[aria-label="Run value of image_path"]')} !== null`, 'the starter workflow to open', 30_000);
    check(existsSync(starter), 'the starter workflow is written where the person chose');
    await page.fill('[aria-label="Run value of image_path"]', parts);
    await run(page);
    const outputs = await appOutputs(page);
    const cli = ov(['run', starter, '-i', `image_path=${parts}`]);
    cliFirst = cli.json.outputs;
    check(cli.status === 0, '`ov run` runs the same starter workflow');
    for (const id of ['label', 'score', 'unknown', 'model_version']) {
      check(JSON.stringify(plain(outputs[id])) === JSON.stringify(plain(cliFirst[id])), `${id}: the application gives what the CLI gives (${JSON.stringify(plain(outputs[id]))})`);
    }
    check(plain(outputs.label) === 'dark' && Math.abs(plain(outputs.score) - 0.9670524) < 1e-5, 'and it is the hand-computed answer (dark, 0.96705)');

    console.log('   the tensor inspector on the preprocessed input');
    await selectNode(page, 'preprocess');
    await page.waitFor(`${q(tid('tensor-toggle-tensor'))} !== null`, 'the elements button of the input tensor');
    await page.click(tid('tensor-toggle-tensor'));
    await page.waitFor(`${q(tid('tensor-histogram'))} !== null`, 'the histogram', 30_000);
    const layout = await page.evaluate(text(tid('tensor-layout')));
    check(layout.includes('f32') && layout.includes('host') && /strides \[\d+, \d+, \d+, 1\]/.test(layout), `element type, storage and strides (${layout.trim()})`);
    const stats = await page.evaluate(text(tid('tensor-stats')));
    const mean = Number(/mean ([\d.]+)/.exec(stats)?.[1]);
    check(Math.abs(mean - 55 / 255) < 1e-3, `the statistics of the selection: mean ${mean} = 55/255, the image mean the classifier sees`);
    await page.click(tid('tensor-map-toggle'));
    await page.waitFor(`${q(tid('tensor-map-info'))} !== null`, 'the feature map', 30_000);
    check((await page.evaluate(text(tid('tensor-map-info')))).includes('cells'), `a feature map of the selection (${(await page.evaluate(text(tid('tensor-map-info')))).trim()})`);

    await openResources(page);
    await page.waitFor(`${text(tid('resource-use-model-status'))} === 'verified'`, 'the reference to be checked', 30_000);
    check((await page.evaluate(text(tid('resource-use-model-version')))) === '1.0.0', 'the workflow reads version 1.0.0, verified');
    await writeFileSync(join(output, '96-onnx-model-manager.png'), await page.screenshot());
  });
}

// ---------------------------------------------------------------------------
// 2. Close, reopen, exact version, explicit replacement.

async function reopen() {
  console.log('2. reopened: the exact version, an explicit replacement, undo');
  const v2 = join(work, 'models', '2.0.0', 'brightness.ovmodel.json');
  const options = JSON.parse(readFileSync(v1, 'utf8'));
  // Version 2.0.0 through the shared service (the CLI): other labels.
  const created = ov([
    'resource', 'create', classifier, '--to', v2, '--options',
    JSON.stringify({
      id: 'example.brightness', version: '2.0.0', task: 'classification', labels: ['low', 'mid', 'high'],
      preprocessing: { input: 'image', element: 'f32', layout: 'nchw', channels: 'gray', scale: 1 / 255 },
      postprocessing: { decoder: 'ai.classify', outputs: { scores: 'logits' }, parameters: { labels: { model: 'labels' }, activation: 'softmax', threshold: 0.5 }, publish: ['label', 'score', 'unknown'] },
    }),
  ]);
  check(created.status === 0 && options !== null, 'version 2.0.0 is created beside it');
  await session('reopen', [starter], [v2], async (page) => {
    await page.waitFor(`${q('[aria-label="Run value of image_path"]')} !== null`, 'the saved workflow', 30_000);
    await page.fill('[aria-label="Run value of image_path"]', parts);
    await run(page);
    let outputs = await appOutputs(page);
    check(plain(outputs.label) === 'dark' && plain(outputs.model_version) === '1.0.0', 'after reopening, the workflow runs version 1.0.0 with the same answer');
    await openResources(page);
    await page.waitFor(`${text(tid('resource-use-model-status'))} === 'verified'`, 'the reference to be checked', 30_000);
    await page.click(tid('resource-use-model-replace'));
    await page.waitFor(`${text(tid('resource-use-model-version'))} === '2.0.0'`, 'the replacement', 30_000);
    check(true, 'Replace… makes the node read version 2.0.0, pinned to it');
    await run(page);
    outputs = await appOutputs(page);
    check(plain(outputs.label) === 'low' && plain(outputs.model_version) === '2.0.0', 'version 2.0.0 runs with its own labels');
    await page.click('[aria-label="Undo"]');
    await openResources(page);
    await page.waitFor(`${text(tid('resource-use-model-version'))} === '1.0.0'`, 'the undo', 30_000);
    await run(page);
    outputs = await appOutputs(page);
    check(plain(outputs.label) === 'dark' && plain(outputs.model_version) === '1.0.0', 'undo returns to version 1.0.0');
  });
}

// ---------------------------------------------------------------------------
// 3. The examples, against the CLI.

function sameValue(a, b) {
  // A list: the same elements (the views may differ in their metadata).
  if (b && typeof b === 'object' && Array.isArray(b.items)) return a && typeof a === 'object' && Array.isArray(a.items) && a.items.length === b.items.length && a.items.every((x, i) => sameValue(x, b.items[i]));
  if (typeof a === 'number' && typeof b === 'number') return a === b || Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a));
  return JSON.stringify(a) === JSON.stringify(b);
}

/** The detection inspector: a table of detections linked to their boxes in the viewer. */
async function detectionInspector(page) {
  await selectNode(page, 'detect');
  await page.waitFor(`${q(tid('ai-results-detections'))} !== null`, 'the detection inspector');
  check((await page.evaluate(text(tid('ai-results-detections')))).includes('2 detections'), 'the detections are a table, not a tree');
  const layers = () => page.evaluate('JSON.stringify(window.__openvisionTest.viewers().find((v) => v.pane === "primary")?.layers ?? [])').then(JSON.parse);
  await page.click(tid('ai-row-detections-1'));
  await page.waitFor(`window.__openvisionTest.viewers().some((v) => v.layers.some((l) => l.style.color === '#facc15'))`, 'the emphasised box', 30_000);
  const emphasised = (await layers()).find((l) => l.style.color === '#facc15');
  check(emphasised?.overlays === 1, 'a row emphasises its own box in the image viewer, on top');
  // Clicking the other box in the viewer emphasises its row.
  const other = (await layers()).find((l) => l.key.endsWith(':detections') && l.style.color !== '#facc15');
  check(other?.at !== null && other?.at !== undefined, 'the boxes are drawn over the image');
  await page.click(tid('ai-row-detections-1'));
  await page.waitFor(`!window.__openvisionTest.viewers().some((v) => v.layers.some((l) => l.style.color === '#facc15'))`, 'the emphasis to go');
  await page.mouse('mousePressed', other.at.x, other.at.y);
  await page.mouse('mouseReleased', other.at.x, other.at.y);
  await page.waitFor(`${q(tid('ai-row-detections-0'))}?.getAttribute('aria-selected') === 'true'`, 'the row of the clicked box', 30_000);
  check(true, 'a click on a box in the viewer emphasises its row');
  writeFileSync(join(output, '98-onnx-detections-linked.png'), await page.screenshot());
}

async function examplesAgainstCli() {
  console.log('3. classification, detection, segmentation and anomaly examples, against the CLI');
  for (const [name, file] of [
    ['classification', 'classify_brightness.ovflow.json'],
    ['detection', 'detect_parts.ovflow.json'],
    ['segmentation', 'segment_parts.ovflow.json'],
    ['anomaly', 'inspect_anomalies.ovflow.json'],
  ]) {
    const path = join(examples, 'onnx-inference', file);
    const cli = ov(['run', path]);
    check(cli.status === 0, `${name}: \`ov run\` completes`);
    await session(name, [path], [], async (page) => {
      await page.waitFor(`document.querySelectorAll('.ov-node').length > 3`, 'the workflow', 30_000);
      await run(page);
      const outputs = await appOutputs(page);
      const ids = Object.keys(cli.json.outputs);
      let compared = 0;
      for (const id of ids) {
        const a = plain(outputs[id]);
        const b = plain(cli.json.outputs[id]);
        if (b === null || (typeof b === 'object' && !Array.isArray(b) && b.items === undefined)) continue;
        check(sameValue(a, b), `${name}: output ${id} equals the CLI's (${JSON.stringify(b?.items ?? b).slice(0, 80)})${sameValue(a, b) ? '' : ` — application: ${JSON.stringify(a).slice(0, 300)}`}`);
        compared += 1;
      }
      check(compared > 0, `${name}: ${compared} outputs compared`);
      await page.click(tid('tab-results'));
      await page.waitFor(`document.querySelectorAll('[data-testid^="result-"]').length >= ${ids.length}`, 'the results table');
      check(true, `${name}: every output is listed in the Results tab`);
      if (name === 'detection') await detectionInspector(page);
      if (name === 'segmentation') {
        // The classes present: a table, with their share of the label image.
        await selectNode(page, 'segment');
        await page.waitFor(`${q(tid('ai-results-classes present'))} !== null`, 'the class-area inspector');
        check(/classes present/.test(await page.evaluate(text(tid('ai-results-classes present')))) && (await page.evaluate(text(tid('ai-row-classes present-0')))).includes('%'), 'segmentation: the classes present are a table with their share');
      }
      if (name === 'anomaly') {
        // The regions: a table linked to their boxes in the viewer.
        await selectNode(page, 'decode');
        await page.waitFor(`${q(tid('ai-results-regions'))} !== null`, 'the anomaly-region inspector');
        await page.click(tid('ai-row-regions-0'));
        await page.waitFor(`window.__openvisionTest.viewers().some((v) => v.layers.some((l) => l.key.endsWith(':regions') && l.style.color === '#facc15'))`, 'the emphasised region', 30_000);
        check(true, 'anomaly: a region row emphasises its box in the image viewer');
        writeFileSync(join(output, '98-onnx-anomaly-regions.png'), await page.screenshot());
      }
    });
  }
}

// ---------------------------------------------------------------------------
// 4. A dataset.

async function dataset() {
  console.log('4. a dataset classified by an AI workflow, against `ov batch`');
  const workflow = join(examples, 'hybrid-ai', 'ai_localized_measurement.ovflow.json');
  const data = join(examples, 'hybrid-ai', 'carriers.ovdata.json');
  const cli = ov(['batch', workflow, data, '--input', 'image_path', '--outcome', 'part_outcome']);
  const counts = cli.json.counts;
  check(counts?.invalid === 1 && counts?.classified === 5, `\`ov batch\`: 5 classified, 1 invalid (${JSON.stringify(counts)})`);
  await session('dataset', [workflow, data], [], async (page) => {
    await page.waitFor(`document.querySelectorAll('.ov-node').length > 3`, 'the workflow', 30_000);
    await page.click(tid('tab-dataset'));
    await page.waitFor(`${text(tid('dataset-name'))}.length > 0`, 'the dataset', 30_000);
    await choose(page, tid('dataset-outcome'), 'part_outcome');
    await page.waitFor(`!${q(tid('batch-run'))}?.disabled`, 'the batch to be possible', 30_000);
    await page.click(tid('batch-run'));
    await page.waitFor(`${q(tid('batch-counts'))} !== null && ${q(tid('batch-cancel'))} === null`, 'the batch to finish', 300_000);
    const shown = (await page.evaluate(text(tid('batch-counts')))).replace(/\s+/g, ' ');
    for (const [outcome, n] of Object.entries(counts.by_outcome)) {
      check((await page.evaluate(text(tid(`batch-count-${outcome}`)))).startsWith(`${n} `), `${n} ${outcome}, as the CLI counts (${shown})`);
    }
    check(shown.includes(`${counts.invalid} invalid`), 'the missing image is an invalid run, apart from the outcomes');
    writeFileSync(join(output, '97-onnx-dataset.png'), await page.screenshot());
  });
}

// ---------------------------------------------------------------------------
// 5. A pretrained model from its preset (when the cache is there).

async function pretrainedPreset() {
  const source = join(pretrained, 'squeezenet1.0-12', 'data', 'squeezenet1.0-12', 'squeezenet1.0-12.onnx');
  const photo = join(pretrained, 'images-cc0', 'golden_retrievers.jpg');
  if (!existsSync(source) || !existsSync(photo)) {
    console.log('5. skipped: no pretrained cache (node fixtures/pretrained/fetch.mjs)');
    return;
  }
  console.log('5. SqueezeNet from its preset, tested in its starter workflow');
  const folder = join(work, 'squeezenet');
  mkdirSync(folder, { recursive: true });
  copyFileSync(source, join(folder, 'squeezenet.onnx'));
  copyFileSync(join(dirname(source), 'synset.txt'), join(folder, 'synset.txt'));
  const resource = join(folder, 'squeezenet.ovmodel.json');
  const workflow = join(work, 'try_squeezenet.ovflow.json');
  await session('pretrained', [], [join(folder, 'squeezenet.onnx'), resource, workflow], async (page) => {
    await page.waitFor(`${q('[title="Run the workflow (F5)"]')} !== null`, 'the editor', 30_000);
    await openResources(page);
    await choose(page, tid('resource-create-format'), 'openvision.model');
    await page.click(tid('resource-create-source'));
    await field(page, 'id', 'onnx_model_zoo.squeezenet1_0');
    await field(page, 'version', '1.0.0');
    await field(page, 'labels_file', 'synset.txt');
    await choose(page, tid('resource-create-preset'), 'imagenet_caffe');
    const mean = await page.evaluate(`${q(tid('resource-option-preprocessing.mean'))}.value`);
    check(mean === '104, 117, 123', `the preset fills the visible form with Caffe's BGR mean (${mean})`);
    check((await page.evaluate(`${q(tid('resource-option-preprocessing.channels'))}.value`)) === 'bgr', 'and its channel order');
    await page.click(tid('resource-create-save'));
    await page.waitFor(`${q(tid('resource-created'))} !== null`, 'the resource', 60_000);
    await page.click(tid('resource-created-starter'));
    await page.waitFor(`${q('[aria-label="Run value of image_path"]')} !== null`, 'the starter workflow', 30_000);
    await page.fill('[aria-label="Run value of image_path"]', photo);
    await run(page);
    const outputs = await appOutputs(page);
    check(String(plain(outputs.label)).includes('golden retriever'), `the verified top class (${plain(outputs.label)}, ${plain(outputs.score)})`);
  });
}

// ---------------------------------------------------------------------------
// 6. A decoder an extension registers, named by a model resource.

async function extensionDecoder() {
  console.log("6. a model decoded by the example extension's decoder, tested from its resource");
  const folder = join(examples, 'extension-decoder');
  const workflow = join(folder, 'decide_by_margin.ovflow.json');
  const tried = join(work, 'try_margin.ovflow.json');
  await session('decoder', [workflow], [tried], async (page) => {
    await page.waitFor(`${q('[title="Run the workflow (F5)"]')} !== null`, 'the editor', 30_000);
    await openResources(page);
    await page.waitFor(`${text(tid('resource-use-model-status'))} === 'verified'`, 'the model reference to be checked', 30_000);
    await page.click(tid('resource-use-model-details'));
    await page.waitFor(`${q(tid('resource-shown-starter'))} !== null`, 'the resource details');
    check((await page.evaluate(text(tid('resource-shown')))).includes('example.decode.margin'), 'the resource names the extension decoder, shown in the Model Manager');
    await page.click(tid('resource-shown-starter'));
    await page.waitFor(`${text(tid('status-bar'))}.includes('try_margin.ovflow.json')`, 'the starter workflow to open', 30_000);
    await page.waitFor(`${q('[aria-label="Run value of image_path"]')} !== null`, 'its inputs');
    check(existsSync(tried), 'the starter workflow is written');
    await page.fill('[aria-label="Run value of image_path"]', join(folder, 'parts.pgm'));
    await run(page);
    const outputs = await appOutputs(page);
    const cli = ov(['run', tried, '-i', `image_path=${join(folder, 'parts.pgm')}`]);
    check(cli.status === 0, '`ov run` runs the same workflow');
    for (const id of ['label', 'best', 'margin', 'ambiguous']) {
      check(JSON.stringify(plain(outputs[id])) === JSON.stringify(plain(cli.json.outputs[id])), `${id}: the application gives what the CLI gives (${JSON.stringify(plain(outputs[id]))})`);
    }
    check(plain(outputs.label) === 'dark' && Math.abs(plain(outputs.margin) - 12 * (0.5 - 55 / 255)) < 1e-4, 'and it is the hand-computed answer (dark by 3.41176)');

    // The original workflow publishes the decoder's structured decision,
    // and the extension's plot of it is shown.
  });
  await session('decoder-plot', [workflow], [], async (page) => {
    await page.waitFor(`${q('[aria-label="Run value of image_path"]')} !== null`, 'the editor', 30_000);
    await page.fill('[aria-label="Run value of image_path"]', join(folder, 'parts.pgm'));
    await run(page);
    await selectNode(page, 'decode');
    await page.waitFor(`${q(tid('plot-toggle-decision'))} !== null`, "the plot button of the decoder's decision");
    await page.click(tid('plot-toggle-decision'));
    await page.waitFor(`${q(`${tid('plot-panel-decision')} [data-testid="plot"]`)} !== null`, 'the decision plot');
    const plot = await page.evaluate(text(tid('plot-panel-decision')));
    check(plot.includes('Margin decision') && (await page.evaluate(`${q(`${tid('plot-panel-decision')} [data-testid="plot-series-scores"]`)} !== null`)), "the extension's plot of the decision: the scores as a series");
    check(await page.evaluate(`${q(`${tid('plot-panel-decision')} [data-testid="plot-level-1"]`)} !== null`), 'both levels are drawn');
    writeFileSync(join(output, '99-onnx-extension-decoder-plot.png'), await page.screenshot());
  });
}

let failure = null;
try {
  // OV_E2E_ONLY=manage,pretrained runs some of them (reopen needs manage).
  const only = (process.env.OV_E2E_ONLY ?? '').split(',').filter(Boolean);
  const wanted = (name) => only.length === 0 || only.includes(name);
  if (wanted('manage') || wanted('reopen')) await manage();
  if (wanted('reopen')) await reopen();
  if (wanted('examples')) await examplesAgainstCli();
  if (wanted('dataset')) await dataset();
  if (wanted('pretrained')) await pretrainedPreset();
  if (wanted('decoder')) await extensionDecoder();
} catch (error) {
  failure = error;
}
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
