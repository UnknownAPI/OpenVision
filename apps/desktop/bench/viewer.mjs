// The image viewer in a page: taking, drawing and measuring with a real
// pointer, over a real picture, with answers of the test backend. Not the
// application; `e2e/roi-editing.mjs` drives the real one.
//
//   pnpm bench:build && node bench/viewer.mjs [output folder]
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

await inBrowser(join(here, 'dist'), 9381, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  const text = (id) => page.evaluate(`document.querySelector('${tid(id)}')?.innerText ?? null`);
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const seen = () => page.evaluate(`window.__openvisionTest.viewers()[0]`);
  const cursor = () => page.evaluate(`getComputedStyle(document.querySelector('[aria-roledescription="image viewer"]')).cursor`);
  const box = () => page.evaluate(`window.model.doc.workflow.nodes.box.inputs.value.const`);
  const edits = () => page.evaluate(`window.backend.callsTo('applyEdit').length`);
  const on = async (x, y) => { const v = await seen(); return { x: v.area.left + v.view.x + x * v.view.scale, y: v.area.top + v.view.y + y * v.view.scale }; };
  let hand = { x: 700, y: 700 };
  let modifiers = 0;
  let buttons = 0;
  const go = async (to, ms = 450) => {
    const from = hand;
    const n = Math.max(2, Math.round(ms / 16));
    const began = performance.now();
    for (let i = 1; i <= n; i++) {
      const t = i / n;
      const s = t * t * (3 - 2 * t);
      hand = { x: from.x + (to.x - from.x) * s, y: from.y + (to.y - from.y) * s };
      await page.mouse('mouseMoved', hand.x, hand.y, { buttons, button: buttons ? 'left' : 'none', modifiers });
      const ahead = began + ms * t - performance.now();
      if (ahead > 0) await page.pause(ahead);
    }
    await page.pause(60);
  };
  const press = async () => { buttons = 1; await page.mouse('mousePressed', hand.x, hand.y, { modifiers }); await page.pause(60); };
  const release = async () => { buttons = 0; await page.mouse('mouseReleased', hand.x, hand.y, { modifiers }); await page.pause(180); };
  const near = (a, b, by) => Math.abs(a - b) <= by;

  await page.send('Page.navigate', { url: `${site}/?page=window&picture=1&theme=dark` });
  await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
  await page.evaluate(`(async () => { const m = window.model; m.shell.side = null; await m.runWorkflow(); m.imageSelection = { node: 'load', port: 'image' }; m.toggleOverlay('ring', 'value'); m.select(['box']); })()`);
  await page.pause(600);
  check((await seen())?.image?.width === 640, 'the picture is shown');
  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;

  console.log('the tools float, and cover nothing of the whole picture');
  const v0 = await seen();
  const foot = await page.evaluate(`document.querySelector('[aria-label="Tools of the picture"]').getBoundingClientRect().top`);
  check(v0.area.top + v0.view.y + 480 * v0.view.scale <= foot, 'the whole picture ends above them');
  await picture('viewer-0-still');

  console.log('a value taken by its handles and by its outline');
  await page.click(tid('edit-in-image-value'));
  await page.pause(250);
  await picture('viewer-1-editing');
  await go(await on(430, 283));
  check((await cursor()) === 'nwse-resize', `the pointer says which way the corner goes (${await cursor()})`);
  // Taken a few pixels beside its middle, it does not jump.
  await go({ x: hand.x + 5, y: hand.y + 3 }, 80);
  await press();
  await page.pause(40);
  const before = await box();
  await go(await on(470, 300), 500);
  check(/^\d.*×.*px$/.test(await text('live')), `its size goes along with the hand: ${await text('live')}`);
  await picture('viewer-2-resizing');
  const grown = await seen();
  const corner = grown.handles.find((h) => h.id === 'corner');
  const scale = grown.view.scale;
  check(near(corner.x, 470 - 5 / scale, 1) && near(corner.y, 300 - 3 / scale, 1), `it keeps its distance from the hand (${corner.x.toFixed(1)}, ${corner.y.toFixed(1)})`);
  await page.key('Escape', { keyCode: 27 });
  await page.pause(80);
  check(near((await seen()).handles.find((h) => h.id === 'corner').x, 430, 0.01), 'Escape: it is as it was');
  await release();
  check((await edits()) === 0 && JSON.stringify(await box()) === JSON.stringify(before), 'and nothing was changed');

  await go(await on(280, 193));
  check((await cursor()) === 'move', 'over the outline the whole of it can be taken');
  await press();
  await go(await on(300, 213), 350);
  await picture('viewer-3-moving');
  await release();
  check((await edits()) === 1 && near((await box()).center.x, 350, 1) && near((await box()).center.y, 258, 1), `taken by the outline it is moved, one change (${JSON.stringify((await box()).center)})`);
  await page.evaluate(`window.model.undo()`);
  await page.pause(150);
  check((await box()).center.x === 330, 'one undo takes it back');

  console.log('held on to what was found');
  await go(await on(330, 238));
  modifiers = 2;
  await press();
  await go(await on(223, 235), 500);
  await picture('viewer-4-held');
  await release();
  modifiers = 0;
  check((await box()).center.x === 219 && (await box()).center.y === 232, `with Ctrl its middle is exactly that of the hole (${JSON.stringify((await box()).center)})`);

  console.log('drawn');
  await page.key('d', { keyCode: 68 });
  await page.pause(120);
  check((await seen()).analysis.tool === 'draw', 'D takes the tool');
  await go(await on(390, 160));
  await press();
  await go(await on(484, 238), 500);
  check(/×/.test((await text('live')) ?? ''), `the size while it is drawn: ${await text('live')}`);
  await picture('viewer-5-drawing');
  await release();
  check(near((await box()).width, 94, 2) && (await seen()).analysis.tool === 'navigate', 'let go of, it is the value, and the hand is empty');

  console.log('measured, and the picture stays where it is');
  const still = (await seen()).view;
  await page.evaluate(`window.model.editInImage(null)`);
  await page.click(tid('measure-tool'));
  await page.pause(250);
  const after = (await seen()).view;
  check(after.x === still.x && after.y === still.y && after.scale === still.scale, 'the panel that opens moves nothing');
  await go(await on(219, 232));
  modifiers = 2;
  await press();
  await go(await on(435, 201), 600);
  check(/px · /.test((await text('live')) ?? ''), `length and angle: ${await text('live')}`);
  await picture('viewer-6-measuring');
  await release();
  modifiers = 0;
  const shape = (await seen()).measurements.items[0]?.shape;
  check(JSON.stringify(shape?.to) === '[437,199]', `from middle to middle (${JSON.stringify(shape)})`);
  await picture('viewer-7-measured');

  console.log('moved with any tool');
  await go(await on(320, 120));
  await page.send('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  await press();
  await go({ x: hand.x + 40, y: hand.y + 25 }, 250);
  await release();
  await page.send('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
  const panned = await seen();
  check(near(panned.view.x, after.x + 40, 1) && panned.analysis.tool === 'measure' && panned.measurements.items.length === 1, 'the space bar moves the picture and keeps the tool');

  console.log('as large as the window');
  await page.click(tid('measure-tool'));
  await page.click(tid('viewer-maximise'));
  await page.click('[aria-label="Overlay layers"]');
  await page.click('[aria-label="Histogram"]');
  await page.pause(400);
  const beside = await page.evaluate(`(() => { const a = document.querySelector('${tid('viewer-aside')}').getBoundingClientRect(); const c = document.querySelector('[aria-roledescription="image viewer"]').getBoundingClientRect(); return a.left >= c.right - 1; })()`);
  check(beside, 'what belongs to the picture stands beside it');
  const large = await seen();
  check(large.view.scale > 1.5 * panned.view.scale, `the same part of it, larger (${panned.view.scale.toFixed(2)} → ${large.view.scale.toFixed(2)})`);
  await page.click('[aria-label="More about ring:value"]');
  await page.pause(150);
  await picture('viewer-8-maximised');
  await page.click('[aria-label="Overlay layers"]');
  await page.click('[aria-label="Histogram"]');
  await page.click(tid('viewer-maximise'));
  await page.pause(300);
  const back = await seen();
  check(near(back.view.x, panned.view.x, 0.5) && near(back.view.y, panned.view.y, 0.5) && back.view.scale === panned.view.scale, 'and back, it is seen as before');
  if (stop) await stop();
});
process.exit(failed ? 1 : 0);
