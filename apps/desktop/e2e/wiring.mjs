// End-to-end scenario: connections that end nowhere, and finding one's way in a
// graph (docs/ux/design-system.md, "Wires" and "Finding one's way").
//
// - let go of in empty space: what can go on from there, added and connected by
//   one change, where the connection ended;
// - at a port it does not fit: what would make it fit, put between the two;
// - what a node reads and what reads it, the others stepping back;
// - the whole graph put in order in one step that one undo takes back;
// - back to where one was, and the first problem;
// - what was saved is valid for `ov`, and only the layout was moved by tidying.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/wiring.mjs
import { copyFileSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ov, scenario } from './app.mjs';
import { handOf } from './hand.mjs';

const example = resolve(dirname(fileURLToPath(import.meta.url)), '../../../examples/foreground-ratio');
const workflow = 'foreground_ratio.ovflow.json';

await scenario(
  'wiring',
  9355,
  (file) => {
    for (const name of [workflow, 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) copyFileSync(`${example}/${name}`, file(name));
    return [file(workflow)];
  },
  async ({ page, file, tid, q, text, check, shot, there, gone, has, until }) => {
    const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r && r.width > 0 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
    const revision = () => page.evaluate(`Number(document.querySelector('[data-pane="0"]').dataset.revision)`);
    const places = () => page.evaluate(`Object.fromEntries([...document.querySelectorAll('.svelte-flow__node')].map((n) => { const m = new DOMMatrix(getComputedStyle(n).transform); return [n.dataset.id, [Math.round(m.e), Math.round(m.f)]]; }))`);
    const links = () => page.evaluate(`[...document.querySelectorAll('.svelte-flow__edge')].map((e) => e.dataset.id).sort()`);
    const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
    const port = async (node, id, side) => {
      const r = await box(`.svelte-flow__node[data-id="${node}"] .svelte-flow__handle.${side}[data-handleid="${id}"]`);
      return { x: r.x + r.w / 2, y: r.y + r.h / 2 };
    };
    const ctrl = (key, code, keyCode) => page.key(key, { code, keyCode, modifiers: 2 });
    const command = async (name) => {
      await ctrl('k', 'KeyK', 75);
      await there('palette-query');
      await page.send('Input.insertText', { text: name });
      await page.pause(250);
      await page.key('Enter', { keyCode: 13, text: '\r' });
      await gone('palette');
    };
    const hand = handOf(page);

    // Room for the whole graph.
    await command('Arrangement: Only the graph');
    await page.pause(400);
    await page.click('.svelte-flow__controls-fitview');
    await page.pause(500);
    const before = { places: await places(), links: await links(), revision: await revision() };
    const canvas = await box('[data-pane="0"]');

    console.log('a connection into nothing');
    const gray = await box(tid('node-gray'));
    const free = { x: gray.x + gray.w * 1.5, y: Math.min(gray.y + gray.h * 3, canvas.y + canvas.h * 0.72) };
    await hand.drag(await port('gray', 'image', 'source'), free);
    await there('wire-example.image.invert', 10_000);
    check((await page.evaluate(`document.activeElement?.dataset.testid`)) === 'wire-query', 'it offers what can go on from there, and one can type at once');
    await shot('w1-into-nothing');
    await page.key('Escape', { keyCode: 27 });
    await gone('wire-menu');
    check(same(await places(), before.places) && (await revision()) === before.revision, 'Escape: nothing changed');
    await hand.drag(await port('gray', 'image', 'source'), free);
    await there('wire-example.image.invert', 10_000);
    await page.send('Input.insertText', { text: 'invert' });
    await page.pause(200);
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await until('the node', async () => Object.keys(await places()).length === Object.keys(before.places).length + 1);
    const added = Object.keys(await places()).find((id) => !(id in before.places));
    check((await revision()) === before.revision + 1 && (await links()).includes(`${added}:image`), `one change: ${added} is there and reads it`);
    const put = await port(added, 'image', 'target');
    check(Math.hypot(put.x - free.x, put.y - free.y) < 30, 'where the connection ended');
    await ctrl('z', 'KeyZ', 90);
    await until('the undo', async () => same(await places(), before.places) && same(await links(), before.links));
    check(true, 'one undo takes both back');

    console.log('where it does not fit');
    const start = await revision();
    await hand.drag(await port('gray', 'image', 'source'), await port('compare', 'a', 'target'));
    await there('wire-title');
    check((await text('wire-title')).includes('does not fit'), `it says so: ${await text('wire-title')}`);
    await page.waitFor(`document.querySelectorAll('${tid('wire-menu')} button').length > 0`, 'what would make it fit', 10_000);
    await shot('w2-does-not-fit');
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await until('the node between', async () => (await revision()) > start);
    const between = Object.keys(await places()).find((id) => !(id in before.places));
    const now = await links();
    check((await revision()) === start + 1 && now.some((id) => id.startsWith(`${between}:`)) && now.includes('compare:a'), `one change puts ${between} between the two`);
    // Only the graph is shown: the state is said above it, and the file menu
    // with its count of errors is away.
    await has('toolbar-status', 'Valid');
    check((await page.evaluate(`document.querySelectorAll('.ov-node .text-destructive').length`)) === 0, 'the workflow is valid');

    console.log('what belongs to a node');
    await page.click(`${tid('node-threshold')} .truncate`);
    await page.key('F', { code: 'KeyF', keyCode: 70, modifiers: 8 });
    await page.waitFor(`document.querySelectorAll('.ov-node.ov-apart').length > 0`, 'the others to step back');
    const apart = await page.evaluate(`[...document.querySelectorAll('.ov-node.ov-apart')].map((n) => n.dataset.testid)`);
    // What is compared comes from the node between now: no way leads from the threshold to it any more.
    check(same([...apart].sort(), [`node-${between}`, 'node-compare'].sort()), `only ${apart.join(', ')} have nothing to do with it`);
    await shot('w3-what-belongs');
    await page.key('F', { code: 'KeyF', keyCode: 70, modifiers: 8 });
    await page.waitFor(`document.querySelectorAll('.ov-apart').length === 0`, 'all of it again');

    console.log('in order');
    const untidy = await places();
    const was = await revision();
    await command('Auto-layout graph');
    await until('the nodes to move', async () => !same(await places(), untidy));
    await page.pause(700);
    const tidy = await places();
    check(tidy.load[0] < tidy.gray[0] && tidy.gray[0] < tidy.invert[0] && tidy.invert[0] < tidy.threshold[0] && tidy.threshold[0] < tidy.count[0], 'what reads stands after what it reads');
    check((await revision()) === was && same(await links(), now), 'the workflow is the same: only its layout changed');
    await shot('w4-in-order');
    await ctrl('z', 'KeyZ', 90);
    await until('every node where it was', async () => same(await places(), untidy));
    check(true, 'one undo puts all of them back');

    console.log('back and forth');
    const chosen = () => page.evaluate(`document.querySelector('.svelte-flow__node.selected')?.dataset.id ?? null`);
    for (const id of ['load', 'count']) {
      await command(`@${id}`);
      await until(`${id} to be shown`, async () => (await chosen()) === id);
    }
    await page.key('ArrowLeft', { code: 'ArrowLeft', keyCode: 37, modifiers: 1 });
    await until('the node before', async () => (await chosen()) === 'load');
    check(true, 'Alt ← is back at the node one was at');
    await page.key('ArrowRight', { code: 'ArrowRight', keyCode: 39, modifiers: 1 });
    await until('the node after', async () => (await chosen()) === 'count');
    check(true, 'and Alt → at the other again');

    await ctrl('s', 'KeyS', 83);
    await until('the file', async () => JSON.parse(readFileSync(file(workflow), 'utf8')).nodes[between] !== undefined);
    check(ov('validate', file(workflow)).valid === true, '`ov` finds the saved workflow valid');
  },
);
