// End-to-end scenario: ways that go through several parts of the window.
//
// - a node explained by F1: the description the catalogue has, read without
//   running anything;
// - a value changed and saved: what that means, in words, beside the last
//   commit; staged, described and committed by a person, and `git log` says so;
// - a connection taken away and saved, shown in the graph over the last
//   commit: the connection that was is drawn where it was, the node marked;
// - a sample a study got wrong, taken from its results by hand over
//   *Workflow* to *Debug*: the run waits at the first node with the picture of
//   that sample, and it is said that the workflow has changed since the study;
// - the node's result put on the debugger: it is computed at every pause.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/journeys.mjs
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { ov, scenario } from './app.mjs';
import { handOf } from './hand.mjs';

const WORKFLOW = 'project/check.ovflow.json';

/** Six plates, the odd ones with a mark the workflow of the study is too strict for. */
function prepare(file) {
  mkdirSync(file('pictures'));
  mkdirSync(file('project'));
  for (let n = 0; n < 6; n++) {
    const pixels = Buffer.alloc(64 * 48, 10);
    if (n % 2 === 1) for (let y = 10; y < 20; y++) pixels.fill(n === 5 ? 60 : 160, y * 64 + 10, y * 64 + 20);
    pixels[0] = n; // no two plates are the same file
    writeFileSync(file(`pictures/p${n}.pgm`), Buffer.concat([Buffer.from('P5\n64 48\n255\n'), pixels]));
  }
  const from = (node, port) => ({ connection: { node, port } });
  writeFileSync(
    file(WORKFLOW),
    JSON.stringify({
      format: 'openvision.workflow', format_version: 5, name: 'Check',
      inputs: { image_path: { type: 'core.string' } },
      outputs: { count: { type: 'core.int', source: { node: 'blobs', port: 'count' } } },
      nodes: {
        load: { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } },
        mask: { type: 'std.image.threshold', type_version: 1, inputs: { image: from('load', 'image'), threshold: { const: 100 } } },
        label: { type: 'std.segment.label', type_version: 1, inputs: { mask: from('mask', 'image') } },
        blobs: { type: 'std.segment.blobs', type_version: 1, inputs: { labels: from('label', 'labels'), max_count: { const: 0 } } },
      },
    }, null, 2),
  );
  const dataset = file('plates');
  ov('data', 'create', dataset, '--name', 'Plates');
  ov('data', 'import', dataset, file('pictures'));
  const ids = ov('data', 'query', dataset, '--limit', '10').rows.sort((a, b) => a.name.localeCompare(b.name)).map((r) => r.id);
  const classes = [
    { id: 'good', name: 'Good', role: 'label', acceptance: 'accept' },
    { id: 'bad', name: 'Bad', role: 'label', acceptance: 'reject' },
  ];
  const edits = [
    { edit: 'set_schema', schema: { version: 1, single_label: true, classes } },
    ...ids.map((id, n) => ({ edit: 'label', samples: [id], class: n % 2 === 1 ? 'bad' : 'good', present: true })),
  ];
  writeFileSync(file('edits.json'), JSON.stringify({ edit: 'batch', summary: 'labelled', edits }));
  ov('data', 'edit', dataset, `@${file('edits.json')}`);
  ov('data', 'freeze', dataset, '-m', 'first', '--allow-errors');
  writeFileSync(
    file('study.json'),
    JSON.stringify({
      name: 'As it is',
      version: 'v0001',
      predictions: {
        from: 'workflow',
        path: file(WORKFLOW),
        setup: { inputs: { image_path: { from: 'image' } } },
        outputs: [{ output: 'count', becomes: { as: 'annotations', classes: { 0: 'good', 1: 'bad' } } }],
      },
    }),
  );
  ov('eval', 'run', dataset, `@${file('study.json')}`);
  return { dataset, missed: ids[5] };
}

let made;
const git = (file, ...args) => {
  const done = spawnSync('git', args, { cwd: file('project'), encoding: 'utf8' });
  if (done.status !== 0) throw new Error(`git ${args.join(' ')}: ${done.stderr}`);
  return done.stdout.trim();
};

