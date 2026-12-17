// End-to-end test of graph productivity in the built application: moving a
// node is undone and redone, two nodes are multi-selected and aligned, the
// two are dragged together and put back by one undo, the selection is framed
// as a coloured group, a note is added, written and dragged, a node is found
// by name, nodes are copied and pasted (and the paste undone), a node is
// folded to its name and connected ports, and saving puts groups, notes and
// the folded node in the layout file only.
//
// Run from apps/desktop after `pnpm tauri build --debug --no-bundle`:
//   node e2e/graph-editing.mjs
import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9361);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-graph-'));
const example = join(root, 'examples', 'foreground-ratio');
for (const file of ['foreground_ratio.ovflow.json', 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) cpSync(join(example, file), join(work, file));
const workflowPath = join(work, 'foreground_ratio.ovflow.json');
const layoutPath = join(work, 'foreground_ratio.ovflow.layout.json');
const workflowBefore = JSON.parse(readFileSync(workflowPath, 'utf8'));
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: ['ignore', 'ignore', 'pipe'],
});
let appErrors = '';
app.stderr.on('data', (chunk) => (appErrors = (appErrors + chunk).slice(-4000)));

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}

const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const count = (selector) => `document.querySelectorAll(${JSON.stringify(selector)}).length`;
const tid = (id) => `[data-testid="${id}"]`;
const CTRL = 2;
const flowNode = (id) => `.svelte-flow__node[data-id="${id}"]`;

let page = null;

