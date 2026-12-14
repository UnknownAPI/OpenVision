// The properties of a node in a page: a number pulled with a real pointer over
// a real picture, its line, its sources, several nodes at once. Answers are
// those of a stand-in; `e2e/` drives the application.
//
//   pnpm bench:build && node bench/properties.mjs [output folder]
//
// OV_FILM=<folder> records it at the pace of a hand.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { record } from '../e2e/film.mjs';
import { handOf } from '../e2e/hand.mjs';
import { inBrowser } from '../e2e/pages.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = process.argv[2] ?? join(here, 'pictures');
mkdirSync(out, { recursive: true });
let failed = 0;
const check = (ok, what) => {
  console.log(`  ${ok ? 'ok' : 'FAILED'}: ${what}`);
  if (!ok) failed += 1;
};

await inBrowser(join(here, 'dist'), 9383, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const box = () => page.evaluate(`window.model.doc.workflow.nodes.box.inputs.value.const`);
  const edits = () => page.evaluate(`window.backend.callsTo('applyEdit').length`);
  const place = (selector, at = 0.5) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { x: r.left + r.width * ${at}, y: r.top + r.height / 2 }; })()`);
  const tops = () => page.evaluate(`[...document.querySelectorAll('${tid('inspector')} [data-testid^="inspector-input-"], ${tid('inspector')} [data-testid^="inspector-output-"]')].map((e) => Math.round(e.getBoundingClientRect().top))`);
  const field = (id, label) => `${tid('inspector-input-value')} ${tid(`struct-field-${id}`)} ${label ? `[aria-label="${label}"]` : ''}`.trim();
  const hand = handOf(page);

  await page.send('Page.navigate', { url: `${site}/?page=window&picture=1&theme=dark` });
  await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
  await page.evaluate(`(async () => { const m = window.model; m.shell.side = null; await m.runWorkflow(); m.imageSelection = { node: 'load', port: 'image' }; m.select(['box']); m.editInImage('box', 'value', 'std.rectangle'); })()`);
  await page.pause(700);
  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;
  await picture('properties-0');

  console.log('the buttons of an output');
  await page.evaluate(`window.model.select(['load'])`);
  await page.pause(300);
  const asked = await edits();
  await hand.go(await place(tid('publish-image')));
  await hand.press();
  await hand.release();
  await page.pause(300);
  check((await edits()) === asked + 1 && JSON.stringify(await page.evaluate(`window.backend.callsTo('applyEdit').at(-1)`)).includes('output'), 'a click on one does what it says, though its line can be dragged');
  await page.evaluate(`window.model.select(['box'])`);
  await page.evaluate(`window.model.editInImage('box', 'value', 'std.rectangle')`);
  await page.pause(400);

  console.log('a number pulled');
  const before = { box: await box(), edits: await edits(), tops: await tops() };
  const grip = await place(`${field('width')} ${tid('scrub')}`);
  await hand.go(grip);
  await hand.press();
  await hand.go({ x: grip.x - 60, y: grip.y }, 700);
  const live = await page.evaluate(`window.model.trying.valueOf('box', 'value')?.width`);
  check(live !== undefined && live < before.box.width, `the value goes with the hand: ${live}`);
  check((await edits()) === before.edits, 'nothing is changed before it is let go of');
  check(JSON.stringify(await tops()) === JSON.stringify(before.tops), 'nothing beside it moves');
  const drawn = await page.evaluate(`window.__openvisionTest.viewers()[0].handles.find((h) => h.role === 'resize').x`);
  check(Math.abs(drawn - (before.box.center.x + live / 2)) < 1e-6, 'the shape over the picture has that width already');
  await picture('properties-1-pulled');
  await hand.release();
  await page.pause(300);
  check((await edits()) === before.edits + 1 && (await box()).width === live, 'let go of, it is one change');
  await hand.go(await place(`${field('height')} ${tid('scrub')}`));
  await hand.press();
  await hand.go({ x: hand.at.x + 50, y: hand.at.y }, 500);
  await page.key('Escape', { keyCode: 27 });
  await hand.release();
  await page.pause(200);
  check((await edits()) === before.edits + 1 && (await box()).height === before.box.height, 'Escape: as it was');

  console.log('said about a property, and several nodes');
  await hand.tap(await place(tid('about-value')));
  await page.pause(150);
  await picture('properties-2-about');
  await page.evaluate(`window.model.select(['load', 'box'])`);
  await page.pause(250);
  await picture('properties-3-several');

  console.log('what it was, and what it is');
  await page.evaluate(`(() => {
    const { backend: b, model: m } = window;
    const usual = b.fetchRegion;
    // The picture of a preview is the same one, darker.
    b.fetchRegion = async (handle, region) => {
      const tile = await usual(handle, region);
      if (handle >= 90000) for (let i = 0; i < tile.data.length; i++) if (i % 4 !== 3) tile.data[i] *= 0.45;
      return tile;
    };
    const whole = b.fetchPreview;
    b.fetchPreview = async (handle, ...rest) => {
      const all = await whole(handle, ...rest);
      return handle < 90000 ? all : { ...all, pixels: all.pixels.map((v, i) => (i % 4 === 3 ? v : v * 0.45)) };
    };
    let sequence = 0;
    b.onPreview = (request) => {
      const outputs = m.run.node_outputs.load.map((o) => (o.image ? { ...o, image: { ...o.image, handle: 90000 + ++sequence } } : o));
      const report = { ...m.run.report, nodes: m.run.report.nodes.filter((n) => n.node === 'load') };
      return { sequence: ++sequence, revision: request.revision, level: request.level, content_hash: 'sha256:0', temporary: true, authoritative: false, report, node_outputs: { load: outputs }, drawn: {}, ran: 1, reused: 0, latency_ns: 1000 };
    };
    m.shell.side = null;
    m.select(['load']);
    m.trying.begin('load');
    m.trying.look();
  })()`);
  await page.waitFor(`document.querySelector('${tid('preview-before-after')}') !== null`, 'the switch', 5000);
  await page.pause(500);
  const light = () => page.evaluate(`window.__openvisionTest.viewers()[0].handle ?? window.model.paneHandles.primary`);
  const changed = await light();
  await picture('before-after');
  await hand.tap(await place(tid('preview-before')));
  await page.pause(400);
  check((await light()) !== changed && (await light()) < 90000, 'Before: the picture of the last run, at the same place');
  await picture('before-before');
  await hand.tap(await place(tid('preview-after')));
  await page.pause(300);
  check((await light()) === changed, 'and back');
  await hand.tap(await place(tid('preview-beside')));
  await page.pause(700);
  check(await page.evaluate(`window.model.paneHandles.primary >= 90000 && window.model.paneHandles.compare < 90000`), 'both beside each other');
  await picture('before-beside');
  await page.evaluate(`(window.model.trying.discard(), window.model.comparing = false)`);
  await page.pause(300);
  check((await page.evaluate(`document.querySelector('${tid('preview-before-after')}')`)) === null, 'discarded, nothing of it stays');

  console.log('arrangements of the window');
  await page.evaluate(`(window.model.shell.side = 'workflow', window.model.shell.arranging = true)`);
  await page.pause(300);
  await picture('arrangements');
  await hand.tap(await place(tid('arrangement-Looking')));
  await page.pause(500);
  check(await page.evaluate(`window.model.shell.side === null && window.model.shell.arranging`), 'taken with a click, and the list stays to try another');
  await picture('arrangement-looking');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(200);

  console.log('what was measured is carried to a property');
  await page.evaluate(`(window.model.shell.viewer = true, window.model.imageSelection = { node: 'load', port: 'image' }, window.model.select(['box']), window.model.editInImage(null))`);
  await page.pause(400);
  await page.click(tid('measure-tool'));
  await page.evaluate(`(() => { const s = document.querySelector('[aria-label="Measurement shape"]'); s.value = 'rectangle'; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  const canvas = await page.evaluate(`(() => { const r = document.querySelector('[aria-roledescription="image viewer"]').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  await hand.drag({ x: canvas.x - 30, y: canvas.y - 20 }, { x: canvas.x + 50, y: canvas.y + 30 }, 400);
  await page.pause(300);
  const had = await edits();
  await hand.go(await place('[data-testid^="measurement-"] button'));
  await hand.press();
  await hand.go(await place(tid('inspector-input-value'), 0.3), 600);
  await page.pause(200);
  await picture('form-over');
  check((await page.evaluate(`document.querySelector('${tid('carried-says')}')?.textContent ?? ''`)).includes('in the frame “image”'), 'the property says what it becomes, and in which frame');
  check((await edits()) === had, 'nothing is changed before it is let go of');
  await hand.release();
  await page.pause(400);
  check((await edits()) === had + 1, 'let go of, it is one change');
  await page.click(tid('measure-tool'));

  console.log('more room around things, and the keys');
  const nodeWide = () => page.evaluate(`document.querySelector('.ov-node').offsetWidth + ' ' + document.querySelector('.ov-node').offsetHeight`);
  const still = await nodeWide();
  await page.evaluate(`(window.model.shell.arrangements.take('Usual'), window.model.shell.density = 'comfortable')`);
  await page.pause(500);
  check((await nodeWide()) === still, 'the nodes are as large as their layout says');
  const over = await page.evaluate(`[...document.querySelectorAll('.ov-sheet, .ov-float')].filter((e) => e.offsetParent !== null && e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY === 'visible').map((e) => e.dataset.testid ?? e.getAttribute('aria-label') ?? e.className)`);
  check(over.length === 0, `nothing is larger than its sheet (${over.join(', ')})`);
  await picture('comfortable');
  await page.evaluate(`(window.model.shell.density = 'compact', window.model.shell.keyList = true)`);
  await page.pause(300);
  await page.evaluate(`document.querySelector('[data-command="run.validate"]').scrollIntoView({ block: 'center' })`);
  await hand.tap(await place('[data-command="run.validate"]'));
  await page.key('F5', { code: 'F5', keyCode: 116 });
  await page.pause(150);
  check((await page.evaluate(`document.querySelector('${tid('keys-answer')}').innerText`)).includes('Run'), 'it says whose keys these are');
  await picture('keys');
  await page.key('Escape', { keyCode: 27 });
  await page.key('Escape', { keyCode: 27 });
  await page.pause(200);

  console.log('a file of the project, put on a property and on the graph');
  await page.evaluate(`(() => {
    const m = window.model, p = m.bench.project;
    m.doc.path ??= 'C:/work/part.ovflow.json';
    p.folder = 'C:/work';
    p.load = async () => {};
    p.all = p.entries = ['pictures/part_a.png', 'pictures/part_b.png', 'bracket.ovpattern.json'].map((path) => ({ path, category: path.endsWith('png') ? 'image' : 'resource', bytes: 1, references: [] }));
    p.memory.set('fold:pictures', true);
    m.select(['load']);
    m.shell.show('project');
  })()`);
  await page.pause(400);
  const batches = () => page.evaluate(`window.backend.callsTo('applyEdits').map(([c]) => c)`);
  await hand.tap(await place(tid('choose-file-path')));
  await page.pause(250);
  await picture('properties-4-files');
  await page.key('Escape', { keyCode: 27 });
  const sent = (await batches()).length;
  await hand.go(await place(tid('file-pictures/part_b.png'), 0.4));
  await hand.press();
  const target = await place(tid('inspector-input-path'), 0.6);
  await hand.go({ x: target.x - 260, y: target.y + 120 }, 500);
  await picture('properties-5-carried');
  await hand.go(target, 400);
  await page.pause(150);
  await picture('properties-6-over');
  check(await page.evaluate(`document.querySelector('${tid('inspector-input-path')}').classList.contains('here')`), 'the property says that it takes the file');
  check((await batches()).length === sent, 'nothing is changed before it is let go of');
  await hand.release();
  await page.pause(400);
  const put = (await batches()).at(-1);
  check((await batches()).length === sent + 1 && put[0].op === 'set_binding' && put[0].binding.const.endsWith('part_b.png'), `let go of, it reads it: ${JSON.stringify(put)}`);
  await hand.go(await place(tid('file-bracket.ovpattern.json'), 0.4));
  await hand.press();
  const pane = await page.evaluate(`(() => { const r = document.querySelector('.svelte-flow__pane').getBoundingClientRect(); return { x: r.left + r.width * 0.45, y: r.top + r.height * 0.75 }; })()`);
  await hand.go(pane, 700);
  await page.pause(250);
  await picture('properties-7-node');
  await hand.release();
  await page.pause(400);
  const added = (await batches()).at(-1);
  check(added[0].op === 'add_node' && added.some((c) => c.op === 'set_binding'), 'on the graph it is the node that reads it');
  await page.pause(500);
  if (stop) await stop();
});
console.log(failed === 0 ? '\npassed' : `\n${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
