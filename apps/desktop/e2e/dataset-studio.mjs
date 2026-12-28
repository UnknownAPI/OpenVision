// End-to-end scenario: the Dataset Studio in the built application, on
// pictures whose content is known (bright rectangles at known places). It
// checks what the stored dataset holds with `ov data … --json`, not only
// what the screen says:
//
// - a dataset made in an empty folder, classes and a field defined, pictures
//   imported after a preview, filtered, selected, described;
// - a rectangle and a polygon drawn, a rectangle resized by its handle, an
//   area painted and erased, undo and redo, labels;
// - suggestions of a workflow, in Label: tried, stored, one accepted, one rejected; the
//   box a person draws answered by a workflow;
// - a version frozen, the dataset closed and opened again as it was;
// - a partition evaluated: metrics, a failed sample with what is known and
//   what was found; the numbers `ov eval` gives;
// - a measurement study from a table of readings, against numbers computed
//   here;
// - with `--prompts` (part of `pnpm e2e:onnx`; the application and `ov`
//   built with ONNX Runtime): an object pointed at and found by a promptable
//   model, corrected, refined, kept, confirmed and opened again. Once with
//   the constructed model of the examples (no training, checks the path), and
//   once with MobileSAM if `fixtures/pretrained/fetch.mjs mobilesam` put it
//   there (a trained one); the output says which of the two ran.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/dataset-studio.mjs

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const PROMPTS = process.argv.includes('--prompts');
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9377);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-data-'));
const file = (name) => join(work, name);
const [W, H] = [160, 120];
/** Pictures by name: [x, y, width, height, grey value] of what is on them. */
const PICTURES = {
  plate_1: [[20, 20, 24, 16, 220]],
  plate_2: [
    [20, 20, 24, 16, 220],
    [100, 70, 20, 20, 220],
  ],
  plate_3: [],
  plate_4: [[60, 40, 30, 12, 220]],
  // Darker than the workflow looks for: it will miss this one.
  plate_5: [[110, 30, 20, 20, 80]],
  plate_6: [],
};
mkdirSync(file('pictures'));
for (const [name, things] of Object.entries(PICTURES)) {
  const pixels = Buffer.alloc(W * H, 20);
  pixels[0] = 20 + Number(name.slice(-1));
  for (const [x, y, w, h, grey] of things) for (let v = y; v < y + h; v++) pixels.fill(grey, v * W + x, v * W + x + w);
  writeFileSync(file(`pictures/${name}.pgm`), Buffer.concat([Buffer.from(`P5\n${W} ${H}\n255\n`), pixels]));
}
const image = { input: 'image' };
const from = (node, port) => ({ connection: { node, port } });
writeFileSync(
  file('find.ovflow.json'),
  JSON.stringify({
    format: 'openvision.workflow', format_version: 5, name: 'Bright things',
    inputs: { image: { type: 'core.image' } },
    outputs: {
      blobs: { type: { type: 'core.list', args: ['std.blob'] }, source: { node: 'blobs', port: 'blobs' } },
      count: { type: 'core.int', source: { node: 'blobs', port: 'count' } },
    },
    nodes: {
      mask: { type: 'std.image.threshold', type_version: 1, inputs: { image, threshold: { const: 120 } } },
      label: { type: 'std.segment.label', type_version: 1, inputs: { mask: from('mask', 'image') } },
      blobs: { type: 'std.segment.blobs', type_version: 1, inputs: { labels: from('label', 'labels') } },
    },
  }),
);
writeFileSync(
  file('in_box.ovflow.json'),
  JSON.stringify({
    format: 'openvision.workflow', format_version: 5, name: 'Bright in the box',
    inputs: { image: { type: 'core.image' }, box: { type: { type: 'core.optional', args: ['std.rectangle'] } } },
    outputs: { mask: { type: 'core.image', source: { node: 'mask', port: 'image' } } },
    nodes: {
      box: { type: 'std.optional.require', type_version: 1, inputs: { optional: { input: 'box' } } },
      crop: { type: 'std.image.crop', type_version: 1, inputs: { image, rectangle: from('box', 'value') } },
      mask: { type: 'std.image.threshold', type_version: 1, inputs: { image: from('crop', 'image'), threshold: { const: 50 } } },
    },
  }),
);
writeFileSync(file('empty.ovflow.json'), JSON.stringify({ format: 'openvision.workflow', format_version: 5, name: 'Empty', nodes: {} }));
const dataset = file('plates');
const answers = file('answers.json');
const answer = (...values) => writeFileSync(answers, JSON.stringify(values));
answer();

