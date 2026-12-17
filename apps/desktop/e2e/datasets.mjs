// End-to-end test of datasets in the built application: a dataset is
// created, filled from a folder and from chosen files (stable ids,
// thumbnails), classified and tagged by hand, filtered, a sample is shown
// (it becomes the run input and the workflow runs), a batch keeps accepted,
// rejected and invalid apart without touching the expected classifications,
// a long batch is cancelled, and the dataset is closed and opened again from
// its manifest.
//
// File dialogs cannot be driven through the web view: the debug build
// answers them from `OV_E2E_DIALOG_ANSWERS` (`e2e_dialog_answer` in the
// shell), a list this scenario writes before it starts.
//
// Run from apps/desktop after `pnpm tauri build --debug --no-bundle`:
//   node e2e/datasets.mjs
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9360);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

// The demonstration workflow; its images in a folder of their own, one more
// part elsewhere (imported as a file), and many copies of a part for a batch
// long enough to be cancelled.
const work = mkdtempSync(join(tmpdir(), 'ov-e2e-datasets-'));
const example = join(root, 'examples', 'vision-studio');
const images = join(work, 'images');
const more = join(work, 'more');
const bulk = join(work, 'bulk');
for (const folder of [images, more, bulk]) mkdirSync(folder);
cpSync(join(example, 'part_check.ovflow.json'), join(work, 'part_check.ovflow.json'));
for (const file of readdirSync(example).filter((f) => f.endsWith('.pgm'))) cpSync(join(example, file), join(images, file));
cpSync(join(example, 'nominal.pgm'), join(more, 'extra_part.pgm'));
const BULK = 200;
for (let i = 0; i < BULK; i++) cpSync(join(example, 'nominal.pgm'), join(bulk, `copy_${String(i).padStart(3, '0')}.pgm`));
const workflowPath = join(work, 'part_check.ovflow.json');
const datasetPath = join(work, 'line.ovdata.json');
const answers = join(work, 'dialog-answers.json');
// In the order the scenario opens the dialogs.
writeFileSync(answers, JSON.stringify([datasetPath, images, [join(more, 'extra_part.pgm')], bulk, datasetPath]));
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'),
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

const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const count = (selector) => `document.querySelectorAll(${JSON.stringify(selector)}).length`;
const tid = (id) => `[data-testid="${id}"]`;

// Ids follow the sorted file names of the folder, then the imported file.
const SAMPLE = {
  at_edge: 's000001',
  debris: 's000002',
  missing: 's000003',
  nominal: 's000004',
  rotated: 's000005',
  round: 's000006',
  short_block: 's000007',
  translated: 's000008',
  extra_part: 's000009',
};

