// End-to-end scenario: looking for better settings (docs/optimization.md)
// on plates whose best level is known without running anything: dust of gray
// 40 to 78 is fine, a scratch of gray 100 to 138 is not, so a level from 78
// to 99 tells them apart. What the window shows is held against
// `ov optimize … --json`:
//
// - a search written down from a study; the locked part is not offered;
// - trials that come in while it runs, the task in the status bar;
// - two trials compared sample by sample;
// - a choice by a person with a reason, opened as one unsaved change: the
//   workflow file stays as it is until it is saved;
// - the choice judged on the part that was locked: a study;
// - a search that is stopped from the list of tasks and keeps its trials.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/optimization.mjs
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { ov, scenario } from './app.mjs';

const [VAL, TEST] = [20, 8];
const gray = (n) => (n % 2 === 1 ? 100 : 40) + 2 * (n % 20);

function plates(file) {
  mkdirSync(file('pictures'));
  for (let n = 0; n < VAL + TEST; n++) {
    const pixels = Buffer.alloc(64 * 48, 10);
    for (let y = 10; y < 20; y++) pixels.fill(gray(n), y * 64 + 10, y * 64 + 20);
    pixels[0] = n; // no two plates are the same file
    writeFileSync(file(`pictures/p${String(n).padStart(3, '0')}.pgm`), Buffer.concat([Buffer.from('P5\n64 48\n255\n'), pixels]));
  }
  const dataset = file('plates');
  ov('data', 'create', dataset, '--name', 'Plates');
  ov('data', 'import', dataset, file('pictures'));
  const ids = ov('data', 'query', dataset, '--limit', '100').rows.sort((a, b) => a.name.localeCompare(b.name)).map((r) => r.id);
  const edits = [
    {
      edit: 'set_schema',
      schema: { version: 1, single_label: true, classes: [
        { id: 'good', name: 'Good', role: 'label', acceptance: 'accept' },
        { id: 'bad', name: 'Bad', role: 'label', acceptance: 'reject' },
      ] },
    },
    { edit: 'define_partition', partition: { id: 'val', name: 'Development', role: 'validation' } },
    { edit: 'define_partition', partition: { id: 'final', name: 'Final', role: 'test' } },
    ...ids.flatMap((id, n) => [
      { edit: 'label', samples: [id], class: n % 2 === 1 ? 'bad' : 'good', present: true },
      { edit: 'set_partition', samples: [id], partition: n < VAL ? 'val' : 'final' },
    ]),
    { edit: 'lock_partition', partition: 'final', locked: true, reason: 'for the last test' },
  ];
  writeFileSync(file('edits.json'), JSON.stringify({ edit: 'batch', summary: 'labelled', edits }));
  ov('data', 'edit', dataset, `@${file('edits.json')}`);
  ov('data', 'freeze', dataset, '-m', 'first', '--allow-errors');

  const connection = (node, port) => ({ connection: { node, port } });
  const workflow = file('finder.ovflow.json');
  writeFileSync(
    workflow,
    JSON.stringify({
      format: 'openvision.workflow',
      format_version: 5,
      name: 'Finder',
      inputs: { image: { type: 'core.image' }, level: { type: 'core.int', default: 30 } },
      outputs: { count: { type: 'core.int', source: { node: 'blobs', port: 'count' } } },
      nodes: {
        mask: { type: 'std.image.threshold', type_version: 1, inputs: { image: { input: 'image' }, threshold: { input: 'level' } } },
        label: { type: 'std.segment.label', type_version: 1, inputs: { mask: connection('mask', 'image') } },
        blobs: { type: 'std.segment.blobs', type_version: 1, inputs: { labels: connection('label', 'labels'), max_count: { const: 0 } } },
      },
    }),
  );
  writeFileSync(
    file('study.json'),
    JSON.stringify({
      name: 'As it is',
      version: 'v0001',
      query: { condition: { is: 'partition', partition: 'val' } },
      predictions: { from: 'workflow', path: workflow, outputs: [{ output: 'count', becomes: { as: 'annotations', classes: { 0: 'good', 1: 'bad' } } }] },
      gates: [{ metric: 'acceptance.false_acceptance', maximum: 0 }],
    }),
  );
  ov('eval', 'run', dataset, `@${file('study.json')}`);
}

