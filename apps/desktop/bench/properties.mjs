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
  await page.waitFor(`document.documentElement.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
  await page.evaluate(`(async () => { const m = window.model; m.shell.side = null; await m.runWorkflow(); m.imageSelection = { node: 'load', port: 'image' }; m.select(['box']); m.editInImage('box', 'value', 'std.rectangle'); })()`);
  await page.pause(700);
  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;
  await picture('properties-0');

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
