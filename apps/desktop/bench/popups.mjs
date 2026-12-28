// Everything that opens, opened with the keyboard in the smallest window the
// application allows: it has to lie inside the window, above everything else,
// close with Escape and give the focus back. Then Tab goes through each page:
// what has the focus has to be seen. Pages of a stand-in, not the application.
//
//   pnpm bench:build && node bench/popups.mjs [output folder]
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inBrowser } from '../e2e/pages.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = process.argv[2] ?? join(here, 'pictures');
mkdirSync(out, { recursive: true });
const only = process.argv[3];
const PAGES = {
  ...Object.fromEntries(['setup', 'label', 'check', 'train', 'evaluate', 'samples', 'annotate'].map((tab) => [tab, [`page=annotate&tab=${tab}`]])),
  study: ['page=annotate&tab=evaluate', `document.querySelector('[data-testid="study-new"]').click()`],
  // The options of a tab, by the group they are folded in.
  ...Object.fromEntries(
    Object.entries({ setup: ['pictures', 'class', 'divide', 'dataset'], label: ['shown', 'suggest', 'many'], check: ['check'] }).flatMap(([tab, groups]) =>
      groups.map((g) => [`${tab}-${g}`, [`page=annotate&tab=${tab}`, `document.querySelector('[data-testid="options-${g}"]')?.click()`]]),
    ),
  ),
  ...Object.fromEntries(['steps', 'results', 'measure', 'files'].map((s) => [`studio-${s}`, ['page=window&picture=1&studio=1', `document.querySelector('[data-testid="studio-tab-${s}"]')?.click()`]])),
  inspector: ['page=window&picture=1', `(async () => { await window.model.runWorkflow(); window.model.select(['part']); })()`],
  ...Object.fromEntries(['problems', 'results', 'timings', 'debug', 'dataset', 'resources'].map((t) => [`lower-${t}`, ['page=window&work=nested', `(async () => { await window.model.runWorkflow(); window.model.bottomTab = '${t}'; if ('${t}' === 'dataset') { window.backend.folderPath = '/images'; await window.model.datasets.create(); await window.model.datasets.importFolder(); } })()`]])),
  ...Object.fromEntries(['nodes', 'project', 'versions', 'learn'].map((v) => [`side-${v}`, ['page=window&work=merge', `(() => { window.model.bench.project.folder = 'C:/work'; window.model.shell.show('${v}'); })()`]])),
};

