// A node taken from the library and put on the graph, in a page with answers of
// the test backend: what the hand sees at every moment, and what the document is
// told. Not the application; `e2e/placing.mjs` does the same there.
//
//   pnpm bench:build && node bench/placing.mjs [output folder]
//
// OV_FILM=<folder> records it at the pace of a hand.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { record } from '../e2e/film.mjs';
import { inBrowser } from '../e2e/pages.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = process.argv[2] ?? join(here, 'pictures');
mkdirSync(out, { recursive: true });
let failed = 0;
const check = (ok, what) => {
  console.log(`  ${ok ? 'ok' : 'FAILED'}: ${what}`);
  if (!ok) failed += 1;
};

await inBrowser(join(here, 'dist'), 9379, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r && r.width > 0 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const mouse = (type, x, y, modifiers = 0) => page.mouse(type, x, y, { modifiers });
  const proposal = () => page.evaluate(`document.querySelector('${tid('carried')}')?.dataset.proposal ?? null`);
  const told = (method) => page.evaluate(`window.backend.calls.filter(([name]) => name === '${method}').map(([, ...args]) => args)`);
  const transform = () => page.evaluate(`document.querySelector('.svelte-flow__viewport').style.transform`);
  await page.send('Page.navigate', { url: `${site}/?page=window&theme=dark&r=${Math.random()}` });
  await page.pause(150);
  await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
  await page.pause(500);
  await page.click(tid('view-nodes'));
  await page.pause(300);
  await picture('library');
  const tile = async () => {
    await page.click('[aria-label="Search nodes"]');
    await page.evaluate(`document.querySelector('[aria-label="Search nodes"]').select()`);
    await page.send('Input.insertText', { text: 'invert' });
    await page.pause(150);
    const row = await box(tid('library-example.image.invert'));
    return { x: row.x + 40, y: row.y + 14 };
  };
  const to = async (from, x, y, steps = 20) => {
    const n = film ? steps * 2 : steps;
    for (let i = 1; i <= n; i++) {
      const t = i / n;
      const s = t * t * (3 - 2 * t);
      await mouse('mouseMoved', from.x + (x - from.x) * s, from.y + (y - from.y) * s);
      await page.pause(8);
    }
    await page.pause(film ? 600 : 150);
    return { x, y };
  };

  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;
  let hand = await tile();
  await page.evaluate(`window.backend.calls.length = 0`);
  await picture('placing-0-search');
  await mouse('mouseMoved', hand.x, hand.y);
  await mouse('mousePressed', hand.x, hand.y);
  await page.pause(90);
  check(await page.evaluate(`document.querySelector('${tid('library-example.image.invert')}').classList.contains('pressed')`), 'the row answers to the press');
  await picture('placing-1-pressed');
  hand = await to(hand, hand.x + 60, hand.y + 30, 6);
  check((await box(tid('carried')))?.w > 0, 'it is a node as soon as it is moved');
  await picture('placing-2-held');
  const empty = await page.evaluate(`(() => { const r = document.querySelector('[data-pane]').getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
  const before = await transform();
  hand = await to(hand, empty.x + empty.w * 0.45, empty.y + empty.h * 0.75, 30);
  const held = await box(`${tid('carried')} .ov-node`);
  const zoom = await page.evaluate(`Number(/scale\\(([\\d.]+)\\)/.exec(${JSON.stringify(before)})?.[1])`);
  check(Math.abs(held.w - 224 * zoom) < 2, `it has the size it will have in the graph (${held.w.toFixed(1)} at zoom ${zoom.toFixed(2)})`);
  check(hand.x > held.x && hand.x < held.x + held.w && Math.abs(hand.y - held.y - 17 * zoom) < 12, 'and the hand holds it by its head');
  check((await page.evaluate(`document.querySelectorAll('.ov-port-candidate').length`)) > 0, 'the ports it belongs to are marked');
  await picture('placing-3-canvas');

  // Into the middle of a connection.
  const wire = await page.evaluate(`(() => { const p = document.querySelector('.svelte-flow__edge[data-id="gray:image"] .svelte-flow__edge-path, .svelte-flow__edge[data-id="threshold:image"] .svelte-flow__edge-path'); const at = p.getPointAtLength(p.getTotalLength() / 2).matrixTransform(p.getScreenCTM()); return { x: at.x, y: at.y }; })()`);
  hand = await to(hand, wire.x, wire.y + 1, 30);
  check((await proposal()) === 'wire', 'over a connection: it would go into it');
  check((await page.evaluate(`document.querySelectorAll('.ov-edge-opens').length`)) === 1, 'and that connection opens');
  await picture('placing-4-wire');
  hand = await to(hand, hand.x + 10, empty.y + empty.h * 0.8, 20);
  check((await proposal()) !== 'wire', 'the hand goes on, and it closes');
  await page.pause(200);
  const drawn = await page.evaluate(`(() => { const of = Object.fromEntries(window.model.graph.nodes.map((n) => [n.id, n.position.x])); return [...document.querySelectorAll('.svelte-flow__node')].every((n) => Math.abs(new DOMMatrix(getComputedStyle(n).transform).e - of[n.dataset.id]) < 0.6); })()`);
  check(drawn, 'and every node is where it was');
  check((await told('applyEdits')).length + (await told('applyEditsMoving')).length === 0, 'the document was told nothing yet');

  // Escape.
  await page.key('Escape', { keyCode: 27 });
  await page.pause(300);
  check((await box(tid('carried'))) === null && (await told('applyEdits')).length === 0, 'Escape: it goes back, nothing changed');
  await mouse('mouseReleased', hand.x, hand.y);
  check((await transform()) === before, 'the graph lies where it lay');

  // Once more, and let go in the connection.
  hand = await tile();
  await mouse('mouseMoved', hand.x, hand.y);
  await mouse('mousePressed', hand.x, hand.y);
  hand = await to(hand, wire.x, wire.y + 1, 40);
  const landing = await box('svg .landing');
  await mouse('mouseReleased', hand.x, hand.y);
  await page.pause(60);
  await picture('placing-5-let-go');
  await page.pause(500);
  const calls = await told('applyEditsMoving');
  check(calls.length === 1 && calls[0][0].length === 3 && Object.keys(calls[0][3]).length > 0, `one change: the node, two connections and the room for it (${JSON.stringify(calls[0]?.[0].map((c) => c.op))})`);
  const node = calls[0]?.[0][0].id;
  const put = await box(tid(`node-${node}`));
  check(put && landing && Math.abs(put.x - landing.x) < 2 && Math.abs(put.y - landing.y) < 2, 'it lies where it was shown to land');
  check((await page.evaluate(`window.model.selection`)).join() === node && (await box(tid('carried'))) === null, 'it is chosen, and the hand is empty');
  await picture('placing-6-put');

  // Beside an output, below the row.
  const out1 = await box(`${tid('node-load')} .svelte-flow__handle-right`);
  hand = await tile();
  await mouse('mouseMoved', hand.x, hand.y);
  await mouse('mousePressed', hand.x, hand.y);
  hand = await to(hand, out1.x + 50, out1.y + 55, 20);
  check((await proposal()) === 'near', 'beside a port: it would be connected to it');
  await picture('placing-7-near');
  await page.key('Escape', { keyCode: 27 });
  await mouse('mouseReleased', hand.x, hand.y);
  await page.pause(300);

  // By the edge of the canvas it comes along.
  hand = await tile();
  await mouse('mouseMoved', hand.x, hand.y);
  await mouse('mousePressed', hand.x, hand.y);
  hand = await to(hand, empty.x + empty.w * 0.5, empty.y + empty.h * 0.7, 20);
  const was = await transform();
  hand = await to(hand, hand.x, empty.y + empty.h - 8, 10);
  await page.pause(300);
  check((await transform()) !== was, 'at the edge the canvas comes along');
  await page.key('Escape', { keyCode: 27 });
  await mouse('mouseReleased', hand.x, hand.y);
  await page.pause(300);

  // Far away the graph's nodes say their names; so does the one in the hand.
  await page.key('-', { code: 'Minus', keyCode: 189, modifiers: 2 });
  await page.key('-', { code: 'Minus', keyCode: 189, modifiers: 2 });
  await page.key('-', { code: 'Minus', keyCode: 189, modifiers: 2 });
  await page.pause(300);
  hand = await tile();
  await mouse('mouseMoved', hand.x, hand.y);
  await mouse('mousePressed', hand.x, hand.y);
  hand = await to(hand, empty.x + empty.w * 0.5, empty.y + empty.h * 0.6, 20);
  const far = await page.evaluate(`(() => { const g = document.querySelector('[data-far]:not([data-testid="carried"])')?.dataset.far; const c = document.querySelector('${tid('carried')}'); return { graph: g, held: c?.dataset.far, says: c && getComputedStyle(c.querySelector('.ov-node'), '::after').content }; })()`);
  check(far.graph === 'true' && far.held === 'true' && far.says.includes('Invert'), `far away the node in the hand says its name like the others (${JSON.stringify(far)})`);
  await picture('placing-8-far');
  await page.key('Escape', { keyCode: 27 });
  await mouse('mouseReleased', hand.x, hand.y);
  await page.pause(300);
  // The pointer resting on a node and going on (its tip said and gone) takes nothing from it.
  const over = await page.evaluate(`(() => { const r = document.querySelector('.svelte-flow__node[data-id="threshold"]').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  await mouse('mouseMoved', over.x, over.y);
  await page.pause(900);
  await mouse('mouseMoved', empty.x + 10, empty.y + 10);
  await page.pause(300);
  const named = JSON.parse(await page.evaluate(`JSON.stringify([...document.querySelectorAll('.svelte-flow__node .ov-node')].map((n) => [n.dataset.name ?? null, getComputedStyle(n, '::after').content]))`));
  check(named.length > 3 && named.every(([name, says]) => name && says === JSON.stringify(name)), `far away every node still says its name after the pointer rested on one (${JSON.stringify(named)})`);
  await stop?.();
});
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
