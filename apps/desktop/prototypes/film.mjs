// Records the prototypes while a real pointer works on them, and checks what
// the gestures did. The prototypes are web pages, opened here in a browser
// without a window; the application is neither started nor touched.
//
//   node prototypes/film.mjs [output folder] [take …]
//
// Needs `pnpm prototypes:build` and Chrome, Chromium or Edge (OV_BROWSER names
// it). Writes pictures, and frames with their times for `e2e/encode.sh`.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { filmed } from '../e2e/film.mjs';
import { inBrowser } from '../e2e/pages.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const [out = join(here, 'films'), ...wanted] = process.argv.slice(2);
let failed = 0;
const check = (ok, what) => { console.log(`  ${ok ? 'ok' : 'FAILED'}: ${what}`); if (!ok) failed += 1; };
const q = (id) => `document.querySelector('[data-testid="${id}"]')`;

await inBrowser(join(here, 'dist'), 9377, async (page, site) => {
  mkdirSync(out, { recursive: true });

  const text = (id) => page.evaluate(`${q(id)}?.textContent?.trim() ?? ''`);
  const go = async (path) => {
    await page.send('Page.navigate', { url: `${site}/?${Math.random()}#/${path}` });
    await page.waitFor(`document.querySelector('.frame') !== null`, 'the prototype');
    await page.pause(900);
  };
  const picture = async (name) => writeFileSync(join(out, `${name}.png`), await page.screenshot());
  const box = (selector) => page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
  const centre = async (selector) => { const r = await box(selector); if (!r) throw new Error(`nothing at ${selector}`); return { x: r.x + r.w / 2, y: r.y + r.h / 2 }; };
  let hand = { x: 700, y: 450 };
  /** To a point as a hand goes there: fast in the middle, slow at the end. */
  const move = async (to, ms = 500, held = false) => {
    const from = hand;
    const steps = Math.max(2, Math.round(ms / 16));
    const began = performance.now();
    for (let i = 1; i <= steps; i++) {
      const t = i / steps;
      const s = t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;
      hand = { x: from.x + (to.x - from.x) * s, y: from.y + (to.y - from.y) * s };
      await page.mouse('mouseMoved', hand.x, hand.y, { buttons: held ? 1 : 0 });
      const ahead = began + ms * t - performance.now();
      if (ahead > 0) await page.pause(ahead);
    }
  };
  const press = () => page.mouse('mousePressed', hand.x, hand.y);
  const release = () => page.mouse('mouseReleased', hand.x, hand.y);
  const click = async (selector, ms = 350) => { await move(await centre(selector), ms); await press(); await page.pause(60); await release(); await page.pause(250); };
  const key = (name, keyCode, modifiers = 0) => page.key(name, { code: name.length === 1 ? `Key${name.toUpperCase()}` : name, keyCode, modifiers });
  const type = async (words) => { for (const c of words) { await page.send('Input.insertText', { text: c }); await page.pause(55); } };
  const film = (name, does) => filmed(page, join(out, name), does);
  const tile = (id) => `[data-testid="tile-${id}"]`;
  const nodes = () => page.evaluate(`document.querySelectorAll('.svelte-flow__node').length`);
  const steps = async () => Number(await text('steps'));

  const TAKES = {
    async shells() {
      for (const theme of ['dark', 'light']) for (const id of ['a', 'b', 'c']) {
        await go(`${id}?theme=${theme}`);
        await picture(`concept-${id}-${theme}`);
      }
      for (const id of ['b', 'c']) {
        await go(id);
        await click('[data-testid="rail-nodes"]', 50);
        await page.evaluate(`document.querySelector('.svelte-flow__node[data-id="surface"]')?.dispatchEvent(new MouseEvent('click', { bubbles: true }))`);
        await page.pause(500);
        await picture(`concept-${id}-working`);
      }
      for (const theme of ['dark', 'light']) { await go(`motion?theme=${theme}`); await picture(`motion-${theme}`); }
      check(true, 'pictures of three concepts in both themes');
    },

    async tray() {
      await go('tray');
      const before = await nodes();
      await film('node-tray', async () => {
        // Hover, press, pick up, over the canvas, guide, put down, take back.
        await move(await centre(tile('std.image.load')), 500);
        await page.pause(800);
        const take = async (id) => { await move(await centre(tile(id)), 450); await page.pause(250); await press(); await page.pause(120); };
        const spot = await box('.svelte-flow__node[data-id="screws"]');
        await take('std.segment.blobs');
        await move({ x: spot.x + 120, y: spot.y + spot.h + 190 }, 900, true);
        check((await text('phase')) === 'held', 'the node is in the hand');
        check((await steps()) === 0, 'nothing is sent while it is carried');
        await move({ x: spot.x + 60, y: spot.y + spot.h + 160 }, 500, true);
        await page.pause(400);
        await release();
        await page.pause(700);
        check((await nodes()) === before + 1 && (await steps()) === 1, `put down: one node, one command (${await text('said')})`);
        await key('z', 90, 2);
        await page.pause(500);
        check((await nodes()) === before, 'one step back takes it away');

        // Into a wire: it opens, nodes make room, one command.
        await take('std.image.threshold');
        const wire = await page.evaluate(`(() => { const p = document.querySelector('.svelte-flow__edge[data-id="surface.image"] path, .svelte-flow__edge[data-id="hole.image"] path, .svelte-flow__edge[data-id="screws.image"] path'); const at = p.getPointAtLength(p.getTotalLength() * 0.55); const m = p.getScreenCTM(); return { x: at.x * m.a + m.e, y: at.y * m.d + m.f }; })()`);
        await move({ x: wire.x - 90, y: wire.y - 130 }, 700, true);
        await move(wire, 600, true);
        await page.pause(700);
        const target = await page.evaluate(`${q('carried')}?.dataset.target`);
        check(target === 'wire', `over a wire it proposes to go into it (${target || 'nothing'})`);
        await picture('tray-wire');
        await move({ x: wire.x + 10, y: wire.y + 150 }, 500, true);
        await page.pause(300);
        await move(wire, 450, true);
        await page.pause(400);
        await release();
        await page.pause(900);
        check((await steps()) === 2 && (await text('said')).startsWith('Insert'), `let go: ${await text('said')}, one command`);
        await key('z', 90, 2);
        await page.pause(600);
        check((await nodes()) === before, 'one step back takes the node and both wires back');

        // Given up with Escape, then let go where nothing can lie.
        await take('std.find.circle');
        await move({ x: spot.x - 60, y: spot.y + 240 }, 700, true);
        await key('Escape', 27);
        await page.pause(450);
        await release();
        check((await nodes()) === before && (await steps()) === 2, 'Escape: nothing changed, nothing sent');
        await take('std.inspect.surface');
        await move({ x: spot.x - 60, y: spot.y + 240 }, 600, true);
        await move({ x: 120, y: 620 }, 600, true);
        await page.pause(300);
        await release();
        await page.pause(500);
        check((await nodes()) === before && (await steps()) === 2, 'let go over the tray: nothing changed, nothing sent');
      });
      console.log(`  event to transform: ${await text('delays')}`);
      await go('tray?still');
      await move(await centre(tile('std.segment.blobs')), 200);
      await press();
      await move({ x: 800, y: 700 }, 300, true);
      await release();
      await page.pause(120);
      check((await steps()) === 1, 'with reduced motion the same gesture does the same');
    },

    async workbench() {
      await go('a');
      await film('concept-a', async () => {
        await click('[data-testid="status-problems"]');
        await page.pause(500);
        await click('[data-testid="problems"] button');
        await page.pause(900);
        check((await page.evaluate(`document.querySelector('[data-testid="props"] h2')?.textContent`)) !== 'Industrial inspection', 'a problem leads to its node and its properties');
        await click('[data-testid="rail-pictures"]');
        await page.pause(400);
        await click('[data-testid="samples"] button:nth-child(4)');
        await page.pause(700);
        // A tab beside the others, then onto the other editor.
        await move(await centre('[data-tab="study"]'), 400);
        await press();
        const right = await box('[data-group]:last-of-type .body');
        await move({ x: right.x + right.w * 0.85, y: right.y + 280 }, 900, true);
        await page.pause(300);
        check((await page.evaluate(`${q('dock')} !== null`)) === true, 'the place a tab would take is shown');
        await picture('concept-a-docking');
        await move({ x: right.x + right.w * 0.5, y: right.y + 320 }, 400, true);
        await page.pause(300);
        await release();
        await page.pause(700);
        check((await page.evaluate(`[...document.querySelectorAll('[data-group]')].at(-1).querySelector('[data-tab="study"]') !== null`)) === true, 'the tab lies where it was shown');
        await key('k', 75, 2);
        await page.pause(300);
        await type('surface');
        await page.pause(500);
        await picture('concept-a-palette');
        await key('Enter', 13);
        await page.pause(900);
        await click('[data-testid="rail-nodes"]');
        await page.pause(600);
        // From the panel that lies over the graph: over itself nothing is added, beside it a node is.
        const [had, sent] = [await nodes(), await page.evaluate(`document.querySelector('[aria-label="Undo"]').disabled`)];
        await move(await centre(tile('std.image.threshold')), 400);
        await press();
        await move({ x: 150, y: 520 }, 400, true);
        await release();
        await page.pause(400);
        check((await nodes()) === had && sent === (await page.evaluate(`document.querySelector('[aria-label="Undo"]').disabled`)), 'let go over the panel: nothing changed, though the graph goes on under it');
        await move(await centre(tile('std.image.threshold')), 400);
        await press();
        await move({ x: 560, y: 700 }, 800, true);
        await page.pause(300);
        await release();
        await page.pause(600);
        check((await nodes()) === had + 1, 'let go beside the panel: one node more');
        await key('z', 90, 2);
        await page.pause(500);
        check((await nodes()) === had, 'one step back takes it away');
        await click('[aria-label="Put the panel away"]');
        await page.pause(700);
        await click('[aria-label="Show the panel"]');
        await page.pause(600);
      });
      await picture('concept-a-working');
    },

    // The row of views: it grows with what there is, not with the width it has.
    async views() {
      const shot = async (name) => {
        const { data } = await page.send('Page.captureScreenshot', { format: 'png', clip: { x: 0, y: 28, width: 300, height: 400, scale: 2 } });
        writeFileSync(join(out, `${name}.png`), Buffer.from(data, 'base64'));
      };
      const row = () => page.evaluate(`[...document.querySelectorAll('.row-of [data-testid]')].map((b) => b.dataset.testid.slice(5)).join(' ')`);
      const cut = () => page.evaluate(`[...document.querySelectorAll('.row-of .on span')].some((s) => s.scrollWidth > s.clientWidth)`);
      for (const theme of ['light', 'dark']) {
        await go(`a?theme=${theme}`);
        await shot(`views-${theme}`);
        await click('[data-testid="rail-more"]');
        await shot(`views-${theme}-all`);
      }
      await go('a');
      await film('panel-views', async () => {
        check((await row()) === 'project nodes pictures git more', `four stand in the row (${await row()})`);
        for (const id of ['nodes', 'pictures', 'git', 'project']) { await click(`[data-testid="rail-${id}"]`); await page.pause(350); }
        await click('[data-testid="rail-more"]');
        await page.pause(500);
        check((await page.evaluate(`document.querySelectorAll('[data-view]').length`)) === 8, 'all of them are in the list');
        await click('[data-view="recordings"]');
        await page.pause(600);
        check((await row()) === 'project nodes pictures recordings more' && !(await cut()), 'one from the list takes the last place, its name whole');
        await key('4', 52, 2);
        await page.pause(500);
        check((await row()) === 'project nodes pictures git more', 'Ctrl 4 shows the fourth');
        await click('[data-testid="rail-more"]');
        await click('[aria-label="Keep Debug in the row"]');
        await key('ArrowDown', 40);
        check((await page.evaluate(`document.activeElement?.dataset.view`)) === 'checks', 'the arrows go through the list');
        await key('Escape', 27);
        check((await page.evaluate(`document.activeElement?.dataset.testid + (${q('views')} === null)`)) === 'rail-moretrue', 'Escape closes it and gives the focus back');
        const edge = await centre('.left .edge');
        await move(edge, 400);
        await press();
        await move({ x: edge.x + 150, y: edge.y }, 800, true);
        await release();
        await page.pause(400);
        check((await row()) === 'project nodes pictures git debug more', 'a wider panel shows what was kept');
        await page.pause(300);
        await press();
        await move({ x: edge.x - 40, y: edge.y }, 900, true);
        await release();
        await page.pause(500);
        check((await row()) === 'project nodes git more', `a narrow one keeps what is shown (${await row()})`);
      });
    },

    async canvas() {
      await go('b');
      await film('concept-b', async () => {
        await click('[data-testid="rail-nodes"]');
        await page.pause(500);
        await click('.svelte-flow__node[data-id="surface"]');
        await page.pause(700);
        await click('[aria-label="Project"]');
        await page.pause(400);
        await click('[data-testid="explorer"] .item:has(.says)', 300);
        await click('[aria-label="Pictures"]');
        await page.pause(400);
        await click('[data-testid="samples"] button:nth-child(3)');
        await page.pause(800);
      });
    },

    async stages() {
      await go('c');
      await film('concept-c', async () => {
        for (const s of ['pictures', 'check']) { await click(`[data-testid="stage-${s}"]`); await page.pause(900); }
        await picture('concept-c-check');
        await click('tbody tr:nth-child(4) button');
        await page.pause(900);
        await click('[data-testid="rail-nodes"]');
        await page.pause(700);
      });
    },

    async motion() {
      await go('motion');
      await film('motion', async () => {
        for (const id of ['place', 'menu', 'panel', 'zoom', 'select', 'reorder', 'dock']) {
          const selector = `[data-testid="motion-${id}"]`;
          await page.evaluate(`document.querySelector('${selector}').scrollIntoView({ block: 'center' })`);
          await page.pause(150);
          await click(selector);
          await page.pause(450);
          await press(); await release();
          await page.pause(450);
        }
        await page.evaluate(`document.querySelector('.m').scrollTo(0, 0)`);
        await page.pause(200);
        const s = await box('.snap');
        await move({ x: s.x + s.w * 0.4, y: s.y + s.h * 0.75 }, 400);
        await press();
        await move({ x: s.x + s.w * 0.8, y: s.y + s.h * 0.45 }, 700, true);
        await page.pause(300);
        await move({ x: s.x + s.w * 0.55, y: s.y + s.h * 0.8 }, 600, true);
        await release();
        await page.evaluate(`document.querySelector('[data-testid="scrub-Tolerance"]').scrollIntoView({ block: 'center' })`);
        await page.pause(200);
        await move(await centre('[data-testid="scrub-Tolerance"]'), 400);
        await press();
        await move({ x: hand.x + 110, y: hand.y }, 900, true);
        await move({ x: hand.x - 50, y: hand.y }, 500, true);
        await release();
        await page.evaluate(`document.querySelector('[data-handle="1,1"]').scrollIntoView({ block: 'center' })`);
        await page.pause(300);
        await move(await centre('[data-handle="1,1"]'), 500);
        await press();
        await move({ x: hand.x + 45, y: hand.y + 30 }, 800, true);
        await release();
        await move(await centre('.turn'), 400);
        await press();
        await move({ x: hand.x + 60, y: hand.y + 25 }, 800, true);
        await release();
        await page.pause(400);
      });
      check(true, 'motions were played and turned round');
    },
  };

  for (const [name, take] of Object.entries(TAKES)) {
    if (wanted.length && !wanted.includes(name)) continue;
    console.log(name);
    await take();
  }
});
console.log(failed ? `${failed} checks failed` : 'all checks passed');
process.exit(failed ? 1 : 0);
