// Inputs and outputs put into another order with a real pointer and from the
// keyboard, in a page with answers of the test backend: what the hand sees,
// and what the document is told. Not the application.
//
//   pnpm bench:build && node bench/arranging.mjs [output folder]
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

await inBrowser(join(here, 'dist'), 9385, async (page, site) => {
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const tid = (id) => `[data-testid="${id}"]`;
  const hand = handOf(page);
  const edits = () => page.evaluate(`window.backend.callsTo('applyEdit').length`);
  const of = (side) => page.evaluate(`[...document.querySelectorAll('${tid(`arranged-${side}`)} > [data-item]')].map((e) => e.dataset.item).join(' ')`);
  const order = () => of('inputs');
  const tops = () => page.evaluate(`Object.fromEntries([...document.querySelectorAll('${tid('arranged-inputs')} > [data-item]')].map((e) => [e.dataset.item, Math.round(e.getBoundingClientRect().top)]))`);
  const middle = (selector, x = 0.5) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { x: r.left + r.width * ${x}, y: r.top + r.height / 2 }; })()`);
  const item = (id) => `${tid('arranged-inputs')} > [data-item="${id}"]`;

  await page.send('Page.navigate', { url: `${site}/?page=window&inputs=1&theme=dark&r=${Math.random()}` });
  await page.pause(150);
  await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
  await page.evaluate(`(window.model.shell.side = 'workflow', window.model.runWorkflow())`);
  await page.pause(700);
  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;
  await picture('arranging-0');
  const START = 'image_path recipe part_width part_height #Limits width_tolerance height_tolerance max_ratio #Edge detection';
  check((await order()) === START, 'they stand as the workflow arranges them');

  console.log('one row, over a heading');
  const before = { edits: await edits(), tops: await tops() };
  await hand.go(await middle(`${item('recipe')} .name`));
  await hand.press();
  const over = await middle(item('height_tolerance'));
  await hand.go({ x: over.x, y: over.y + 4 }, 700);
  await page.pause(250);
  const during = await tops();
  await picture('arranging-1');
  check(during.part_width < before.tops.part_width && during['#Limits'] < before.tops['#Limits'] && during.max_ratio === before.tops.max_ratio, 'those it passed close up and the others stay');
  check((await edits()) === before.edits && (await order()) === START, 'nothing is changed before the hand lets go');
  await hand.release();
  await page.pause(50);
  const after = await tops();
  check((await order()) === 'image_path part_width part_height #Limits width_tolerance height_tolerance recipe max_ratio #Edge detection', 'it stands where it was let go');
  check(Object.keys(during).every((id) => id === 'recipe' || Math.abs(after[id] - during[id]) <= 1), 'no other row moves when the hand lets go');
  check((await edits()) === before.edits + 1, 'that is one change');
  check((await page.evaluate(`document.querySelectorAll('[data-testid^="input-definition-"]').length`)) === 0, 'and the click of it opens nothing');

  console.log('taken back');
  await hand.go(await middle(`${item('part_width')} .grip`));
  await hand.press();
  await hand.go(await middle(item('max_ratio')), 400);
  await page.key('Escape');
  await page.pause(300);
  await hand.release();
  check((await edits()) === before.edits + 1 && JSON.stringify(await tops()) === JSON.stringify(after), 'Escape puts it back and changes nothing');

  console.log('a group');
  const group = await middle(`${item('#Edge detection')} .fold`);
  await hand.go(group);
  await hand.press();
  await hand.go({ x: group.x, y: (await middle(item('#Limits'))).y }, 700);
  await page.pause(250);
  await picture('arranging-2');
  await hand.release();
  await page.pause(100);
  check((await order()).endsWith('part_height #Edge detection #Limits width_tolerance height_tolerance recipe max_ratio'), 'it goes with all that is in it');
  check((await page.evaluate(`document.querySelector('${item('#Edge detection')} .fold').ariaExpanded`)) === 'false', 'and stays folded');

  console.log('onto a folded group');
  await hand.go(await middle(`${item('part_height')} .grip`));
  await hand.press();
  const folded = await middle(item('#Edge detection'));
  await hand.go({ x: folded.x, y: folded.y + 4 }, 500);
  await hand.release();
  await page.pause(100);
  const held = await page.evaluate(`window.model.doc.workflow.interface.inputs.find((s) => s.title === 'Edge detection').members.at(-1)`);
  check(held === 'part_height' && !(await order()).includes('part_height'), 'it becomes its last one');

  console.log('from the keyboard');
  const now = await edits();
  await page.evaluate(`document.querySelector('${item('part_width')} .grip').focus()`);
  await page.key('ArrowUp', 'ArrowUp', 38);
  await page.waitFor(`document.querySelector('${tid('arranged-inputs')} > [data-item]').dataset.item === 'part_width'`, 'the move');
  check((await edits()) === now + 1 && (await page.evaluate(`document.activeElement.dataset.testid`)) === 'move-part_width', 'one step, and the focus goes along');
  check((await page.evaluate(`document.querySelector('${tid('arranged-inputs')} [aria-live]').textContent`)) === 'part_width: 1 of 2', 'and it is said');
  await picture('arranging-3');
  if (stop) await stop();
});
console.log(failed === 0 ? 'all checks passed' : `${failed} checks FAILED`);
process.exitCode = failed === 0 ? 0 : 1;