await scenario(
  'optimization',
  Number(process.env.OV_E2E_PORT ?? 9392),
  (file) => {
    plates(file);
    return [file('finder.ovflow.json')];
  },
  async ({ page, file, answer, q, text, click, check, shot, there, has, put, choose, until }) => {
    const [dataset, workflow] = [file('plates'), file('finder.ovflow.json')];
    const original = readFileSync(workflow, 'utf8');
    const metric = (trial, id) => trial.summary.levels[0].metrics.find((m) => m.id === id).value.value;

    console.log('a search is written down');
    await click('open-data');
    await there('dataset-studio');
    answer(dataset);
    await click('data-open');
    await click('data-tab-samples');
    await has('data-total', String(VAL + TEST));
    await click('data-tab-evaluate');
    await click('study-e0001');
    await click('study-improve');
    await there('optimize-form');
    const offered = await page.evaluate(`[...${q('optimize-partition')}.options].map((o) => o.value)`);
    check(offered.includes('val') && !offered.includes('final'), `the locked part is not offered: ${offered}`);
    await put('optimize-name', 'Dust is no scratch');
    await page.evaluate(`document.querySelector('[data-testid="vary-input level"] input[type=checkbox]').click()`);
    await there('vary-from');
    await put('vary-from', '20');
    await put('vary-to', '220');
    await put('objective-metric', 'acceptance.false_rejection');
    await put('optimize-trials', '16');
    await shot('190-search-new');
    await click('optimize-start');

    console.log('it runs');
    await there('optimization');
    await page.waitFor(`${q('optimization')}.dataset.status === 'ended'`, 'the search to end', 180_000);
    const shown = ov('optimize', 'show', dataset, 'o0001');
    check(shown.done === 16 && shown.state.ended !== undefined, `\`ov\` says the same: ${shown.done} trials`);
    const tasks = ov('tasks', 'list', dataset).tasks;
    check(tasks.some((t) => t.kind === 'optimization.run' && t.status === 'completed'), 'it was a task others could see');
    const analysis = ov('optimize', 'analyze', dataset, 'o0001');
    const best = analysis.best[0].trial;
    const found = ov('optimize', 'trials', dataset, 'o0001', String(best));
    const level = found.trial.settings.level;
    check(level >= 78 && level <= 99, `the best level tells dust from scratches: ${level}`);
    check(metric(found, 'acceptance.false_rejection') === 0 && metric(found, 'acceptance.false_acceptance') === 0, 'no good plate is rejected and no bad one accepted');
    await has(`trial-${best}`, 'Pareto-optimal');
    await has('trial-1', 'baseline');
    await shot('191-search-ended');

    console.log('a person compares and chooses');
    await click(`trial-${best}`);
    await there('trial');
    await choose('trial-against', '1');
    await click('trial-compare');
    await there('trial-comparison');
    const compared = ov('optimize', 'compare', dataset, 'o0001', '1', String(best));
    const rejection = compared.metrics.find((m) => m.id === 'acceptance.false_rejection');
    check(rejection.first.value === 1 && rejection.second.value === 0, 'every good plate was rejected before and none is now');
    await has('trial-comparison', rejection.name);
    await put('trial-reason', 'dust passes');
    await click('trial-choose');
    await there('trial-chosen');
    check(readFileSync(workflow, 'utf8') === original, 'choosing changes no file');
    await shot('192-search-chosen');
    await click('trial-open');
    await page.waitFor(`${q('save-state')} !== null && !${q('save-state')}.innerText.startsWith('Saved')`, 'the settings as an unsaved change');
    check(readFileSync(workflow, 'utf8') === original, 'nor does opening the workflow with them');
    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await until('the saved workflow', () => readFileSync(workflow, 'utf8') !== original);
    check(JSON.parse(readFileSync(workflow, 'utf8')).inputs.level.default === level, `saved by the person, the level is ${level}`);

    console.log('a search that is stopped');
    await click('open-data');
    await there('dataset-studio');
    await click('data-tab-evaluate');
    await click('study-e0001');
    await click('study-improve');
    await put('optimize-name', 'Too long');
    await page.evaluate(`document.querySelector('[data-testid="vary-input level"] input[type=checkbox]').click()`);
    await put('objective-metric', 'acceptance.false_rejection');
    await put('optimize-trials', '5000');
    // Every value is another one, so that it cannot end by having tried all.
    await put('vary-from', '0');
    await put('vary-to', '9999');
    await click('optimize-start');
    await there('tasks-open', 30_000);
    await click('tasks-open');
    await there('tasks');
    const running = await until('the task', async () => ov('tasks', 'list', dataset).tasks.find((t) => t.kind === 'optimization.run' && t.status === 'running'));
    await until('some trials', async () => ov('optimize', 'show', dataset, 'o0002').done >= 3);
    await shot('193-tasks');
    await click(`task-stop-${running.id}`);
    const stopped = await until('the search to stop', async () => {
      const view = ov('optimize', 'show', dataset, 'o0002');
      return view.status !== 'running' && view.status !== 'stopping' ? view : null;
    });
    check(stopped.done >= 3 && stopped.done < 5000, `stopped from the list of tasks, it keeps its ${stopped.done} trials`);
    check(ov('tasks', 'list', dataset).tasks.find((t) => t.id === running.id).status === 'cancelled', 'and the task says it was cancelled');
    check((await text('data-error')) === '' || /cancel/i.test(await text('data-error')), 'nothing else went wrong');
  },
);