let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const choose = (selector, chosen) =>
    page.evaluate(`(() => {
      const select = ${q(selector)};
      select.value = ${JSON.stringify(chosen)};
      select.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
  const rows = () => page.evaluate(count('[data-testid^="sample-s"]'));
  const manifest = () => JSON.parse(readFileSync(datasetPath, 'utf8'));
  const sampleIn = (file, name) => file.samples.find((s) => s.name === name);
  const tab = async (id) => {
    const selected = `${q(tid(`tab-${id}`))}?.getAttribute('aria-selected') === 'true'`;
    for (let attempt = 0; attempt < 5; attempt++) {
      await page.click(tid(`tab-${id}`));
      await page.waitFor(selected, `the ${id} tab`);
      await page.pause(300);
      if (await page.evaluate(selected)) return;
    }
    throw new Error(`the ${id} tab does not stay selected`);
  };

  await page.waitFor(`${count('.ov-node')} > 0`, 'the workflow');

  console.log('create a dataset and import a folder');
  await tab('dataset');
  await page.click(tid('dataset-new'));
  await page.waitFor(`${text(tid('dataset-name'))} === 'line'`, 'the new dataset');
  check(existsSync(datasetPath), 'creating a dataset writes its manifest');
  await page.click(tid('dataset-import'));
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === 8`, 'the samples of the folder');
  const ids = await page.evaluate(`JSON.stringify([...document.querySelectorAll('[data-testid^="sample-s"]')].map((row) => [row.dataset.testid.slice(7), row.querySelector('[aria-label^="Show sample"]').innerText.trim()]))`);
  const expectedIds = Object.entries(SAMPLE)
    .filter(([name]) => name !== 'extra_part')
    .map(([name, id]) => [id, name]);
  check(ids === JSON.stringify(expectedIds), 'the folder is imported sorted by file name, with ids s000001 to s000008');
  // Thumbnails load as their rows come into view.
  for (const id of Object.values(SAMPLE).slice(0, 8)) {
    await page.evaluate(`${q(tid(`thumbnail-${id}`))}.scrollIntoView({ block: 'nearest' })`);
    await page.waitFor(`${q(tid(`thumbnail-${id}`))}.dataset.state !== 'loading'`, `the thumbnail of ${id}`, 30_000);
  }
  check((await page.evaluate(count('[data-testid^="thumbnail-"][data-state="loaded"]'))) === 8, 'every sample scrolled into view gets its thumbnail');
  const thumb = await page.evaluate(`(() => {
    const c = ${q(tid(`thumbnail-${SAMPLE.nominal}`))};
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let dark = 0, light = 0;
    for (let i = 0; i < d.length; i += 4) (d[i] < 64 ? dark++ : d[i] > 192 ? light++ : 0);
    return { w: c.width, h: c.height, dark, light };
  })()`);
  check(thumb.w > 0 && thumb.w <= 80 && thumb.h <= 80 && thumb.dark > 0 && thumb.light > 0, `every sample has a thumbnail of its image (${thumb.w}×${thumb.h}, dark and light pixels)`);

  console.log('import a chosen file; ids stay stable');
  await page.click(tid('dataset-import-files'));
  await page.waitFor(`${q(tid(`sample-${SAMPLE.extra_part}`))} !== null`, 'the imported file');
  check((await rows()) === 9, 'the chosen file is added as the ninth sample, s000009');
  check(sampleIn(manifest(), 'extra_part').path.replaceAll('\\', '/').endsWith('more/extra_part.pgm'), 'the manifest keeps its path relative to the dataset');
  await page.evaluate(`${q(tid(`thumbnail-${SAMPLE.extra_part}`))}.scrollIntoView({ block: 'nearest' })`);
  await page.waitFor(`${q(tid(`thumbnail-${SAMPLE.extra_part}`))}?.dataset.state === 'loaded'`, 'its thumbnail', 30_000);

  console.log('classify and tag by hand; filter');
  await choose('[aria-label="Expected for nominal"]', 'good');
  await choose('[aria-label="Expected for extra_part"]', 'good');
  await choose('[aria-label="Expected for short_block"]', 'defective');
  await page.waitFor(`${q('[aria-label="Expected for short_block"]')}.value === 'defective'`, 'the classifications');
  await page.pause(300);
  let file = manifest();
  check(sampleIn(file, 'nominal').expected === 'good' && sampleIn(file, 'short_block').expected === 'defective', 'expected classifications are saved as they are set');
  await page.click('[aria-label="Show sample nominal"]');
  await page.waitFor(`${q(tid(`sample-${SAMPLE.nominal}`))}?.classList.contains('bg-accent')`, 'the nominal sample to be selected', 30_000);
  await page.waitFor(`!${text(tid('status-bar'))}.includes('Running') && ${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run of the nominal sample', 60_000);
  const input = await page.evaluate(`${q('[aria-label="Run value of image_path"]')}?.value ?? ''`);
  check(input.replaceAll('\\', '/').endsWith('/images/nominal.pgm'), 'showing a sample makes its file the run input and runs the workflow');
  await tab('dataset');
  await page.fill('[aria-label="Add a tag to nominal"]', 'line-a');
  await page.waitFor(`${text(tid(`sample-${SAMPLE.nominal}`))}.includes('line-a')`, 'the tag');
  check((sampleIn(manifest(), 'nominal').tags ?? []).includes('line-a'), 'a tag is added to the selected sample and saved');
  await choose('[aria-label="Filter by tag"]', 'line-a');
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === 1`, 'the tag filter');
  check(true, 'filtering by tag lists the tagged sample only');
  await choose('[aria-label="Filter by tag"]', '');
  await choose('[aria-label="Filter by expected"]', 'good');
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === 2`, 'the expectation filter');
  check(true, 'filtering by expected classification lists the two good samples');
  await choose('[aria-label="Filter by expected"]', '');
  await page.fill('[aria-label="Filter samples by name"]', 'block');
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === 1`, 'the name filter');
  check(true, 'filtering by name lists the short block only');
  await page.fill('[aria-label="Filter samples by name"]', '');
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === 9`, 'every sample again');
  await shot('80-datasets-classified');

  console.log('a batch: outcomes apart from expectations');
  await choose(tid('dataset-verdict'), 'pass');
  await page.waitFor(`!${q(tid('batch-run'))}?.disabled`, 'the batch to be possible');
  await page.click(tid('batch-run'));
  await page.waitFor(`${text(tid('batch-counts'))}.includes('accepted') && ${q(tid('batch-cancel'))} === null`, 'the batch to finish', 120_000);
  const counts = (await page.evaluate(text(tid('batch-counts')))).replace(/\s+/g, ' ');
  check(counts.includes('4 accepted') && counts.includes('2 rejected') && counts.includes('3 invalid'), `accepted, rejected and invalid stay apart: ${counts}`);
  const outcome = (name) => page.evaluate(text(tid(`outcome-${SAMPLE[name]}`)));
  check((await outcome('nominal')).includes('accepted') && (await outcome('short_block')).includes('rejected') && (await outcome('round')).includes('invalid'), 'each sample shows its own outcome');
  check(!counts.includes('disagree'), 'every classified sample agrees with its outcome');
  check((await page.evaluate(`${q('[aria-label="Expected for round"]')}.value`)) === 'unknown', 'an invalid sample keeps its expected classification (none)');
  file = manifest();
  check(sampleIn(file, 'nominal').expected === 'good' && [undefined, 'unknown'].includes(sampleIn(file, 'round').expected) && !JSON.stringify(file).includes('accepted'), 'the batch changes no expected classification and writes no outcome into the dataset');
  await shot('81-datasets-batch');

  console.log('a long batch is cancelled');
  await page.click(tid('dataset-import'));
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === ${9 + BULK}`, 'the bulk samples', 30_000);
  check(true, `a second folder adds ${BULK} samples after s000009`);
  await page.click(tid('batch-run'));
  await page.waitFor(`${q(tid('batch-cancel'))} !== null && Number((${text(tid('batch-progress'))}.match(/^(\\d+)/) ?? [0, 0])[1]) >= 3`, 'the batch to be under way', 60_000);
  await page.click(tid('batch-cancel'));
  await page.waitFor(`${q(tid('batch-cancel'))} === null && ${text(tid('batch-counts'))}.includes('cancelled')`, 'the batch to stop', 60_000);
  const cancelled = (await page.evaluate(text(tid('batch-counts')))).replace(/\s+/g, ' ');
  const n = (label) => Number((cancelled.match(new RegExp(`(\\d+) ${label}`)) ?? [0, 0])[1]);
  check(n('cancelled') > 0 && n('accepted') + n('rejected') + n('invalid') + n('cancelled') === 9 + BULK, `cancelling stops the batch; the samples not run are cancelled, apart from the others: ${cancelled}`);
  await shot('82-datasets-cancelled');

  console.log('close and open the dataset again');
  await page.click('[aria-label="Close the dataset"]');
  await page.waitFor(`${q(tid('dataset-name'))} === null`, 'the dataset to close');
  await page.click(tid('dataset-open'));
  await page.waitFor(`${text(tid('dataset-name'))} === 'line'`, 'the dataset again');
  await page.waitFor(`${count('[data-testid^="sample-s"]')} === ${9 + BULK}`, 'its samples');
  check((await page.evaluate(`${q('[aria-label="Expected for nominal"]')}.value`)) === 'good', 'expected classifications come back from the manifest');
  check((await page.evaluate(text(tid(`sample-${SAMPLE.nominal}`)))).includes('line-a'), 'tags come back');
  check((await page.evaluate(`${q(tid(`sample-${SAMPLE.extra_part}`))}?.innerText.includes('extra_part')`)) === true, 'ids are the same after reopening');
  check((await page.evaluate(count('[data-testid^="outcome-"] span'))) === 0, 'batch outcomes are not part of the dataset');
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
    writeFileSync(join(output, 'datasets-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    const state = await page
      .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, bottom: ${text(tid('bottom-panel'))}.slice(0, 1500), error: document.querySelector('[role="alert"]')?.innerText ?? null })`)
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
