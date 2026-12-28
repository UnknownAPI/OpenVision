// How quickly the window follows the hand (docs/interaction-performance.md):
// graphs of 50 to 1000 nodes, a large image, a region being drawn over it, a
// mask being painted, a dataset of 2000 samples, panels, and the same while
// a workflow computes.
//
// Measured in the page, from real mouse input:
//
// - latency: from a pointer event's own time to the end of the frame that
//   followed it (the first task after `requestAnimationFrame`). The time the
//   compositor and the screen take after that is not in it;
// - frames: the time between frames while the pointer moves; a frame longer
//   than 1.5 times the usual one is counted as late;
// - long tasks (over 50 ms) and the time spent in scripts, styles and layout.
//
// Every phase also checks that what was done is right: a fast window that
// loses a movement is no improvement. The limits here are far above what is
// aimed at, since this runs on whatever machine CI gives; the numbers go to
// `output/interaction.json` with the machine they were measured on.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/interaction.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { cpus, totalmem } from 'node:os';
import { join } from 'node:path';
import { ov, output, scenario } from './app.mjs';
import { viewerTools } from './viewer.mjs';

const SIZES = [50, 100, 500, 1000];
const SAMPLES = 2000;
const connection = (node, port) => ({ connection: { node, port } });

/** Additions in rows of 25, each of the sum before it. */
function graph(file, n, as = `graph${n}`) {
  const nodes = {};
  const places = {};
  for (let i = 0; i < n; i++) {
    nodes[`n${i}`] = { type: 'std.math.add', type_version: 1, inputs: { a: i === 0 ? { const: 1.0 } : connection(`n${i - 1}`, 'result'), b: { const: 1.0 } } };
    places[`n${i}`] = { x: (i % 25) * 260, y: Math.floor(i / 25) * 160 };
  }
  const name = file(as);
  writeFileSync(`${name}.ovflow.json`, JSON.stringify({ format: 'openvision.workflow', format_version: 5, name: `${n} nodes`, outputs: { sum: { type: 'core.float', source: { node: `n${n - 1}`, port: 'result' } } }, nodes }));
  writeFileSync(`${name}.ovflow.layout.json`, JSON.stringify({ format: 'openvision.layout', format_version: 2, viewport: { x: 60, y: 60, zoom: 0.6 }, nodes: places }));
  return `${name}.ovflow.json`;
}

function picture(path, w, h, seed) {
  const pixels = Buffer.alloc(w * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) pixels[y * w + x] = 60 + (((x >> 5) + (y >> 5) + seed) % 2) * 90 + ((x * 7 + y * 13 + seed) % 23);
  // No two are the same: a dataset takes a picture once.
  pixels[0] = seed >> 8;
  pixels[1] = seed & 255;
  writeFileSync(path, Buffer.concat([Buffer.from(`P5\n${w} ${h}\n255\n`), pixels]));
}

/** A large picture taken through many nodes: seconds of work. */
function busy(file) {
  picture(file('large.pgm'), 4000, 3000, 1);
  const nodes = { load: { type: 'std.image.load', type_version: 1, inputs: { path: { const: 'large.pgm' } } } };
  const places = { load: { x: 0, y: 0 } };
  for (let i = 0; i < 40; i++) {
    nodes[`t${i}`] = { type: 'example.image.tone', type_version: 1, inputs: { image: connection(i === 0 ? 'load' : `t${i - 1}`, 'image'), gamma: { const: 1 + i / 100 } } };
    places[`t${i}`] = { x: ((i + 1) % 10) * 260, y: Math.floor((i + 1) / 10) * 160 };
  }
  writeFileSync(file('busy.ovflow.json'), JSON.stringify({ format: 'openvision.workflow', format_version: 5, name: 'Busy', nodes }));
  writeFileSync(file('busy.ovflow.layout.json'), JSON.stringify({ format: 'openvision.layout', format_version: 2, viewport: { x: 60, y: 60, zoom: 0.6 }, nodes: places }));
  const box = { center: { x: 1600, y: 1250, frame: 'image' }, width: 1200, height: 900 };
  writeFileSync(
    file('view.ovflow.json'),
    JSON.stringify({ format: 'openvision.workflow', format_version: 5, name: 'View', nodes: {
      load: nodes.load,
      cut: { type: 'std.image.crop', type_version: 1, inputs: { image: connection('load', 'image'), rectangle: { const: box } } },
    } }),
  );
}