async function main() {
  page = await connect(PORT);
  const position = async (id) =>
    JSON.parse(
      await page.evaluate(`(() => {
        const m = /translate\\(([-\\d.]+)px, ?([-\\d.]+)px\\)/.exec(${q(flowNode(id))}?.style.transform ?? '');
        return JSON.stringify(m ? { x: Math.round(+m[1]), y: Math.round(+m[2]) } : null);
      })()`),
    );
  const same = (a, b) => a && b && a.x === b.x && a.y === b.y;
  const ctrl = (key, code, keyCode) => page.key(key, { code, keyCode, modifiers: CTRL });
  // Keys go to the window, not to a text field that still has the focus.
  const unfocus = () => page.evaluate(`document.activeElement?.blur()`);
  const waitPosition = async (id, wanted, description) => {
    for (let i = 0; i < 100; i++) {
      if (wanted(await position(id))) return;
      await page.pause(50);
    }
    throw new Error(`timed out waiting for ${description} (at ${JSON.stringify(await position(id))})`);
  };

  await page.waitFor(`${count('.ov-node')} === 7`, 'the seven nodes', 30_000);
  await page.click('[data-testid="fit-view"]');
  await page.pause(300);

  console.log('moving a node is an undo step');
  const start = await position('gray');
  const from = await page.centre(`${tid('node-gray')} .truncate`);
  await page.drag(from, { x: from.x + 90, y: from.y + 70 }, 10);
  await waitPosition('gray', (p) => !same(p, start), 'the node to move');
  const moved = await position('gray');
  await page.pause(300);
  await unfocus();
  await ctrl('z', 'KeyZ', 90);
  await waitPosition('gray', (p) => same(p, start), 'undo to put the node back');
  check(true, 'Ctrl+Z puts a moved node back');
  await ctrl('y', 'KeyY', 89);
  await waitPosition('gray', (p) => same(p, moved), 'redo to move it again');
  check(true, 'Ctrl+Y moves it again');
  check(!(await page.evaluate(text(tid('status-bar')))).includes('Modified'), 'moving nodes does not modify the workflow');

  console.log('multi-select and align');
  await page.click(`${tid('node-gray')} .truncate`);
  const second = await page.centre(`${tid('node-threshold')} .truncate`);
  await page.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17, modifiers: CTRL });
  await page.mouse('mouseMoved', second.x, second.y, { buttons: 0, modifiers: CTRL });
  await page.mouse('mousePressed', second.x, second.y, { modifiers: CTRL });
  await page.mouse('mouseReleased', second.x, second.y, { modifiers: CTRL });
  await page.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Control', code: 'ControlLeft', windowsVirtualKeyCode: 17 });
  await page.waitFor(`${count('.svelte-flow__node.selected')} === 2`, 'two selected nodes');
  check(true, 'Ctrl+click adds a node to the selection');
  const thresholdBefore = await position('threshold');
  // The six ways stand in the bar where there is room, otherwise in the Arrange menu (SelectionTools.svelte).
  if (await page.evaluate(`${q(tid('arrange-left'))} !== null`)) await page.click(tid('arrange-left'));
  else {
    await page.click(tid('arrange-menu'));
    await page.waitFor(`${q(tid('arrange-menu-left'))}?.checkVisibility() === true`, 'the Arrange menu');
    await page.click(tid('arrange-menu-left'));
  }
  const left = Math.min(moved.x, thresholdBefore.x);
  await waitPosition('gray', (p) => p.x === left, 'gray aligned');
  await waitPosition('threshold', (p) => p.x === left, 'threshold aligned');
  check(true, 'the selected nodes are aligned on their left edges');
  await unfocus();
  await ctrl('z', 'KeyZ', 90);
  await waitPosition('threshold', (p) => same(p, thresholdBefore) || same(p, moved), 'undo of the alignment');
  check(same(await position('threshold'), thresholdBefore) || same(await position('gray'), moved), 'aligning is one undo step');

  console.log('two chosen nodes dragged together');
  await page.waitFor(`${count('.svelte-flow__node.selected')} === 2`, 'both nodes still chosen');
  const pair = { gray: await position('gray'), threshold: await position('threshold') };
  const offset = { x: pair.threshold.x - pair.gray.x, y: pair.threshold.y - pair.gray.y };
  const grip = await page.centre(`${tid('node-gray')} .truncate`);
  await page.drag(grip, { x: grip.x + 70, y: grip.y + 55 }, 10);
  await waitPosition('threshold', (p) => !same(p, pair.threshold), 'the second chosen node to come along');
  await page.pause(300);
  const after = { gray: await position('gray'), threshold: await position('threshold') };
  check(!same(after.gray, pair.gray) && after.threshold.x - after.gray.x === offset.x && after.threshold.y - after.gray.y === offset.y, `both chosen nodes move and keep their offset (${offset.x}, ${offset.y})`);
  check((await page.evaluate(count('.svelte-flow__node.selected'))) === 2, 'and both stay chosen');
  await unfocus();
  await ctrl('z', 'KeyZ', 90);
  await waitPosition('gray', (p) => same(p, pair.gray), 'undo to put the first back');
  check(same(await position('threshold'), pair.threshold), 'one undo puts both back');

  console.log('group with a colour');
  await page.waitFor(`${count('.svelte-flow__node.selected')} === 2`, 'the selection to stay');
  await page.fill('[aria-label="Group label"]', 'Pre-processing');
  await page.waitFor(`${q(tid('group-g1'))} !== null`, 'the group frame');
  check((await page.evaluate(text(tid('group-g1')))).includes('Pre-processing'), 'the selection is framed with its label');
  await page.click(tid('group-colour-g1'));
  await page.waitFor(`${q(tid('group-g1'))}.style.borderColor !== ''`, 'the group colour');
  check(true, 'the group gets a colour');

  console.log('a note on the canvas');
  await page.click(tid('add-comment'));
  await page.waitFor(`${q(tid('comment-c1'))} !== null`, 'the note');
  await page.click(tid('comment-text-c1'));
  await page.evaluate(`${q(tid('comment-text-c1'))}.select()`);
  await page.send('Input.insertText', { text: 'Threshold tuned on batch 7' });
  await unfocus();
  await page.pause(300);
  const noteLeft = await page.evaluate(`parseInt(${q(tid('comment-c1'))}.style.left)`);
  const bar = await page.centre(tid('comment-bar-c1'));
  await page.drag(bar, { x: bar.x + 60, y: bar.y + 30 }, 8);
  await page.waitFor(`parseInt(${q(tid('comment-c1'))}.style.left) !== ${noteLeft}`, 'the note to move');
  check(true, 'a note is written and dragged by its bar');

  console.log('find a node');
  await page.fill(tid('find-node'), 'count');
  await page.waitFor(`${q(flowNode('count'))}?.classList.contains('selected')`, 'the found node to be selected');
  check((await page.evaluate(text(tid('find-count')))) === '1', 'finding a node by name selects it');

  console.log('copy and paste');
  await unfocus();
  await ctrl('c', 'KeyC', 67);
  await page.pause(200);
  await ctrl('v', 'KeyV', 86);
  await page.waitFor(`${count('.ov-node')} === 8`, 'the pasted node');
  check((await page.evaluate(text(tid('status-bar')))).includes('Modified'), 'pasting adds a node to the workflow');
  await unfocus();
  await ctrl('z', 'KeyZ', 90);
  await page.waitFor(`${count('.ov-node')} === 7`, 'undo of the paste');
  check(true, 'the paste is undone');

  console.log('a node folded to its name and connected ports');
  const tall = await page.evaluate(`${q(tid('node-ratio'))}.getBoundingClientRect().height`);
  const wires = await page.evaluate(count('.svelte-flow__edge'));
  await page.click(tid('fold-ratio'));
  await page.waitFor(`${q(tid('node-ratio'))}.dataset.collapsed === 'true'`, 'the node to fold');
  check((await page.evaluate(count(`${tid('node-ratio')} [data-testid^="input-"]`))) === 0, 'folded, the node lists no ports');
  check((await page.evaluate(`${q(tid('node-ratio'))}.getBoundingClientRect().height`)) < tall, 'and takes less room');
  const named = await page.evaluate(text(`${tid('node-ratio')} ${tid('folded-ports')}`));
  check(named.includes('A, B') && named.includes('Result'), `its connected ports are named (${named.replace(/\s+/g, ' ')})`);
  check((await page.evaluate(count('.svelte-flow__edge'))) === wires, 'its connections are still drawn');
  await unfocus();
  await ctrl('z', 'KeyZ', 90);
  await page.waitFor(`${q(tid('node-ratio'))}.dataset.collapsed === 'false'`, 'undo to unfold it');
  check(true, 'folding is one undo step');
  await page.click(tid('fold-ratio'));
  await page.waitFor(`${q(tid('node-ratio'))}.dataset.collapsed === 'true'`, 'the node to fold again');

  console.log('save: presentation goes to the layout only');
  await ctrl('s', 'KeyS', 83);
  await page.waitFor(`!${text(tid('status-bar'))}.includes('Modified')`, 'the save');
  await page.pause(300);
  const layout = JSON.parse(readFileSync(layoutPath, 'utf8'));
  check(layout.format_version === 4, 'the layout is written in version 4');
  check(layout.groups?.g1?.label === 'Pre-processing' && !!layout.groups.g1.color, 'the group and its colour are in the layout');
  check(layout.comments?.c1?.text === 'Threshold tuned on batch 7', 'the note is in the layout');
  check(layout.nodes?.ratio?.collapsed === true, 'the folded node is folded in the layout');
  const workflow = JSON.parse(readFileSync(workflowPath, 'utf8'));
  check(JSON.stringify(workflow) === JSON.stringify(workflowBefore), 'the workflow file is unchanged');
  writeFileSync(join(output, 'graph-editing.png'), await page.screenshot());
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  failure.message += `\napplication: ${app.exitCode === null && app.signalCode === null ? 'running' : `exited (code ${app.exitCode})`}`;
  if (appErrors) failure.message += `\napplication errors:\n${appErrors}`;
  if (page) {
    writeFileSync(join(output, 'graph-editing-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
    const state = await page
      .evaluate(`JSON.stringify({ status: ${text(tid('status-bar'))}, error: document.querySelector('[role="alert"]')?.innerText ?? null, selected: ${count('.svelte-flow__node.selected')} })`)
      .catch((e) => `unavailable: ${e.message}`);
    failure.message += `\nwindow: ${state}`;
  }
}
app.kill();
await new Promise((resolve) => setTimeout(resolve, 300));
try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // The profile can stay locked for a moment after the application exits.
}
if (failure) {
  console.error(`\n${failure.message}\n(${passed} checks passed before the failure)`);
  process.exit(1);
}
console.log(`\n${passed} checks passed`);