/** What `ov` says of the dataset: never what the page shows. */
function ov(...args) {
  const run = spawnSync(OV, [...args, '--json'], { encoding: 'utf8', maxBuffer: 1 << 26 });
  if (run.status === 2 || run.status === null) throw new Error(`ov ${args.join(' ')}: ${run.stderr}`);
  return JSON.parse(run.stdout);
}
const sample = (id, ...more) => ov('data', 'show', dataset, id, ...more);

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
const near = (a, b, tolerance) => Math.abs(a - b) <= tolerance;
const tid = (id) => `[data-testid="${id}"]`;
const tile = (id) => `[data-testid="data-sample"][data-sample="${id}"]`;
const q = (id) => `document.querySelector(${JSON.stringify(tid(id))})`;
let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const text = (id) => page.evaluate(`(${q(id)}?.innerText ?? '').replace(/\\s+/g, ' ').trim()`);
  const there = (id, waitMs = 20_000) => page.waitFor(`${q(id)} !== null`, id, waitMs);
  const click = async (id) => {
    await page.waitFor(`${q(id)} !== null && !${q(id)}.disabled`, `${id} to be usable`, 20_000);
    await page.click(tid(id));
  };
  /** Takes a shape of the class: the one on the button, or one of the others. */
  const shape = async (id) => {
    if (!(await page.evaluate(`${q('tool-' + id)} !== null`))) await click('tool-shapes');
    await click(`tool-${id}`);
  };
  const has = (id, wanted, waitMs = 30_000) =>
    page.waitFor(`(${q(id)}?.innerText ?? '').replace(/\\s+/g, ' ').includes(${JSON.stringify(wanted)})`, `${id}: ${wanted}`, waitMs);
  const choose = async (id, value) => {
    await there(id);
    await page.evaluate(`(() => { const s = ${q(id)}; s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  };
  const put = async (id, value) => {
    await there(id);
    await page.click(tid(id));
    await page.evaluate(`${q(id)}.select()`);
    await page.send('Input.insertText', { text: value });
  };
  const tab = async (id) => {
    await click(`data-tab-${id}`);
    await page.pause(50);
  };
  /** Opens an option of the group it is folded in. */
  const option = async (group, id) => {
    await there(`options-${group}`);
    if (!(await page.evaluate(`${q(`option-${id}`)} !== null`))) await click(`options-${group}`);
    const row = `${tid(`option-${id}`)} > div > button`;
    await page.waitFor(`document.querySelector('${row}') !== null`, id);
    if (!(await page.evaluate(`document.querySelector('${row}').getAttribute('aria-expanded') === 'true'`))) await page.click(row);
    await page.waitFor(`document.querySelector('${row}').getAttribute('aria-expanded') === 'true'`, `${id} open`);
  };
  const info = () => ov('data', 'info', dataset);
  /** Does something that changes the dataset and waits until it is stored. */
  async function changing(description, act) {
    const before = info().revision;
    await act();
    const end = Date.now() + 20_000;
    while (info().revision === before) {
      if (Date.now() > end) throw new Error(`${description}: nothing was changed; the studio says: ${await text('data-error')}`);
      await page.pause(100);
    }
    // The page asks again for what it shows.
    await page.pause(150);
  }
  const at = async ([x, y]) => {
    await page.waitFor(`${q('data-canvas')}?.dataset.ready === 'true'`, 'the picture');
    const c = await page.evaluate(`(() => { const c = ${q('data-canvas')}, r = c.getBoundingClientRect(); return { left: r.left, top: r.top, scale: +c.dataset.scale, x: +c.dataset.x, y: +c.dataset.y }; })()`);
    return { x: c.left + c.x + x * c.scale, y: c.top + c.y + y * c.scale, scale: c.scale };
  };
  const press = async (point) => {
    const { x, y } = await at(point);
    await page.mouse('mouseMoved', x, y, { buttons: 0 });
    await page.mouse('mousePressed', x, y);
    await page.mouse('mouseReleased', x, y);
  };
  const drag = async (a, b) => page.drag(await at(a), await at(b));
  const open = async (id) => {
    await tab('samples');
    await page.waitFor(`document.querySelector('${tile(id)}') !== null`, id);
    const { x, y } = await page.centre(tile(id));
    for (const clickCount of [1, 2]) {
      await page.mouse('mousePressed', x, y, { clickCount });
      await page.mouse('mouseReleased', x, y, { clickCount });
    }
    await page.waitFor(`${q('annotate-sample')}?.dataset.sample === '${id}'`, `${id} in the editor`);
    await page.waitFor(`${q('data-canvas')}?.dataset.ready === 'true'`, 'the picture');
    await page.pause(200);
  };

  console.log('a dataset, its classes and pictures');
  await click('open-data');
  await there('dataset-studio');
  await put('data-new-name', 'Plates');
  answer(dataset);
  await click('data-create');
  await there('data-setup');
  check(info().header.name === 'Plates', 'a dataset is made in the folder chosen');
  check(await page.evaluate(`${q('data-tab-setup')}.getAttribute('aria-selected') === 'true' && ${q('step-pictures')}.dataset.done === 'false' && ${q('step-classes')}.dataset.done === 'false'`), 'an empty dataset opens on what is missing');
  for (const [name, role] of [['Good', 'label'], ['Bad', 'label'], ['Dirt', 'object'], ['Print', 'region']]) {
    await changing(`class ${name}`, async () => {
      await put('class-new', name);
      await choose('class-role', role);
      await click('class-add');
    });
  }
  for (const [id, acceptance] of [['good', 'accept'], ['bad', 'reject']]) {
    await click(`class-row-${id}`);
    await there('class-acceptance');
    await changing(`acceptance of ${id}`, () => choose('class-acceptance', acceptance));
  }
  const classes = info().header.schema.classes;
  check(classes.map((c) => c.id).join() === 'good,bad,dirt,print', 'four classes, with identifiers made of their names');
  check(classes[0].acceptance === 'accept' && classes[1].acceptance === 'reject', 'what the labels mean for the part is stored');
  await option('dataset', 'fields');
  await changing('a field', async () => {
    await put('field-new', 'Camera');
    await click('field-add');
  });

  answer(file('pictures'));
  await click('import-folder');
  await has('import-source', 'pictures');
  // What it would bring in is looked at by itself.
  await has('import-report', '6 samples');
  check(info().samples === 0, 'a preview imports nothing');
  await click('import-do');
  await page.waitFor(`${q('import-report')}?.dataset.done === 'true'`, 'the import', 30_000);
  check(info().samples === 6, 'six pictures are imported');
  await page.waitFor(`${q('step-pictures')}.dataset.done === 'true' && ${q('step-classes')}.dataset.done === 'true'`, 'both steps done');
  await shot('160-data-import');

  console.log('samples');
  await tab('samples');
  await has('data-total', '6 of 6');
  await page.waitFor(`document.querySelectorAll('${tid('data-sample')} img').length === 6`, 'six small pictures', 30_000);
  const names = ov('data', 'query', dataset).rows.map((s) => [s.id, s.name]);
  const id = (name) => names.find(([, n]) => n.includes(name))[0];
  check(new Set(Object.keys(PICTURES).map(id)).size === 6, 'every picture has a sample');
  await page.click(tile(id('plate_1')));
  await has('data-selected', '1 selected');
  await changing('a value', async () => {
    await put('data-bulk-camera', 'left');
    await page.key('Enter', { keyCode: 13 });
  });
  check(sample(id('plate_1')).metadata.camera === 'left', 'metadata of a sample is stored');
  // The first three to train with, the others to test.
  for (const [first, last, partition] of [['plate_1', 'plate_3', 'train'], ['plate_4', 'plate_6', 'test']]) {
    await page.click(tile(id(first)));
    const { x, y } = await page.centre(tile(id(last)));
    await page.mouse('mousePressed', x, y, { modifiers: 8 });
    await page.mouse('mouseReleased', x, y, { modifiers: 8 });
    await has('data-selected', '3 selected');
    await changing(partition, () => choose('data-bulk-partition', partition));
  }
  const groups = ov('data', 'query', dataset, '--group-by', 'partition').groups;
  check(['train', 'test'].every((p) => groups.find((g) => g.value === p)?.samples === 3), 'a range of samples goes into a partition at once');
  await choose('data-filter-kind', 'partition');
  await choose('data-filter-partition', 'test');
  await click('data-filter-add');
  await has('data-total', '3 of 6');
  check(true, 'the filter finds the samples of a partition');
  await shot('161-data-samples');
  await page.click(`${tid('data-condition')} button`);
  await has('data-total', '6 of 6');

  console.log('labels by key');
  await tab('label');
  const front = () => page.evaluate(`${q('label-one')}?.dataset.sample ?? null`);
  await page.waitFor(`document.querySelector('${tile(id('plate_1'))}') !== null`, 'the pictures');
  await page.click(tile(id('plate_1')));
  await page.waitFor(`${q('label-one')}?.dataset.sample === '${id('plate_1')}'`, 'the picture in front');
  await changing('a label by key', () => page.key('1', { keyCode: 49 }));
  check((sample(id('plate_1')).annotations ?? []).some((a) => a.class === 'good' && a.state === 'accepted'), 'a key says what the picture is');
  const following = await front();
  check(following !== id('plate_1') && (sample(following).annotations ?? []).length === 0, 'the next without a label is in front by itself');
  await changing('taking it back', () => click('data-undo'));
  check((sample(id('plate_1')).annotations ?? []).length === 0, 'one undo takes it back');

  console.log('annotating');
  await open(id('plate_1'));
  await changing('a label', () => click('label-bad'));
  await click('class-dirt');
  await shape('std.rectangle');
  await changing('a rectangle', () => drag([20, 20], [40, 34]));
  // A sample nothing is said of has no list.
  const drawn = (name, cls) => (sample(id(name)).annotations ?? []).filter((a) => a.class === cls && a.geometry);
  let [box] = drawn('plate_1', 'dirt');
  const size = (b) => [b.geometry.value.width, b.geometry.value.height];
  // Input arrives in whole screen pixels.
  const pixel = 1 / (await at([0, 0])).scale + 0.01;
  check(box.geometry.type === 'std.rectangle' && near(size(box)[0], 20, 2 * pixel) && near(size(box)[1], 14, 2 * pixel), 'a rectangle drawn is stored in pixels of the image');
  check(box.source === 'human' && box.state !== 'accepted', 'a person made it, and nobody has reviewed it');
  await click('tool-select');
  await click(`annotation-${box.id}`);
  const [width] = size(box);
  await changing('its corner', () => drag([40, 34], [44, 36]));
  [box] = drawn('plate_1', 'dirt');
  // As in the image viewer, a rectangle is resized about its centre (30, 27):
  // twice the distance of the corner from it, 2 · 14 by 2 · 9.
  check(near(size(box)[0], 28, 4 * pixel) && near(size(box)[1], 18, 4 * pixel), `its corner follows the handle: ${size(box)}`);
  const changed = size(box)[0];
  await changing('undo', () => click('data-undo'));
  check(size(drawn('plate_1', 'dirt')[0])[0] === width, 'undo takes the change back');
  await changing('redo', () => click('data-redo'));
  check(size(drawn('plate_1', 'dirt')[0])[0] === changed, 'redo makes it again');

  await shape('std.polygon');
  for (const p of [[100, 20], [130, 20], [130, 50]]) {
    await press(p);
    await page.pause(60);
  }
  await changing('a polygon', () => page.key('Enter', { keyCode: 13, text: '\r' }));
  const polygon = drawn('plate_1', 'dirt').find((a) => a.geometry.type === 'std.polygon');
  check(polygon !== undefined, 'a polygon clicked point by point is stored');

  await click('class-print');
  await click('tool-brush');
  await put('brush-radius', '5');
  await changing('an area', () => drag([40, 90], [80, 90]));
  const painted = drawn('plate_1', 'print')[0];
  check(painted.geometry.type === 'std.mask', 'what is painted is an area');
  await click(`annotation-${painted.id}`);
  await click('tool-eraser');
  await changing('erasing', () => drag([60, 80], [60, 100]));
  const erased = drawn('plate_1', 'print')[0];
  check(erased.id === painted.id && JSON.stringify(erased.geometry) !== JSON.stringify(painted.geometry), 'the eraser changes the same area');
  await shot('162-data-annotate');

  console.log('suggestions');
  const become = async (port, value, cls) => {
    const scope = q(`workflow-output-${port}`);
    const set = async (label, v) => {
      const select = `${scope}?.querySelector('select[aria-label="${label}"]')`;
      await page.waitFor(`(${select} ?? null) !== null`, label);
      await page.evaluate(`(() => { const s = ${select}; s.value = ${JSON.stringify(v)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
    };
    await set(`Target of ${port}`, value);
    await set(`Class of ${port}`, cls);
  };
  // It runs on what is selected: the editor left one sample selected.
  await tab('samples');
  await click('data-select-all');
  await has('data-selected', '6 selected');
  await tab('label');
  await has('data-selected', '6 selected');
  await click('suggest');
  await there('source-alike');
  answer(file('find.ovflow.json'));
  await click('source-file');
  // Two classes could be what it finds: that is for a person to say.
  await there('workflow-output-blobs');
  check(true, 'what the workflow finds could be of two classes, so it is asked');
  await become('blobs', 'annotations', 'dirt');
  const before = info().revision;
  await click('propose-try');
  await has('label-preview', '4 suggestions on 3 of 6 pictures');
  await has('label-preview', 'Nothing is stored yet');
  check(info().revision === before, 'trying a workflow stores nothing');
  await option('suggest', 'suggest-preview');
  await has('proposal-counts', '4 annotations on 3 of 6 samples');
  await changing('the suggestions', () => click('label-preview-store'));
  const proposed = drawn('plate_2', 'dirt');
  check(proposed.length === 2 && proposed.every((a) => a.state === 'proposed' && a.source === 'classical'), 'its findings are proposals, not truth');
  check(proposed[0].provenance?.resources?.some((r) => r.checksum), 'they say by checksum which workflow they are from');
  await open(id('plate_2'));
  await click(`annotation-${proposed[0].id}`);
  await changing('accepting', () => click('review-accepted'));
  await click(`annotation-${proposed[1].id}`);
  await changing('rejecting', () => click('review-rejected'));
  const reviewed = Object.fromEntries(drawn('plate_2', 'dirt').map((a) => [a.id, a.state]));
  check(reviewed[proposed[0].id] === 'accepted' && reviewed[proposed[1].id] === 'rejected', 'a person accepts one and rejects the other');
  await shot('163-data-proposals');

  // The workflow finds nothing on the dark one; a person boxes it in.
  await open(id('plate_5'));
  check(drawn('plate_5', 'dirt').length === 0, 'nothing is proposed where the workflow is blind');
  await page.evaluate(`[...document.querySelectorAll('summary')].find((s) => s.innerText.includes('Assisting workflow')).click()`);
  answer(file('in_box.ovflow.json'));
  await click('workflow-pick');
  await has('workflow-name', 'Bright in the box');
  await become('mask', 'annotations', 'print');
  await click('class-print');
  await click('tool-assist-box');
  // What the picture says from the moment the box is let go: the box, and that it waits for its answer.
  await page.evaluate(`(() => {
    const canvas = ${q('data-canvas')};
    window.__ovPending = [];
    new MutationObserver(() => window.__ovPending.push({ pending: canvas.dataset.pending ?? null, prompts: canvas.dataset.prompts ?? null, found: ${q('assist-found')} !== null }))
      .observe(canvas, { attributes: true, attributeFilter: ['data-pending', 'data-prompts'] });
  })()`);
  await drag([100, 20], [140, 60]);
  await there('assist-accept');
  const seen = await page.evaluate('window.__ovPending');
  const waiting = seen.find((s) => s.pending === 'true');
  check(waiting && waiting.prompts === '1' && !waiting.found, `the box is shown waiting before the answer (${JSON.stringify(seen)})`);
  await page.waitFor(`${q('data-canvas')}.dataset.pending === undefined && ${q('assist-found')}?.dataset.fresh === 'true'`, 'the answer to this box');
  check(true, 'the answer shown is the one to this box, and it no longer waits');
  check(drawn('plate_5', 'print').length === 0, 'what is found in the box is only shown');
  await changing('keeping it', () => click('assist-accept'));
  check(drawn('plate_5', 'print')[0]?.geometry.type === 'std.mask', 'what is kept is stored as an area');
  await changing('taking it back', () => click('data-undo'));
  await click('class-dirt');
  await shape('std.rectangle');
  await changing('what it is', () => drag([110, 30], [130, 50]));
  await click(`annotation-${drawn('plate_5', 'dirt')[0].id}`);
  await changing('reviewing', () => click('review-accepted'));
  await open(id('plate_4'));
  await click(`annotation-${drawn('plate_4', 'dirt')[0].id}`);
  await changing('reviewing', () => click('review-accepted'));

  console.log('check');
  const untouched = info().revision;
  await tab('check');
  await page.waitFor(`/looked for/.test(${q('check-health')}?.innerText ?? '') && !${q('check-again')}.disabled`, 'the report that fills itself', 60_000);
  check(info().revision === untouched, 'the report fills itself and changes nothing');
  const listed = await page.evaluate(`[...document.querySelectorAll('[data-testid^="finding-"][data-level]')].filter((c) => c.dataset.level !== 'info').length`);
  check((await text('data-waits-check')) === (listed === 0 ? '' : String(listed)), `the tab counts what the report lists (${listed})`);
  await option('check', 'check-check');
  await there('check-counts');
  check(true, 'a check in full is an option of it');
  await option('check', 'check-duplicates');
  await there('duplicate-count');
  check(await page.evaluate(`${q('check-counts')} === null`), 'one option is open at a time');
  await shot('164-data-check');

  console.log('a version');
  await click('data-freeze');
  await put('data-freeze-message', 'first');
  await click('data-freeze-do');
  await page.waitFor(`[...${q('data-version')}.options].some((o) => o.value === 'v0001')`, 'the version', 30_000);
  const verified = ov('data', 'verify', dataset, '--version', 'v0001');
  check(verified.problem_count === 0 && verified.images === 6, 'the files of the version are what it says');
  const known = JSON.stringify(sample(id('plate_1')).annotations);
  check(known === JSON.stringify(sample(id('plate_1'), '--version', 'v0001').annotations), 'it holds what the draft held');
  await click('data-close');
  answer(dataset);
  await click('data-open');
  await has('data-total', '6 of 6');
  await open(id('plate_1'));
  await there(`annotation-${box.id}`);
  check(known === JSON.stringify(sample(id('plate_1')).annotations), 'opened again, the annotations are as they were');

  console.log('an evaluation');
  await tab('evaluate');
  await click('study-new');
  await there('study-form');
  await put('study-name', 'Bright things');
  await choose('study-version', 'v0001');
  await choose('study-partition', 'test');
  answer(file('find.ovflow.json'));
  await click('workflow-pick');
  await has('workflow-name', 'Bright things');
  await become('blobs', 'annotations', 'dirt');
  await put('study-score', 'count');
  await click('gate-add');
  await put('gate-metric', 'objects.recall');
  await put('gate-minimum', '0.9');
  await click('study-start');
  await page.waitFor(`${q('study')}?.dataset.status === 'completed'`, 'the study to end', 60_000);
  const { summary } = ov('eval', 'show', dataset, 'e0001');
  const metric = (name) => summary.levels[0].metrics.find((m) => m.id === name);
  // Two things on the three pictures of the partition; one is too dark.
  check(metric('objects.recall').value.value === 0.5 && metric('objects.recall').counts.join() === '1,2', 'half of what is there is found');
  check(metric('objects.precision').value.value === 1, 'what is found is there');
  await has('study-metrics-table', '1 / 2');
  // The requirement asks for 30 independent cases by default; there are 2.
  check(summary.gates[0].verdict === 'insufficient_evidence' && (await text('study-gates')).includes('Insufficient evidence'), 'two cases are too few to decide a requirement, and the studio says so');
  await shot('164-data-study');
  await click('study-tab-results');
  await choose('results-filter', 'missed');
  await has('results-total', '1 results');
  await click(`result-${id('plate_5')}`);
  await has('result-detail', '0 detected, 1 missed');
  await page.waitFor(`${q('result-canvas')}?.dataset.ready === 'true'`, 'the picture of the result');
  check(true, 'the failed sample is shown with what is known of it');
  await shot('165-data-result');

  console.log('readings');
  const readings = [];
  for (let part = 1; part <= 5; part++)
    for (const [operator, offset] of [['A', 0], ['B', 0.02]])
      for (let trial = 1; trial <= 3; trial++) readings.push({ part, operator, trial, value: 10 + part * 0.1 + offset + ((part * 7 + trial * 5) % 4) * 0.01 });
  await click('study-table');
  await there('measure-csv');
  await page.click(tid('measure-csv'));
  await page.send('Input.insertText', { text: ['part,operator,trial,measured', ...readings.map((r) => `${r.part},${r.operator},${r.trial},${r.value}`)].join('\n') });
  await click('measure-run');
  await there('gauge-components');
  // An operator adds the same to every part, so there is no interaction:
  // its 4 degrees of freedom join the 20 of the repetitions.
  let squares = 0;
  for (let part = 1; part <= 5; part++)
    for (const operator of ['A', 'B']) {
      const list = readings.filter((r) => r.part === part && r.operator === operator).map((r) => r.value);
      const mean = list.reduce((s, v) => s + v, 0) / list.length;
      squares += list.reduce((s, v) => s + (v - mean) ** 2, 0);
    }
  const expected = Math.sqrt(squares / 24);
  const row = await page.evaluate(`[...${q('gauge-components')}.querySelectorAll('tr')].map((r) => [...r.cells].map((c) => c.innerText.trim())).find((r) => r[0] === 'repeatability')`);
  check(near(Number(row[1].split(' ')[0]), expected, expected * 0.005), `the repeatability is ${expected.toPrecision(4)}, as computed here`);
  check((await page.evaluate(`document.querySelectorAll('${tid('measure-report')} svg').length`)) > 0, 'plots of the readings are drawn');
  await shot('166-data-measurement');
  check((await text('data-error')) === '', 'the studio reports no problem');

  if (!PROMPTS) return;
  /** The pixels of an area: run lengths as signed numbers of 5-bit digits. */
  const pixels = ({ value: { x, y, width, runs } }) => {
    const set = new Set();
    let [value, scale, at, on] = [0, 1, 0, false];
    for (const c of runs) {
      const digit = c.charCodeAt(0) - 48;
      value += (digit & 31) * scale;
      scale *= 32;
      if (digit & 32) continue;
      if (on) for (let k = at; k < at + value; k++) set.add((y + Math.floor(k / width)) * W + x + (k % width));
      [value, scale, at, on] = [0, 1, at + value, !on];
    }
    return set;
  };
  const overlap = (set, things) => {
    const truth = new Set(things.flatMap(([x, y, w, h]) => Array.from({ length: w * h }, (_, k) => (y + Math.floor(k / w)) * W + x + (k % w))));
    const both = [...set].filter((p) => truth.has(p)).length;
    return both / (set.size + truth.size - both);
  };
  const answered = async (act) => {
    await act();
    await page.pause(100);
    await page.waitFor(`${q('assist-accept')} !== null && ${q('assist-busy')} === null`, 'the area found', 180_000);
  };
  const beside = async (point) => {
    const { x, y } = await at(point);
    await page.mouse('mousePressed', x, y, { modifiers: 1 });
    await page.mouse('mouseReleased', x, y, { modifiers: 1 });
  };
  async function pointing(what, workflow, name, things, trained, picture) {
    console.log(what);
    await open(id('plate_2'));
    await page.evaluate(`[...document.querySelectorAll('summary')].find((s) => s.innerText.includes('Assisting workflow')).click()`);
    answer(workflow);
    await click('workflow-pick');
    await has('workflow-name', name);
    await become('mask', 'annotations', 'print');
    await click('class-print');
    await click('tool-assist');
    const known = drawn('plate_2', 'print').length;
    await answered(() => press([32, 28]));
    check(drawn('plate_2', 'print').length === known, 'what is found at the point is only shown');
    await shot(picture);
    if (trained) {
      // The second part as well, then taken away again: a correction.
      await answered(() => press([110, 80]));
      await page.key('Escape', { keyCode: 27 });
      await page.waitFor(`${q('assist-accept')} === null`, 'the suggestion to be given up');
      await answered(() => press([32, 28]));
      await answered(() => beside([110, 80]));
      await answered(() => click('assist-refine'));
      await shot(`${picture}-refined`);
    }
    await changing('keeping it', () => click('assist-accept'));
    const kept = drawn('plate_2', 'print').at(-1);
    check(kept.state === 'proposed' && kept.source === 'model', 'what is kept is a proposal of a model');
    check(kept.provenance.resources.some((r) => r.name.endsWith('.onnx') && r.checksum.startsWith('sha256:')), 'it says which model by its checksum');
    const share = overlap(pixels(kept.geometry), things);
    check(share >= 0.95, `it covers what is on the picture: overlap ${share.toFixed(3)}`);
    await click('tool-select');
    await click(`annotation-${kept.id}`);
    await changing('confirming it', () => click('review-accepted'));
    await click('data-close');
    answer(dataset);
    await click('data-open');
    await has('data-total', '6 of 6');
    await open(id('plate_2'));
    await there(`annotation-${kept.id}`);
    const again = drawn('plate_2', 'print').find((a) => a.id === kept.id);
    check(again.state === 'accepted' && JSON.stringify(again.geometry) === JSON.stringify(kept.geometry), 'opened again, the confirmed area is the same');
    await shot(`${picture}-reopened`);
    check((await text('data-error')) === '', 'the studio reports no problem');
  }
  // The constructed model finds everything as bright as the point: both parts.
  await pointing('pointing, with a constructed model', join(root, 'examples/onnx-inference/segment_at_points.ovflow.json'), 'Segment at Points (constructed segmenter)', PICTURES.plate_2, false, '167-data-point-constructed');
  if (existsSync(join(root, 'fixtures/pretrained/cache/mobilesam/sam_mask_decoder_single.onnx')))
    await pointing('pointing, with MobileSAM, a trained model', join(root, 'fixtures/pretrained/workflows/segment_mobilesam.ovflow.json'), 'Segment with MobileSAM', [PICTURES.plate_2[0]], true, '168-data-point-mobilesam');
  else console.log('not run: pointing with a trained model (fixtures/pretrained/fetch.mjs mobilesam)');
}

let failed = false;
try {
  await main();
  console.log(`\n${passed} checks passed`);
} catch (error) {
  failed = true;
  console.error(`\n${error.stack ?? error}`);
  try {
    writeFileSync(join(output, 'dataset-studio-failed.png'), await page.screenshot());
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
