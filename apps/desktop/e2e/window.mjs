// End-to-end scenario: the window itself (docs/ux/README.md, "The window").
//
// - panels are put away, called back and pulled wider; the graph stays where
//   it is in the window while that happens;
// - subjects of the panel, the file menu, the theme and the list of
//   everything (Ctrl K), by pointer and by keyboard, and where the focus is
//   afterwards;
// - a run, its results and its problems in this window, as `ov` says them;
// - the files of a folder, two workflows in tabs and beside each other, each
//   with its own edits and undo steps;
// - changes that are not saved set aside as an experiment, run on both sides
//   as `ov` computes them, taken over; a file renamed with what names it;
// - closed and opened again: the same folder, workflows, panels and places;
//   a workflow that has gone meanwhile is named and nothing else is lost.
// - the project: named after its folder when opened, renamed by a person
//   (openvision.project.json, the window title); a file dragged to another
//   folder with what names it; a pretrained model fetched only after its
//   licence, source and SHA-256 were shown, and one that is not as pinned
//   refused; closing with unsaved work offers Save, Don't save and Cancel; a
//   new project from a template, its files ordinary (`ov test` passes).
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/window.mjs
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ov, run, scenario } from './app.mjs';
import { handOf } from './hand.mjs';

const example = resolve(dirname(fileURLToPath(import.meta.url)), '../../../examples/foreground-ratio');
const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');
/** A model the scenario offers from a folder of its own: no download from the internet. */
const TINY = { bytes: Buffer.from('a tiny file that stands for a model\n'), licence: 'CC0-1.0 (made by the scenario)' };
TINY.sha256 = sha256(TINY.bytes);