function dataset(file) {
  mkdirSync(file('many'));
  for (let i = 0; i < SAMPLES; i++) picture(file(`many/s${String(i).padStart(4, '0')}.pgm`), 64, 48, i);
  ov('data', 'create', file('set'), '--name', 'Many');
  ov('data', 'import', file('set'), file('many'));
  const schema = { version: 1, classes: [{ id: 'spot', name: 'Spot', role: 'object' }] };
  ov('data', 'edit', file('set'), JSON.stringify({ edit: 'set_schema', schema }));
}

const RECORDER = `(() => {
  if (window.__pace) return;
  const pace = (window.__pace = { on: false, frames: [], latency: [], long: [] });
  let last = null;
  const tick = (now) => {
    if (pace.on && last !== null) pace.frames.push(now - last);
    last = now;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  const after = new MessageChannel();
  let waiting = [];
  after.port1.onmessage = () => {
    const end = performance.now();
    for (const t of waiting) pace.latency.push(end - t);
    waiting = [];
  };
  for (const type of ['pointermove', 'wheel', 'dragover']) {
    window.addEventListener(type, (event) => {
      if (!pace.on) return;
      const at = event.timeStamp;
      requestAnimationFrame(() => {
        waiting.push(at);
        after.port2.postMessage(0);
      });
    }, { capture: true, passive: true });
  }
  new PerformanceObserver((list) => {
    if (pace.on) for (const entry of list.getEntries()) pace.long.push(entry.duration);
  }).observe({ type: 'longtask' });
})()`;

const round = (v) => Math.round(v * 10) / 10;
function spread(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (q) => round(sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0);
  return { n: sorted.length, p50: at(0.5), p95: at(0.95), p99: at(0.99), max: round(sorted[sorted.length - 1] ?? 0) };
}

