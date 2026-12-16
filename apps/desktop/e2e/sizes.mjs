// End-to-end scenario: the window at the sizes and scales people have, in
// both themes, with a real workflow and its run (docs/ux/README.md, "The
// window").
//
// At each size, at device scale factors 1 and 2, light and dark:
// - the top bar and the bar below the graph do not overflow, and nothing in
//   them lies over something else;
// - Run, Debug, Live and the state of the run are seen;
// - what folds away at a narrow width is in *More tools*, which opens, says
//   it by name and closes with Escape;
// - with two nodes chosen, the tools for them come in place of zoom and map
//   while Run, Debug, Live and the state stay where they were;
// - the properties come with a node and do not cover it.
// A picture of each is kept in e2e/output (`300-…`).
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/sizes.mjs
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ov, scenario } from './app.mjs';

const example = resolve(dirname(fileURLToPath(import.meta.url)), '../../../examples/foreground-ratio');

const SIZES = [
  [1920, 1080],
  [1366, 768],
  [1024, 700],
  [800, 600],
];

await scenario(
  'sizes',
  9385,
  (file) => {
    mkdirSync(file('project'), { recursive: true });
    const flow = JSON.parse(readFileSync(`${example}/foreground_ratio.ovflow.json`, 'utf8'));
    copyFileSync(`${example}/foreground_ratio.ovflow.layout.json`, file('project/ratio.ovflow.layout.json'));
    writeFileSync(file('project/ratio.ovflow.json'), JSON.stringify(flow, null, 2));
    copyFileSync(`${example}/sample.ppm`, file('project/sample.ppm'));
    return [file('project/ratio.ovflow.json')];
  },
  async ({ page, file, tid, q, click, check, shot, there, gone }) => {
    const box = (selector) =>
      page.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect(); return r && r.width > 0 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null; })()`);
    const settled = () => page.pause(450);
    /** Children of a bar that are seen: none lies over another, none goes past the bar. */
    const tidy = (selector) =>
      page.evaluate(`(() => {
        const bar = document.querySelector(${JSON.stringify(selector)});
        if (!bar) return 'no bar';
        const outer = bar.getBoundingClientRect();
        if (bar.scrollWidth > bar.clientWidth + 1) return 'it overflows by ' + (bar.scrollWidth - bar.clientWidth) + ' px';
        const items = [...bar.querySelectorAll('button, [role="switch"], [data-testid="toolbar-status"], input')]
          .filter((e) => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden' && !e.closest('[role="menu"], [role="dialog"]'))
          .map((e) => [e.getAttribute('aria-label') || e.dataset.testid || e.title || e.innerText.trim().slice(0, 20), e.getBoundingClientRect()]);
        for (const [name, r] of items) if (r.left < outer.left - 1 || r.right > outer.right + 1) return name + ' goes past the bar';
        for (let i = 0; i < items.length; i++)
          for (let j = i + 1; j < items.length; j++) {
            const [a, r] = items[i];
            const [b, s] = items[j];
            const w = Math.min(r.right, s.right) - Math.max(r.left, s.left);
            const h = Math.min(r.bottom, s.bottom) - Math.max(r.top, s.top);
            const inside = (p, c) => p.left <= c.left && p.right >= c.right && p.top <= c.top && p.bottom >= c.bottom;
            if (w > 1 && h > 1 && !inside(r, s) && !inside(s, r)) return a + ' lies over ' + b;
          }
        return '';
      })()`);
    const dark = () => page.evaluate(`document.documentElement.classList.contains('dark')`);
    const node = (id) => `.svelte-flow__node[data-id="${id}"]`;

    console.log('a run, as `ov` computes it');
    const ratio = ov('run', file('project/ratio.ovflow.json'), '-i', 'image_path=sample.ppm').outputs.ratio.value;
    await page.click('[title^="Run the workflow"]');
    await page.waitFor(`document.body.innerText.includes(${JSON.stringify(String(ratio).slice(0, 6))}) || ${q('toolbar-status')}?.innerText.includes('completed')`, 'the run to complete', 30_000);
    check(true, `the workflow ran (ratio ${ratio})`);

    for (const theme of ['light', 'dark']) {
      if ((await dark()) !== (theme === 'dark')) await page.click('[aria-label="Toggle theme"]');
      await settled();
      check((await dark()) === (theme === 'dark'), `the window is ${theme}`);
      for (const scale of ['1', '2']) {
        for (const [width, height] of SIZES) {
          const at = `${width}×${height} at ${scale}×, ${theme}`;
          console.log(at);
          await page.emulate({ width, height, scale });
          await page.evaluate(`document.activeElement?.blur?.()`);
          await page.click('[data-pane="0"] .svelte-flow__pane');
          await page.key('0', { code: 'Digit0', keyCode: 48, modifiers: 2 });
          await settled();

          check((await tidy('[data-testid="top-bar"]')) === '', `${at}: the top bar is in order`);
          check((await tidy('[data-testid="toolbar"]')) === '', `${at}: the bar below the graph is in order (${await tidy('[data-testid="toolbar"]')})`);
          for (const what of ['[title^="Run the workflow"]', '[title^="Debug"]', '[data-testid="toolbar"] [role="switch"]', tid('toolbar-status')])
            check((await box(what)) !== null, `${at}: ${what} is seen`);

          const zoom = await box(tid('zoom-in'));
          if (zoom === null) {
            check((await box(tid('more-tools'))) !== null, `${at}: what folds away is in More tools`);
            await click('more-tools');
            await there('more-view.zoom-in');
            check((await box(tid('more-view.zoom-in'))) !== null, `${at}: More tools has the zoom, by name`);
            if (scale === '1') await shot(`300-${width}-${theme}-more-tools`);
            await page.key('Escape', { keyCode: 27 });
            await gone('more-view.zoom-in');
          } else check(true, `${at}: there is room for the zoom in the bar`);

          // Two nodes chosen.
          const run = await box('[data-testid="toolbar"] [title^="Run the workflow"]');
          const graphLeft = async () => (await box('[data-pane="0"] .svelte-flow'))?.x;
          const leftBefore = await graphLeft();
          const showBefore = await box(tid('show-panel'));
          await page.click(node('gray'));
          const other = await box(node('invert'));
          // Ctrl+click adds a node to the choice (docs/desktop.md); Shift drags a frame.
          // Ctrl is held down as a hand holds it: the canvas follows the key itself, not
          // only the flags of the click.
          const ctrlKey = { key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17, modifiers: 2 };
          await page.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...ctrlKey });
          await page.mouse('mouseMoved', other.x + other.w / 2, other.y + other.h / 2, { buttons: 0, modifiers: 2 });
          for (const type of ['mousePressed', 'mouseReleased'])
            await page.send('Input.dispatchMouseEvent', { type, x: other.x + other.w / 2, y: other.y + other.h / 2, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1, modifiers: 2 });
          await page.send('Input.dispatchKeyEvent', { type: 'keyUp', ...ctrlKey, modifiers: 0 });
          await page.waitFor(`${q('toolbar')}?.dataset.several === 'true'`, 'two nodes chosen', 5000);
          await settled();
          const still = await box('[data-testid="toolbar"] [title^="Run the workflow"]');
          // Below the window's least width (960 px, tauri.conf.json) the side panel gives way to
          // the properties (src/lib/shell/layout.ts): the graph moves, and Run with it, as one.
          const leftAfter = await graphLeft();
          const below = width < 960;
          if (below && leftAfter !== leftBefore) console.log(`      (${at}: below the least width of the window the side panel gave way to the properties: the graph moved by ${(leftAfter - leftBefore).toFixed(0)} px)`);
          // With the panel gone, Show the panel stands before Run (Toolbar.svelte, 2 px apart).
          const showAfter = await box(tid('show-panel'));
          const shift = below ? leftAfter - leftBefore + (showAfter && !showBefore ? showAfter.w + 2 : 0) : 0;
          check(still && Math.abs(still.x - run.x - shift) < 1 && Math.abs(still.y - run.y) < 1, `${at}: with two nodes chosen Run stays where it was${below ? ' in the graph' : ''} (${JSON.stringify(run && [run.x, run.y])} -> ${JSON.stringify(still && [still.x, still.y])})`);
          check((await box(tid('toolbar-status'))) !== null && (await box(tid('zoom-in'))) === null, `${at}: the tools for them come in place of the zoom`);
          check((await tidy('[data-testid="toolbar"]')) === '', `${at}: the bar is still in order (${await tidy('[data-testid="toolbar"]')})`);

          // One node chosen: its properties, and the node not under them.
          await page.click(node('threshold'));
          await page.waitFor(`document.querySelector('aside[aria-label="Properties"]') !== null`, 'the properties', 5000);
          await page.pause(500);
          const aside = await box('aside[aria-label="Properties"]');
          const chosen = await box(node('threshold'));
          check(aside && chosen && (chosen.x + chosen.w <= aside.x + 1 || chosen.x >= aside.x + aside.w), `${at}: the properties do not cover the chosen node`);
          if (scale === '1' || width === 1366) await shot(`300-${width}-${scale}x-${theme}`);
          await page.key('Escape', { keyCode: 27 });
        }
      }
    }
    await page.emulate({ width: 0, height: 0, scale: 'native' });
  },
);
