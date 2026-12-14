// End-to-end scenario: pattern authoring and industrial localisation in
// the built application, on examples/industrial-localization (M6-F,
// ADR 0041). Not part of `pnpm e2e`: it needs a build with OpenCV.
//
// 1. Authoring: the training workflow (train_bracket.ovflow.json) runs and
//    publishes the bracket's model with the checksum the CLI gives; the
//    training region, a configuration variable, is dragged larger in the
//    image with real mouse input; the next run trains a different model
//    (other checksum, larger region) and saving writes the new region.
//    "Save as file" in the inspector saves the retrained model
//    (`bracket_large.ovpattern.json`, ADR 0042); `ov resource inspect`
//    reads it back with the checksum the application shows.
// 2. Localisation: the inspection workflow loads the committed model, finds
//    the bracket in rotated.pgm and gives the position, angle and outcome
//    that `ov run --json` gives for the same image, and the match is drawn
//    over the image as an overlay layer.
// 3. Reuse after reopening: the application is started again on the
//    localisation workflow; "Use a saved file" adds the loader of the saved
//    model (checked first) without training, and with `model_path` set to
//    that file the run gives what `ov run` gives with the same file.
// 4. Cross-view: `inspect_matches.ovflow.json` finds two brackets in
//    `two_brackets.pgm`. The model's template (frame `bracket`) beside the
//    searched image (frame `image`, another acquisition) is not linked
//    until the person chooses a match (`ambiguous-placement`); through the
//    chosen one, the template's origin under the pointer is the crosshair at
//    that match, as `ov run` finds it.
//
// Windows only (WebView2). With OpenCV (docs/opencv.md):
//
//   . native/opencv/env.sh
//   pnpm tauri build --debug --no-bundle --features opencv
//   cargo build -p ov-cli --features opencv
//   node e2e/localization.mjs

import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { near, viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const OV = exe('ov');
const PORT = Number(process.env.OV_E2E_PORT ?? 9373);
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

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-localization-'));
// Scripted answers to the file dialogs, in order (`e2e_dialog_answer`).
const answers = join(work, 'dialog-answers.json');
const answer = (...values) => writeFileSync(answers, JSON.stringify(values));
answer();
cpSync(join(root, 'examples', 'industrial-localization'), work, { recursive: true });
mkdirSync(output, { recursive: true });

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}
const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const tid = (id) => `[data-testid="${id}"]`;
const value = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(2)`)}?.innerText.trim() ?? '')`;

/** The CLI's answer for the same workflow and inputs (`ov run --json`). */
function cli(workflow, inputs) {
  const args = ['run', join(work, workflow), '--json'];
  for (const [k, v] of Object.entries(inputs)) args.push('--input', `${k}=${v}`);
  const result = spawnSync(OV, args, { encoding: 'utf8' });
  const report = JSON.parse(result.stdout);
  if (report.status !== 'completed') {
    throw new Error(`FAILED: \`ov run\` did not complete (is ov built with --features opencv?): ${result.stdout.slice(0, 400)}`);
  }
  return report.outputs;
}

/** Starts the application on `workflow` and connects to it. */
async function launch(workflow, port) {
  const app = spawn(APP, [join(work, workflow)], {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: join(work, `webview-${port}`),
      OV_E2E_DEVTOOLS_PORT: String(port),
      OV_E2E_DIALOG_ANSWERS: answers,
    },
    stdio: 'ignore',
  });
  const page = await connect(port);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface', 30_000);
  return { app, page };
}

async function runOnce(page, expected = 'completed') {
  // Counted: two runs may take the same time and read the same.
  const before = await page.evaluate(`${q(tid('status-bar'))}.dataset.runs`);
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(
    `(() => { const s = ${text(tid('status-bar'))}; return ${q(tid('status-bar'))}.dataset.runs !== ${JSON.stringify(before)} && s.includes('Last run: ${expected}'); })()`,
    `a ${expected} run`,
    60_000,
  );
}

async function showResults(page) {
  for (let attempt = 0; attempt < 5; attempt++) {
    await page.click(tid('tab-results'));
    if (await page.evaluate(`${q(tid('tab-results'))}?.getAttribute('aria-selected') === 'true'`)) return;
  }
}

