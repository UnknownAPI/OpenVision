// The samples of a dataset in a page: looked at, found, chosen and changed
// together, with a stand-in for the dataset service. Not the application;
// `e2e/dataset-studio.mjs` drives the real one.
//
//   pnpm bench:build && node bench/datasets.mjs [output folder]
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

await inBrowser(join(here, 'dist'), 9384, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const place = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, top: r.top }; })()`);
  const edits = () => page.evaluate(`window.edits`);
  const tile = (n) => `${tid('data-sample')}[data-sample="s00000${n}"]`;
  const hand = handOf(page);

  await page.send('Page.navigate', { url: `${site}/?page=annotate&tab=samples&theme=dark` });
  await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelectorAll('${tid('data-sample')}').length > 3`, 'the samples', 30_000);
  await page.pause(500);
  const film = process.env.OV_FILM;
  const stop = film ? await record(page, film) : null;
  await picture('datasets-0');

  console.log('one sample, several samples');
  const before = (await place(tile(2))).top;
  await hand.tap(await place(tile(1)));
  await page.pause(200);
  await picture('datasets-1-one');
  check((await place(tile(2))).top === before, 'the pictures stay where they are when one is chosen');
  await hand.go(await place(tile(4)));
  hand.at.modifiers = 8;
  await hand.press();
  await hand.release();
  hand.at.modifiers = 0;
  await page.pause(200);
  await picture('datasets-2-several');
  check((await page.evaluate(`document.querySelector('${tid('data-selected')}').innerText`)) === '4 selected', 'a range is chosen');

  console.log('where the work stands');
  await hand.tap(await place(tid('data-journey')));
  await page.pause(250);
  await picture('datasets-9-journey');
  check((await place(tile(2))).top === before, 'the steps lie over the pictures and move none');
  await page.key('Escape', { keyCode: 27 });

  console.log('conditions, order');
  await hand.tap(await place(tid('data-filter-open')));
  await page.pause(250);
  await picture('datasets-3-filter');
  check((await place(tile(2))).top === before, 'a sheet lies over the pictures and moves none');
  await page.key('Escape', { keyCode: 27 });
  await hand.tap(await place(tid('data-order-open')));
  await page.pause(250);
  await picture('datasets-4-view');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(100);
  check((await edits()).length === 0, 'looking changes nothing');
  await page.click(tid('data-table'));
  await page.pause(200);
  await picture('datasets-5-table');

  console.log('what was found');
  await page.click(tid('data-tab-evaluate'));
  await page.waitFor(`document.querySelector('${tid('study-e0001')}') !== null`, 'the studies');
  await hand.tap(await place(tid('study-e0001')));
  await page.waitFor(`document.querySelector('${tid('study-metrics-table')}') !== null`, 'the study');
  await page.pause(300);
  await picture('datasets-6-study');
  const cell = await page.evaluate(`[...document.querySelectorAll('[data-testid^="confusion-"]')].find((c) => !c.disabled && !c.classList.contains('right'))?.dataset.testid ?? null`);
  if (cell) {
    await hand.tap(await place(tid(cell)));
    await page.pause(300);
    check((await page.evaluate(`document.querySelectorAll('${tid('results-only')}').length`)) === 2, 'a cell leads to its results: what it is, what was said');
  }
  await page.click(tid('study-tab-results'));
  await page.waitFor(`document.querySelector('[data-testid^="result-s"]') !== null`, 'the results');
  await page.click('[data-testid^="result-s"]');
  await page.pause(400);
  await picture('datasets-7-results');
  await page.click(tid('study-tab-thresholds'));
  await page.waitFor(`document.querySelector('${tid('plot-cut')}') !== null`, 'the thresholds');
  const value = () => page.evaluate(`document.querySelector('${tid('threshold-value')}').value`);
  const grip = await place(`${tid('plot-cut')} .grip`);
  await hand.drag(grip, { x: grip.x - 90, y: grip.y }, 600);
  const low = await value();
  await hand.drag(await place(`${tid('plot-cut')} .grip`), { x: grip.x + 90, y: grip.y }, 600);
  check(Number(await value()) > Number(low), `the threshold goes with the hand (${low} to ${await value()})`);
  await picture('datasets-8-thresholds');
  if (stop) await stop();
});
console.log(failed === 0 ? '\npassed' : `\n${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
