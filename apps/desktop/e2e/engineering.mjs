// End-to-end scenario of the tools an engineer improves a workflow with
// (docs/performance.md, docs/debugging.md, docs/recordings.md,
// docs/experiments.md). What is shown is held against `ov … --json` and
// against pixels counted by hand:
//
// - a profile in the Timings tab, and runs that use unchanged results again,
//   with the reason for every node that was computed;
// - values that are tried: previews while the document and its file stay as
//   they are, then one change that can be undone;
// - a breakpoint with a condition, a watch, an expression, a pause at a
//   failure;
// - a recorded run, looked at afterwards.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/engineering.mjs
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { ov, scenario } from './app.mjs';
import { handOf } from './hand.mjs';

const [W, H] = [1600, 1200];
/** Rectangles on a ground of 30, so that every count is known. */
const PARTS = [
  { x: 100, y: 100, w: 200, h: 100, gray: 90 },
  { x: 500, y: 300, w: 300, h: 100, gray: 150 },
  { x: 1000, y: 800, w: 100, h: 100, gray: 220 },
];
const above = (level) => PARTS.filter((p) => p.gray > level).reduce((n, p) => n + p.w * p.h, 0);

const connection = (node, port) => ({ connection: { node, port } });
const node = (type, inputs) => ({ type, type_version: 1, inputs });
const WORKFLOW = {
  format: 'openvision.workflow',
  format_version: 5,
  name: 'Bright parts',
  inputs: { divisor: { type: 'core.float', default: 2.0 } },
  outputs: {
    count: { type: 'core.int', source: { node: 'count', port: 'count' } },
    half: { type: 'core.float', source: { node: 'half', port: 'result' } },
  },
  nodes: {
    load: node('std.image.load', { path: { const: 'parts.pgm' } }),
    tone: node('example.image.tone', { image: connection('load', 'image') }),
    mask: node('std.image.threshold', { image: connection('tone', 'image'), threshold: { const: 120 } }),
    count: node('std.image.count_nonzero', { image: connection('mask', 'image') }),
    half: node('std.math.divide', { a: connection('count', 'count'), b: { input: 'divisor' } }),
  },
};

