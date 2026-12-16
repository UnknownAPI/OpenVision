// Connections in graphs below and above the size where the canvas draws only
// what is in view (DRAW_ALL_UP_TO = 150): the production window with a chain
// of additions whose nodes and types are what the session answered
// (bench/chain.ts), driven with the pointer as interaction.mjs drives the
// application. Each step is checked in the document and on the canvas.
//
//   pnpm bench:build && node bench/connecting.mjs
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inBrowser } from '../e2e/pages.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
let failed = 0;
const check = (ok, what) => {
  console.log(`  ${ok ? 'ok' : 'FAILED'}: ${what}`);
  if (!ok) failed += 1;
};
const SIZES = (process.env.OV_SIZES ?? '50,150,151,500,1000').split(',').map(Number);

await inBrowser(join(here, 'dist'), 9381, async (page, site) => {
  await page.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  let held = '';
  async function stroke(from, by, steps = 60) {
    await page.mouse('mouseMoved', from.x, from.y, { buttons: 0 });
    await page.mouse('mousePressed', from.x, from.y);
    for (let i = 1; i <= steps; i++) {
      await page.mouse('mouseMoved', from.x + (by.x * i) / steps, from.y + (by.y * i) / steps, { buttons: 1 });
      await page.pause(4);
    }
    held = await page.evaluate(`(() => { const e = document.elementFromPoint(${from.x + by.x}, ${from.y + by.y}); return (document.querySelector('.svelte-flow__connectionline') ? 'line; ' : 'no line; ') + String(e?.className?.baseVal ?? e?.className); })()`);
    await page.mouse('mouseReleased', from.x + by.x, from.y + by.y);
    await page.pause(50);
  }
  async function turns(at, n) {
    await page.mouse('mouseMoved', at.x, at.y, { buttons: 0 });
    for (let i = 0; i < n; i++) {
      await page.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: at.x, y: at.y, deltaX: 0, deltaY: i % 20 < 10 ? -60 : 60, buttons: 0 });
      await page.pause(8);
    }
  }
  // The wire into an input, by the id the canvas gives it (projection.ts edgeId).
  const wire = (to, port) => page.evaluate(`document.querySelector('.svelte-flow__edge[data-id="${to}:${port}"]') !== null`);
  const binding = (to, port) => page.evaluate(`JSON.stringify(window.model.current.nodes['${to}'].inputs['${port}'] ?? null)`);
  const edge = (from, to, port) => page.evaluate(`document.querySelector('.svelte-flow__edge[data-id]') !== null && [...document.querySelectorAll('.svelte-flow__edge')].some((e) => (e.dataset.id ?? e.getAttribute('data-testid') ?? '').includes('${from}') && (e.dataset.id ?? '').includes('${to}') && (e.dataset.id ?? '').includes('${port}'))`);
  const edgeIds = () => page.evaluate(`[...document.querySelectorAll('.svelte-flow__edge')].map((e) => e.dataset.id).join(' ')`);
  const until = async (what, test, ms = 5000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      if (await test()) return true;
      await page.pause(50);
    }
    console.log(`      waited ${ms} ms for ${what}`);
    return false;
  };
  const inside = () => page.evaluate(`(() => { const a = document.querySelector('.svelte-flow').getBoundingClientRect(); return [...document.querySelectorAll('.svelte-flow__node')].filter((n) => { const r = n.getBoundingClientRect(); return r.left > a.left + 120 && r.right < a.right - 120 && r.top > a.top + 120 && r.bottom < a.bottom - 120; }).map((n) => n.dataset.id); })()`);
  const centre = (q) => page.evaluate(`(() => { const e = document.querySelector('${q}'); if (!e) return null; const b = e.getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; })()`);

  for (const n of SIZES) {
    await page.send('Page.navigate', { url: `${site}/?page=window&chain=${n}&r=${Math.random()}` });
    await page.pause(150);
    await page.waitFor(`document.documentElement?.dataset.ready === 'true' && document.querySelectorAll('.svelte-flow__node').length > 0`, 'the graph', 30_000);
    // The graph as wide as in the application's scenario: the panels aside.
    await page.evaluate(`window.model.shell.side = null; window.model.shell.inspector = false`);
    await page.pause(800);
    const at = `${n} nodes`;
    const area = await page.evaluate(`(() => { const r = document.querySelector('.svelte-flow').getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
    console.log(`${at}: ${await page.evaluate(`document.querySelectorAll('.svelte-flow__node').length`)} in the page, edges ${await page.evaluate(`document.querySelectorAll('.svelte-flow__edge').length`)}`);
    // As interaction.mjs: pan there and back, zoom in and out, drag a node and undo it.
    const free = { x: area.x + 40, y: area.y + area.h - 60 };
    await stroke(free, { x: -120, y: 60 });
    await stroke({ x: free.x - 120, y: free.y + 60 }, { x: 120, y: -60 });
    await turns({ x: area.x + area.w / 2, y: area.y + area.h / 2 }, 40);
    await page.pause(300);
    const [moved] = await inside();
    const grip = await centre(`.svelte-flow__node[data-id="${moved}"]`);
    const shown = await page.evaluate(`window.model.doc.revision`);
    await stroke({ x: grip.x, y: grip.y - 8 }, { x: 90, y: 45 });
    await page.pause(200);
    await page.click('[aria-label="Undo"]');
    await until('the move undone', async () => (await page.evaluate(`window.model.doc.revision`)) === shown && !(await page.evaluate(`window.model.doc.can_redo === false`)));
    await page.pause(200);

    console.log(`      in view: ${(await inside()).join(" ")}; area ${JSON.stringify(area)}; zoom ${await page.evaluate(`window.model.doc.layout.viewport.zoom`)}`);
    const chain = (await inside()).map((id) => [id, Number(id.slice(1))]).sort((a, b) => a[1] - b[1]);
    const tail = chain[0][0];
    const head = chain.find(([, i]) => i > chain[0][1] + 1)[0];
    const from = await centre(`.svelte-flow__handle.source[data-nodeid="${tail}"]`);
    const to = await centre(`.svelte-flow__handle.target[data-nodeid="${head}"][data-handleid="b"]`);
    const before = await page.evaluate(`document.querySelectorAll('.svelte-flow__edge').length`);
    const revision = await page.evaluate(`window.model.doc.revision`);
    await stroke(from, { x: to.x - from.x, y: to.y - from.y });
    console.log(`      held: ${held}`);
    const sent = await until('the edit', async () => (await page.evaluate(`window.model.doc.revision`)) > revision);
    check(sent, `${at}: the connection reaches the document (revision ${revision} -> ${await page.evaluate(`window.model.doc.revision`)}, ${await page.evaluate(`JSON.stringify(window.backend.callsTo('applyEdit').at(-1)?.[0] ?? null)`)})`);
    check((await binding(head, 'b')) === JSON.stringify({ connection: { node: tail, port: 'result' } }), `${at}: ${head}.b is bound to ${tail}.result`);
    const drawn = await until('the wire', async () => (await wire(head, 'b')) && (await page.evaluate(`document.querySelectorAll('.svelte-flow__edge').length`)) === before + 1);
    check(drawn, `${at}: the wire is drawn (edges ${before} -> ${await page.evaluate(`document.querySelectorAll('.svelte-flow__edge').length`)}; given to the canvas ${await page.evaluate(`document.querySelector('[data-revision]').dataset.edges`)})`);

    await page.click('[aria-label="Undo"]');
    check(await until('undone', async () => (await binding(head, 'b')) === JSON.stringify({ const: 1 })), `${at}: undo puts the constant back`);
    check(await until('the wire gone', async () => !(await wire(head, 'b'))), `${at}: and the wire goes`);
    await page.click('[aria-label="Redo"]');
    check(await until('redone', async () => wire(head, 'b')), `${at}: redo draws it again`);

    // Away and back: the wire whose ends left the view is drawn again.
    // An empty place of the pane near the lower right corner: a press on a node would move it.
    const empty = (x0, y0, dx, dy) => page.evaluate(`(() => { for (let i = 0; i < 40; i++) for (let j = 0; j < 40; j++) { const x = ${x0} + ${dx} * 10 * j, y = ${y0} + ${dy} * 10 * i; const e = document.elementFromPoint(x, y); if (e?.classList.contains('svelte-flow__pane')) return { x, y }; } return null; })()`);
    const corner = await empty(area.x + area.w - 40, area.y + area.h - 60, -1, -1);
    const away = { x: -(area.w - 80), y: -(area.h - 120) };
    const box = () => page.evaluate(`(() => { const e = document.querySelector('.svelte-flow__node[data-id="${head}"]'); const a = document.querySelector('.svelte-flow').getBoundingClientRect(); if (!e) return 'out'; const r = e.getBoundingClientRect(); return r.right < a.left || r.bottom < a.top ? 'out' : 'in'; })()`);
    await stroke(corner, away, 30);
    await page.pause(300);
    check((await box()) === 'out', `${at}: panned until the wire's ends are out of view`);
    if (n > 150) check(!(await wire(head, 'b')), `${at}: with both ends out of view the canvas does not draw it`);
    const start = await empty(area.x + 40, area.y + 60, 1, 1);
    await stroke(start, { x: -away.x, y: -away.y }, 30);
    await page.pause(300);
    check(await until('back', async () => wire(head, 'b')), `${at}: after panning away and back the wire is there`);
    await turns({ x: area.x + area.w / 2, y: area.y + area.h / 2 }, 20);
    await page.pause(300);
    check((await binding(head, 'b')).includes('connection'), `${at}: zooming changes nothing in the document`);

    // Disconnected by the command, the wire goes and the input is unbound.
    const r = await page.evaluate(`window.model.doc.revision`);
    await page.evaluate(`window.model.edit({ op: 'disconnect', node: '${head}', port: 'b' })`);
    check(await until('disconnected', async () => (await page.evaluate(`window.model.doc.revision`)) > r && (await binding(head, 'b')) === 'null'), `${at}: disconnected`);
    check(await until('the wire gone', async () => !(await wire(head, 'b'))), `${at}: and its wire goes`);
  }
});
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
