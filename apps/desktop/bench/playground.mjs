// The interaction playground (playground.html): every behaviour it lists opens
// the components in a frame that is ready, and the two sides of a comparison
// get the theme, density and reduced motion each asks for.
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inBrowser } from '../e2e/pages.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
let failed = 0;
const check = (ok, what) => {
  console.log(`  ${ok ? 'ok' : 'FAILED'}: ${what}`);
  if (!ok) failed += 1;
};

await inBrowser(join(here, 'dist'), 9381, async (page, site) => {
  const tid = (id) => `[data-testid="${id}"]`;
  await page.send('Page.navigate', { url: `${site}/playground.html` });
  await page.waitFor(`document.querySelectorAll('nav button').length > 0`, 'the playground', 30_000);
  const ids = await page.evaluate(`[...document.querySelectorAll('nav button')].map((b) => b.dataset.testid)`);
  check(ids.length === 22, `it lists the 22 behaviours of the specification (${ids.length})`);
  const inside = (n, expression) => page.evaluate(`(() => { const w = document.querySelector('${tid(`frame-${n}`)}')?.contentWindow; try { return w ? (${expression}) : null; } catch { return null; } })()`);
  const ready = async (n, what) => {
    for (let i = 0; i < 300; i++) {
      if (await inside(n, `w.document.documentElement?.dataset.ready === 'true'`)) return true;
      await page.pause(100);
    }
    check(false, `${what}: the frame is ready`);
    return false;
  };
  let opened = 0;
  for (const id of ids) {
    await page.click(tid(id));
    await page.pause(100);
    if (await ready(0, id)) opened += 1;
  }
  check(opened === ids.length, `each behaviour opens the components in a frame (${opened} of ${ids.length})`);

  await page.click(tid('behaviour-motion'));
  await page.click(tid('compare'));
  await page.pause(100);
  const set = async (testid, value) => {
    await page.evaluate(`(() => { const e = document.querySelector('${tid(testid)}'); if (e.type === 'checkbox') e.checked = ${JSON.stringify(value)}; else e.value = ${JSON.stringify(value)}; e.dispatchEvent(new Event('change')); })()`);
    await page.pause(100);
  };
  await set('motion-1', true);
  await set('density-1', 'comfortable');
  await set('theme-0', 'light');
  await set('theme-1', 'dark');
  await ready(0, 'first side');
  await ready(1, 'second side');
  await page.pause(300);
  check((await page.evaluate(`document.querySelectorAll('iframe').length`)) === 2, 'compared side by side: two frames');
  check((await inside(0, `w.matchMedia('(prefers-reduced-motion: reduce)').matches`)) === false && (await inside(1, `w.matchMedia('(prefers-reduced-motion: reduce)').matches`)) === true, 'reduced motion on the second side only');
  check((await inside(0, `w.document.documentElement.dataset.density`)) === 'compact' && (await inside(1, `w.document.documentElement.dataset.density`)) === 'comfortable', 'comfortable density on the second side only');
  check((await inside(0, `w.document.documentElement.classList.contains('dark')`)) === false && (await inside(1, `w.document.documentElement.classList.contains('dark')`)) === true, 'light on the first side, dark on the second');
});
console.log(failed ? `${failed} failed` : 'playground: every check passed');
process.exit(failed ? 1 : 0);
