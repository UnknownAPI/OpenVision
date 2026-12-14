// The window of the application in a page, with answers of the test backend:
// pictures of it, and whether its panels, menus and gestures do what they say.
// Not the application and not a person's judgement; `e2e/` drives the real one.
//
//   pnpm bench:build && node bench/shell.mjs [output folder]
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inBrowser } from '../e2e/pages.mjs';
import { layoutProblems } from '../e2e/viewer.mjs';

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
  const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
  const there = async (selector) => ((await box(selector))?.w ?? 0) > 0;
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const go = async (query = '') => {
    await page.send('Page.navigate', { url: `${site}/?page=window&${query}&r=${Math.random()}` });
    await page.pause(150);
    await page.waitFor(`document.documentElement.dataset.ready === 'true' && document.querySelectorAll('.svelte-flow__node').length > 2`, 'the window', 30_000);
    await page.pause(600);
  };
  for (const theme of ['dark', 'light']) {
    await go(`theme=${theme}`);
    await page.click('.svelte-flow__controls-fitview');
    await page.pause(400);
    await picture(`window-${theme}`);
    await page.evaluate(`window.model.runWorkflow()`);
    await page.pause(500);
    await page.evaluate(`window.model.focusNode(window.model.graph.nodes[2].id)`);
    await page.click(tid('lower-toggle'));
    await page.pause(400);
    await picture(`window-${theme}-results`);
  }

  // Light or dark as the system is set, until one chooses.
  await page.evaluate(`localStorage.clear()`);
  const dark = () => page.evaluate(`document.documentElement.classList.contains('dark')`);
  const system = (value) => page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value }] });
  await system('light');
  await go();
  const asLight = !(await dark());
  await system('dark');
  await page.pause(200);
  check(asLight && (await dark()), 'the theme is that of the system, and follows it');
  await page.click('[aria-label="Toggle theme"]');
  await system('light');
  await system('dark');
  await go();
  check(!(await dark()), 'a theme chosen by hand stays, in the next window too');
  await page.click('[aria-label="Theme of the system"]');
  await page.pause(100);
  check(await dark(), 'and is given back to the system');
  const node = () => box('.svelte-flow__node');
  const before = await node();
  await page.click('[aria-label="Put the panel away"]');
  await page.pause(400);
  let now = await node();
  check(Math.abs(now.x - before.x) < 1.5 && !(await there(tid('node-library'))), 'the panel put away: the graph stays where it was in the window');
  await page.click(tid('show-panel'));
  await page.pause(400);
  now = await node();
  check(Math.abs(now.x - before.x) < 1.5 && (await there(tid('workflow-panel'))), 'called back, it shows what it showed');
  await page.click(tid('view-nodes'));
  await page.pause(300);
  check((await there(tid('node-library'))) && !(await there(tid('workflow-panel'))), 'Nodes instead of Workflow');
  await picture('window-nodes');
  await page.key('1', { keyCode: 49, modifiers: 2 });
  await page.pause(250);
  check(await there(tid('workflow-panel')), 'Ctrl 1 shows the first');
  await page.click(tid('views-all'));
  await page.pause(250);
  await picture('window-views');
  await page.key('ArrowDown', { keyCode: 40 });
  await page.key('Enter', { keyCode: 13, text: '\r' });
  await page.pause(250);
  check((await there(tid('node-library'))) && !(await there(tid('views-list'))), 'the list by keyboard: the next one, and it closes');
  await page.click(tid('file-menu'));
  await page.pause(250);
  await picture('window-file');
  check(await there('[aria-label="Save as"]'), 'the file menu opens');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(150);
  check(!(await there('[aria-label="Save as"]')) && (await page.evaluate(`document.activeElement?.dataset.testid`)) === 'file-menu', 'Escape closes it and gives the focus back');

  // What the tray gives is put down beside the panel, and not on it.
  const gap = await box('[data-slot="resizable-handle"]');
  const library = await box(tid('node-library'));
  await page.drag({ x: gap.x + 5, y: gap.y + 300 }, { x: gap.x + 85, y: gap.y + 300 });
  await page.pause(300);
  check(Math.abs((await box(tid('node-library'))).w - library.w - 80) < 6, 'the gap between two sheets changes their width');
  const inside = await page.evaluate(`(() => {
    const pane = document.querySelector('.svelte-flow__pane').getBoundingClientRect();
    return [...document.querySelectorAll('.ov-sheet')].filter((s) => !s.closest('.ov-ground')).every((s) => { const r = s.getBoundingClientRect(); return r.right <= pane.left + 1 || r.left >= pane.right - 1 || r.top >= pane.bottom - 1; });
  })()`);
  check(inside, 'no sheet lies over the place of the graph');

  await page.click('[aria-label="Put the properties away"]');
  await page.click('[aria-label="Put the picture away"]');
  await page.pause(400);
  await picture('window-graph-alone');
  check((await there(tid('debug-run'))) && (await box('.svelte-flow__pane')).w > 900, 'without properties Run stands with the tools, and the graph has the room');
  await page.click(tid('show-viewer'));
  await page.click(tid('show-inspector'));
  await page.pause(300);
  check((await there(tid('image-viewer'))) && (await there(tid('inspector'))), 'both called back');

  await page.click(tid('viewer-maximise'));
  await page.pause(300);
  const on = await page.evaluate(`[[4, 4], [innerWidth - 4, 4], [4, innerHeight - 4], [innerWidth - 4, innerHeight - 4], [innerWidth / 2, innerHeight - 40], [100, 300]].filter(([x, y]) => !document.elementFromPoint(x, y)?.closest('[data-testid="viewer-panes"]')).length`);
  check(on === 0, 'the picture maximised lies over the whole window');
  await picture('window-maximised');
  await page.click(tid('viewer-maximise'));
  await page.pause(200);

  for (const [id, studio] of [['open-data', 'dataset-studio'], ['open-studio', 'calibration-studio']]) {
    await page.click(tid(id));
    await page.waitFor(`document.querySelector('${tid(studio)}') !== null`, studio);
    await page.pause(400);
    await picture(studio);
  }
  await page.click(tid('open-workflow'));
  await page.pause(400);
  check(await there('.svelte-flow__pane'), 'back to the workflow');
  // What a scenario looks for is brought to light as a person would do it.
  await page.evaluate(`window.model.shell.keep('nodes')`);
  await page.evaluate(`window.model.shell.show('workflow')`);
  await page.pause(200);
  await page.click('[aria-label="Search nodes"]');
  check(await there(tid('node-library')), 'a subject that stands only in the list is found there');
  await page.evaluate(`window.model.shell.keep('nodes')`);
  await page.click('[aria-label="Validate"]');
  await page.pause(200);
  check(!(await there('[aria-label="Validate"]')), 'an entry of the file menu is chosen, and the menu closes');
  for (const [w, h] of [[1100, 700], [1920, 1080]]) {
    await page.send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await page.pause(500);
    await picture(`window-${w}`);
    const over = await page.evaluate(`[...document.querySelectorAll('.ov-sheet')].filter((s) => { const r = s.getBoundingClientRect(); return r.right > innerWidth || r.bottom > innerHeight || r.left < 0; }).length`);
    await page.evaluate(`window.model.shell.show('workflow')`);
    await page.pause(200);
    check(await there(tid('view-nodes')), `both subjects stand in the row at ${w} × ${h}`);
    for (const font of ['', 'Verdana, DejaVu Sans, monospace']) {
      const whole = await page.evaluate(`(() => { document.body.style.fontFamily = ${JSON.stringify(font)}; const s = document.querySelector('${tid('view-workflow')} span'); return s.scrollWidth <= s.clientWidth; })()`);
      check(whole, `the name of the subject is whole at ${w} × ${h}${font ? ', in a wide font too' : ''}`);
    }
    await page.evaluate(`document.body.style.fontFamily = ''`);
    const problems = await page.evaluate(layoutProblems);
    check(problems.length === 0, `nothing is cut off at ${w} × ${h} ${problems.join('; ')}`);
    check(over === 0, `everything is inside a window of ${w} × ${h}`);
  }
});
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