await scenario(
  'engineering',
  Number(process.env.OV_E2E_PORT ?? 9391),
  (file) => {
    const pixels = Buffer.alloc(W * H, 30);
    for (const p of PARTS) for (let y = p.y; y < p.y + p.h; y++) pixels.fill(p.gray, y * W + p.x, y * W + p.x + p.w);
    writeFileSync(file('parts.pgm'), Buffer.concat([Buffer.from(`P5\n${W} ${H}\n255\n`), pixels]));
    writeFileSync(file('bright.ovflow.json'), JSON.stringify(WORKFLOW));
    return [file('bright.ovflow.json')];
  },
  async ({ page, file, answer, tid, q, text, click, check, shot, there, gone, has, put, until }) => {
    const workflow = file('bright.ovflow.json');
    const saved = () => readFileSync(workflow, 'utf8');
    const select = async (id) => {
      await page.click(`${tid(`node-${id}`)} .truncate`);
      await page.waitFor(`${q('inspector')}.innerText.includes(${JSON.stringify(id)})`, `the inspector of ${id}`);
    };
    const finished = () => page.waitFor(`${q('status-bar')}.innerText.includes('Last run: completed')`, 'the run', 60_000);
    const result = (id) => page.evaluate(`document.querySelector('[data-testid="result-${id}"] td:nth-child(2)')?.innerText.trim() ?? ''`);
    const runIt = async () => {
      const before = await page.evaluate(`${q('status-bar')}.innerText`);
      await page.click('[title="Run the workflow (F5)"]');
      await until('a new run', async () => (await page.evaluate(`${q('status-bar')}.innerText`)) !== before && !(await page.evaluate(`${q('run-cancel')} !== null`)));
      await finished();
    };
    const original = saved();
    await page.waitFor(`document.querySelectorAll('.ov-node').length === 5`, 'the nodes');

    console.log('a profile');
    await click('tab-timings');
    await click('profile-measure');
    await there('profile', 120_000);
    const named = await page.evaluate(`[...document.querySelectorAll('[data-testid^="profile-work-"]')].map((e) => e.dataset.testid.slice(13))`);
    const same = ov('profile', workflow).nodes.map((n) => n.path);
    check(named.length === 5 && named.every((n) => same.includes(n)), `it names the nodes \`ov profile\` names: ${named}`);
    check((await page.evaluate(`${q('timings')}.innerText`)).includes('Not an optimized build'), 'it says that times of this build say nothing about production');
    check(/images [\d.]+ MB/.test(await text('profile-memory')), `it says what the values hold: ${await text('profile-memory')}`);
    await shot('180-profile');

    console.log('unchanged results are used again');
    await click('reuse');
    await page.pause(2200); // a file written just now is not trusted yet
    await runIt();
    await runIt();
    await click('tab-timings');
    const reuse = () => page.evaluate(`Object.fromEntries([...document.querySelectorAll('[data-testid^="reuse-"]')].map((e) => [e.dataset.testid.slice(6), e.innerText.trim()]))`);
    const again = await reuse();
    check(['load', 'tone', 'mask'].every((n) => again[n] === 'used again'), `nothing is computed twice: ${JSON.stringify(again)}`);
    await shot('181-reuse');

    console.log('values are tried without changing the workflow');
    await select('mask');
    await click('try-values');
    await there('try-threshold');
    const slide = (value) => page.evaluate(`(() => { const s = ${q('try-threshold')}; s.value = '${value}'; s.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await page.evaluate(`${q('try-further')}.click()`);
    for (const v of [130, 150, 170, 190, 200]) await slide(v);
    const note = () => page.evaluate(`${q('preview-note')}?.dataset.level ?? null`);
    await until('the exact preview', async () => ['exact', 'downstream'].includes(await note()));
    await has('try-reused', 'tone');
    check(true, `what comes before the tried step is not run again, and the window says so: ${await text('try-reused')}`);
    check((await page.evaluate(`${q('save-state')}.innerText`)).includes('Saved'), 'the document has no change to save');
    check(saved() === original, 'its file is the same to the byte');
    const previewed = () => page.evaluate(`${q('node-count')}.innerText`);
    await until('the count after the mask', async () => (await previewed()).replace(/\D/g, '').includes(String(above(200))));
    check(true, `what comes after it is shown too: ${above(200)} pixels above 200, as counted by hand`);
    await shot('182-try-values');
    await click('try-keep');
    await gone('trying');
    await runIt();
    await click('tab-results');
    check((await result('count')) === String(above(200)), 'kept, it is the workflow’s result');
    const changed = await reuseOf();
    check(['tone', 'mask', 'count'].every((n) => changed[n] === 'used again'), `what was computed while trying is not computed a second time: ${JSON.stringify(changed)}`);

    console.log('what the change did, and how it was before');
    const numbers = async (id) => (await page.evaluate(`${q(`node-${id}`)}.innerText`)).replace(/[^\d→]/g, '');
    const mark = (id) => page.evaluate(`${q(`node-${id}`)}.dataset.result`);
    const both = `${above(120)}→${above(200)}`;
    await until('the marks of the change', async () => (await mark('count')) === 'changed');
    check((await numbers('count')).includes(both), `the node shows both values: ${both}`);
    check((await mark('load')) === 'none' && (await mark('tone')) === 'none', 'what is the same is marked by nothing');
    check((await text('line-state')) === 'Changed' && (await text('line-what')).includes('120 → 200'), `the line below says it: ${await text('line-what')}`);
    const ran = await page.evaluate(`${q('status-bar')}.innerText`);
    await page.holdKey('b', { code: 'KeyB', keyCode: 66 }, async () => {
      await until('the results before', async () => (await text('line-state')) === 'Before');
      const held = await numbers('count');
      check(held.includes(String(above(120))) && !held.includes('→'), `while B is held the graph shows ${above(120)}`);
      await shot('182-before');
    });
    await until('the results of now', async () => (await numbers('count')).includes(both));
    check((await page.evaluate(`${q('status-bar')}.innerText`)) === ran, 'nothing ran for it');
    await click('lower-toggle');
    await there('what-changed');
    check((await text('output-change-count')).replace(/[^\d→]/g, '').includes(both), 'pressed, the line lists the outputs with both values');
    await shot('182-what-changed');
    await click('change-put-away');
    await until('the marks to go', async () => (await mark('count')) === 'none');
    await gone('what-changed');
    await page.click('[aria-label="Undo"]');
    await page.waitFor(`document.querySelector('[aria-label="Undo"]').disabled`, 'one step to undo all of it');
    check(true, 'many values tried are one change');
    check((await mark('count')) === 'waiting' && (await mark('load')) === 'none', 'after it, what the change reaches waits for a run, and nothing else');

    console.log('a number is pulled, and what it does is seen meanwhile');
    await runIt();
    const hand = handOf(page);
    const grip = await page.evaluate(`(() => { const r = document.querySelector('${tid('inspector-input-threshold')} ${tid('scrub')}').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    const field = () => page.evaluate(`document.querySelector('${tid('inspector-input-threshold')} input').value`);
    const [was, stored] = [await field(), saved()];
    await hand.go(grip);
    await hand.press();
    await hand.go({ x: grip.x + 30, y: grip.y }, 700);
    const pulled = await field();
    check(Number(pulled) > Number(was), `the number goes with the hand (${was} to ${pulled})`);
    await until('what it does, while it is held', async () => ['approximate', 'exact'].includes(await note()));
    await shot('183-pulled');
    check(await page.evaluate(`document.querySelector('[aria-label="Undo"]').disabled`), 'nothing is changed while it is held');
    await hand.release();
    await page.waitFor(`!document.querySelector('[aria-label="Undo"]').disabled`, 'the change');
    await until('the exact result of it', async () => (await note()) === 'exact');
    await page.click('[aria-label="Undo"]');
    await page.waitFor(`document.querySelector('[aria-label="Undo"]').disabled`, 'one step to undo it');
    check((await field()) === was && saved() === stored, 'let go of, it was one change, and it is undone');
    await hand.go(grip);
    await hand.press();
    await hand.go({ x: grip.x + 40, y: grip.y }, 400);
    await page.key('Escape', { keyCode: 27 });
    await hand.release();
    await page.pause(200);
    check((await field()) === was && (await page.evaluate(`document.querySelector('[aria-label="Undo"]').disabled`)), 'and Escape brings it back');
    async function reuseOf() {
      await click('tab-timings');
      const seen = await reuse();
      await click('tab-results');
      return seen;
    }

    // A value nobody tried yet.
    await select('mask');
    await page.fill(`${tid('inspector-input-threshold')} input`, '199');
    await until('the new value', async () => (await text('node-mask')).includes('199'));
    await runIt();
    const other = await reuseOf();
    check(other.tone === 'used again' && other.mask === 'computed: changed: threshold', `only what changed was computed: ${JSON.stringify(other)}`);
    await page.click('[aria-label="Undo"]');
    await page.waitFor(`document.querySelector('[aria-label="Undo"]').disabled`, 'the value as it was');

    console.log('a breakpoint with a condition, watches');
    await select('count');
    await click('breakpoint-after');
    await click('tab-debug');
    // A condition that is false: the run goes through.
    await page.evaluate(`document.querySelector('${tid('breakpoint-condition-count')}').closest('details').open = true`);
    await put('breakpoint-condition-count', '$count.count < 5');
    await click('debug-run');
    await finished();
    check(await page.evaluate(`${q('debug-controls')} === null`), 'where the condition is false the run does not stop');
    await click('tab-debug'); // a run that ended shows its results
    await put('breakpoint-condition-count', '$count.count > 5');
    await click('debug-run');
    await has('debug-paused', 'count', 60_000);
    check(true, 'where it is true it does');
    await put('debug-expression', '$count.count * 2');
    await click('debug-evaluate');
    await has('debug-answer', String(2 * above(120)));
    check(true, 'an expression is computed where the run waits');
    await put('debug-expression', '$count.count + 1');
    await click('debug-watch');
    await has('debug-watch-value', String(above(120) + 1));
    await shot('183-debug-condition');
    await click('debug-step-over');
    await has('debug-paused', 'half', 30_000);
    await has('debug-watch-value', String(above(120) + 1));
    check(true, 'a watch is computed again at the next pause');
    await click('debug-continue');
    await gone('debug-controls');

    console.log('an expression typed against the last run');
    await finished();
    const status = await page.evaluate(`${q('status-bar')}.innerText`);
    await there('expression-input');
    const typed = async (expression) => {
      await put('expression-input', expression);
      await click('expression-evaluate');
      await page.waitFor(`${q('expression-answer')}?.dataset.expression === ${JSON.stringify(expression)}`, expression);
      return { text: await text('expression-answer'), code: await page.evaluate(`${q('expression-answer')}.dataset.code`) };
    };
    const doubled = await typed('$count.count * 2 + 1');
    check(doubled.text.includes(String(2 * above(120) + 1)) && doubled.code === '', `its value, from the values of the run (${doubled.text})`);
    check(/int/i.test(await text('expression-type')), `and its type (${await text('expression-type')})`);
    const halved = await typed('$count.count / @divisor');
    check(halved.text.includes(String(above(120) / 2)) && /float/i.test(await text('expression-type')), `inputs are read with their values (${halved.text})`);
    const wrong = await typed('$count.count + "pixels"');
    check(wrong.code === 'type-mismatch', `a type error is said with its code (${wrong.text})`);
    const cut = await typed('$count.count *');
    check(cut.code === 'expression-syntax', `a syntax error too (${cut.text})`);
    check((await page.evaluate(`${q('status-bar')}.innerText`)) === status && saved() === original, 'nothing ran and nothing changed');
    await shot('183b-expression');

    console.log('a pause at a failure');
    await select('count');
    await click('breakpoint-after');
    await click('tab-debug');
    await click('pause-on-failure');
    const failing = JSON.parse(original);
    failing.nodes.half.inputs.b = { const: 0.0 };
    writeFileSync(file('failing.ovflow.json'), JSON.stringify(failing));
    answer(file('failing.ovflow.json'));
    await page.key('o', { code: 'KeyO', keyCode: 79, modifiers: 2 });
    await page.waitFor(`${q('document-path')}.innerText.includes('failing')`, 'the failing workflow');
    await click('tab-debug');
    await page.evaluate(`(() => { const c = ${q('pause-on-failure')}; if (!c.checked) c.click(); })()`);
    await click('debug-run');
    await has('debug-paused', 'half', 60_000);
    check((await text('debug-error')).length > 0, `the run waits where it fails: ${await text('debug-error')}`);
    await shot('184-debug-failure');
    await click('debug-continue');
    await gone('debug-controls');

    console.log('a recorded run');
    const recording = file('failed.ovrecording');
    answer(recording);
    await click('tab-debug');
    await click('record-run');
    await there('recording', 60_000);
    await there('event-half');
    const kept = ov('record', 'show', recording);
    check(kept.status === 'failed', `\`ov\` reads the same recording: ${kept.events} events`);
    await click('event-half');
    await has('moment', 'count.count');
    check((await text('moment')).includes(String(above(120))), `the values it failed with are there: ${above(120)} pixels`);
    await shot('185-recording');

    console.log('old experiments are cleaned up');
    for (const name of ['old-try', 'newer-try']) ov('experiment', 'create', workflow, file(`${name}.ovexp.json`), '--name', name);
    const palette = async (words) => {
      await page.key('k', { code: 'KeyK', keyCode: 75, modifiers: 2 });
      await there('palette-query');
      await page.send('Input.insertText', { text: words });
      await page.pause(300);
      await page.key('Enter', { keyCode: 13, text: '\r' });
    };
    await palette('clean up experiments');
    await there('experiment-cleanup');
    const entries = () => page.evaluate(`[...document.querySelectorAll('${tid('experiment-entry')}')].map((e) => e.innerText)`);
    const listed = await entries();
    check(['old-try', 'newer-try'].every((n) => listed.some((e) => e.includes(`${n}.ovexp.json`))) && listed.every((e) => /\d/.test(e)), `the experiments of the folder with size and date (${listed.length})`);
    await page.click('[aria-label="Choose old-try.ovexp.json"]');
    await click('experiment-delete');
    await there('experiment-confirm');
    const asked = await page.evaluate(`[...document.querySelectorAll('${tid('experiment-confirm-file')}')].map((e) => e.innerText)`);
    check(JSON.stringify(asked) === JSON.stringify(['old-try.ovexp.json']) && existsSync(file('old-try.ovexp.json')), 'the question names what goes, and nothing is gone before the answer');
    await shot('186-experiment-cleanup');
    await click('experiment-delete-confirm');
    await until('the list without it', async () => (await entries()).every((e) => !e.includes('old-try')));
    check(!existsSync(file('old-try.ovexp.json')) && existsSync(file('newer-try.ovexp.json')) && saved() === original, 'only the chosen experiment is deleted; the other and the workflow stay');

    console.log('a profile and a recording are stopped like any task');
    // Long enough to be stopped while it works: twenty steps over a large picture.
    const [BW, BH] = [4000, 3000];
    writeFileSync(file('heavy.pgm'), Buffer.concat([Buffer.from(`P5\n${BW} ${BH}\n255\n`), Buffer.alloc(BW * BH, 90)]));
    const steps = Object.fromEntries(Array.from({ length: 20 }, (_, i) => [`tone${i}`, node('example.image.tone', { image: connection(i === 0 ? 'load' : `tone${i - 1}`, 'image') })]));
    const heavy = { ...WORKFLOW, name: 'Heavy', nodes: { ...WORKFLOW.nodes, ...steps, load: node('std.image.load', { path: { const: 'heavy.pgm' } }), mask: node('std.image.threshold', { image: connection('tone19', 'image'), threshold: { const: 120 } }) } };
    writeFileSync(file('heavy.ovflow.json'), JSON.stringify(heavy));
    answer(file('heavy.ovflow.json'));
    await page.key('o', { code: 'KeyO', keyCode: 79, modifiers: 2 });
    await page.waitFor(`${q('document-path')}.innerText.includes('heavy')`, 'the heavy workflow');
    await click('tab-timings');
    await click('profile-measure');
    await click('profile-stop');
    await there('profile-stopped', 120_000);
    check(true, `stopped, the profile says so: ${await text('profile-stopped')}`);
    const stoppedTask = async (title) => {
      // A task the person stopped is no news: the bar shows no button for it,
      // the Task Center is opened by its command.
      await palette('background tasks');
      await there('tasks');
      // Opening asks for the list again; it is there a moment later.
      const rows = `[...document.querySelectorAll('[data-testid^="task-"][data-status]')].filter((t) => t.innerText.includes(${JSON.stringify(title)}))`;
      await page.waitFor(`${rows}.length > 0`, `${title} in the Task Center`, 5000).catch(() => undefined);
      const found = await page.evaluate(`${rows}.map((t) => t.dataset.status)`);
      await page.key('Escape', { keyCode: 27 });
      return found;
    };
    const profiled = await stoppedTask('Where the time of heavy');
    check(profiled.includes('cancelled'), `the Task Center lists it as cancelled, as other stopped tasks (${profiled})`);
    answer(file('stopped.ovrecording'));
    await click('tab-debug');
    await click('record-run');
    await click('record-stop');
    await there('record-stopped', 120_000);
    check(!existsSync(file('stopped.ovrecording')), `a stopped recording keeps nothing: ${await text('record-stopped')}`);
    const recorded = await stoppedTask('Recording of heavy');
    check(recorded.includes('cancelled'), `and is listed as cancelled too (${recorded})`);
    await shot('187-stopped');
  },
);
