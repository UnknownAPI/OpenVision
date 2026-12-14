// Connections let go of where they cannot end, what belongs to a node, the graph
// in order and from far away: in a page with answers of the test backend. Not
// the application; `e2e/wiring.mjs` does the same there.
//
//   pnpm bench:build && node bench/wiring.mjs [output folder]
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

await inBrowser(join(here, 'dist'), 9381, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r && r.width > 0 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const told = (method) => page.evaluate(`window.backend.calls.filter(([name]) => name === '${method}').map(([, ...args]) => args)`);
  const port = async (node, id, side) => {
    const r = await box(`.svelte-flow__node[data-id="${node}"] .svelte-flow__handle.${side}[data-handleid="${id}"]`);
    return { x: r.x + r.w / 2, y: r.y + r.h / 2 };
  };
  await page.send('Page.navigate', { url: `${site}/?page=window&theme=${process.env.OV_THEME ?? 'light'}&r=${Math.random()}` });
  await page.pause(150);
  await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
  await page.pause(500);
  const hand = handOf(page);
  await page.evaluate(`(() => {
    const b = window.backend;
    b.candidates = [{ node: 'threshold', port: 'image' }, { node: 'invert', port: 'image' }];
    b.ends = ['example.image.invert', 'std.image.threshold', 'example.image.flip'].map((node_type) => ({ node_type, port: 'image', wanted: true }));
    b.between = [{ node_type: 'std.image.count_nonzero', input: 'image', output: 'count' }];
    b.reaches = { gray: { reads: ['load'], read_by: ['invert', 'threshold'] } };
    b.calls.length = 0;
  })()`);

  const stop = process.env.OV_FILM ? await record(page, process.env.OV_FILM) : null;

  console.log('a connection into nothing');
  const canvas = await box('[data-pane]');
  const free = { x: canvas.x + canvas.w * 0.42, y: canvas.y + canvas.h * 0.8 };
  await hand.drag(await port('gray', 'image', 'source'), free);
  await page.waitFor(`document.querySelector('${tid('wire-example.image.invert')}') !== null`, 'what goes on from there', 5000);
  await page.pause(200);
  const menu = await box(tid('wire-menu'));
  check(Math.abs(menu.x - free.x) < 40 && menu.y < free.y && menu.y + menu.h <= canvas.y + canvas.h, 'the list stands at the end of the connection, all of it in the graph');
  check((await page.evaluate(`document.activeElement?.dataset.testid`)) === 'wire-query', 'one can type at once');
  await picture('wire-nothing');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(100);
  check((await box(tid('wire-menu'))) === null && (await told('applyEdits')).length === 0, 'Escape: nothing happened');
  await hand.drag(await port('gray', 'image', 'source'), free);
  await page.waitFor(`document.querySelector('${tid('wire-example.image.invert')}') !== null`, 'what goes on from there', 5000);
  await page.key('Enter', { keyCode: 13, text: '\r' });
  await page.pause(300);
  const [[commands] = []] = await told('applyEdits');
  check(commands?.length === 2 && commands[1].op === 'connect' && commands[1].from_node === 'gray', 'chosen, it is added and connected by one change');
  const made = commands?.[0].position;
  check(made !== undefined && Number.isFinite(made.x), `it stands where the connection ended (${JSON.stringify(made)})`);

  console.log('over a node, and at a port it does not fit');
  await page.evaluate(`window.backend.calls.length = 0`);
  const node = await box(tid('node-invert'));
  await hand.drag(await port('gray', 'image', 'source'), { x: node.x + node.w / 2, y: node.y + 14 });
  await page.pause(200);
  const asked = [...(await told('applyEdit')), ...(await told('applyEdits'))].flat(2);
  check(asked.some((c) => c?.op === 'connect' && c.to_node === 'invert' && c.to_port === 'image'), 'let go of over a node, it goes to the port that can be meant');
  const wrong = ['load', 'keep_depth'];
  wrong[1] = await page.evaluate(`document.querySelector('.svelte-flow__node[data-id="load"] .svelte-flow__handle.target:last-of-type, .svelte-flow__node[data-id="load"] .svelte-flow__handle.target').dataset.handleid`);
  await hand.drag(await port('gray', 'image', 'source'), await port(...wrong, 'target'));
  await page.waitFor(`document.querySelector('${tid('wire-title')}') !== null`, 'what would make it fit', 5000);
  await page.pause(200);
  check((await page.evaluate(`document.querySelector('${tid('wire-title')}').textContent`)).includes('does not fit'), `at ${wrong.join('.')} it says that it does not fit, and what would`);
  await picture('wire-conversion');
  await page.key('Escape', { keyCode: 27 });

  console.log('what belongs to a node');
  await page.click(tid('node-gray'));
  await page.key('F', { code: 'KeyF', keyCode: 70, modifiers: 8 });
  await page.pause(400);
  const apart = await page.evaluate(`[...document.querySelectorAll('.ov-node.ov-apart')].map((n) => n.dataset.testid)`);
  check(apart.length > 0 && !apart.includes('node-load') && !apart.includes('node-gray') && !apart.includes('node-threshold'), `what does not belong to it steps back: ${apart.join(', ')}`);
  await picture('follow');
  await page.key('F', { code: 'KeyF', keyCode: 70, modifiers: 8 });
  await page.pause(300);
  check((await page.evaluate(`document.querySelectorAll('.ov-apart').length`)) === 0, 'and comes back');

  console.log('in order');
  await page.evaluate(`window.backend.calls.length = 0`);
  await page.key('k', { code: 'KeyK', keyCode: 75, modifiers: 2 });
  await page.waitFor(`document.querySelector('${tid('palette-query')}') !== null`, 'the list of everything', 5000);
  await page.send('Input.insertText', { text: 'graph in order' });
  await page.pause(200);
  await page.key('Enter', { keyCode: 13, text: '\r' });
  await page.pause(900);
  const moves = (await told('updateLayout')).flat().filter((u) => u?.op === 'move_nodes');
  check(moves.length === 1 && Object.keys(moves[0].positions).length >= 8, `all nodes are moved in one step (${moves.length})`);
  await picture('tidy');

  console.log('from far away');
  const size = await box(tid('node-gray'));
  const zoomOf = () => page.evaluate(`Number(/scale\\(([\\d.]+)\\)/.exec(document.querySelector('.svelte-flow__viewport').style.transform)[1])`);
  const near = await zoomOf();
  for (let i = 0; i < 8 && (await zoomOf()) > 0.35; i++) {
    await page.click('.svelte-flow__controls-zoomout');
    await page.pause(250);
  }
  await page.pause(300);
  const far = await box(tid('node-gray'));
  check((await page.evaluate(`document.querySelector('[data-pane]').dataset.far`)) === 'true', 'the nodes say their names');
  check(Math.abs(far.h / size.h - (await zoomOf()) / near) < 0.01, 'and have the size they had');
  await picture('far');
  if (stop) await stop();
  process.exitCode = failed ? 1 : 0;
});