await scenario(
  'window',
  9351,
  (file) => {
    mkdirSync(file('project/more'), { recursive: true });
    const flow = JSON.parse(readFileSync(`${example}/foreground_ratio.ovflow.json`, 'utf8'));
    copyFileSync(`${example}/foreground_ratio.ovflow.layout.json`, file('project/first.ovflow.layout.json'));
    writeFileSync(file('project/first.ovflow.json'), JSON.stringify({ ...flow, name: 'First' }, null, 2));
    copyFileSync(`${example}/foreground_ratio.ovflow.layout.json`, file('project/more/second.ovflow.layout.json'));
    writeFileSync(file('project/more/second.ovflow.json'), JSON.stringify({ ...flow, name: 'Second' }, null, 2));
    copyFileSync(`${example}/sample.ppm`, file('project/sample.ppm'));
    copyFileSync(`${example}/sample.ppm`, file('project/more/sample.ppm'));
    mkdirSync(file('projects'), { recursive: true });
    // The pretrained models offered come from a manifest of the scenario (OV_PRETRAINED_MANIFEST).
    mkdirSync(file('offered'), { recursive: true });
    writeFileSync(file('offered/tiny.onnx'), TINY.bytes);
    const url = `file:///${file('offered/tiny.onnx').replace(/\\/g, '/').replace(/^\/+/, '')}`;
    const artifact = (id, sha) => ({ id, role: 'pretrained-verification', task: 'classification', name: `Tiny model (${id})`, origin: 'Made by the scenario for this test.', licence: TINY.licence, model: 'tiny.onnx', files: [{ name: 'tiny.onnx', url, size: TINY.bytes.length, sha256: sha }] });
    const altered = sha256(Buffer.concat([TINY.bytes, Buffer.from('x')]));
    writeFileSync(file('offered/manifest.json'), JSON.stringify({ format: 'openvision.model-fixtures', format_version: 1, artifacts: [artifact('tiny-model', TINY.sha256), artifact('tiny-altered', altered)] }));
    process.env.OV_PRETRAINED_MANIFEST = file('offered/manifest.json');
    return [file('project/first.ovflow.json')];
  },
  async ({ page, again, knock, closed, file, answer, tid, q, text, click, put, check, shot, there, gone, has, until }) => {
    const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
    const seen = async (selector) => ((await box(selector))?.w ?? 0) > 0;
    const node = () => box(tid('node-gray'));
    const focus = () => page.evaluate(`(document.activeElement?.dataset.testid ?? document.activeElement?.ariaLabel ?? document.activeElement?.tagName)`);
    const ctrl = (key, code, keyCode, more = 0) => page.key(key, { code, keyCode, modifiers: 2 + more });
    const still = async (a, b, what) => {
      check(Math.abs(a.x - b.x) < 1.5 && Math.abs(a.y - b.y) < 1.5, `${what} (moved ${(b.x - a.x).toFixed(1)}, ${(b.y - a.y).toFixed(1)})`);
    };
    const changed = () => page.evaluate(`document.querySelector('[data-testid="file-menu"] .ov-dot[title="Not saved"]') !== null`);
    const settled = () => page.pause(350);
    const wide = '[aria-label="Width of the panel"]';
    const panel = 'aside[aria-label="Panel"]';

    console.log('panels');
    let at = await node();
    await page.click('[aria-label="Hide panel"]');
    await settled();
    check(!(await seen(panel)), 'the panel is put away');
    await still(at, await node(), 'the graph stays where it was');
    await ctrl('b', 'KeyB', 66);
    await settled();
    check(await seen(panel), 'Ctrl B calls it back');
    await still(at, await node(), 'and the graph is still there');
    const before = await box(panel);
    const grip = await box(wide);
    check(grip.w >= 14, `${grip.w} pixels between the sheets can be taken hold of`);
    const from = { x: grip.x + grip.w / 2, y: grip.y + 260 };
    let held = null;
    await page.drag(from, { x: from.x + 70, y: from.y }, 10, async () => (held = [await box(panel), await node()]));
    check(Math.abs(held[0].w - before.w - 70) < 1.5, `the panel is 70 pixels wider while the hand still holds it (${(held[0].w - before.w).toFixed(1)})`);
    await still(at, held[1], 'the graph is not moved by it');
    await page.evaluate(`document.querySelector('${wide}').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
    await page.pause(100);
    check(Math.abs((await box(panel)).w - before.w) < 1, 'a double click gives the usual width back');
    // The properties are those of what is chosen: a node first.
    await page.click('.svelte-flow__node[data-id="load"]');
    await settled();
    check(await seen('aside[aria-label="Properties"]'), 'a node chosen, its properties come');
    for (const [key, code, keyCode, more, what] of [['b', 'KeyB', 66, 8, 'aside[aria-label="Properties"]'], ['i', 'KeyI', 73, 0, tid('image-viewer')], ['j', 'KeyJ', 74, 0, tid('tab-results')]]) {
      const was = await seen(what);
      await ctrl(key, code, keyCode, more);
      await settled();
      const then = await seen(what);
      await ctrl(key, code, keyCode, more);
      await settled();
      check(was !== then && (await seen(what)) === was, `Ctrl ${more ? 'Shift ' : ''}${key.toUpperCase()}: ${what} goes and comes`);
    }
    await still(at, await node(), 'after all of that the graph is where it was');
    await shot('210-window');

    console.log('subjects, menu, theme, everything by name');
    await ctrl('5', 'Digit5', 53);
    await settled();
    check(await seen(tid('node-library')), 'Ctrl 5 shows the node library');
    await ctrl('1', 'Digit1', 49);
    await settled();
    check(await seen(tid('workflow-panel')), 'Ctrl 1 the workflow');
    await click('file-menu');
    check(await seen('[aria-label="Save as"]'), 'the file menu is open');
    check((await focus()) === 'New workflow', 'opened, the focus is on its first command');
    await page.key('ArrowDown', { keyCode: 40 });
    check((await focus()) === 'Open', 'the arrow keys go through it');
    await page.key('Escape', { keyCode: 27 });
    // A menu goes as it came, in --motion-exit (90 ms).
    await page.pause(250);
    check(!(await seen('[aria-label="Save as"]')) && (await focus()) === 'file-menu', 'Escape closes it and the focus is back');

    console.log('menus come and go, and nothing of them is left moving');
    const moving = () => page.evaluate(`document.getAnimations().filter((a) => a.playState === 'running' && a.effect?.target?.closest?.('.ov-popup')).length`);
    await click('file-menu');
    await page.key('Escape', { keyCode: 27 });
    await page.pause(400);
    check((await moving()) === 0 && !(await seen('[aria-label="Save as"]')), 'opened and closed at once: the menu is gone and nothing of it is still moving');
    const opener = await box(tid('file-menu'));
    const [ox, oy] = [opener.x + opener.w / 2, opener.y + opener.h / 2];
    await page.mouse('mouseMoved', ox, oy, { buttons: 0 });
    // Seven presses in quick succession: each reverses the last from where it is; at the end it is open, as after one.
    for (let i = 0; i < 7; i++) {
      await page.mouse('mousePressed', ox, oy, { button: 'left', buttons: 1 });
      await page.mouse('mouseReleased', ox, oy, { button: 'left', buttons: 0 });
      await page.pause(30);
    }
    await page.pause(400);
    const menus = await page.evaluate(`[...document.querySelectorAll('.ov-popup:popover-open')].filter((p) => getComputedStyle(p).opacity === '1').length`);
    check((await moving()) === 0 && (await seen('[aria-label="Save as"]')) && menus === 1, `pressed seven times: one menu, open and still, and no motion queued behind it (${menus} open)`);

    console.log('a pressed command looks pressed');
    const item = await box('[aria-label="Toggle theme"]');
    const menu = await box('[data-opener="file-menu"]');
    const background = () => page.evaluate(`getComputedStyle(document.querySelector('[aria-label="Toggle theme"]')).backgroundColor`);
    await page.mouse('mouseMoved', item.x + item.w / 2, item.y + item.h / 2, { buttons: 0 });
    await page.pause(150);
    const over = await background();
    await page.mouse('mousePressed', item.x + item.w / 2, item.y + item.h / 2, { button: 'left', buttons: 1 });
    await page.pause(150);
    const down = await background();
    // Let go of on the edge of the menu: nothing is done.
    await page.mouse('mouseMoved', menu.x + 2, menu.y + 2, { button: 'left', buttons: 1 });
    await page.mouse('mouseReleased', menu.x + 2, menu.y + 2, { button: 'left', buttons: 0 });
    check(down !== over && down !== "rgba(0, 0, 0, 0)", `held down, a command changes its ground (under the pointer ${over}, held ${down})`);
    await page.key('Escape', { keyCode: 27 });
    await page.pause(250);
    check(!(await seen('[aria-label="Save as"]')), 'and the menu closes again with Escape');
    const dark = () => page.evaluate(`document.documentElement.classList.contains('dark')`);
    const was = await dark();
    await page.click('[aria-label="Toggle theme"]');
    await page.pause(150);
    check((await dark()) !== was, `the window is ${was ? 'light' : 'dark'}`);
    await shot('211-window-other-theme');
    await page.evaluate(`${q('find-node')}.focus()`);
    await ctrl('k', 'KeyK', 75);
    await there('palette-query');
    check((await focus()) === 'palette-query', 'Ctrl K: the list of everything waits for a word');
    await page.send('Input.insertText', { text: 'put on one line nothing like this' });
    await page.pause(150);
    await page.key('Escape', { keyCode: 27 });
    await gone('palette-query');
    check((await focus()) === 'find-node', 'closed, the focus is where it was');
    await ctrl('k', 'KeyK', 75);
    await there('palette-query');
    await page.send('Input.insertText', { text: 'run' });
    await page.pause(150);
    await shot('212-window-palette');
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await gone('palette-query');

    console.log('a run in this window');
    if (!(await seen(tid('tab-results')))) await ctrl('j', 'KeyJ', 74);
    await click('tab-results');
    const ratio = ov('run', file('project/first.ovflow.json'), '-i', 'image_path=sample.ppm').outputs.ratio.value;
    await page.waitFor(`document.body.innerText.includes(${JSON.stringify(String(ratio).slice(0, 6))})`, 'the ratio in the results', 30_000);
    check(true, `the result is that of \`ov run\` (${ratio})`);
    await still(at, await node(), 'the graph stays where it was');

    console.log('a folder and two workflows');
    await click('view-project');
    answer(file('project'));
    await click('open-folder');
    await there('file-first.ovflow.json');
    if (!(await page.evaluate(`${q('file-more/second.ovflow.json')} !== null`))) await click('folder-more');
    await click('file-more/second.ovflow.json');
    await there('document-tabs');
    await page.waitFor(`document.querySelectorAll('.ov-node').length > 3`, 'the nodes of the second');
    await has('file-menu', 'second');
    check(true, 'the second stands beside the first');
    await page.click(tid('node-gray'));
    await page.key('Delete', { code: 'Delete', keyCode: 46 });
    await page.waitFor(`${q('node-gray')} === null`, 'the node to go');
    await ctrl('Tab', 'Tab', 9);
    await has('file-menu', 'first');
    await page.waitFor(`${q('node-gray')} !== null`, 'the first graph');
    check(!(await changed()), 'what was done in one was not done in the other');
    await ctrl('Tab', 'Tab', 9);
    await has('file-menu', 'second');
    await ctrl('1', 'Digit1', 49);
    await page.waitFor(`${q('changes')} !== null`, 'what changed');
    await page.click(`${tid('changes')} > summary`);
    await page.waitFor(`document.querySelectorAll('${tid('change')}').length > 0`, 'the changes');
    const said = await page.evaluate(`${q('changes')}.innerText`);
    check(said.includes('gray') && /removed/i.test(said), 'the node that has gone is said');
    await shot('213-changes');
    const backs = await page.evaluate(`document.querySelectorAll('${tid('change-back')}').length`);
    for (let left = backs; left > 0; left--) {
      await page.click(tid('change-back'));
      await page.waitFor(`document.querySelectorAll('${tid('change-back')}').length < ${left}`, 'one change fewer');
    }
    check(!(await changed()), `${backs} changes, each taken back by itself: the workflow is as it was saved`);
    for (let i = 0; i < backs; i++) {
      await ctrl('z', 'KeyZ', 90);
      await page.pause(200);
    }
    check(await changed(), 'and taking back is undone like any edit');
    await ctrl('Tab', 'Tab', 9);
    await has('file-menu', 'first');
    await page.waitFor(`${q('node-gray')} !== null`, 'the first graph');
    const below = await node();
    check(Math.abs(below.x - at.x) < 1.5 && Math.abs(below.y - at.y) < 1.5, 'and the first is where it was');
    await ctrl('\\', 'Backslash', 220);
    await there('pane-1');
    await settled();
    const halves = [await box(tid('pane-0')), await box(tid('pane-1'))];
    check(halves[1].x >= halves[0].x + halves[0].w, 'both are there side by side');
    await shot('213-window-two');
    await page.click(`${tid('pane-1')} .svelte-flow__pane`);
    await has('file-menu', 'second');
    await ctrl('z', 'KeyZ', 90);
    await page.waitFor(`document.querySelectorAll('[data-testid="node-gray"]').length === 2`, 'the node to be back');
    check(!(await changed()), 'undo works in the one that was touched');

    console.log('closed and opened again');
    await page.click(tid('view-project'));
    await there('project-explorer');
    await ctrl('\\', 'Backslash', 220);
    await gone('pane-1');
    const pull = await box(wide);
    await page.drag({ x: pull.x + 8, y: pull.y + 260 }, { x: pull.x + 48, y: pull.y + 260 });
    const width = (await box(panel)).w;
    await settled();
    const where = await node();
    await again([]);
    await there('document-tabs', 30_000);
    await page.waitFor(`${q('node-gray')} !== null`, 'the graph');
    await settled();
    check((await text('file-menu')) === 'second' && (await page.evaluate(`document.querySelectorAll('${tid('document-tabs')} [role=tab]').length`)) === 2, 'both workflows are open, the same one is shown');
    check(Math.abs((await box(panel)).w - width) < 1 && (await seen(tid('project-explorer'))), 'the panel has its width and its subject');
    check((await dark()) !== was, 'and the window its theme');
    await still(where, await node(), 'the graph is where one left it');
    await there('file-first.ovflow.json');
    check((await text('project-name')) === 'project', 'in the same folder');
    await shot('214-window-again');

    console.log('a file of the project on the graph, and on a property');
    const hand = handOf(page);
    const middle = async (selector, across = 0.5) => {
      const r = await box(selector);
      return { x: r.x + r.w * across, y: r.y + r.h / 2 };
    };
    const nodes = () => page.evaluate(`[...document.querySelectorAll('[data-testid^="node-"].svelte-flow__node, .svelte-flow__node')].map((e) => e.dataset.id)`);
    const path = () => page.evaluate(`document.querySelector('${tid('inspector-input-path')} input')?.value ?? null`);
    if (!(await page.evaluate(`${q('file-more/sample.ppm')} !== null`))) await click('folder-more');
    await there('file-more/sample.ppm');
    const known = await nodes();
    const pane = await box('.svelte-flow__pane');
    await hand.go(await middle(tid('file-more/sample.ppm'), 0.3));
    await hand.press();
    await hand.go({ x: pane.x + pane.w * 0.5, y: pane.y + pane.h * 0.8 }, 700);
    check((await page.evaluate(`${q('carried')}?.innerText ?? ''`)).includes('Load Image'), 'over the graph the file is the node that reads it');
    await shot('215-file-carried');
    await hand.release();
    await until('the node', async () => (await nodes()).length === known.length + 1);
    await until('what it reads', async () => (await path()) === 'sample.ppm');
    check(true, 'it reads that file, named as from the folder of the workflow');
    await hand.go(await middle(tid('file-sample.ppm'), 0.3));
    await hand.press();
    await hand.go(await middle(tid('inspector-input-path'), 0.6), 700);
    check(await page.evaluate(`${q('inspector-input-path')}.classList.contains('here')`), 'the property says that it takes the file');
    await hand.release();
    await until('the other file', async () => ((await path()) ?? '').endsWith('project/sample.ppm') || ((await path()) ?? '').endsWith('project\\\\sample.ppm'));
    check(true, 'it reads the other file, which is outside the folder of the workflow');
    await click('choose-file-path');
    await there('file-choice');
    await shot('216-file-choice');
    await page.key('Escape', { keyCode: 27 });
    await gone('file-choice');
    for (let i = 0; i < 2; i++) {
      await page.click('[aria-label="Undo"]');
      await page.pause(200);
    }
    check((await nodes()).length === known.length && !(await changed()), 'two changes, undone by two steps');

    console.log('something tried beside the saved workflow');
    const second = file('project/more/second.ovflow.json');
    const limit = tid('inspector-input-threshold');
    await page.click(tid('node-threshold'));
    await page.waitFor(`document.querySelector('${limit} select') !== null`, 'the property');
    await page.evaluate(`(() => { const s = document.querySelector('${limit} select'); s.value = 'const'; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
    await page.waitFor(`document.querySelector('${limit} input') !== null`, 'a constant');
    const revision = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/Revision (\\d+)/)[1])`);
    const constant = await revision();
    await page.fill(`${limit} input`, '200');
    await until('the value', async () => (await revision()) > constant);
    const stored = readFileSync(second, 'utf8');
    answer(file('project/more/brighter.ovexp.json'));
    await ctrl('k', 'KeyK', 75);
    await there('palette-query');
    await page.send('Input.insertText', { text: 'move changes to an experiment' });
    await page.pause(300);
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await there('experiment');
    check(!(await changed()) && readFileSync(second, 'utf8') === stored, `the saved workflow is shown again, its file untouched`);
    await click('experiment-run');
    await there('experiment-outputs', 60_000);
    const row = await text('experiment-output-ratio');
    const tried = ['128', '200'].map((level) => ov('run', second, '-i', 'image_path=sample.ppm', '-i', `threshold=${level}`).outputs.ratio.value);
    check(tried.every((value) => row.includes(String(Number(value.toPrecision(6))))), `both sides say what the CLI computes (${row}; ${tried.join(', ')})`);
    await shot('217-experiment');
    await click('experiment-take');
    await until('the change to be back', changed);
    check(readFileSync(second, 'utf8') === stored, 'taken over into the window, not into the file');
    await ctrl('s', 'KeyS', 83);
    await until('it to be saved', async () => !(await changed()));
    check(JSON.parse(readFileSync(second, 'utf8')).nodes.threshold.inputs.threshold.const === 200, 'saved by hand, the file has the value that was tried');
    await page.click('[aria-label="Undo"]');
    await until('the change undone', changed);

    console.log('the experiment edited in a tab of its own');
    const experimentFile = file('project/more/brighter.ovexp.json');
    await there('experiment-files');
    const used = await page.evaluate(`${q('experiment-file')}?.textContent ?? ''`);
    check(used.includes('sample.ppm'), `the files its runs read are named (${used.replace(/\s+/g, ' ').trim()})`);
    const workflowNow = readFileSync(second, 'utf8');
    await click('experiment-edit');
    await there('experiment-tab');
    check((await page.evaluate(`${q('file-menu')}.title`)).includes('brighter.ovexp.json'), 'its tab says it is an experiment and where it is kept');
    await page.waitFor(`${q('node-threshold')} !== null`, 'the copy in the graph');
    await page.click(tid('node-threshold'));
    await page.waitFor(`document.querySelector('${limit} input') !== null`, 'the value of the copy');
    await page.fill(`${limit} input`, '180');
    await until('the change in the copy', changed);
    check(!(await page.evaluate(`document.querySelector('[aria-label="Undo"]').disabled`)), 'the copy is changed by an ordinary edit that can be undone');
    await page.click('[title="Run the workflow (F5)"]');
    await page.waitFor(`${q('status-bar')}.innerText.includes('Last run: completed')`, 'the run of the copy', 60_000);
    check(true, 'the copy runs on the ordinary engine with the values of the experiment');
    await ctrl('s', 'KeyS', 83);
    await until('it to be kept', async () => !(await changed()));
    check(JSON.parse(readFileSync(experimentFile, 'utf8')).experiment.nodes.threshold.inputs.threshold.const === 180, 'saved, it is kept in the experiment file');
    check(readFileSync(second, 'utf8') === workflowNow, 'the workflow it began from is untouched');
    await shot('217b-experiment-tab');
    await ctrl('w', 'KeyW', 87);
    await gone('experiment-tab');
    await page.evaluate(`[...document.querySelectorAll('[role=tab][aria-selected=false]')].find((t) => t.innerText.includes('second'))?.click()`);
    await page.waitFor(`${q('file-menu')}.innerText.includes('second')`, 'the workflow again');
    await has('experiment', '180');
    check(true, 'the experiment beside the workflow shows what was kept');

    console.log('a file renamed with what names it');
    const names = () => JSON.parse(readFileSync(second.replace('.ovflow.json', '.ovflow.layout.json'), 'utf8')).run_inputs?.image_path;
    await ctrl('s', 'KeyS', 83);
    await until('it to be saved', async () => !(await changed()));
    const named = names();
    // The panel shows one view at a time, and the experiment left it at the inputs: the
    // files are shown again as a person would, and the row is in sight before it is focused.
    await click('view-project');
    await there('project-explorer');
    await page.waitFor(`${q('file-more/sample.ppm')}?.getBoundingClientRect().width > 0`, 'the picture in the files');
    await page.evaluate(`${q('file-more/sample.ppm')}.focus()`);
    check(await page.evaluate(`document.activeElement === ${q('file-more/sample.ppm')}`), 'the picture in the files has the focus');
    await page.key('F2', { keyCode: 113 });
    await there('rename-to');
    await page.evaluate(`${q('rename-to')}.select()`);
    await page.send('Input.insertText', { text: 'more/part.ppm' });
    // What was tried is a record of its own: its content names the picture and stays as it was.
    await page.waitFor(`document.querySelector('[aria-label="New name of sample.ppm"]')?.closest('form').innerText.includes('more/brighter.ovexp.json')`, 'the experiment that names it');
    check(await page.evaluate(`${q('rename-done')}.disabled`), 'a picture an experiment names is not renamed under it');
    await page.key('Escape', { keyCode: 27 });
    await gone('rename-to');
    rmSync(file('project/more/brighter.ovexp.json'));
    await page.click('[aria-label="Refresh"]');
    await gone('file-more/brighter.ovexp.json');
    await page.evaluate(`${q('file-more/sample.ppm')}.focus()`);
    await page.key('F2', { keyCode: 113 });
    await there('rename-to');
    await page.evaluate(`${q('rename-to')}.select()`);
    await page.send('Input.insertText', { text: 'more/part.ppm' });
    await there('rename-plan');
    await shot('218-rename');
    await click('rename-done');
    await there('file-more/part.ppm');
    check(named === 'sample.ppm' && names() === 'part.ppm', `what names the file names it still (${named}, then ${names()})`);

    rmSync(file('project/first.ovflow.json'));
    await again([]);
    await page.waitFor(`${q('node-gray')} !== null`, 'the graph', 30_000);
    await until('the one that has gone to be named', () => page.evaluate(`document.body.innerText.includes('first.ovflow.json')`), 10_000);
    check((await text('file-menu')) === 'second', 'a workflow that has gone is named, the other one is there');

    console.log('what the project is called');
    const identityOf = (folder) => JSON.parse(readFileSync(file(`${folder}/openvision.project.json`), 'utf8'));
    check(!existsSync(file('project/openvision.project.json')) && (await text('project-name')).includes('project'), 'opened as a project, nothing is written into the folder; it is called after it');
    await click('project-name');
    await there('project-about');
    await put('project-name-field', 'Station A');
    await page.evaluate(`${q('project-description-field')}.focus()`);
    await page.send('Input.insertText', { text: 'Brackets after pressing' });
    await click('project-describe');
    await until('the new name', async () => (await text('project-name')) === 'Station A');
    check(identityOf('project').name === 'Station A' && identityOf('project').description === 'Brackets after pressing', 'the name and the description a person gave are in openvision.project.json');
    check((await page.evaluate('document.title')).startsWith('Station A'), 'the window is called after the project');
    await shot('219-project-name');

    console.log('a file dragged to another folder of the project');
    const runImage = () => JSON.parse(readFileSync(file('project/more/second.ovflow.layout.json'), 'utf8')).run_inputs?.image_path;
    if (!(await page.evaluate(`${q('file-more/part.ppm')} !== null`))) await click('folder-more');
    await there('file-more/part.ppm');
    check(runImage() === 'part.ppm', 'the second workflow runs with the picture beside it');
    const mover = handOf(page);
    const centre = async (selector, across = 0.5) => {
      const r = await box(selector);
      return { x: r.x + r.w * across, y: r.y + r.h / 2 };
    };
    await mover.go(await centre(tid('file-more/part.ppm'), 0.3));
    await mover.press();
    await mover.go(await centre(tid('project-name'), 0.4), 700);
    await page.pause(300);
    const says = await page.evaluate(`${q('carried-says')}?.innerText ?? ''`);
    check(says.includes('Move part.ppm to the top of Station A'), `over the project the hand says what letting go does (${says})`);
    await shot('220-file-moved');
    await mover.release();
    await there('file-part.ppm');
    await gone('file-more/part.ppm');
    check(runImage() === '../part.ppm', `what names the picture was changed with it (${runImage()})`);
    check(!(await changed()), 'the open workflow shows its files as they are, nothing unsaved');

    console.log('a pretrained model fetched only after its licence and digest were shown');
    if (!(await seen(tid('tab-results')))) await ctrl('j', 'KeyJ', 74);
    await click('tab-resources');
    await there('resources-panel');
    await click('resources-more');
    await click('resources-pretrained');
    await there('pretrained-tiny-model');
    check(!existsSync(file('project/pretrained')), 'listing what can be fetched fetches nothing');
    await click('pretrained-tiny-model');
    await there('pretrained-confirm');
    const terms = await text('pretrained-confirm');
    const files = await text('pretrained-files');
    check(terms.includes(TINY.licence) && terms.includes('Made by the scenario'), `the licence and the source are shown (${terms})`);
    check(files.includes(`SHA-256 ${TINY.sha256}`) && files.includes('tiny.onnx'), 'every file is shown with its SHA-256');
    await shot('221-pretrained-confirm');
    await click('pretrained-download');
    await there('pretrained-done', 60_000);
    const fetched = file('project/pretrained/tiny-model/tiny.onnx');
    check(existsSync(fetched) && sha256(readFileSync(fetched)) === TINY.sha256, 'confirmed, the file is fetched into the project and is the one pinned');
    await click('pretrained-close');
    await gone('pretrained');
    await click('resources-more');
    await click('resources-pretrained');
    await click('pretrained-tiny-altered');
    await click('pretrained-download');
    await there('pretrained-refused', 60_000);
    check((await text('pretrained-refused')).includes('SHA-256'), 'a file that is not the one pinned is refused, with why');
    check(!existsSync(file('project/pretrained/tiny-altered/tiny.onnx')) && !existsSync(file('project/pretrained/tiny-altered/tiny.onnx.part')), 'and nothing of it is kept');
    await page.key('Escape', { keyCode: 27 });
    await gone('pretrained');

    console.log('closing the window with unsaved work');
    await page.click(tid('node-threshold'));
    await page.waitFor(`document.querySelector('${limit} select') !== null`, 'the property');
    if (!(await page.evaluate(`document.querySelector('${limit} input') !== null`))) {
      await page.evaluate(`(() => { const s = document.querySelector('${limit} select'); s.value = 'const'; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
      await page.waitFor(`document.querySelector('${limit} input') !== null`, 'a constant');
    }
    const edited = await revision();
    await page.fill(`${limit} input`, '150');
    await until('the value', async () => (await revision()) > edited);
    await until('it to be unsaved', changed);
    const threshold = () => JSON.parse(readFileSync(second, 'utf8')).nodes.threshold.inputs.threshold.const;
    const kept = threshold();
    knock();
    await there('leave-question');
    const offered = [await text('leave-save'), await text('leave-lose'), await text('leave-keep')];
    check(offered.join(' | ') === "Save | Don't save | Cancel", `closing asks: ${offered.join(', ')}`);
    await shot('222-leave-question');
    await click('leave-keep');
    await gone('leave-question');
    await page.pause(500);
    check((await changed()) && threshold() === kept, 'Cancel: the window stays, the change is still there and not saved');
    knock();
    await there('leave-question');
    await click('leave-save');
    await closed();
    check(threshold() === 150, 'Save: the change is in the file, then the window closes');
    await again([]);
    await there('document-tabs', 30_000);
    await page.waitFor(`${q('node-threshold')} !== null`, 'the graph');
    check(!(await changed()) && (await text('project-name')) === 'Station A', 'opened again: nothing unsaved, the project keeps its name');

    console.log('a new project from a template');
    await ctrl('k', 'KeyK', 75);
    await there('palette-query');
    await page.send('Input.insertText', { text: 'new project' });
    await page.pause(300);
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await there('template-openvision.example.part-check');
    await click('template-openvision.example.part-check');
    await put('new-project-name', 'Station B');
    await there('template-brings');
    await shot('223-new-project');
    answer(file('projects'));
    await click('new-project-create');
    await until('the new project', async () => (await text('project-name')) === 'Station B', 30_000);
    const made = file('projects/Station B');
    check(identityOf('projects/Station B').template === 'openvision.example.part-check', 'its identity names the template it came from');
    await there('file-part_check.ovflow.json');
    await has('file-menu', 'part_check');
    check(true, 'its first workflow is open');
    const suite = run('test', `${made}/part_check.ovtest.json`);
    check(suite.status === 0, `ordinary files: \`ov test\` passes on the copy (status ${suite.status})`);
  },
);