async function authoring() {
  console.log('authoring: train the bracket pattern and change its region in the image');
  const model = cli('train_bracket.ovflow.json', {}).model.value;
  const expected = Object.fromEntries(model.fields.map((f) => [f.name, f.value]));
  const { app, page } = await launch('train_bracket.ovflow.json', PORT);
  try {
    const viewer = viewerTools(page);
    await page.waitFor(`${text(tid('status-bar'))}.includes('0 errors')`, 'the training workflow to be valid');
    await runOnce(page);
    await showResults(page);
    await page.waitFor(`${value('model')} !== ''`, 'the model in the results');
    const shown = await page.evaluate(value('model'));
    check(shown.includes(expected.checksum), `the trained model has the checksum the CLI gives (${expected.checksum})`);

    await page.click(tid('edit-variable-in-image-training_region'));
    let v = await viewer.settled('the handles of the training region', `v.editing?.label === 'variable training_region' && v.handles.length > 0`);
    check(v.image.width === 260 && v.image.height === 220, 'the region is edited over the 260×220 reference image');
    const corner = viewer.handle(v, 'corner');
    check(near(corner.x, 158, 1e-6) && near(corner.y, 138, 1e-6), `the corner handle is where the region (76 × 76 at (120, 100)) puts it (${corner.x}, ${corner.y})`);
    v = await viewer.dragHandle('corner', 166, 146, 'the enlarged training region');
    writeFileSync(join(output, '92-pattern-region.png'), await page.screenshot());

    await runOnce(page);
    await showResults(page);
    await page.waitFor(`!${value('model')}.includes(${JSON.stringify(expected.checksum)})`, 'a model with another checksum');
    const retrained = await page.evaluate(value('model'));
    const width = Number((retrained.match(/width\s+([0-9.]+)/) ?? [])[1]);
    check(near(width, 92, 2) && /image 92×92 gray8/.test(retrained), `the next run trains on the larger region: width ${width}, a 92×92 template (shown: ${retrained.replace(/\s+/g, ' ').slice(0, 300)})`);

    await page.click('[aria-label="Save"]');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save');
    const saved = JSON.parse(readFileSync(join(work, 'train_bracket.ovflow.json'), 'utf8'));
    const region = saved.variables.training_region.value;
    check(near(region.width, 92, 2) && near(region.height, 92, 2), `the saved workflow holds the edited region (${region.width} × ${region.height})`);
    check(saved.nodes.train.inputs.region.variable === 'training_region', 'training still reads the variable');

    console.log('save the retrained model as a file');
    const checksum = (retrained.match(/checksum\s+"([0-9a-f]{16})"/) ?? [])[1];
    await page.click(`${tid('node-train')} .truncate`);
    await page.waitFor(`${q(tid('export-model'))} !== null`, 'Save as file on the model output');
    const target = join(work, 'bracket_large.ovpattern.json');
    answer(target);
    await page.click(tid('export-model'));
    await page.waitFor(`${q(tid('resource-saved'))} !== null`, 'the saved files to be reported', 30_000);
    const reported = await page.evaluate(text(tid('resource-saved')));
    check(reported.includes('bracket_large.ovpattern.json') && reported.includes(checksum), `the inspector says what it saved (${reported.trim()})`);
    check(existsSync(target) && existsSync(join(work, 'bracket_large.template.png')), 'the model file and its template are written');
    const inspected = JSON.parse(spawnSync(OV, ['resource', 'inspect', target, '--json'], { encoding: 'utf8' }).stdout);
    check(inspected.summary?.checksum === checksum && inspected.summary?.details?.template === '92×92 gray8', `\`ov resource inspect\` reads it back: checksum ${inspected.summary?.checksum}, template ${inspected.summary?.details?.template}`);
    writeFileSync(join(output, '94-pattern-saved.png'), await page.screenshot());
  } finally {
    page.close();
    app.kill();
  }
}