await scenario(
  'journeys',
  Number(process.env.OV_E2E_PORT ?? 9397),
  (file) => {
    made = prepare(file);
    git(file, 'init', '--quiet', '--initial-branch=main');
    git(file, 'config', 'user.name', 'Ada');
    git(file, 'config', 'user.email', 'ada@example.test');
    git(file, 'config', 'commit.gpgsign', 'false');
    git(file, 'add', '.');
    git(file, 'commit', '--quiet', '-m', 'The check as it was');
    return [file(WORKFLOW)];
  },
  async ({ page, file, answer, q, tid, text, click, check, shot, there, gone, has, until }) => {
    const hand = handOf(page);
    const middle = (id) => page.evaluate(`(() => { const r = ${q(id)}.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    const changed = () => page.evaluate(`document.querySelector('[data-testid="file-menu"] .ov-dot[title="Not saved"]') !== null`);

    console.log('a node explained');
    await there('node-mask');
    await page.click(tid('node-mask'));
    await there('inspector-input-threshold');
    await page.key('F1', { keyCode: 112 });
    await there('learn-page');
    await page.waitFor(`${q('learn-page')}.dataset.entry.includes('std.image.threshold')`, 'the page of the node', 10_000);
    const says = ov('nodes').nodes.find((n) => n.id === 'std.image.threshold').description.slice(0, 40);
    check((await text('learn-page')).includes(says), `the page says what the catalogue says: ${says}…`);
    await shot('230-explained');

    console.log('what changed since the last commit');
    await click('view-project');
    answer(file('project'));
    await click('open-folder');
    await there('file-check.ovflow.json');
    const revision = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/Revision (\\d+)/)[1])`);
    const before = await revision();
    await page.fill(`${tid('inspector-input-threshold')} input`, '90');
    await until('the value', async () => (await revision()) > before);
    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await until('it to be saved', async () => !(await changed()));
    await page.key('k', { code: 'KeyK', keyCode: 75, modifiers: 2 });
    await there('palette-query');
    await page.send('Input.insertText', { text: 'versions' });
    await page.pause(300);
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await there('versions');
    await click('look-changed-check.ovflow.json');
    await there('difference');
    await until('what changed', async () => /90/.test(await text('difference')) && /100/.test(await text('difference')));
    check(true, `in words, not in lines: ${await text('difference')}`);
    await shot('231-difference');
    await click('stage-check.ovflow.json');
    await there('commit-subject');
    // `fill` ends with Enter, and Enter in a form is what the person does who commits.
    await page.click(tid('commit-subject'));
    await page.evaluate(`${q('commit-subject')}.select()`);
    await page.send('Input.insertText', { text: 'Fainter marks count' });
    await page.pause(500);
    check(git(file, 'log', '--format=%s').split('\n').length === 1, 'nothing is committed before a person says so');
    await click('commit');
    await until('the commit', () => git(file, 'log', '-1', '--format=%s') === 'Fainter marks count');
    check(git(file, 'diff', 'HEAD', '--', 'check.ovflow.json') === '', 'git has the commit, with the file as it is');
    await shot('232-committed');

    console.log('a changed connection, drawn in the graph over what it was');
    // `mask` no longer feeds `label`: the graph marks the node, and draws the
    // connection the last commit has where it was.
    await click('view-project');
    await page.click(`${tid('node-label')} .truncate`);
    await page.waitFor(`document.querySelector('[aria-label="Disconnect Mask"]') !== null`, 'the connection of label in its properties', 20_000);
    const unhooked = await revision();
    await page.click('[aria-label="Disconnect Mask"]');
    await until('the connection to go', async () => (await revision()) > unhooked);
    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await until('it to be saved', async () => !(await changed()));
    await click('view-versions');
    await click('look-changed-check.ovflow.json');
    await click('compare-in-graph');
    await there('removed-wire-label:mask');
    check(true, 'the connection the last commit has is drawn on the graph, from mask to label');
    await page.waitFor(`${q('node-label')}?.dataset.differs === 'changed'`, 'the changed node to be marked', 10_000);
    check((await text('node-label')).includes('changed'), 'and the node whose input changed is marked as changed');
    check((await page.evaluate(`${q('node-mask')}.dataset.differs`)) === 'none', 'a node that is as it was is not marked');
    await shot('232b-compared-in-graph');
    await page.click('[aria-label="Stop comparing"]');
    await gone('compared-layer', 10_000);
    const compared = await revision();
    await page.click('[aria-label="Undo"]');
    await until('the connection back', async () => (await revision()) !== compared);
    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await until('it to be saved again', async () => !(await changed()));
    check(git(file, 'status', '--porcelain', '--', 'check.ovflow.json') === '', 'undone and saved, the file is as committed');

    console.log('a sample the study got wrong, to the debugger');
    await click('open-data');
    await there('dataset-studio');
    answer(made.dataset);
    await click('data-open');
    await click('data-tab-samples');
    await has('data-total', '6 of 6');
    await click('data-tab-evaluate');
    await click('study-e0001');
    await click('study-tab-results');
    const row = `result-${made.missed}`;
    await there(row);
    const from = await middle(row);
    // Measured as the hand goes (E75): every frame from the press to the release, and how
    // long the workflow takes to come under the hand.
    await page.evaluate(`(() => { const f = (window.__frames = []); let last = performance.now(); const tick = (t) => { f.push(t - last); last = t; if (!window.__framesDone) requestAnimationFrame(tick); }; window.__framesDone = false; requestAnimationFrame(tick); })()`);
    await hand.go(from, 300);
    await hand.press();
    // Picked up, the places it can go to open by themselves.
    await hand.go({ x: from.x + 40, y: from.y - 30 }, 250);
    await page.waitFor(`(${q('open-workflow')}?.getClientRects().length ?? 0) > 0`, 'the places to open by themselves', 5000);
    check(true, 'picked up, the places it can go to are shown');
    await hand.go(await middle('open-workflow'), 700);
    const over = Date.now();
    await gone('dataset-studio', 5000);
    await there('debug-run');
    const switched = Date.now() - over;
    check(true, 'held over it, the workflow opens under the hand');
    await hand.go(await middle('debug-run'), 600);
    await page.pause(200);
    const would = await text('carried-says');
    await shot('233-carried-to-debug');
    await hand.release();
    const frames = await page.evaluate(`(() => { window.__framesDone = true; return window.__frames.slice(1); })()`);
    const sorted = [...frames].sort((a, b) => a - b);
    const at = (p) => Math.round(sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))] * 10) / 10;
    const late = frames.filter((f) => f > 50).length;
    console.log(`      carrying a sample across: ${frames.length} frames, ${at(0.5)} / ${at(0.95)} / ${at(0.99)} ms, longest ${at(1)} ms, ${late} longer than 50 ms; the workflow under the hand after ${switched} ms`);
    check(frames.length > 30, `the frames of the carry were measured (${frames.length})`);
    check(switched < 2000, `the workflow comes under the hand within ${switched} ms`);
    await there('debug-paused', 30_000);
    const { file: picture } = ov('data', 'do', made.dataset, JSON.stringify({ op: 'sample_inputs', sample: made.missed, study: 'e0001' }));
    check(would.startsWith('Debug with') && (await text('debug-paused')).includes('load'), `the run waits before its first node (${would})`);
    check((await text('notice')).includes('changed since the study'), 'it is said that the workflow is not the one of the study any more');
    if (!(await page.evaluate(`${q('debug-panel')} !== null`))) await page.key('j', { code: 'KeyJ', keyCode: 74, modifiers: 2 });
    await click('debug-step-over');
    await there('debug-value-load-image');
    await page.click(tid('node-blobs'));
    await there('take-count');
    await hand.drag(await middle('take-count'), await middle('debug-panel'), 700);
    await has('debug-watch-value', '$blobs.count');
    check(true, 'a result put on the debugger is watched');
    await shot('234-debugged');
    await click('debug-continue');
    await gone('debug-paused', 30_000);
    await click('tab-results');
    const count = ov('run', file(WORKFLOW), '-i', `image_path=${picture}`).outputs.count.value;
    await until('the count', async () => new RegExp(`count\\D*${count}\\b`).test(await text('results')));
    check(true, `the run found what \`ov run\` finds in the picture of that sample: ${count}`);
    check(readFileSync(file(WORKFLOW), 'utf8').includes('"const": 90'), 'the workflow file is as it was committed');
    check(git(file, 'status', '--porcelain', '--', 'check.ovflow.json') === '', 'and git sees no change of it');
  },
);
