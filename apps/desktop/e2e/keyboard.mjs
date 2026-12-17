// End-to-end scenario: a way through the window with the keyboard alone, in
// the built application. No step uses the pointer.
//
// - the places one after the other by Alt 2, 3, 4 and back by Alt 1;
// - a node found by Ctrl F and its name, chosen with Enter, its properties shown;
// - that node renamed in place by F2 and Enter, and back by Ctrl Z;
// - a run by F5 whose results are those of `ov run`;
// - the inputs view by Ctrl 2, the run value of an input reached by Tab and
//   typed, and a run whose results are those of `ov run` with that value;
// - the list of everything by Ctrl K, a command found by name and done;
// - a focus reached by Tab is drawn; the window follows the system's theme
//   once asked to; with reduced motion nothing has a transition.
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/keyboard.mjs
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ov, scenario } from './app.mjs';

const example = resolve(dirname(fileURLToPath(import.meta.url)), '../../../examples/foreground-ratio');

await scenario(
  'keyboard',
  9386,
  (file) => {
    mkdirSync(file('project'), { recursive: true });
    const flow = JSON.parse(readFileSync(`${example}/foreground_ratio.ovflow.json`, 'utf8'));
    copyFileSync(`${example}/foreground_ratio.ovflow.layout.json`, file('project/ratio.ovflow.layout.json'));
    writeFileSync(file('project/ratio.ovflow.json'), JSON.stringify(flow, null, 2));
    copyFileSync(`${example}/sample.ppm`, file('project/sample.ppm'));
    return [file('project/ratio.ovflow.json')];
  },
  async ({ page, file, tid, q, check, shot, there, gone }) => {
    const press = (key, code, keyCode, modifiers = 0, text) => page.key(key, { code, keyCode, modifiers, text });
    const alt = (digit) => press(String(digit), `Digit${digit}`, 48 + digit, 1);
    const ctrl = (key, code, keyCode) => press(key, code, keyCode, 2);
    const place = () => page.evaluate(`${q('place')}?.dataset.value`);
    const focused = () => page.evaluate(`(() => { const e = document.activeElement; return e ? (e.dataset.testid || e.getAttribute('aria-label') || e.tagName) : null; })()`);
    const shows = (wanted) => page.waitFor(`document.body.innerText.includes(${JSON.stringify(wanted)})`, wanted, 30_000);

    await there('place');
    await page.evaluate(`document.activeElement?.blur?.()`);

    console.log('the places by Alt and a digit');
    for (const [digit, name] of [[2, 'datasets'], [3, 'calibrate'], [4, 'learn'], [1, 'workflow']]) {
      await alt(digit);
      await page.waitFor(`${q('place')}?.dataset.value === ${JSON.stringify(name)}`, name, 10_000);
      check((await place()) === name, `Alt ${digit}: ${name}`);
    }

    console.log('a node by its name');
    await ctrl('f', 'KeyF', 70);
    check((await focused()) === 'find-node', 'Ctrl F: the field that finds a node has the focus');
    await page.send('Input.insertText', { text: 'threshold' });
    await press('Enter', 'Enter', 13, 0, '\r');
    await page.waitFor(`document.querySelector('.svelte-flow__node.selected')?.dataset.id === 'threshold'`, 'the node to be chosen', 10_000);
    await page.waitFor(`document.querySelector('aside[aria-label="Properties"]') !== null`, 'its properties', 10_000);
    check(true, 'Enter: the node is chosen and its properties are shown');
    await shot('320-keyboard-found');

    console.log('renamed in place');
    await press('F2', 'F2', 113);
    await page.waitFor(`document.activeElement?.dataset.testid === 'rename-node-field'`, 'the identifier open for writing', 10_000);
    check(true, 'F2: the identifier of the chosen node is open for writing');
    await page.send('Input.insertText', { text: 'binarize' });
    await press('Enter', 'Enter', 13, 0, '\r');
    await page.waitFor(`${q('node-binarize')} !== null && ${q('node-threshold')} === null`, 'the node under its new name', 10_000);
    const wire = await page.evaluate(`document.querySelectorAll('.svelte-flow__edge').length`);
    await page.waitFor(`${q('toolbar-status')}?.innerText.includes('Valid')`, 'the workflow to stay valid', 10_000);
    check(wire > 0, `Enter: renamed everywhere it is named, the workflow still valid (${wire} connections)`);
    await ctrl('z', 'KeyZ', 90);
    await page.waitFor(`${q('node-threshold')} !== null && ${q('node-binarize')} === null`, 'the old name back', 10_000);
    check(true, 'Ctrl Z: one step back, the old name');
    await press('Escape', 'Escape', 27);

    console.log('a run by F5');
    const before = ov('run', file('project/ratio.ovflow.json'), '-i', 'image_path=sample.ppm').outputs.ratio.value;
    await press('F5', 'F5', 116);
    if (!(await page.evaluate(`${q('tab-results')} !== null && ${q('tab-results')}.getBoundingClientRect().width > 0`))) await ctrl('j', 'KeyJ', 74);
    await page.waitFor(`${q('toolbar-status')}?.innerText.includes('completed')`, 'the run to complete', 30_000);
    await shows(String(before).slice(0, 6));
    check(true, `F5: the ratio is that of \`ov run\` (${before})`);

    console.log('a run value by Ctrl 2 and Tab');
    await ctrl('2', 'Digit2', 50);
    await there('run-with-threshold');
    let reached = false;
    for (let i = 0; i < 60 && !reached; i++) {
      await press('Tab', 'Tab', 9);
      reached = await page.evaluate(`${q('run-with-threshold')}?.contains(document.activeElement) ?? false`);
    }
    check(reached, 'Tab reaches the run value of the input threshold');
    await ctrl('a', 'KeyA', 65);
    await page.send('Input.insertText', { text: '200' });
    await press('Enter', 'Enter', 13, 0, '\r');
    await press('Tab', 'Tab', 9);
    const after = ov('run', file('project/ratio.ovflow.json'), '-i', 'image_path=sample.ppm', '-i', 'threshold=200').outputs.ratio.value;
    check(after !== before, `with 200 \`ov run\` gives another ratio (${after})`);
    await page.evaluate(`document.activeElement?.blur?.()`);
    await press('F5', 'F5', 116);
    await shows(String(after).slice(0, 6));
    check(true, `F5 again: the ratio is that of \`ov run\` with 200 (${after})`);
    await shot('321-keyboard-run-value');

    console.log('the list of everything');
    await ctrl('k', 'KeyK', 75);
    await there('palette-query');
    await page.send('Input.insertText', { text: 'Datasets' });
    await page.pause(150);
    await press('Enter', 'Enter', 13, 0, '\r');
    await gone('palette-query');
    await page.waitFor(`${q('place')}?.dataset.value === 'datasets'`, 'the datasets', 10_000);
    check(true, 'Ctrl K, its name and Enter: the datasets');
    await alt(1);
    await page.waitFor(`${q('place')}?.dataset.value === 'workflow'`, 'the workflow', 10_000);
    check(await page.evaluate(`document.body.innerText.includes(${JSON.stringify(String(after).slice(0, 6))})`), 'back in the workflow its last results are still there');
    await shot('322-keyboard-back');

    console.log('where the focus is, seen');
    await page.evaluate(`document.activeElement?.blur?.()`);
    await press('Tab', 'Tab', 9);
    await press('Tab', 'Tab', 9);
    const ring = await page.evaluate(`(() => { const e = document.activeElement; if (!e || e === document.body) return null; const s = getComputedStyle(e); return { who: e.dataset.testid || e.getAttribute('aria-label') || e.tagName, outline: s.outlineStyle + ' ' + s.outlineWidth, visible: e.matches(':focus-visible') }; })()`);
    check(ring && ring.visible && ring.outline.startsWith('solid') && ring.outline !== 'solid 0px', `a focus reached by Tab is drawn (${JSON.stringify(ring)})`);

    console.log('the system theme');
    const command = async (name) => {
      await ctrl('k', 'KeyK', 75);
      await there('palette-query');
      await page.send('Input.insertText', { text: name });
      await page.pause(150);
      await press('Enter', 'Enter', 13, 0, '\r');
      await gone('palette-query');
    };
    // A theme of its own first, so that following the system is a choice that is made here.
    await command('Toggle light and dark theme');
    await command('Use system theme');
    const dark = () => page.evaluate(`document.documentElement.classList.contains('dark')`);
    for (const value of ['dark', 'light', 'dark']) {
      await page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value }] });
      await page.waitFor(`document.documentElement.classList.contains('dark') === ${value === 'dark'}`, `the window to follow the system to ${value}`, 5_000);
      check((await dark()) === (value === 'dark'), `the system set to ${value}: the window is ${value}`);
    }

    console.log('less movement');
    await page.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    const moving = await page.evaluate(`[...document.querySelectorAll('button, [data-fade], .ov-node')].slice(0, 200).map((e) => getComputedStyle(e).transitionDuration).filter((d) => d.split(',').some((t) => parseFloat(t) > 0)).length`);
    check(moving === 0, `with reduced motion nothing has a transition (${moving} that do)`);
    await page.send('Emulation.setEmulatedMedia', { features: [] });
  },
);