async function localisation() {
  console.log('localisation: find the bracket in rotated.pgm with the saved model');
  const expected = cli('industrial_localization.ovflow.json', { image_path: 'rotated.pgm' });
  const { app, page } = await launch('industrial_localization.ovflow.json', PORT + 1);
  try {
    const viewer = viewerTools(page);
    await page.waitFor(`${text(tid('status-bar'))}.includes('0 errors')`, 'the inspection workflow to be valid');
    await page.fill('[aria-label="Run value of image_path"]', 'rotated.pgm');
    await runOnce(page);
    await showResults(page);
    await page.waitFor(`${value('outcome')} !== ''`, 'the outcome');
    check((await page.evaluate(value('outcome'))).includes('good'), 'the outcome is good, as in the CLI');
    for (const id of ['x', 'y', 'angle', 'score']) {
      const shown = Number.parseFloat(await page.evaluate(value(id)));
      const cli = expected[id].value;
      check(near(shown, cli, 1e-6 * Math.max(1, Math.abs(cli))), `${id} is ${shown}, as \`ov run\` gives (${cli})`);
    }
    check(near(expected.x.value, 241.6, 0.5) && near(expected.angle.value, 33, 1), 'and that is the true pose within 0.5 px and 1°');
    await page.evaluate(`(() => {
      const select = document.querySelector('[data-testid="image-viewer"] select[aria-label="Image output"]');
      const option = [...select.options].find((o) => o.value === 'load:image');
      if (option && select.value !== option.value) {
        select.value = option.value;
        select.dispatchEvent(new Event('change', { bubbles: true }));
      }
    })()`);
    await page.click(`${tid('node-find')} .truncate`);
    await page.waitFor(
      `${q(tid('inspector'))}?.dataset.node === 'find' && document.querySelector('[data-testid^="overlay-toggle-"]') !== null`,
      'the overlay toggles of the find node in the inspector',
    );
    const toggles = await page.evaluate(`[...document.querySelectorAll('[data-testid^="overlay-toggle-"]')].map((e) => e.dataset.testid).join(',')`);
    check(toggles.includes('overlay-toggle-matches'), `the find node offers its matches as an overlay (${toggles})`);
    await page.click(tid('overlay-toggle-matches'));
    const v = await viewer.settled('the match drawn over the image', `v.layers.some((l) => l.key.includes('find') && l.overlays >= 1)`);
    check(v.image.frame === 'image' && v.image.width === 400, 'the match is drawn over the inspected 400×300 image');
    writeFileSync(join(output, '93-localisation.png'), await page.screenshot());
  } finally {
    page.close();
    app.kill();
  }
}

async function reuse() {
  console.log('reuse: reopen, use the saved model file, match without training');
  const saved = 'bracket_large.ovpattern.json';
  const expected = cli('industrial_localization.ovflow.json', { image_path: 'rotated.pgm', model_path: saved });
  const { app, page } = await launch('industrial_localization.ovflow.json', PORT + 2);
  try {
    await page.waitFor(`${text(tid('status-bar'))}.includes('0 errors')`, 'the inspection workflow to be valid');
    answer(join(work, saved));
    await page.click(tid('use-resource-file'));
    await page.waitFor(`${q(tid('node-bracket_large_model'))} !== null || ${q(tid('node-bracket_model'))} !== null`, 'the loader node of the saved file', 30_000);
    const loader = (await page.evaluate(`${q(tid('node-bracket_model'))} !== null`)) ? 'bracket_model' : 'bracket_large_model';
    check(true, `"Add resource from file" adds its loader node (${loader}), selected`);
    const file = JSON.parse(readFileSync(join(work, 'industrial_localization.ovflow.json'), 'utf8'));
    check(!file.nodes[loader], 'nothing is written until the workflow is saved');
    await page.fill('[aria-label="Run value of image_path"]', 'rotated.pgm');
    await page.fill('[aria-label="Run value of model_path"]', saved);
    await runOnce(page);
    await showResults(page);
    await page.waitFor(`${value('outcome')} !== ''`, 'the outcome');
    for (const id of ['x', 'y', 'angle', 'score']) {
      const shown = Number.parseFloat(await page.evaluate(value(id)));
      const cli = expected[id].value;
      check(near(shown, cli, 1e-6 * Math.max(1, Math.abs(cli))), `with the saved model, ${id} is ${shown}, as \`ov run\` gives with the same file (${cli})`);
    }
    check(near(expected.x.value, 241.6, 0.5) && near(expected.angle.value, 33, 1), 'the saved model still finds the true pose within 0.5 px and 1°');
    await page.click(`${tid(`node-${loader}`)} .truncate`);
    await page.waitFor(`${q(tid('inspector'))}?.dataset.type === 'std.pattern.load'`, 'the loader in the inspector');
    const shownModel = await page.evaluate(text(tid('inspector')));
    check(/92×92 gray8/.test(shownModel), 'the added loader node loads the saved 92×92 model');
    writeFileSync(join(output, '95-pattern-reused.png'), await page.screenshot());
  } finally {
    page.close();
    app.kill();
  }
}

