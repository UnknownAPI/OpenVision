// The annotation editor in a page: drawing, changing and painting with a real
// pointer, over a real picture, with a stand-in for the dataset service. Not
// the application; `e2e/dataset-studio.mjs` drives the real one.
//
//   pnpm bench:build && node bench/annotate.mjs [output folder]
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

await inBrowser(join(here, 'dist'), 9382, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  const text = (id) => page.evaluate(`document.querySelector('${tid(id)}')?.innerText ?? null`);
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const view = () => page.evaluate(`(() => { const c = document.querySelector('${tid('data-canvas')}'), r = c.getBoundingClientRect(); return { left: r.left, top: r.top, bottom: r.bottom, scale: +c.dataset.scale, x: +c.dataset.x, y: +c.dataset.y, clicked: +c.dataset.clicked, ready: c.dataset.ready }; })()`);
  const cursor = () => page.evaluate(`getComputedStyle(document.querySelector('${tid('data-canvas')}')).cursor`);
  const edits = () => page.evaluate(`window.edits.length`);
  const edit = () => page.evaluate(`window.edits.at(-1) ?? null`);
  const of = (what) => page.evaluate(`window.model.data.annotate.${what}`);
  const on = async (x, y) => { const v = await view(); return { x: v.left + v.x + x * v.scale, y: v.top + v.y + y * v.scale }; };
  let hand = { x: 700, y: 600 };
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
  const release = async () => { buttons = 0; await page.mouse('mouseReleased', hand.x, hand.y, { modifiers }); await page.pause(200); };
  const tap = async (to, ms) => { await go(to, ms); await press(); await release(); };
  const shape = async (id) => {
    if (!(await page.evaluate(`document.querySelector('${tid(`tool-${id}`)}') !== null`))) await page.click(tid('tool-shapes'));
    await page.pause(120);
    await page.click(tid(`tool-${id}`));
    await page.pause(120);
  };

  await page.send('Page.navigate', { url: `${site}/?page=annotate&theme=dark` });
  await page.waitFor(`document.querySelector('${tid('data-canvas')}')?.dataset.ready === 'true'`, 'the sample', 30_000);
  await page.pause(400);
  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;

  console.log('the tools float, and cover nothing of the whole picture');
  const v0 = await view();
  const foot = await page.evaluate(`document.querySelector('[aria-label="Annotation tools"]').getBoundingClientRect().top`);
  check(v0.top + v0.y + 480 * v0.scale <= foot, 'the whole picture ends above them');
  await picture('annotate-0-still');

  console.log('a rectangle drawn');
  await shape('std.rectangle');
  await go(await on(405, 168));
  await press();
  await go(await on(470, 232), 700);
  check((await text('annotate-live')) !== null, `its size while it is drawn: ${await text('annotate-live')}`);
  await picture('annotate-1-drawing');
  check((await edits()) === 0, 'nothing is changed before it is let go of');
  await release();
  check((await edits()) === 1 && (await edit()).edit === 'draw', 'let go of, it is one change');

  console.log('a polygon, corner by corner');
  await shape('std.polygon');
  const corners = [[304, 274], [404, 282], [402, 306], [302, 298]];
  for (const [x, y] of corners.slice(0, 3)) await tap(await on(x, y), 380);
  await go(await on(350, 262), 350);
  check((await text('annotate-live')) === 'the outline crosses itself', 'it says that the outline would cross itself');
  await picture('annotate-2-crossing');
  await tap(await on(250, 330), 380);
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: 2 });
  check((await view()).clicked === 3 && (await edits()) === 1, 'Ctrl Z takes the last corner back, not the rectangle');
  await tap(await on(...corners[3]), 380);
  const first = await on(...corners[0]);
  await go({ x: first.x + 5, y: first.y + 3 }, 380);
  check((await text('annotate-live')) === 'closes it, 4 corners', 'near the first corner it says that it ends there');
  await picture('annotate-3-closing');
  await press();
  await release();
  check((await edits()) === 2 && (await edit()).points.length === 4, 'and a click there ends it');

  console.log('changed by its handles and as a whole');
  await page.key('v', { code: 'KeyV', keyCode: 86 });
  await tap(await on(354, 278), 400);
  check((await of('selected.length')) === 1, 'a click on an outline selects it');
  await go(await on(404, 282), 350);
  check((await cursor()) === 'move', `the pointer says that a corner is taken (${await cursor()})`);
  await press();
  await go(await on(430, 262), 600);
  await picture('annotate-4-corner');
  await release();
  check((await edit()).change?.set === 'handle' && (await edits()) === 3, 'one change');
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: 2 });
  await page.pause(250);

  console.log('an area painted and erased');
  await page.key('2', { code: 'Digit2', keyCode: 50 });
  check((await of('cls')) === 'print', 'a number chooses the class');
  await page.key('b', { code: 'KeyB', keyCode: 66 });
  await page.evaluate(`window.model.data.annotate.radius = 14`);
  await go(await on(160, 130), 400);
  const before = await edits();
  await press();
  for (const at of [[200, 124], [250, 140], [300, 132], [350, 146]]) await go(await on(...at), 260);
  await picture('annotate-5-painting');
  check((await edits()) === before, 'the stroke is drawn before anything is stored');
  await release();
  check((await edits()) === before + 1 && (await edit()).edit === 'draw_mask', 'one stroke is one change');
  await page.key('e', { code: 'KeyE', keyCode: 69 });
  await go(await on(250, 100), 300);
  await press();
  await go(await on(258, 180), 420);
  await release();
  check((await edit()).change?.erase === true, 'the eraser takes away from the same area');
  await picture('annotate-6-erased');

  console.log('back to the first class, with its tool');
  await page.key('1', { code: 'Digit1', keyCode: 49 });
  check((await of('tool.draw')) === 'std.polygon' && (await of('cls')) === 'dirt', 'the class brings back the tool it was drawn with');
  await picture('annotate-7-back');
  if (stop) await stop();
});
console.log(failed === 0 ? 'passed' : `${failed} failed`);
process.exitCode = failed === 0 ? 0 : 1;