let opened = 0;
let stops = 0;
const faults = [];
await inBrowser(join(here, 'dist'), 9384, async (page, site) => {
  await page.send('Emulation.setDeviceMetricsOverride', { width: 960, height: 600, deviceScaleFactor: 1, mobile: false });
  const KEYS = { Tab: { keyCode: 9 }, Enter: { keyCode: 13, text: '\r' }, Escape: { keyCode: 27 }, ArrowDown: { keyCode: 40 } };
  const press = (name) => page.key(name, KEYS[name]);
  for (const [name, [query, then]] of Object.entries(PAGES)) {
    if (only && !name.includes(only)) continue;
    await page.send('Page.navigate', { url: `${site}/?${query}&theme=dark` });
    await page.waitFor(`document.documentElement?.dataset.ready === 'true'`, name, 30_000);
    await page.pause(400);
    if (then) await page.evaluate(then);
    await page.pause(400);
    const wrong = async (what) => {
      faults.push(`${name}: ${what}`);
      console.log(`  FAILED ${name}: ${what}`);
      writeFileSync(join(out, `popups-${faults.length}.png`), await page.screenshot());
    };
    // What can open something, named so that it is found again.
    const openers = await page.evaluate(`(() => {
      const all = [...document.querySelectorAll('button[aria-expanded="false"], button[aria-haspopup], select, button.patch')].filter((e) => !e.disabled && e.checkVisibility?.() !== false && e.getClientRects().length > 0);
      return all.map((e, i) => { e.dataset.opens = i; return { i, what: e.dataset.testid ?? e.getAttribute('aria-label') ?? e.title ?? e.innerText.slice(0, 30), list: e.tagName === 'SELECT', one: e.tagName === 'SELECT' && e.options.length < 2 }; });
    })()`);
    for (const { i, what, list, one } of openers) {
      if (one) continue;
      const there = await page.evaluate(`(() => { const e = document.querySelector('[data-opens="${i}"]'); if (!e || e.getClientRects().length === 0) return false; e.scrollIntoView({ block: 'nearest' }); e.focus(); return document.activeElement === e; })()`);
      if (!there) continue;
      await press(list ? 'ArrowDown' : 'Enter');
      await page.pause(220);
      const found = await page.evaluate(`(() => {
        const all = [...document.querySelectorAll('.ov-popup:popover-open')];
        const box = all.at(-1);
        if (!box) return null;
        const r = box.getBoundingClientRect();
        const under = [];
        // Inside its round corners.
        for (const x of [r.left + 12, (r.left + r.right) / 2, r.right - 12]) for (const y of [r.top + 12, (r.top + r.bottom) / 2, r.bottom - 12]) {
          const hit = document.elementFromPoint(x, y);
          if (hit && !box.contains(hit)) under.push(hit.tagName + '.' + String(hit.className).slice(0, 40));
        }
        const cut = [...box.querySelectorAll('button, input, label, p')].filter((e) => { const q = e.getBoundingClientRect(); return q.width > 0 && (q.right > r.right + 1 || q.left < r.left - 1); }).map((e) => (e.dataset.testid ?? e.innerText ?? '').slice(0, 30));
        return { rect: [r.left, r.top, r.right, r.bottom].map(Math.round), under, cut, inside: r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight, size: r.width > 8 && r.height > 8 };
      })()`);
      if (!found) {
        // It folds a part of the page open: that is no popup. A list has to open.
        if (list) await wrong(`the list ${what} does not open with the arrow key`);
        else await page.evaluate(`(() => { const e = document.querySelector('[data-opens="${i}"]'); if (e?.getAttribute('aria-expanded') === 'true') e.click(); })()`);
        continue;
      }
      opened += 1;
      if (!found.inside || !found.size) await wrong(`${what} is not inside the window: ${found.rect}`);
      if (found.under.length > 0) await wrong(`${what} is covered by ${found.under[0]}`);
      if (found.cut.length > 0) await wrong(`${what} cuts ${found.cut.join(', ')}`);
      await press('Escape');
      await page.pause(120);
      const after = await page.evaluate(`({ open: document.querySelectorAll('.ov-popup:popover-open').length, back: document.activeElement?.dataset.opens ?? document.activeElement?.tagName })`);
      if (after.open > 0) await wrong(`${what} stays open after Escape`);
      else if (after.back !== String(i)) await wrong(`${what} does not give the focus back (${after.back})`);
      // Opened and closed at once: it goes back from where it is, and nothing of it is left moving.
      const moving = `document.getAnimations().filter((a) => a.playState === 'running' && a.effect?.target?.closest?.('.ov-popup')).length`;
      if (after.open === 0 && after.back === String(i)) {
        await press(list ? 'ArrowDown' : 'Enter');
        await press('Escape');
        await page.pause(300);
        const left = await page.evaluate(`({ open: document.querySelectorAll('.ov-popup:popover-open').length, moving: ${moving} })`);
        if (left.open > 0 || left.moving > 0) await wrong(`${what} opened and closed at once: ${left.open} open, ${left.moving} moving`);
      }
    }
    // Tab, as far as a page usually goes.
    await page.evaluate(`(() => { document.getElementById('before-all')?.remove(); const e = document.createElement('button'); e.id = 'before-all'; e.textContent = 'Start of the check'; document.body.prepend(e); e.focus(); })()`);
    const told = new Set();
    for (let n = 0; n < 160; n++) {
      await press('Tab');
      const at = await page.evaluate(`(() => {
        const e = document.activeElement;
        // Round once: back at the button the check began from, which is not of the page.
        if (!e || e === document.body || e.id === 'before-all') return null;
        const r = e.getBoundingClientRect();
        const look = (x) => [null, '::after'].map((part) => { const s = getComputedStyle(x, part); return [s.outlineStyle === 'none' ? '' : s.outlineWidth + s.outlineColor, s.boxShadow, s.backgroundColor, s.borderColor, s.opacity].join('|'); }).join();
        const around = [e, e.parentElement, e.parentElement?.parentElement].filter(Boolean);
        // What focus looks like once it has come in: a fade is read at its end, not at its start.
        const settle = () => document.getAnimations().filter((a) => a instanceof CSSTransition).forEach((a) => a.finish());
        settle();
        const now = around.map(look).join();
        const what = e.dataset.testid ?? e.getAttribute('aria-label') ?? e.title ?? e.innerText?.slice(0, 30);
        e.blur();
        settle();
        const then = around.map(look).join();
        e.focus();
        const named = (e.getAttribute('aria-label') ?? e.title ?? '') + (e.innerText ?? '') + (e.labels?.[0]?.innerText ?? '') + (e.placeholder ?? '');
        return { what: what || e.tagName + '.' + String(e.className).slice(0, 40), seen: now !== then, size: r.width > 0 && r.height > 0, inside: r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight, named: named.trim() !== '' };
      })()`);
      if (!at) break;
      stops += 1;
      if (process.env.SAY) console.log('   ', at.what);
      if (told.has(at.what)) continue;
      told.add(at.what);
      if (!at.size || !at.inside) await wrong(`Tab reaches ${at.what}, which is not in sight`);
      else if (!at.seen) await wrong(`${at.what} does not show that it has the focus`);
      if (!at.named) await wrong(`${at.what} has no name`);
    }
  }
});
console.log(`${opened} popups opened, ${stops} stops of Tab, ${faults.length} faults`);
process.exit(faults.length === 0 ? 0 : 1);