async function views() {
  console.log('views: the template beside the searched image, linked through a chosen match');
  const expected = cli('inspect_matches.ovflow.json', {}).matches.value.items;
  const where = (i) => Object.fromEntries(expected[i].fields.find((f) => f.name === 'position').value.fields.map((f) => [f.name, f.value]));
  const { app, page } = await launch('inspect_matches.ovflow.json', PORT + 3);
  try {
    const viewer = viewerTools(page);
    const VIEWERS = `(window.__openvisionTest?.viewers() ?? [])`;
    const pane = (n) => `document.querySelectorAll('[data-testid="image-viewer"]')[${n}]`;
    const of = async (which) => JSON.parse(await page.evaluate(`JSON.stringify(${VIEWERS}.find((v) => v.pane === '${which}') ?? null)`));
    const settled = async (which, condition, description) => {
      await page.waitFor(`(() => { const v = ${VIEWERS}.find((v) => v.pane === '${which}'); return !!(v && v.ready && v.drawn && (${condition})); })()`, description, 30_000);
      return of(which);
    };
    const select = (scope, label, value) =>
      page.evaluate(`(() => {
        const select = ${scope}.querySelector('select[aria-label="${label}"]');
        const option = select && [...select.options].find((o) => o.value === ${JSON.stringify(value)});
        if (!option) return false;
        select.value = option.value;
        select.dispatchEvent(new Event('change', { bubbles: true }));
        return true;
      })()`);
    const hover = async ({ x, y }) => {
      await page.mouse('mouseMoved', x + 1, y, { buttons: 0 });
      await page.mouse('mouseMoved', x, y, { buttons: 0 });
    };
    await page.waitFor(`${text(tid('status-bar'))}.includes('0 errors')`, 'the workflow to be valid');
    await runOnce(page);
    check(expected.length === 2, `\`ov run\` finds both brackets (${expected.length} matches)`);
    check(await select(pane(0), 'Image output', 'template:template'), 'the template is offered as an image of the run');
    let p = await settled('primary', `v.image?.node === 'template'`, 'the template in the main pane');
    check(p.image.frame === 'bracket', `the template is shown in the model's frame (${p.image.frame})`);
    await page.evaluate(`(() => { const b = ${pane(0)}.querySelector('[aria-label="Compare"]'); b.setAttribute('data-e2e-target', '1'); })()`);
    await page.click('[data-e2e-target="1"]');
    await page.waitFor(`${pane(1)} !== undefined`, 'the comparison pane');
    await select(pane(1), 'Image output', 'load:image');
    let c = await settled('compare', `v.image?.node === 'load' && v.link !== null`, 'the searched image beside it');
    check(c.link.problem === 'ambiguous-placement' && !c.link.following, `two matches relate them differently: not linked (${c.link.problem}), views do not follow`);
    check(c.link.choices.includes('find.matches[0]') && c.link.choices.includes('find.matches[1]'), `the person chooses among ${c.link.choices.join(', ')}`);
    const status = await page.evaluate(text(tid('link-status')));
    check(status.includes('Not linked') && status.includes('2 different ways'), `the pane says so: "${status.trim().slice(0, 120)}"`);
    writeFileSync(join(output, '96-pattern-views-ambiguous.png'), await page.screenshot());

    for (const index of [1, 0]) {
      check(await select(pane(1), 'Relate images through', `find.matches[${index}]`), `match ${index} is chosen`);
      c = await settled('compare', `v.link?.via === 'find.matches[${index}]' && v.link.following`, `the panes linked through match ${index}`);
      check(c.link.kind === 'placed', `linked through find.matches[${index}] (${c.link.exact ? 'exact' : 'centre and scale follow, the image is turned'})`);
      p = await of('primary');
      await hover(viewer.toScreen(p, 0, 0));
      const truth = where(index);
      c = await settled('compare', `v.crosshair !== null && Math.abs(v.crosshair.image[0] - ${truth.x}) < 2`, 'the crosshair at the match');
      check(near(c.crosshair.image[0], truth.x, 0.6) && near(c.crosshair.image[1], truth.y, 0.6), `the template's origin is the crosshair at (${c.crosshair.image.map((n) => n.toFixed(2))}), where match ${index} is (${truth.x.toFixed(2)}, ${truth.y.toFixed(2)})`);
    }
    writeFileSync(join(output, '97-pattern-views-linked.png'), await page.screenshot());
  } finally {
    page.close();
    app.kill();
  }
}

try {
  await authoring();
  await localisation();
  await reuse();
  await views();
  console.log(`\n${passed} checks passed`);
} catch (failure) {
  console.error(failure.message);
  console.error(`(${passed} checks passed before the failure)`);
  process.exitCode = 1;
}
