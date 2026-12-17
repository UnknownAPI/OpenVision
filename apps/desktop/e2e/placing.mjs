// End-to-end scenario: a node from the library to the graph, as a hand does it
// (docs/ux/design-system.md, "Placing a node").
//
// - pressed, picked up, over the canvas, along a line, beside a port, into a
//   connection, and let go of: one change, and one undo takes it back;
// - Escape, outside the graph, and a graph that cannot take it: nothing changes;
// - the canvas comes along at its edge; the keyboard does the same without a hand;
// - what was saved is what `ov` reads and runs.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/placing.mjs
import { copyFileSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ov, scenario } from './app.mjs';

const example = resolve(dirname(fileURLToPath(import.meta.url)), '../../../examples/foreground-ratio');

await scenario(
  'placing',
  9353,
  (file) => {
    for (const name of ['foreground_ratio.ovflow.json', 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) copyFileSync(`${example}/${name}`, file(name));
    return [file('foreground_ratio.ovflow.json')];
  },
  async ({ page, file, tid, q, text, check, shot, there, until }) => {
    const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r && r.width > 0 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
    const proposal = () => page.evaluate(`${q('carried')}?.dataset.proposal ?? null`);
    const revision = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/Revision (\\d+)/)[1])`);
    const places = () => page.evaluate(`Object.fromEntries([...document.querySelectorAll('.svelte-flow__node')].map((n) => { const m = new DOMMatrix(getComputedStyle(n).transform); return [n.dataset.id, [Math.round(m.e), Math.round(m.f)]]; }))`);
    const view = () => page.evaluate(`document.querySelector('.svelte-flow__viewport').style.transform`);
    const links = () => page.evaluate(`[...document.querySelectorAll('.svelte-flow__edge')].map((e) => e.dataset.id).sort()`);
    const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
    const tile = async (name, id) => {
      await page.click('[aria-label="Search nodes"]');
      await page.evaluate(`document.querySelector('[aria-label="Search nodes"]').select()`);
      await page.send('Input.insertText', { text: name });
      await there(`library-${id}`);
      await page.pause(150);
      const row = await box(tid(`library-${id}`));
      return { x: row.x + 40, y: row.y + row.h / 2 };
    };
    /** The hand goes there at the pace of a hand. */
    const go = async (from, to, steps = 45) => {
      for (let i = 1; i <= steps; i++) {
        const t = i / steps;
        const s = t * t * (3 - 2 * t);
        await page.mouse('mouseMoved', from.x + (to.x - from.x) * s, from.y + (to.y - from.y) * s);
        await page.pause(8);
      }
      await page.pause(120);
      return to;
    };
    const press = async (at) => {
      await page.mouse('mouseMoved', at.x, at.y, { buttons: 0 });
      await page.pause(120);
      await page.mouse('mousePressed', at.x, at.y);
      await page.pause(120);
      return at;
    };
    const release = async (at) => {
      await page.mouse('mouseReleased', at.x, at.y);
      await until('the hand to be empty', async () => (await box(tid('carried'))) === null, 5000);
      await page.pause(150);
    };
    const invert = 'example.image.invert';

    await page.click(tid('view-nodes'));
    await page.click('[data-testid="fit-view"]');
    await page.pause(500);
    const canvas = await box('[data-pane="0"]');
    const start = { places: await places(), revision: await revision(), links: await links(), view: await view() };
    const unchanged = async (what) => check(same(await places(), start.places) && same(await links(), start.links) && (await revision()) === start.revision && (await view()) === start.view, what);
    await shot('p0-library');

    console.log('taken, carried, and let go of with Escape');
    let hand = await press(await tile('invert', invert));
    check(await page.evaluate(`${q(`library-${invert}`)}.classList.contains('pressed')`), 'the row answers to the press');
    hand = await go(hand, { x: hand.x + 70, y: hand.y + 40 }, 12);
    check((await box(tid('carried'))) !== null, 'it is a node once it is moved');
    await shot('p1-taken');
    hand = await go(hand, { x: canvas.x + canvas.w * 0.4, y: canvas.y + canvas.h * 0.7 });
    const held = await box(`${tid('carried')} .ov-node`);
    const real = await box(tid('node-gray'));
    check(Math.abs(held.w - real.w) < 1.5, `it is as large as the nodes there (${held.w.toFixed(1)}, ${real.w.toFixed(1)})`);
    check((await page.evaluate(`document.querySelectorAll('.ov-port-candidate').length`)) > 0, 'the ports it belongs to are marked');
    await shot('p2-over-the-canvas');
    const gray = await box(tid('node-gray'));
    await go(hand, { x: hand.x, y: gray.y + gray.h * 3 }, 20);
    await page.key('Escape', { keyCode: 27 });
    await until('the way back', async () => (await box(tid('carried'))) === null, 5000);
    await page.mouse('mouseReleased', hand.x, hand.y);
    await unchanged('Escape: nothing changed');

    console.log('into a connection, and away again');
    const wire = await page.evaluate(`(() => { const p = document.querySelector('.svelte-flow__edge[data-id="threshold:image"] .svelte-flow__edge-path'); const at = p.getPointAtLength(p.getTotalLength() / 2).matrixTransform(p.getScreenCTM()); return { x: at.x, y: at.y }; })()`);
    hand = await go(await press(await tile('invert', invert)), wire);
    check((await proposal()) === 'wire', 'over a connection it would go into it');
    check((await page.evaluate(`document.querySelectorAll('.ov-edge-opens').length`)) === 1, 'the connection opens');
    await shot('p3-into-a-connection');
    hand = await go(hand, { x: canvas.x + canvas.w * 0.4, y: canvas.y + canvas.h * 0.75 });
    check((await proposal()) !== 'wire', 'it closes when the hand goes on');
    await page.pause(250);
    check(same(await places(), start.places), 'and everything is where it was');
    await go(hand, { x: 120, y: 500 }, 30);
    await shot('p4-outside');
    await release({ x: 120, y: 500 });
    await unchanged('let go of outside the graph: nothing changed');

    console.log('put into the connection');
    hand = await go(await press(await tile('invert', invert)), wire);
    const landing = await box('svg .landing');
    await release(hand);
    await until('the change', async () => (await revision()) > start.revision);
    check((await revision()) === start.revision + 1, 'one change');
    const now = await places();
    const added = Object.keys(now).find((id) => !(id in start.places));
    const put = await box(tid(`node-${added}`));
    check(Math.abs(put.x - landing.x) < 2 && Math.abs(put.y - landing.y) < 2, 'it lies where it was shown to land');
    const there2 = await links();
    check(there2.includes(`${added}:image`) && there2.includes('threshold:image') && there2.length === start.links.length + 1, 'and is connected on both sides');
    check((await page.evaluate(`document.querySelector('.svelte-flow__node.selected')?.dataset.id`)) === added, 'it is the node that is chosen');
    check((await text('status-bar')).includes('0 errors'), 'the workflow is valid');
    await shot('p5-put');
    await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: 2 });
    await until('the undo', async () => same(await places(), start.places) && same(await links(), start.links));
    check(true, 'one undo takes the node, its connections and the room back');
    // A revision is never given twice: going back is a change too.
    start.revision = await revision();

    console.log('beside a port, and free of everything');
    const threshold = await box(tid('node-threshold'));
    const last = await page.evaluate(`(() => { const r = document.querySelector('${tid('node-threshold')} .svelte-flow__handle-right').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    hand = await press(await tile('invert', invert));
    // Below the row, so that no connection is under it.
    hand = await go(hand, { x: last.x + threshold.w * 0.5, y: last.y + threshold.h * 0.9 });
    const near = await proposal();
    await shot('p6-beside-a-port');
    check(near === 'near', `beside an output it would be connected to it (${near})`);
    await page.key('Escape', { keyCode: 27 });
    await until('the way back', async () => (await box(tid('carried'))) === null, 5000);
    await page.mouse('mouseReleased', hand.x, hand.y);
    await unchanged('and Escape leaves it all as it was');

    console.log('the edge of the canvas');
    hand = await go(await press(await tile('invert', invert)), { x: canvas.x + canvas.w * 0.4, y: canvas.y + canvas.h * 0.7 });
    hand = await go(hand, { x: hand.x, y: canvas.y + canvas.h - 6 }, 20);
    await page.pause(400);
    check((await view()) !== start.view, 'the canvas comes along');
    await page.key('Escape', { keyCode: 27 });
    await until('the way back', async () => (await box(tid('carried'))) === null, 5000);
    await page.mouse('mouseReleased', hand.x, hand.y);
    check(same(await places(), start.places) && (await revision()) === start.revision, 'no node was moved by it');
    await page.click('[data-testid="fit-view"]');
    await page.pause(400);

    console.log('by the keyboard');
    await page.click(`${tid('node-gray')} .truncate`);
    await tile('invert', invert);
    const before = await places();
    await page.key('Enter', { keyCode: 13, text: '\r' });
    await until('the node', async () => Object.keys(await places()).length === Object.keys(before).length + 1);
    const by = Object.keys(await places()).find((id) => !(id in before));
    check((await links()).includes(`${by}:image`), 'Enter adds it after the chosen node, connected');
    await page.waitFor(`document.querySelector('[data-testid="nodes-following"]') !== null`, 'the filter of what can follow');
    await page.evaluate(`(() => { const i = document.querySelector('[aria-label="Search nodes"]'); i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await page.click(tid('nodes-following'));
    await page.waitFor(`document.querySelector('${tid('library-std.logic.not')}') === null && document.querySelector('${tid('library-std.image.threshold')}') !== null`, 'what can follow an image');
    check(true, 'the library shows what can follow the chosen node, and only that');
    await shot('p7-what-can-follow');

    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await page.waitFor(`document.querySelector('[data-testid="file-menu"] .ov-dot[title="Not saved"]') === null`, 'the save', 10_000);
    await page.pause(500);
    const saved = JSON.parse(readFileSync(file('foreground_ratio.ovflow.json'), 'utf8'));
    check(saved.nodes[by]?.inputs?.image?.connection?.node === 'gray', 'the file has the node and its connection');
    const says = ov('validate', file('foreground_ratio.ovflow.json'));
    check(says.valid === true, '`ov` finds the saved workflow valid');
  },
);