await scenario(
  'interaction',
  Number(process.env.OV_E2E_PORT ?? 9393),
  (file) => {
    for (const n of SIZES) graph(file, n);
    graph(file, 1000, 'library1000');
    busy(file);
    dataset(file);
    return [file('graph50.ovflow.json')];
  },
  async (tools) => {
    const { page, file, answer, q, tid, text, click, check, shot, there, has } = tools;
    const viewer = viewerTools(page);
    const phases = {};
    await page.evaluate(RECORDER);
    await page.send('Performance.enable');
    const metrics = async () => Object.fromEntries((await page.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]));

    /** Measures what happens while `act` runs. */
    async function measure(name, act) {
      await page.pause(300);
      const before = await metrics();
      await page.evaluate(`Object.assign(window.__pace, { on: true, frames: [], latency: [], long: [] })`);
      const began = Date.now();
      await act();
      const ms = Date.now() - began;
      const seen = await page.evaluate(`(() => { const p = window.__pace; p.on = false; return { frames: p.frames, latency: p.latency, long: p.long }; })()`);
      const after = await metrics();
      const spent = (key) => round(1000 * (after[key] - before[key]));
      const frames = spread(seen.frames);
      const usual = Math.max(frames.p50, 1000 / 60);
      phases[name] = {
        ms,
        latency_ms: spread(seen.latency),
        frame_ms: { ...frames, late: seen.frames.filter((f) => f > 1.5 * usual).length },
        long_tasks: { n: seen.long.length, total_ms: round(seen.long.reduce((a, b) => a + b, 0)) },
        script_ms: spent('ScriptDuration'),
        style_ms: spent('RecalcStyleDuration'),
        layout_ms: spent('LayoutDuration'),
        dom_nodes: after.Nodes,
        heap_mb: round(after.JSHeapUsedSize / 1e6),
      };
      const p = phases[name];
      console.log(`      ${name}: latency ${p.latency_ms.p50} / ${p.latency_ms.p95} / ${p.latency_ms.p99} ms, frames ${p.frame_ms.p50} / ${p.frame_ms.p95} / ${p.frame_ms.p99} ms, ${p.frame_ms.late} late, ${p.long_tasks.n} long tasks, scripts ${p.script_ms} ms`);
      return p;
    }
    /** Presses, moves in small steps at the pace of a mouse, releases. */
    async function stroke(from, by, steps = 60, buttons = 1, beforeRelease = null) {
      await page.mouse('mouseMoved', from.x, from.y, { buttons: 0 });
      await page.mouse('mousePressed', from.x, from.y);
      for (let i = 1; i <= steps; i++) {
        await page.mouse('mouseMoved', from.x + (by.x * i) / steps, from.y + (by.y * i) / steps, { buttons });
        await page.pause(4);
      }
      if (beforeRelease) await beforeRelease();
      await page.mouse('mouseReleased', from.x + by.x, from.y + by.y);
      await page.pause(50);
    }
    async function turns(at, n) {
      await page.mouse('mouseMoved', at.x, at.y, { buttons: 0 });
      await page.pause(100);
      for (let i = 0; i < n; i++) {
        await page.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: at.x, y: at.y, deltaX: 0, deltaY: i % 20 < 10 ? -60 : 60, buttons: 0 });
        await page.pause(8);
      }
      await page.pause(100);
    }
    const open = async (name, wanted) => {
      answer(file(name));
      const began = Date.now();
      await page.key('o', { code: 'KeyO', keyCode: 79, modifiers: 2 });
      await page.waitFor(`${q('document-path')}.innerText.includes(${JSON.stringify(name)}) && ${wanted}`, name, 120_000);
      await page.evaluate(`new Promise((done) => requestAnimationFrame(() => setTimeout(done, 0)))`);
      return Date.now() - began;
    };
    const canvas = () => page.evaluate(`(() => { const r = document.querySelector('.svelte-flow__pane').getBoundingClientRect(); return { left: r.left, top: r.top, width: r.width, height: r.height }; })()`);
    const view = () => page.evaluate(`(() => { const m = new DOMMatrix(getComputedStyle(document.querySelector('.svelte-flow__viewport')).transform); return { x: m.e, y: m.f, zoom: m.a }; })()`);
    const place = (id) => page.evaluate(`(() => { const n = document.querySelector('.svelte-flow__node[data-id="${id}"]'); if (!n) return null; const m = new DOMMatrix(getComputedStyle(n).transform); const r = n.getBoundingClientRect(); return { x: m.e, y: m.f, screen: { x: r.left + r.width / 2, y: r.top + 8 } }; })()`);
    const near = (a, b, by) => Math.abs(a - b) <= by;

    /** The nodes in view, the one with most room around it first. */
    const nodesInside = () => page.evaluate(`(() => {
      const r = document.querySelector('.svelte-flow__pane').getBoundingClientRect();
      const [x, y] = [r.left + r.width / 2 - 45, r.top + r.height / 2 - 22];
      const head = (n) => { const b = n.getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + 8 }; };
      const far = (n) => Math.hypot(head(n).x - x, head(n).y - y);
      const free = (n) => document.elementFromPoint(head(n).x, head(n).y)?.closest('.svelte-flow__node') === n;
      return [...document.querySelectorAll('.svelte-flow__node')].filter(free).sort((a, b) => far(a) - far(b)).map((n) => n.dataset.id);
    })()`);

    /** Moving about in the graph that is shown: the canvas, the zoom, a node. */
    /** `wire`: the graph is a chain of additions (`chain`), whose inputs `b` hold constants a wire can replace. */
    async function graphPhases(name, { wire = true } = {}) {
      const area = await canvas();
      // Between two rows of nodes, where the pointer meets only the canvas.
      const free = await page.evaluate(`(() => {
        const r = document.querySelector('.svelte-flow__pane').getBoundingClientRect();
        for (let y = r.top + r.height * 0.3; y < r.bottom - 80; y += 6) for (let x = r.left + r.width * 0.4; x < r.right - 240; x += 12)
          if (document.elementFromPoint(x, y)?.classList.contains('svelte-flow__pane')) return { x, y };
        return null;
      })()`);
      if (!free) throw new Error('no free place on the canvas');
      const from = await view();
      await measure(`${name}: pan`, async () => {
        await stroke(free, { x: -120, y: 60 });
        await stroke({ x: free.x - 120, y: free.y + 60 }, { x: 120, y: -60 });
      });
      const back = await view();
      check(near(back.x, from.x, 2) && near(back.y, from.y, 2), `${name}: there and back is the same place`);
      await measure(`${name}: zoom`, () => turns({ x: area.left + area.width / 2, y: area.top + area.height / 2 }, 40));
      const zoomed = await view();
      check(near(zoomed.zoom, from.zoom, 0.02), `${name}: as many turns in as out is the same zoom`);
      // At the edge the canvas comes along: the hand needs room on every side.
      const [node] = await nodesInside();
      const before = await place(node);
      await measure(`${name}: drag a node`, () => stroke(before.screen, { x: 90, y: 45 }));
      await page.pause(200);
      const moved = await place(node);
      const { zoom } = await view();
      // Three pixels of the window: a press is a drag after the first of them.
      check(near(moved.x - before.x, 90 / zoom, 3 / zoom) && near(moved.y - before.y, 45 / zoom, 3 / zoom), `${name}: the node is where it was dropped (${((moved.x - before.x) * zoom).toFixed(1)}, ${((moved.y - before.y) * zoom).toFixed(1)})`);
      await page.click('[aria-label="Undo"]').catch(() => undefined);
      // The node back where it was before anything else is aimed at: on a large
      // graph the undo takes a moment, and a press aimed at a port meanwhile
      // lands beside it.
      for (let i = 0; i < 100; i++) {
        const back = await place(node);
        if (back && near(back.x, before.x, 0.5) && near(back.y, before.y, 0.5)) break;
        await page.pause(100);
      }
      await page.pause(200);

      // A wire from one node to a later one (no cycle), onto an input that holds a constant.
      const chain = (await nodesInside()).map((id) => [id, Number(id.slice(1))]).sort((a, b) => a[1] - b[1]);
      const tail = chain[0];
      const head = wire ? chain.find(([, i]) => i > tail[1] + 1) : undefined;
      if (head) {
        const ends = await page.evaluate(`(() => {
          const c = (q) => { const b = document.querySelector(q).getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; };
          return [c('.svelte-flow__handle.source[data-nodeid="${tail[0]}"]'), c('.svelte-flow__handle.target[data-nodeid="${head[0]}"][data-handleid="b"]')];
        })()`);
        const wires = () => page.evaluate(`document.querySelectorAll('.svelte-flow__edge').length`);
        const before = await wires();
        const graphState = () => page.evaluate(`(() => { const g = document.querySelector('[data-revision]'); return 'revision ' + g?.dataset.revision + ', edges given to the canvas ' + g?.dataset.edges; })()`);
        const stateBefore = await graphState();
        // What the hand held just before letting go, for the log if no wire comes.
        let held = '';
        const look = async () =>
          (held = await page.evaluate(`(() => {
            const line = document.querySelector('.svelte-flow__connectionline path, .svelte-flow__connection-path');
            const e = document.elementFromPoint(${ends[1].x}, ${ends[1].y});
            return 'a wire in the hand: ' + (line ? 'yes' : 'no') + '; the port under it: ' + (e ? String(e.className.baseVal ?? e.className) : 'nothing');
          })()`));
        await measure(`${name}: draw a wire`, () => stroke(ends[0], { x: ends[1].x - ends[0].x, y: ends[1].y - ends[0].y }, 60, 1, look));
        const start = await page.evaluate(`(() => { const e = document.elementFromPoint(${ends[0].x}, ${ends[0].y}); return e ? e.tagName + '.' + String(e.className).slice(0, 60) + ' ' + (e.dataset.nodeid ?? '') : 'nothing'; })()`);
        const under = await page.evaluate(`(() => { const e = document.elementFromPoint(${ends[1].x}, ${ends[1].y}); return e ? e.tagName + '.' + String(e.className).slice(0, 60) + ' ' + (e.dataset.handleid ?? '') + ' ' + (e.dataset.nodeid ?? '') : 'nothing'; })()`);
        try {
          await page.waitFor(`document.querySelectorAll('.svelte-flow__edge').length > ${before}`, `${name}: the wire`, 10_000);
        } catch (error) {
          // What the window says, for whoever reads the log: where the hand let go, and what it showed.
          console.log(`      no wire: ${tail[0]} -> ${head[0]}.b; before letting go: ${held}; under the start: ${start}; under the end: ${under}; edges ${before} -> ${await wires()}; ${stateBefore} -> ${await graphState()}; ${await page.evaluate(`[...document.querySelectorAll('[role="status"], [role="alert"], [data-testid="notice"]')].map((e) => e.innerText).join(' | ')`)}`);
          throw error;
        }
        check(true, `${name}: the wire from ${tail[0]} to ${head[0]}.b is drawn`);
        await page.click('[aria-label="Undo"]').catch(() => undefined);
        await page.pause(200);
        check((await wires()) === before, `${name}: and undone`);
      } else if (wire) check(false, `${name}: two nodes to wire are in view`);
    }

    // The same turns where nobody does anything with them: what is left of a
    // zoom or a scroll after this is taken off is the application's part.
    const inert = await page.evaluate(`(() => { const r = ${q('toolbar')}?.getBoundingClientRect(); return r ? { x: r.left + r.width / 2, y: r.top + r.height / 2 } : { x: innerWidth / 2, y: innerHeight - 8 }; })()`);
    await measure('control: turns of the wheel nobody uses', () => turns(inert, 40));

    console.log('graphs');
    for (const n of SIZES) {
      const ms = await open(`graph${n}.ovflow.json`, `document.querySelectorAll('.ov-node').length > 10`);
      phases[`${n} nodes: open`] = { ms, shown: await page.evaluate(`document.querySelectorAll('.ov-node').length`) };
      console.log(`      ${n} nodes: open ${ms} ms, ${phases[`${n} nodes: open`].shown} in the page`);
      await page.waitFor(`getComputedStyle(document.querySelector('.svelte-flow__node[data-id="n27"]')).visibility === 'visible'`, 'the nodes to be laid out', 60_000);
      await page.pause(500);
      await graphPhases(`${n} nodes`);
      const three = (await nodesInside()).slice(0, 3);
      check(three.length === 3, `${n} nodes: three of them are in view`);
      // A click is not a movement: what is measured is the time from the press until
      // the window shows the choice, as the scenario sees it (with the round trips of
      // the DevTools protocol, a few milliseconds).
      const shown = [];
      await measure(`${n} nodes: select`, async () => {
        for (const id of three) {
          const at = await place(id);
          await page.mouse('mouseMoved', at.screen.x, at.screen.y, { buttons: 0 });
          const t = performance.now();
          await page.mouse('mousePressed', at.screen.x, at.screen.y);
          await page.mouse('mouseReleased', at.screen.x, at.screen.y);
          await page.waitFor(`${q('inspector')}.innerText.includes(${JSON.stringify(id)})`, `the inspector of ${id}`);
          shown.push(performance.now() - t);
        }
      });
      phases[`${n} nodes: select`].shown_ms = spread(shown);
      // Two more added to the choice with Ctrl, as a hand does: until the bar has the tools for several.
      const added = [];
      await page.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17, modifiers: 2 });
      for (const [k, id] of three.slice(0, 2).entries()) {
        const at = await place(id);
        await page.mouse('mouseMoved', at.screen.x, at.screen.y, { buttons: 0, modifiers: 2 });
        const t = performance.now();
        await page.mouse('mousePressed', at.screen.x, at.screen.y, { modifiers: 2 });
        await page.mouse('mouseReleased', at.screen.x, at.screen.y, { modifiers: 2 });
        await page.waitFor(`document.querySelectorAll('.svelte-flow__node.selected').length === ${k + 2} && ${q('toolbar')}?.dataset.several === 'true'`, `${k + 2} nodes chosen`);
        added.push(performance.now() - t);
      }
      await page.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17 });
      phases[`${n} nodes: add to the choice`] = { shown_ms: spread(added) };
      console.log(`      ${n} nodes: select shown after ${phases[`${n} nodes: select`].shown_ms.p50} / ${phases[`${n} nodes: select`].shown_ms.max} ms; two added with Ctrl, shown after ${added.map((v) => round(v)).join(', ')} ms`);
      await page.key('Escape', { keyCode: 27 });
      // Every node is there for who searches, drawn or not.
      await page.evaluate(`(() => { const f = ${q('find-node')}; f.value = 'n${n - 1}'; f.dispatchEvent(new Event('input', { bubbles: true })); })()`);
      await page.waitFor(`Number(${q('find-count')}?.innerText) >= 1`, `n${n - 1} to be found`);
      check(true, `${n} nodes: the last one is found`);
      await page.evaluate(`(() => { const f = ${q('find-node')}; f.value = ''; f.dispatchEvent(new Event('input', { bubbles: true })); })()`);
      if (n === 1000) await shot('200-graph-1000');
    }

    // Memory stays bounded: the same documents opened again and again take no more after a
    // collection than they took the first time (P142). Measured, not assumed.
    console.log('memory');
    const heap = async () => {
      await page.send('HeapProfiler.collectGarbage');
      await page.pause(300);
      await page.send('HeapProfiler.collectGarbage');
      return (await metrics()).JSHeapUsedSize / 1e6;
    };
    const cycle = async () => {
      await open(`graph${SIZES[0]}.ovflow.json`, `document.querySelectorAll('.ov-node').length > 10`);
      await open(`graph1000.ovflow.json`, `document.querySelectorAll('.ov-node').length > 10`);
      await page.pause(500);
    };
    await cycle();
    const first = await heap();
    const heaps = [];
    for (let i = 0; i < 4; i++) {
      await cycle();
      heaps.push(await heap());
    }
    phases['memory: 50 and 1000 nodes opened five times'] = { first_mb: Math.round(first * 10) / 10, after_mb: heaps.map((h) => Math.round(h * 10) / 10), dom_nodes: await page.evaluate(`document.getElementsByTagName('*').length`) };
    console.log(`      memory after the first time ${first.toFixed(1)} MB, then ${heaps.map((h) => h.toFixed(1)).join(', ')} MB`);
    check(heaps[3] <= first * 1.25 + 5, `memory stays bounded: ${first.toFixed(1)} MB after the first time, ${heaps[3].toFixed(1)} MB after five`);

    console.log('panels');
    const handle = await page.evaluate(`(() => { const r = document.querySelector('[aria-label="Width of the panel"]').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    await measure('1000 nodes: resize a panel', async () => {
      await stroke(handle, { x: 120, y: 0 });
      await stroke({ x: handle.x + 120, y: handle.y }, { x: -120, y: 0 });
    });

    console.log('the library');
    await open('graph50.ovflow.json', `document.querySelectorAll('.ov-node').length > 10`);
    await click('view-nodes');
    // Not `fill`: its Enter adds the first that is found.
    await page.evaluate(`(() => { const f = document.querySelector('[aria-label="Search nodes"]'); f.value = 'std.math.add'; f.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await there('library-std.math.add');
    await page.waitFor(`${q('library-std.math.add')}.getBoundingClientRect().width > 0`, 'the node in the list');
    const tile = await page.evaluate(`(() => { const r = ${q('library-std.math.add')}.getBoundingClientRect(); return { x: r.left + 30, y: r.top + 8 }; })()`);
    const paperArea = await canvas();
    const target = { x: paperArea.left + paperArea.width * 0.5, y: paperArea.top + paperArea.height - 90 };
    const all = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/(\\d+) nodes/)[1])`);
    const revisionNow = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/Revision (\\d+)/)[1])`);
    const shown = () => page.evaluate(`[...document.querySelectorAll('.svelte-flow__node')].map((n) => n.dataset.id)`);
    const had = { nodes: await all(), revision: await revisionNow(), shown: await shown() };
    await measure('50 nodes: drag a node from the library', () => stroke(tile, { x: target.x - tile.x, y: target.y - tile.y }, 90));
    await tools.until('the new node', async () => (await all()) === had.nodes + 1);
    check((await revisionNow()) === had.revision + 1, 'a node dragged from the library is one change');
    const added = await tools.until('the new node to be drawn', async () => (await shown()).find((id) => !had.shown.includes(id)));
    const lies = await page.evaluate(`(() => { const r = document.querySelector('.svelte-flow__node[data-id="${added}"]').getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
    check(target.x > lies.x && target.x < lies.x + lies.w && target.y > lies.y - 12 && target.y < lies.y + lies.h, `it is under the hand that dropped it: ${JSON.stringify(lies)}`);
    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await page.waitFor(`${q('save-state')}.innerText.includes('Saved')`, 'the change to be saved');

    /** The same gesture on whatever graph is open: measured, and one more node. */
    async function fromLibrary(label) {
      if (!(await page.evaluate(`(${q('library-std.math.add')}?.getBoundingClientRect().width ?? 0) > 0`))) await click('view-nodes');
      await page.evaluate(`(() => { const f = document.querySelector('[aria-label="Search nodes"]'); f.value = 'std.math.add'; f.dispatchEvent(new Event('input', { bubbles: true })); })()`);
      await page.waitFor(`(${q('library-std.math.add')}?.getBoundingClientRect().width ?? 0) > 0`, 'the node in the list');
      const from = await page.evaluate(`(() => { const r = ${q('library-std.math.add')}.getBoundingClientRect(); return { x: r.left + 30, y: r.top + 8 }; })()`);
      const area = await canvas();
      const to = { x: area.left + area.width * 0.5, y: area.top + area.height - 90 };
      const before = await all();
      await measure(`${label}: drag a node from the library`, () => stroke(from, { x: to.x - from.x, y: to.y - from.y }, 90));
      await tools.until(`the new node (${label})`, async () => (await all()) === before + 1, 20_000);
      check(true, `${label}: the node from the library is in the graph`);
    }
    await open('library1000.ovflow.json', `document.querySelectorAll('.ov-node').length > 10`);
    await fromLibrary('1000 nodes');

    console.log('a large image');
    await open('view.ovflow.json', `document.querySelectorAll('.ov-node').length === 2`);
    await page.click('[title="Run the workflow (F5)"]');
    await page.waitFor(`${q('status-bar')}.innerText.includes('Last run: completed')`, 'the run', 120_000);
    await page.click(`${tid('node-cut')} .truncate`);
    let v = await viewer.settled('the image', 'v.image.width > 0', 60_000);
    const middle = { x: v.area.left + v.area.width / 2, y: v.area.top + v.area.height / 2 };
    await measure('image of 12 MP: zoom', () => turns(middle, 60));
    v = await viewer.settled('the image after zooming');
    const under = viewer.toImage(v, middle.x, middle.y);
    await measure('image of 12 MP: pan', async () => {
      await stroke(middle, { x: 100, y: 50 });
      await stroke({ x: middle.x + 100, y: middle.y + 50 }, { x: -100, y: -50 });
    });
    v = await viewer.settled('the image after panning');
    const still = viewer.toImage(v, middle.x, middle.y);
    check(near(still.x, under.x, 2 * viewer.pixel(v)) && near(still.y, under.y, 2 * viewer.pixel(v)), 'the image is where it was');

    console.log('a region over it');
    const revision = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/Revision (\\d+)/)[1])`);
    const was = await revision();
    await click('edit-in-image-rectangle');
    v = await viewer.settled('the handles of the region', 'v.handles.length > 0');
    // The whole image, so that the region can be moved within it.
    const grip = viewer.handle(v, 'center');
    await measure('image of 12 MP: move a region', () => stroke(grip.screen, { x: 40, y: 30 }, 60));
    v = await viewer.settled('the region to be where it was dropped');
    const dropped = viewer.handle(v, 'center');
    check(near(dropped.x - grip.x, 40 * viewer.pixel(v), 3 * viewer.pixel(v)), 'the region is where it was dropped');
    await tools.until('the change', async () => (await revision()) > was);
    check((await revision()) === was + 1, 'sixty movements of the hand are one change of the workflow');

    await page.key('s', { code: 'KeyS', keyCode: 83, modifiers: 2 });
    await page.waitFor(`${q('save-state')}.innerText.includes('Saved')`, 'the change to be saved');

    console.log('while something computes');
    await open('busy.ovflow.json', `document.querySelectorAll('.ov-node').length === 41`);
    await page.pause(500);
    await graphPhases('idle, 41 nodes', { wire: false });
    await page.click('[title="Run the workflow (F5)"]');
    await there('run-cancel');
    const computing = () => page.evaluate(`${q('run-cancel')} !== null`);
    const area = await canvas();
    const free = { x: area.left + area.width * 0.5, y: area.top + area.height - 60 };
    await measure('computing, 41 nodes: zoom', () => turns(free, 20));
    const during = await computing();
    if (during) {
      const [busy] = await nodesInside();
      const at = await place(busy);
      await measure('computing, 41 nodes: drag a node', () => stroke(at.screen, { x: 60, y: 30 }, 40));
      await page.pause(200);
      const after = await place(busy);
      const { zoom } = await view();
      // As above: three pixels of the window, whatever the zoom.
      check(near(after.x - at.x, 60 / zoom, 3 / zoom), `a node can be moved while the workflow computes (${((after.x - at.x) * zoom).toFixed(1)} of 60 pixels)`);
      if (await computing()) {
        await fromLibrary('computing, 41 nodes');
        console.log(`      the workflow was ${(await computing()) ? 'still' : 'no longer'} computing when the node was put down`);
      }
    }
    check(during, 'the workflow was still computing: that is what was measured');
    if (await computing()) await page.click(tid('run-cancel'));
    await page.waitFor(`${q('run-cancel')} === null`, 'the run to stop', 60_000);

    console.log('a dataset');
    const went = Date.now();
    await click('open-data');
    await there('dataset-studio');
    phases['switch to the dataset'] = { ms: Date.now() - went };
    answer(file('set'));
    await click('data-open');
    await click('data-tab-samples');
    await has('data-total', String(SAMPLES));
    await there('data-sample');
    const list = await page.evaluate(`(() => { const r = ${q('data-samples')}.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    const scrolled = await measure(`${SAMPLES} samples: scroll`, async () => {
      await page.mouse('mouseMoved', list.x, list.y, { buttons: 0 });
      for (let i = 0; i < 80; i++) {
        await page.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: list.x, y: list.y, deltaX: 0, deltaY: i % 40 < 30 ? 400 : -400, buttons: 0 });
        await page.pause(8);
      }
    });
    const drawn = await page.evaluate(`document.querySelectorAll('[data-testid="data-sample"]').length`);
    check(drawn < SAMPLES / 4 && drawn > 0, `only the samples in view are in the page: ${drawn} of ${SAMPLES}`);
    await shot('201-dataset-scrolled');

    console.log('a mask');
    await click('data-tab-annotate');
    await there('class-spot');
    await click('class-spot');
    await click('tool-brush');
    await page.pause(500);
    const paper = await page.evaluate(`(() => { const r = document.querySelector('[data-testid="data-canvas"]').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    const sample = await page.evaluate(`${q('annotate-sample')}?.dataset.sample ?? null`);
    await measure('paint a mask', () => stroke({ x: paper.x - 60, y: paper.y }, { x: 120, y: 30 }));
    const stored = await tools.until('the mask to be stored', async () => {
      const found = ov('data', 'show', file('set'), sample).annotations ?? [];
      return found.length > 0 ? found : null;
    });
    check(stored.length === 1 && stored[0].geometry.type === 'std.mask', 'one stroke is one mask');

    const machine = { processor: cpus()[0]?.model, logical_processors: cpus().length, memory_gb: Math.round(totalmem() / 1e9), ci: process.env.CI === 'true', commit: process.env.GITHUB_SHA ?? null, web_view: await page.evaluate('navigator.userAgent'), pixel_ratio: await page.evaluate('devicePixelRatio') };
    writeFileSync(join(output, 'interaction.json'), `${JSON.stringify({ format: 'openvision.interaction', format_version: 1, build: 'debug application, production frontend', machine, phases }, null, 2)}\n`);

    // Not what is aimed at: what would be broken on any machine.
    const moved = Object.entries(phases).filter(([, p]) => p.latency_ms?.n > 0);
    // A click is one event; a movement or a turn of the wheel is many.
    const thin = moved.filter(([name, p]) => p.latency_ms.n < (name.endsWith(': select') ? 1 : 8)).map(([name, p]) => `${name}: ${p.latency_ms.n}`);
    check(moved.length > 15 && thin.length === 0, `${moved.length} phases were measured from real pointer input${thin.length ? `; too few events in ${thin.join(', ')}` : ''}`);
    const worst = moved.reduce((a, b) => (a[1].latency_ms.p95 > b[1].latency_ms.p95 ? a : b));
    check(worst[1].latency_ms.p95 < 2000, `nothing hangs: the slowest phase, ${worst[0]}, follows within ${worst[1].latency_ms.p95} ms in 95 of 100 moves`);
    check(scrolled.frame_ms.p50 < 500, 'the list scrolls');
    check((await text('data-error')) === '', 'the studio reports no problem');
  },
);
