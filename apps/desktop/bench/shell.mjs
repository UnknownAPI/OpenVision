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
    await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelector('.svelte-flow__pane') !== null`, 'the window', 30_000);
    await page.pause(600);
  };
  for (const theme of ['dark', 'light']) {
    await go(`theme=${theme}`);
    await page.click('[data-testid="fit-view"]');
    await page.pause(400);
    await picture(`window-${theme}`);
    await page.evaluate(`window.model.runWorkflow()`);
    await page.pause(500);
    await page.evaluate(`window.model.focusNode(window.model.graph.nodes[2].id)`);
    await page.click(tid('lower-toggle'));
    await page.pause(400);
    await picture(`window-${theme}-results`);
  }

  // The picture stays where it is, whatever is said about it.
  const canvasBox = () => box(`${tid('image-viewer')} canvas`);
  const quiet = await canvasBox();
  const spot = { x: quiet.x + quiet.w / 2, y: quiet.y + quiet.h / 2 };
  await page.mouse('mouseMoved', spot.x, spot.y, { buttons: 0 });
  await page.mouse('mouseMoved', spot.x + 3, spot.y + 3, { buttons: 0 });
  await page.pause(300);
  const over = await canvasBox();
  check((await there(tid('readout'))) && over.h === quiet.h && over.y === quiet.y, 'the value under the pointer does not move the picture');
  await picture('window-readout');
  // Shown again as a whole, with the properties beside it.
  await page.click('[data-testid="fit-view"]');
  await page.pause(400);
  const within = await page.evaluate(`(() => { const c = document.querySelector('.svelte-flow').getBoundingClientRect(); return Math.min(...[...document.querySelectorAll('.svelte-flow__node')].flatMap((n) => { const b = n.getBoundingClientRect(); return [b.left - c.left, c.right - b.right]; })); })()`);
  check(within >= 20, `the whole graph fits with room beside it (${within.toFixed(1)})`);

  // A node asked for elsewhere: led to, unless it is seen.
  const placeOf = (nth) => page.evaluate(`(() => { const c = document.querySelector('.svelte-flow').getBoundingClientRect(), id = window.model.graph.nodes.at(${nth}).id, b = document.querySelector('.svelte-flow__node[data-id="' + id + '"]').getBoundingClientRect(); return { x: b.left - c.left, seen: b.left >= c.left - 1 && b.right <= c.right + 1 && b.top >= c.top - 1 && b.bottom <= c.bottom + 1 }; })()`);
  const stood = await placeOf(0);
  await page.evaluate(`window.model.focusNode(window.model.graph.nodes[0].id)`);
  await page.pause(400);
  check(Math.abs((await placeOf(0)).x - stood.x) < 0.5, 'a node that is seen is chosen without moving the graph');
  // From the keys: the buttons fold away when the graph is narrow.
  for (let i = 0; i < 8; i++) (await page.key('=', { code: 'Equal', keyCode: 187, modifiers: 2 }), await page.pause(200));
  await page.pause(300);
  const far = (await placeOf(0)).seen ? -1 : 0;
  check(!(await placeOf(far)).seen, 'closer, not every node is in sight');
  await page.evaluate(`window.model.focusNode(window.model.graph.nodes.at(${far}).id)`);
  await page.pause(500);
  check((await placeOf(far)).seen, 'asked for elsewhere, the graph goes to it');
  await page.click('[data-testid="fit-view"]');
  await page.pause(300);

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
  await page.click('[aria-label="Use system theme"]');
  await page.pause(100);
  check(await dark(), 'and is given back to the system');
  const node = () => box('.svelte-flow__node');
  const before = await node();
  await page.click('[aria-label="Hide panel"]');
  await page.pause(400);
  let now = await node();
  check(Math.abs(now.x - before.x) < 1.5 && !(await there(tid('node-library'))), 'the panel put away: the graph stays where it was in the window');
  await page.click(tid('show-panel'));
  await page.pause(400);
  now = await node();
  check(Math.abs(now.x - before.x) < 1.5 && (await there(tid('workflow-panel'))), 'called back, it shows what it showed');
  await page.click(tid('view-nodes'));
  await page.pause(300);
  check((await there(tid('node-library'))) && !(await there(tid('workflow-panel'))), 'the node library instead of the overview');
  check((await page.evaluate(`document.querySelector('${tid('panel-view')}').dataset.value`)) === 'nodes', 'and the panel says which view it shows');
  await picture('window-nodes');
  // What scrolls fades out where more is hidden, and only there.
  const fades = () => page.evaluate(`(() => { const e = document.querySelector('${tid('node-library')} [data-fade="y"]'); if (!e) return null; const s = getComputedStyle(e); return [s.getPropertyValue('--ov-fade-top').trim(), s.getPropertyValue('--ov-fade-bottom').trim(), s.maskImage !== 'none']; })()`);
  check(JSON.stringify(await fades()) === '["1","0",true]', `the list of nodes fades out below, where more is, and not above (${JSON.stringify(await fades())})`);
  await page.evaluate(`document.querySelector('${tid('node-library')} [data-fade="y"]').scrollTop = 1e6`);
  await page.pause(300);
  check(JSON.stringify(await fades()) === '["0","1",true]', `scrolled to its end, above and not below (${JSON.stringify(await fades())})`);
  await page.evaluate(`document.querySelector('${tid('node-library')} [data-fade="y"]').scrollTop = 0`);
  await page.pause(300);
  await page.key('1', { keyCode: 49, modifiers: 2 });
  await page.pause(250);
  check(await there(tid('workflow-panel')), 'Ctrl 1 shows the first');
  await page.click(tid('panel-view'));
  await page.pause(250);
  await picture('window-views');
  await page.key('ArrowDown', { keyCode: 40 });
  await page.key('Enter', { keyCode: 13, text: '\r' });
  await page.pause(250);
  check((await there(tid('inputs-view'))) && !(await there(tid('panel-view-list'))), 'the list by keyboard: the next one, and it closes');
  await page.click(tid('place'));
  await page.pause(250);
  await picture('window-places');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(150);
  check(!(await there(tid('place-list'))) && (await page.evaluate(`document.activeElement?.dataset.testid`)) === 'place', 'the places: Escape closes them and the focus is back');
  await page.click(tid('file-menu'));
  await page.pause(250);
  await picture('window-file');
  check(await there('[aria-label="Save as"]'), 'the file menu opens');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(150);
  check(!(await there('[aria-label="Save as"]')) && (await page.evaluate(`document.activeElement?.dataset.testid`)) === 'file-menu', 'Escape closes it and gives the focus back');

  // What the tray gives is put down beside the panel, and not on it.
  await page.key('5', { keyCode: 53, modifiers: 2 });
  await page.pause(250);
  check(await there(tid('node-library')), 'Ctrl 5 the node library');
  const gap = await box('[aria-label="Width of the panel"]');
  const library = await box(tid('node-library'));
  check(gap.w >= 16, `the hand has ${gap.w} pixels between two sheets, 10 are seen`);
  // At the very edge of what can be taken hold of.
  const start = { x: gap.x + 1, y: gap.y + 300 };
  let while80 = null;
  const still = await node();
  await page.drag(start, { x: start.x + 80, y: start.y }, 8, async () => (while80 = [(await box(tid('node-library'))).w, (await node()).x]));
  check(Math.abs(while80[0] - library.w - 80) < 1.5, 'the width is under the hand while it is moved, not after');
  check(Math.abs(while80[1] - still.x) < 1.5, 'and the graph is not moved by it');
  const stored = () => page.evaluate(`window.backend.calls.filter(([name, command]) => name === 'updateLayout' && command?.op === 'set_viewport').length`);
  const storedBefore = await stored();
  const followed = await page.evaluate(`(async () => {
    const grip = document.querySelector('[aria-label="Width of the panel"]');
    const sheet = document.querySelector('aside[aria-label="Panel"]');
    const from = grip.getBoundingClientRect().x + 8;
    const send = (type, x) => grip.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: 300, button: 0, pointerId: 1, bubbles: true }));
    grip.setPointerCapture = () => {};
    send('pointerdown', from);
    const apart = [];
    for (let i = 1; i <= 60; i++) {
      const x = from + Math.sin(i / 8) * 60;
      const want = sheet.offsetWidth;
      send('pointermove', x);
      await new Promise(requestAnimationFrame);
      apart.push(Math.abs(grip.getBoundingClientRect().x + 8 - x));
    }
    send('pointermove', from);
    send('pointerup', from);
    delete grip.setPointerCapture;
    return Math.max(...apart);
  })()`);
  check(followed < 1.5, `in every picture the edge is where the hand is (${followed.toFixed(2)} pixels at most)`);
  await page.pause(400);
  const storedNow = (await stored()) - storedBefore;
  check(storedNow <= 1, `the graph kept still is stored once when the panel stops, not in every picture (${storedNow})`);
  const at80 = (await box(tid('node-library'))).w;
  await page.key('ArrowLeft', { keyCode: 37 });
  await page.pause(80);
  check(Math.abs((await box(tid('node-library'))).w - at80 + 16) < 1, 'the arrow keys move it too');
  await page.key('Enter', { keyCode: 13, text: '\r' });
  await page.pause(80);
  check(Math.abs((await box(tid('node-library'))).w - 264) < 1, 'Enter gives the usual width back');
  await page.drag(start, { x: start.x - 200, y: start.y });
  const least = (await box(tid('node-library'))).w;
  check(Math.abs(least - 220) < 1, `and it stops at ${least} where its content would no longer fit`);
  await page.evaluate(`window.model.shell.usualSizes()`);
  const inside = await page.evaluate(`(() => {
    const pane = document.querySelector('.svelte-flow__pane').getBoundingClientRect();
    return [...document.querySelectorAll('.ov-sheet')].filter((s) => !s.closest('.ov-ground')).every((s) => { const r = s.getBoundingClientRect(); return r.right <= pane.left + 1 || r.left >= pane.right - 1 || r.top >= pane.bottom - 1; });
  })()`);
  check(inside, 'no sheet lies over the place of the graph');

  await page.evaluate(`window.model.select([])`);
  await page.click('[aria-label="Close the viewer"]');
  await page.pause(400);
  await picture('window-graph-alone');
  check((await there(tid('debug-run'))) && !(await there('aside[aria-label="Properties"]')) && (await box('.svelte-flow__pane')).w > 900, 'nothing chosen: no properties, Run stands below the graph, and the graph has the room');
  await page.click(tid('show-viewer'));
  await page.evaluate(`window.model.focusNode(window.model.graph.nodes[0].id)`);
  await page.pause(300);
  check((await there(tid('image-viewer'))) && (await there(tid('inspector'))), 'the picture called back, the properties come with a chosen node');

  await page.click(tid('viewer-maximise'));
  await page.pause(300);
  const on = await page.evaluate(`[[4, 4], [innerWidth - 4, 4], [4, innerHeight - 4], [innerWidth - 4, innerHeight - 4], [innerWidth / 2, innerHeight - 40], [100, 300]].filter(([x, y]) => !document.elementFromPoint(x, y)?.closest('[data-testid="viewer-panes"]')).length`);
  check(on === 0, 'the picture maximised lies over the whole window');
  await picture('window-maximised');
  await page.click(tid('viewer-maximise'));
  await page.pause(200);

  // Opened and closed in quick succession: it turns round, and ends where it was sent last.
  const toggled = await page.evaluate(`(async () => {
    const wait = (ms) => new Promise((r) => setTimeout(r, ms));
    // Put away and called back by the person, with a node chosen.
    window.model.focusNode(window.model.graph.nodes[0].id);
    const shell = window.model.shell;
    shell.inspector = false;
    let leaving = 1;
    // Until it is seen on its way: a page without a window is not drawn at an even pace.
    for (let i = 0; i < 60 && leaving === 1; i++) { await new Promise(requestAnimationFrame); const going = document.querySelector('aside[aria-label="Properties"]'); if (!going) break; leaving = Math.min(leaving, getComputedStyle(going).opacity); }
    const graph = document.querySelector('[data-testid="pane-0"]').offsetWidth;
    shell.inspector = true; await wait(40); shell.inspector = false; await wait(30); shell.inspector = true;
    const back = () => { const all = document.querySelectorAll('aside[aria-label="Properties"]'); return all.length === 1 && getComputedStyle(all[0]).opacity === '1'; };
    for (const until = performance.now() + 5000; !back() && performance.now() < until; ) await wait(50);
    await wait(400);
    return { leaving: Number(leaving), graph, n: document.querySelectorAll('aside[aria-label="Properties"]').length, after: getComputedStyle(document.querySelector('aside[aria-label="Properties"]')).opacity };
  })()`);
  check(toggled.leaving > 0 && toggled.leaving < 1 && toggled.n === 1 && toggled.after === '1', `a panel that leaves can be called back on its way (${JSON.stringify(toggled)})`);
  await page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }, { name: 'prefers-color-scheme', value: 'dark' }] });
  // Gone with the second picture of the screen: nothing moved in between.
  await page.evaluate(`(async () => { window.model.shell.inspector = false; for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame); })()`);
  check(!(await there('aside[aria-label="Properties"]')), 'without movement, where a person wants none');
  await page.evaluate(`window.model.shell.inspector = true`);
  await page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });

  // Everything by name.
  await page.key('k', { keyCode: 75, modifiers: 2 });
  await page.pause(250);
  check((await page.evaluate(`document.activeElement?.dataset.testid`)) === 'palette-query', 'Ctrl K: the list of everything, ready to type');
  await picture('window-palette');
  await page.send('Input.insertText', { text: 'threshold' });
  await page.pause(150);
  await picture('window-palette-found');
  check((await page.evaluate(`document.querySelectorAll('${tid('palette-item')}').length`)) > 1, 'nodes are found by name');
  await page.key('Escape', { keyCode: 27 });
  await page.pause(100);
  check(!(await there(tid('palette'))), 'Escape closes it');

  // The project: its files, and a workflow opened beside the other one.
  await page.key('6', { keyCode: 54, modifiers: 2 });
  await page.pause(200);
  await page.click(tid('open-folder'));
  await page.waitFor(`document.querySelector('[data-testid="file-planar.ovflow.json"]') !== null`, 'the files of the project', 5000);
  await page.pause(300);
  await picture('window-project');
  const stays = await node();
  await page.click(tid('file-planar.ovflow.json'));
  await page.waitFor(`document.querySelector('${tid('document-tabs')}') !== null`, 'the tabs', 5000);
  await page.pause(400);
  await picture('window-tabs');
  check((await page.evaluate(`window.model.bench.documents.length`)) === 2, 'a file is opened beside the one that is there');
  await page.evaluate(`window.model.bench.show(window.model)`);
  await page.pause(300);
  now = await node();
  check(Math.abs(now.x - stays.x) < 1.5 && Math.abs(now.y - stays.y) < 1.5, 'the first one is where it was, also below the tabs');
  await page.key('\\', { keyCode: 220, modifiers: 2 });
  await page.pause(500);
  await picture('window-split');
  const halves = [await box(tid('pane-0')), await box(tid('pane-1'))];
  check(halves[1] && halves[1].x >= halves[0].x + halves[0].w + 9, 'Ctrl \\ puts two beside each other');
  await page.click(`${tid('pane-1')} .svelte-flow__pane`);
  await page.pause(250);
  check((await page.evaluate(`window.model.bench.focus`)) === 1, 'the one touched is worked on');
  await page.evaluate(`window.model.bench.split()`);
  // The window closed and opened again.
  await page.evaluate(`(window.model.shell.sideWidth = 310, window.model.shell.lower = false)`);
  await page.pause(600);
  await go('empty=1');
  const again = await page.evaluate(`({ w: document.querySelector('aside[aria-label="Panel"]').offsetWidth, side: window.model.shell.side, folder: window.model.bench.project.folder, open: window.model.bench.documents.map((m) => m.doc.path) })`);
  check(again.w === 310 && again.side === 'project' && again.folder === 'C:/work/calibration', 'the next window has the same panels, sizes and project');
  await page.evaluate(`localStorage.clear()`);
  await go();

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
  await page.evaluate(`window.model.shell.show('workflow')`);
  await page.pause(200);
  await page.click('[aria-label="Search nodes"]');
  check(await there(tid('node-library')), 'a view that is not shown is found through the list of views');
  await page.click('[aria-label="Validate"]');
  await page.pause(200);
  check(!(await there('[aria-label="Validate"]')), 'an entry of the file menu is chosen, and the menu closes');
  // With several nodes chosen the bar holds more; what precedes the tools
  // varies, so they are measured and give way: nothing lies over anything at
  // any width the window can have (960 px and up), with room below.
  const crossing = `(() => {
    const bar = document.querySelector('[data-testid="toolbar"]');
    const items = [...bar.querySelectorAll('button, [role="switch"], input')].filter((e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden').map((e) => [e.getAttribute('aria-label') || e.dataset.testid, e.getBoundingClientRect()]);
    const outer = bar.getBoundingClientRect();
    for (const [n, r] of items) if (r.left < outer.left - 1 || r.right > outer.right + 1) return n + ' goes past the bar';
    for (let i = 0; i < items.length; i++) for (let j = i + 1; j < items.length; j++) {
      const [a, r] = items[i], [b, s] = items[j];
      const inside = (p, c) => p.left <= c.left && p.right >= c.right;
      if (Math.min(r.right, s.right) - Math.max(r.left, s.left) > 1 && !inside(r, s) && !inside(s, r)) return a + ' lies over ' + b;
    }
    return '';
  })()`;
  const crossed = [];
  const moved = [];
  const runAt = `(() => { const r = document.querySelector('[data-testid="toolbar"] [title^="Run the workflow"]')?.getBoundingClientRect(); return r ? [r.x, r.y] : null; })()`;
  for (let w = 1600; w >= 620; w -= 20) {
    await page.send('Emulation.setDeviceMetricsOverride', { width: w, height: 760, deviceScaleFactor: 1, mobile: false });
    await go();
    await page.evaluate(`window.model.select([])`);
    await page.pause(300);
    const none = await page.evaluate(runAt);
    await page.evaluate(`window.model.select(Object.keys(window.model.current.nodes).slice(0, 1))`);
    await page.pause(300);
    const one = await page.evaluate(runAt);
    await page.evaluate(`window.model.select(Object.keys(window.model.current.nodes).slice(0, 2))`);
    await page.pause(300);
    const two = await page.evaluate(runAt);
    // From one node to two the bar alone changes, at every width; from none to one the
    // side panel gives way to the properties below the window's least width (960 px).
    const same = (a, b) => Math.abs(a[0] - b[0]) < 1 && Math.abs(a[1] - b[1]) < 1;
    if (!none || !one || !two || !same(one, two) || (w >= 960 && !same(none, two))) moved.push(`${w}: ${JSON.stringify(none)}, one ${JSON.stringify(one)}, two ${JSON.stringify(two)}`);
    const wrong = await page.evaluate(crossing);
    if (wrong) crossed.push(`${w}: ${wrong}`);
    if (wrong && process.env.OV_SHOW_BAR) console.log(w, await page.evaluate(`[...document.querySelector('[data-testid="toolbar"]').querySelectorAll('*')].filter((e) => e.parentElement?.closest('[data-testid="toolbar"]') && e.getClientRects().length && (e.matches('button,input,span[class*="h-4"],[data-testid]'))).map((e) => (e.getAttribute('aria-label') || e.dataset.testid || 'sep') + ':' + Math.round(e.getBoundingClientRect().width)).join(' ') + ' | bar ' + document.querySelector('[data-testid="toolbar"]').getBoundingClientRect().width`));
  }
  check(crossed.length === 0, `with two nodes chosen the bar is in order from 1600 to 620 px ${crossed.join('; ')}`);
  check(moved.length === 0, `with two nodes chosen Run stays where it was from 1600 to 620 px ${moved.join('; ')}`);
  // Where the label field has given way, Group asks for the name: a group can
  // be named at every width.
  const tightAt = () => page.evaluate(`Number(document.querySelector('[data-testid="selection-tools"]')?.dataset.tight ?? -1)`);
  // The widest window at which the field has gone (step 8), and one where Group went into the menu too (9 and on).
  const widths = [];
  for (let w = 900; w >= 620 && widths.length < 2; w -= 10) {
    await page.send('Emulation.setDeviceMetricsOverride', { width: w, height: 760, deviceScaleFactor: 1, mobile: false });
    await go();
    await page.evaluate(`window.model.select(Object.keys(window.model.current.nodes).slice(0, 2))`);
    await page.pause(200);
    const t = await tightAt();
    if (process.env.OV_SHOW_BAR) console.log(w, t, await page.evaluate(`Math.round(document.querySelector('[data-testid="toolbar"]').parentElement.getBoundingClientRect().width)`));
    if ((widths.length === 0 && t === 8) || (widths.length === 1 && t >= 9)) widths.push([w, t]);
  }
  check(widths.length === 2, `the steps 8 and 9 are reached between 900 and 620 px (${JSON.stringify(widths)})`);
  for (const [w, level] of widths) {
    await page.send('Emulation.setDeviceMetricsOverride', { width: w, height: 760, deviceScaleFactor: 1, mobile: false });
    await go();
    await page.evaluate(`window.model.select(Object.keys(window.model.current.nodes).slice(0, 2))`);
    await page.pause(300);
    const tight = await tightAt();
    const groups = () => page.evaluate(`Object.values(window.model.current.groups).map((g) => g.label)`);
    if (tight < 8) {
      check(false, `at ${w} px the label field has given way (step ${tight})`);
      continue;
    }
    if (tight >= 9) {
      await page.click(tid('arrange-menu'));
      await page.pause(150);
      await page.click(tid('arrange-menu-group'));
    } else await page.click(tid('group-selection'));
    await page.pause(200);
    const focused = await page.evaluate(`document.activeElement?.dataset.testid`);
    check(focused === 'group-label-asked', `at ${w} px (step ${tight}, ${level} expected or more) Group asks for the name, in a field that has the focus (${focused})`);
    await page.send('Input.insertText', { text: 'Feeder' });
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await page.pause(300);
    check((await groups()).includes('Feeder'), `at ${w} px the group has the name given (${JSON.stringify(await groups())})`);
    await page.evaluate(`window.model.select(Object.keys(window.model.current.nodes).slice(2, 4))`);
    await page.pause(300);
    const before = (await groups()).length;
    if ((await tightAt()) >= 9) {
      await page.click(tid('arrange-menu'));
      await page.pause(150);
      await page.click(tid('arrange-menu-group'));
    } else await page.click(tid('group-selection'));
    await page.pause(200);
    await page.key('Escape', { keyCode: 27 });
    await page.pause(200);
    check((await groups()).length === before && (await page.evaluate(`document.activeElement?.dataset.testid`)) !== 'group-label-asked', `at ${w} px Escape asks no more and makes no group`);
  }
  for (const [w, h] of [[1100, 700], [960, 600], [1920, 1080]]) {
    await page.send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await page.pause(500);
    await picture(`window-${w}`);
    const over = await page.evaluate(`[...document.querySelectorAll('.ov-sheet')].filter((s) => { const r = s.getBoundingClientRect(); return r.right > innerWidth || r.bottom > innerHeight || r.left < 0; }).length`);
    await page.evaluate(`window.model.shell.show('workflow')`);
    await page.pause(200);
    check((await there(tid('panel-view'))) && (await there(tid('place'))), `the place and the view are named at ${w} × ${h}`);
    for (const font of ['', 'Verdana, DejaVu Sans, monospace']) {
      const whole = await page.evaluate(`(() => { document.body.style.fontFamily = ${JSON.stringify(font)}; return ['panel-view', 'place'].every((id) => { const s = document.querySelector('[data-testid="' + id + '"] span'); return s.scrollWidth <= s.clientWidth; }); })()`);
      check(whole, `their names are whole at ${w} × ${h}${font ? ', in a wide font too' : ''}`);
    }
    await page.evaluate(`document.body.style.fontFamily = ''`);
    const problems = await page.evaluate(layoutProblems);
    check(problems.length === 0, `nothing is cut off at ${w} × ${h} ${problems.join('; ')}`);
    check(over === 0, `everything is inside a window of ${w} × ${h}`);
  }
});
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
