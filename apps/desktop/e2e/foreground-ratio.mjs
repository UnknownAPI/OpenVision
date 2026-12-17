// End-to-end test of the built desktop application.
//
// Launches the real `openvision-studio` binary on a copy of the
// foreground-ratio example and drives its window through the web view's
// debugging protocol: real mouse and keyboard input, the real Tauri commands
// and the real engine. Finally the saved workflow is run with the `ov` CLI
// and both results are compared.
//
// Windows only: it relies on WebView2's remote-debugging switch.
//
//   pnpm tauri build --debug --no-bundle
//   cargo build -p ov-cli
//   node e2e/foreground-ratio.mjs
//
// Screenshots are written to e2e/output/.

import { spawn, execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const CLI = process.env.OV_CLI ?? exe('ov');
const PORT = Number(process.env.OV_E2E_PORT ?? 9347);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
for (const file of [APP, CLI]) {
  if (!existsSync(file)) {
    console.error(`missing ${file} — build it first (see the header of this file)`);
    process.exit(2);
  }
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-'));
const example = join(root, 'examples', 'foreground-ratio');
for (const file of ['foreground_ratio.ovflow.json', 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) {
  cpSync(join(example, file), join(work, file));
}
const workflowPath = join(work, 'foreground_ratio.ovflow.json');
// The workflow is opened as Milestone 1 wrote it (format version 1), so the
// scenario also covers opening, upgrading and saving an older file.
const milestone1 = join(root, 'crates', 'ov-engine', 'tests', 'data', 'milestone-1', 'foreground_ratio.ovflow.json');
cpSync(milestone1, workflowPath);
const layoutPath = join(work, 'foreground_ratio.ovflow.layout.json');
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  // Its own WebView2 profile: with a shared one, a running instance of the
  // application would make WebView2 ignore the debugging port.
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: 'ignore',
});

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

let page = null;

async function main() {
  page = await connect(PORT);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  /** Chooses an option of a native <select>, as picking it in the popup would. */
  const choose = (selector, value) =>
    page.evaluate(`(() => {
      const select = ${q(selector)};
      select.value = ${JSON.stringify(value)};
      select.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
  const status = () => page.evaluate(text(tid('status-bar')));

  console.log('open the example');
  await page.waitFor(`${count('.ov-node')} === 7`, 'the seven nodes of the example');
  // Svelte Flow hides nodes until it has measured them; text is read after that.
  await page.waitFor(`[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`, 'the nodes to be laid out');
  // Edges are drawn once the nodes have been measured, a frame or more later.
  await page.waitFor(`${count('.svelte-flow__edge')} === 7`, 'the seven connections of the example');
  check(true, 'seven connections are drawn');
  check((await status()).includes('Saved') && (await status()).includes('0 errors'), 'the document is saved and valid');
  check(await page.evaluate(`${q(tid('node-load'))}.style !== null && ${text(tid('node-load'))}.includes('image_path')`), 'a workflow-input binding is shown on its port');

  await page.click('[data-testid="fit-view"]');
  await page.waitFor(`(() => { const b = ${q(tid('node-compare'))}.getBoundingClientRect(), c = ${q('.svelte-flow')}.getBoundingClientRect(); return b.right < c.right && b.left > c.left; })()`, 'fit view to show every node');
  check(true, 'the fit-view control brings the whole graph into view');

  console.log('dynamic nodes from the backend registry');
  check((await page.evaluate(count('[data-testid^="library-"]'))) >= 16, 'the library lists every registered node type');
  check(await page.evaluate(`${q(tid('library-example.image.invert'))} !== null`), 'the example extension\'s Invert node is in the library');
  check(
    await page.evaluate(`${q(`${tid('node-invert')} ${tid('input-image')}`)} !== null && ${q(`${tid('node-invert')} ${tid('output-image')}`)} !== null`),
    'the Invert node is drawn with its typed ports',
  );
  await page.click('[aria-label="Search nodes"]');
  await page.send('Input.insertText', { text: 'example.image.invert' });
  await page.waitFor(`${count('[data-testid^="library-"]')} === 1`, 'the search to filter the library');
  check(true, 'searching the library filters it');
  await page.evaluate(`(() => { const i = ${q('[aria-label="Search nodes"]')}; i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  await page.waitFor(`${count('[data-testid^="library-"]')} >= 16`, 'the full library');

  console.log('edit the threshold');
  await page.click(`${tid('node-threshold')} .truncate`);
  await page.waitFor(`${q(tid('inspector-input-threshold'))} !== null`, 'the inspector to show the threshold node');
  await page.click(tid('node-more'));
  check((await page.evaluate(text(tid('inspector')))).includes('std.image.threshold'), 'the inspector shows the node type and documentation');
  await choose(`${tid('inspector-input-threshold')} select`, 'const');
  await page.waitFor(`${q(`${tid('inspector-input-threshold')} input`)} !== null`, 'a constant editor');
  check((await page.evaluate(`${q(`${tid('inspector-input-threshold')} input`)}.value`)) === '128', 'the constant starts from the previous default');
  await page.fill(`${tid('inspector-input-threshold')} input`, 'abc');
  check(
    (await page.evaluate(`${q(`${tid('inspector-input-threshold')} input`)}.getAttribute('aria-invalid')`)) === 'true',
    'text that is not an integer is rejected by the editor',
  );
  const before = await status();
  await page.fill(`${tid('inspector-input-threshold')} input`, '200');
  await page.waitFor(`${text(`${tid('node-threshold')} ${tid('input-threshold')}`)}.includes('200')`, 'the node to show the new constant');
  check((await status()) !== before && (await status()).includes('Modified'), 'the edit made the document modified with a new revision');

  console.log('undo and redo');
  await page.click(tid('bottom-panel'));
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: CTRL });
  await page.waitFor(`${text(`${tid('node-threshold')} ${tid('input-threshold')}`)}.includes('128')`, 'undo to restore the previous constant');
  check(true, 'Ctrl+Z undoes the edit');
  await page.key('y', { code: 'KeyY', keyCode: 89, modifiers: CTRL });
  await page.waitFor(`${text(`${tid('node-threshold')} ${tid('input-threshold')}`)}.includes('200')`, 'redo to apply it again');
  check(true, 'Ctrl+Y redoes it');

  console.log('validation');
  // With nothing chosen it is connected to nothing.
  const free = await page.evaluate(`(() => { const r = ${q('.svelte-flow__pane')}.getBoundingClientRect(); return { x: r.left + r.width * 0.3, y: r.top + r.height * 0.6 }; })()`);
  await page.mouse('mouseMoved', free.x, free.y, { buttons: 0 });
  await page.mouse('mousePressed', free.x, free.y);
  await page.mouse('mouseReleased', free.x, free.y);
  await page.waitFor(`${count('.svelte-flow__node.selected')} === 0`, 'nothing to be chosen');
  await page.evaluate(`${q(tid('library-example.image.invert'))}.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  await page.waitFor(`${count('.ov-node')} === 8`, 'the added node');
  await page.waitFor(`${count(tid('problem'))} >= 1`, 'a validation problem');
  check((await page.evaluate(text(tid('problems')))).includes('missing-input'), 'the unbound input is reported with its diagnostic code');
  check((await page.evaluate(count('.ov-node[data-invalid="true"]'))) === 1, 'the invalid node is marked on the canvas');
  check((await page.evaluate(text(tid('toolbar-status')))).includes('1 error'), 'the toolbar shows the error count');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${q(tid('error-banner'))} !== null`, 'the run to be refused');
  check(true, 'an invalid workflow is not executed');
  await shot('1-invalid');
  // Out of sight first: choosing the problem brings its node into view, not only chooses it.
  const addedId = await page.evaluate(`[...document.querySelectorAll('.svelte-flow__node')].map((n) => n.dataset.id).find((id) => id.startsWith('invert_'))`);
  const inSight = `(() => {
    const p = ${q('.svelte-flow__pane')}.getBoundingClientRect();
    const r = document.querySelector('.svelte-flow__node[data-id="${addedId}"]').getBoundingClientRect();
    return r.left >= p.left - 1 && r.top >= p.top - 1 && r.right <= p.right + 1 && r.bottom <= p.bottom + 1;
  })()`;
  const outOfSight = `(() => {
    const p = ${q('.svelte-flow__pane')}.getBoundingClientRect();
    const r = document.querySelector('.svelte-flow__node[data-id="${addedId}"]').getBoundingClientRect();
    return r.left > p.right || r.right < p.left || r.top > p.bottom || r.bottom < p.top;
  })()`;
  for (let i = 0; i < 8 && !(await page.evaluate(outOfSight)); i++) {
    const spot = await page.evaluate(`(() => {
      const p = ${q('.svelte-flow__pane')}.getBoundingClientRect();
      for (let y = p.top + 20; y < p.bottom - 20; y += 24) for (let x = p.left + 20; x < p.left + p.width / 2; x += 24)
        if (document.elementFromPoint(x, y)?.classList.contains('svelte-flow__pane')) return { x, y };
      return null;
    })()`);
    if (!spot) break;
    await page.drag(spot, { x: spot.x + 400, y: spot.y }, 10);
    await page.pause(150);
  }
  check(await page.evaluate(outOfSight), 'the node of the problem is out of sight after panning');
  await page.click(tid('problem'));
  await page.waitFor(inSight, 'the node of the problem to come into view', 10_000);
  check(true, 'choosing a problem brings its node into the canvas, whole');
  await page.waitFor(`${q(tid('inspector'))}?.dataset.type === 'example.image.invert'`, 'the node of the problem in the inspector');
  const added = `${q('.svelte-flow__node.selected')}?.dataset.id.startsWith('invert_')`;
  await page.waitFor(`${count('.svelte-flow__node.selected')} === 1 && ${added}`, 'the node to be selected on the canvas');
  check(true, 'clicking a problem selects its node');
  await page.evaluate(`${q('.svelte-flow__node.selected')}.focus()`);
  await page.key('Delete', { keyCode: 46 });
  await page.waitFor(`${count('.ov-node')} === 7`, 'the node to be deleted');
  check((await status()).includes('0 errors'), 'deleting the node makes the workflow valid again');

  console.log('connections');
  await page.click(`${tid('node-invert')} .truncate`);
  await page.waitFor(`${q('[aria-label="Disconnect Image"]')} !== null`, 'the inspector to show the connection');
  await page.click('[aria-label="Disconnect Image"]');
  await page.waitFor(`${count('.svelte-flow__edge')} === 6`, 'the connection to be removed');
  check((await status()).includes('1 errors'), 'a disconnected required input is an error');
  // Measure the ports only after the node has been redrawn without its connection.
  await page.waitFor(`${text(`${tid('node-invert')} ${tid('input-image')}`)}.includes('unbound')`, 'the port to be shown as unbound');
  const from = await page.centre('.svelte-flow__handle.source[data-nodeid="gray"][data-handleid="image"]');
  // While a connection is dragged the backend says where it may end.
  const wrong = await page.centre('.svelte-flow__handle.target[data-nodeid="threshold"][data-handleid="threshold"]');
  const handleClass = (node, port) => `${q(`.svelte-flow__handle.target[data-nodeid="${node}"][data-handleid="${port}"]`)}.className`;
  await page.drag(from, wrong, 8, async () => {
    await page.waitFor(`${handleClass('invert', 'image')}.includes('ov-port-candidate')`, 'the compatible input to be highlighted');
    check((await page.evaluate(handleClass('threshold', 'threshold'))).includes('ov-port-incompatible'), 'an input of another type is dimmed while dragging an image connection');
    check((await page.evaluate(handleClass('threshold', 'image'))).includes('ov-port-candidate'), 'every input the image fits is offered, as judged by the backend');
  });
  await page.waitFor(`!${handleClass('invert', 'image')}.includes('ov-port-')|| ${handleClass('invert', 'image')}.includes('ov-port-idle')`, 'the feedback to end with the drag');
  check((await page.evaluate(count('.svelte-flow__edge'))) === 6, 'releasing on an incompatible port makes no connection');

  check((await page.evaluate('String(getSelection())')) === '', 'dragging a connection across nodes selects no text');
  // Measured again: the first drag may have moved the canvas.
  const source = await page.centre('.svelte-flow__handle.source[data-nodeid="gray"][data-handleid="image"]');
  const moved = Math.abs(source.x - from.x) > 0.5 || Math.abs(source.y - from.y) > 0.5;
  const target = await page.centre('.svelte-flow__handle.target[data-nodeid="invert"][data-handleid="image"]');
  await page.drag(source, target);
  try {
    await page.waitFor(`${count('.svelte-flow__edge')} === 7`, 'the dragged connection');
  } catch (error) {
    // This step has timed out intermittently (about one run in five during
    // Milestone 2) and the cause is not known. Say what the page looked like.
    const state = await page.evaluate(`JSON.stringify({
      edges: ${count('.svelte-flow__edge')},
      line: ${count('.svelte-flow__connection')},
      status: ${text(tid('status-bar'))},
      targetClass: ${handleClass('invert', 'image')},
      under: document.elementFromPoint(${target.x}, ${target.y})?.className ?? null,
    })`);
    error.message += ` — canvas moved by the first drag: ${moved}; from ${JSON.stringify(source)} to ${JSON.stringify(target)}; page: ${state}`;
    throw error;
  }
  check((await status()).includes('0 errors'), 'dragging between two ports connects them');

  console.log('layout');
  // A node in the middle of the canvas: a press next to the canvas edge can
  // start the graph library's edge auto-pan, which moves the node by an
  // amount that depends on frame timing.
  const header = await page.centre(`${tid('node-threshold')} .truncate`);
  await page.drag(header, { x: header.x - 30, y: header.y + 90 });
  await page.key('F7', { keyCode: 118 });
  await page.waitFor(`${text(tid('problems'))}.includes('No problems')`, 'the validation result');
  check(true, 'Validate reports no problems');

  console.log('run');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${q(tid('result-foreground_pixels'))} !== null`, 'the published results', 30_000);
  const results = await page.evaluate(`Object.fromEntries([...document.querySelectorAll('[data-testid^="result-"]')].map((row) => [row.dataset.testid.slice(7), [...row.cells].map((cell) => cell.innerText.trim())]))`);
  check(results.foreground_pixels[1] === '11' && results.foreground_pixels[2] === 'px', 'foreground_pixels is 11 px with the threshold at 200');
  check(results.pass[3] === 'valid' && results.ratio[3] === 'valid', 'the published outputs are valid');
  check((await page.evaluate(count('.ov-node[data-status="ok"]'))) === 7, 'every node shows that it executed');
  check((await page.evaluate(text(tid('toolbar-status')))).includes('Run completed'), 'the toolbar shows the run status');
  await page.click(tid('tab-timings'));
  await page.waitFor(`${count('[data-testid^="timing-"]')} === 7`, 'per-node timings');
  check(/\d (ns|µs|ms)/.test(await page.evaluate(text(tid('timing-threshold')))), 'each node has a measured execution time');

  console.log('images');
  await page.waitFor(`${text(tid('image-info'))}.includes('4×4')`, 'the image viewer to load an image');
  const options = await page.evaluate(`[...${q('[aria-label="Image output"]')}.options].map((o) => o.value)`);
  check(options.length === 4 && options.includes('invert:image'), 'intermediate images of all four image nodes can be selected');
  const painted = `(() => {
    const canvas = ${q(`${tid('image-viewer')} canvas`)};
    const data = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data;
    const seen = new Set();
    for (let i = 0; i < data.length; i += 4) if (data[i + 3] === 255) seen.add(data[i] << 16 | data[i + 1] << 8 | data[i + 2]);
    return [...seen];
  })()`;
  await choose('[aria-label="Image output"]', 'threshold:image');
  await page.waitFor(`${text(tid('image-info'))}.includes('gray8')`, 'the thresholded image');
  // The previous image stays on screen until the new pixels have arrived.
  await page.waitFor(
    `(() => { const c = ${painted}; return c.length === 2 && c.every((v) => v === 0 || v === 0xffffff); })()`,
    'the thresholded image, in pure black and white, on the canvas',
  );
  check(true, 'the thresholded image is drawn in pure black and white');
  const viewer = await page.centre(`${tid('image-viewer')} [role="application"]`);
  await page.mouse('mouseMoved', viewer.x + 3, viewer.y + 3, { buttons: 0 });
  await page.waitFor(`${q(tid('pixel'))} !== null`, 'the pixel readout');
  check(/x \d y \d/.test(await page.evaluate(text(tid('readout')))), 'hovering the image reports the pixel under the cursor');
  const zoomBefore = await page.evaluate(text(tid('image-zoom')));
  await page.click('[aria-label="Zoom in"]');
  check((await page.evaluate(text(tid('image-zoom')))) !== zoomBefore, 'zooming changes the displayed scale');
  await page.click('[aria-label="Fit"]');

  console.log('image transport');
  const transport = await page.evaluate(`(async () => {
    const entries = performance.getEntriesByType('resource').map((e) => e.name).filter((n) => n.includes('ovimage'));
    // The last overview (a preview) and the last region (a tile, here the
    // one the pixel readout fetched).
    const isRegion = (n) => new URL(n).searchParams.has('x');
    const previews = entries.filter((n) => !isRegion(n));
    const regions = entries.filter(isRegion);
    const response = await fetch(previews[previews.length - 1], { cache: 'no-store' });
    const bytes = new Uint8Array(await response.arrayBuffer());
    const tile = regions.length ? new Uint8Array(await (await fetch(regions[regions.length - 1], { cache: 'no-store' })).arrayBuffer()) : new Uint8Array();
    const stale = await fetch(entries[0].replace(/\\/\\d+(\\?.*)?$/, '/999999'), { cache: 'no-store' });
    return {
      requests: entries.length,
      type: response.headers.get('content-type'),
      magic: String.fromCharCode(...bytes.slice(0, 4)),
      length: bytes.length,
      tileMagic: String.fromCharCode(...tile.slice(0, 4)),
      tileLength: tile.length,
      stale: stale.status,
    };
  })()`);
  check(transport.requests >= 2 && transport.type === 'application/octet-stream', 'pixels were fetched as binary data over the image channel');
  check(transport.magic === 'OVIM' && transport.length === 24 + 4 * 4 * 4, 'a preview is a 24-byte header plus raw RGBA, nothing else');
  check(
    transport.tileMagic === 'OVRG' && transport.tileLength === 48 + 4 * 4,
    `a full-resolution region of the grey image is a 48-byte header plus one byte per pixel (${transport.tileMagic}, ${transport.tileLength} bytes)`,
  );
  check(transport.stale === 404, 'an unknown image handle is refused');
  await shot('2-run-dark');
  // A recorded picture showed the threshold node as an empty box far away, after it was
  // edited, dragged and run: the pointer passing over it had taken its name away.
  const names = () => page.evaluate(`JSON.stringify([...document.querySelectorAll('.svelte-flow__node .ov-node')].map((n) => [n.dataset.name ?? null, getComputedStyle(n, '::after').content, n.hasAttribute('title')]))`);
  for (let i = 0; i < 8 && (await page.evaluate(`document.querySelector('[data-far]')?.dataset.far`)) !== 'true'; i++) {
    await page.key('-', { code: 'Minus', keyCode: 189, modifiers: 2 });
    await page.pause(150);
  }
  check((await page.evaluate(`document.querySelector('[data-far]')?.dataset.far`)) === 'true', 'the graph seen from far away');
  const far = JSON.parse(await names());
  check(
    far.length >= 7 && far.every(([name, content, title]) => name && content === JSON.stringify(name) && !title),
    `far away every node says its name, the edited, dragged and run threshold too (${JSON.stringify(far)})`,
  );

  console.log('themes');
  // It starts as the system is set, which differs between machines.
  const dark = () => page.evaluate(`document.documentElement.classList.contains('dark')`);
  const atFirst = await dark();
  await page.click('[aria-label="Toggle theme"]');
  await page.waitFor(`document.documentElement.classList.contains('dark') !== ${atFirst}`, 'the other theme');
  check(true, `the theme switches to ${atFirst ? 'light' : 'dark'}`);
  await shot('3-run-other-theme');
  await page.click('[aria-label="Toggle theme"]');
  await page.waitFor(`document.documentElement.classList.contains('dark') === ${atFirst}`, 'the first theme');

  console.log('enum input rendered from backend type metadata');
  const mode = tid('inspector-input-mode');
  const resultCell = `(${q(`${tid('result-foreground_pixels')} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
  await page.click(`${tid('node-threshold')} .truncate`);
  await page.waitFor(`${q(mode)} !== null`, 'the inspector to show the mode input');
  await page.click(tid('about-mode'));
  await page.waitFor(`${q(`${mode} ${tid('port-type')}`)}?.getClientRects().length > 0`, 'what is known of the input');
  check((await page.evaluate(text(mode))).includes('Threshold Mode'), 'the enum port is named from its type definition');
  check((await page.evaluate(text(`${tid('node-threshold')} ${tid('input-mode')}`))).includes('Binary'), 'the node shows the default variant by its label');
  await choose(`${mode} select`, 'const');
  await page.waitFor(`${q(`${mode} ${tid('enum-editor')}`)} !== null`, 'an enum selector');
  const variants = await page.evaluate(`[...${q(`${mode} ${tid('enum-editor')}`)}.options].map((o) => o.value)`);
  check(variants.join() === 'binary,binary_inverse,truncate,to_zero', 'the selector offers exactly the variants the backend declares');
  await choose(`${mode} ${tid('enum-editor')}`, 'binary_inverse');
  await page.waitFor(`${text(`${tid('node-threshold')} ${tid('input-mode')}`)}.includes('Binary Inverse')`, 'the node to show the chosen variant');
  await page.click(tid('tab-results'));
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${resultCell} === '5'`, 'the run with the inverse mode', 30_000);
  check(true, 'running with the inverse variant counts the other 5 of 16 pixels');
  await choose(`${mode} ${tid('enum-editor')}`, 'binary');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${resultCell} === '11'`, 'the run with the binary mode again', 30_000);
  check(true, 'choosing the binary variant restores the original result');

  console.log('save, then run the saved file with the CLI');
  check((await page.evaluate(text(tid('migration-notice')))).includes('format v1'), 'a file in the previous format is reported as upgraded, not silently rewritten');
  await page.click('[aria-label="Save"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
  check(
    readFileSync(`${workflowPath}.v1.bak`, 'utf8') === readFileSync(milestone1, 'utf8'),
    'saving the upgraded workflow keeps the original file as a backup',
  );
  const savedText = readFileSync(workflowPath, 'utf8');
  const saved = JSON.parse(savedText);
  check(saved.nodes.threshold.inputs.threshold.const === 200, 'the saved workflow contains the edited constant');
  // The examples are always stamped with the current version (`ov migrate` checks it).
  const current = JSON.parse(readFileSync(join(example, 'foreground_ratio.ovflow.json'), 'utf8')).format_version;
  check(saved.format_version === current && saved.nodes.threshold.inputs.mode.const === 'binary', 'it is written in the current format version with the enum constant as its variant identifier');
  check((await page.evaluate(q(tid('migration-notice')))) === null, 'the upgrade notice is gone after saving');
  check(!savedText.includes('\r') && savedText.endsWith('\n'), 'the workflow file is written with LF line endings');
  check(!('layout' in saved) && !savedText.includes('viewport'), 'the workflow file contains no editor layout');
  const layout = JSON.parse(readFileSync(layoutPath, 'utf8'));
  const original = JSON.parse(readFileSync(join(example, 'foreground_ratio.ovflow.layout.json'), 'utf8'));
  check(
    layout.nodes.threshold.y > original.nodes.threshold.y && layout.nodes.threshold.x < original.nodes.threshold.x,
    'the dragged node position is stored in the layout file',
  );
  const cli = JSON.parse(execFileSync(CLI, ['run', workflowPath, '-i', 'image_path=sample.ppm', '--json'], { encoding: 'utf8' }));
  check(cli.status === 'completed', 'the CLI runs the saved workflow');
  check(
    String(cli.outputs.foreground_pixels.value) === results.foreground_pixels[1] &&
      String(cli.outputs.pass.value) === results.pass[1] &&
      String(cli.outputs.ratio.value) === results.ratio[1],
    `the CLI results equal those shown in the application (${results.foreground_pixels[1]} px, ratio ${results.ratio[1]}, pass ${results.pass[1]})`,
  );

  console.log('new document');
  await page.click('[aria-label="New workflow"]');
  await page.waitFor(`${count('.ov-node')} === 0`, 'an empty canvas');
  check((await status()).includes('Untitled') && (await status()).includes('Not run yet'), 'New starts an empty, unsaved document without results');
  check((await page.evaluate(count('[data-testid^="library-"]'))) >= 16, 'the node library is still available');

  console.log('variables');
  await page.fill('[aria-label="New variable id"]', 'limit');
  await page.waitFor(`${q(tid('variable-limit'))} !== null`, 'the declared variable');
  check((await page.evaluate(`${q('[aria-label="Scope of limit"]')}.value`)) === 'constant', 'a variable is declared from the workflow panel with an explicit scope');
  await page.fill('[aria-label="Value of limit"]', '2.5');
  await page.evaluate(`${q(tid('library-std.value.identity'))}.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  await page.waitFor(`${count('.ov-node')} === 1`, 'the added node');
  await page.click(`${tid('node-identity')} .truncate`);
  await page.waitFor(`${q(tid('inspector-input-value'))} !== null`, 'the inspector to show the node');
  await choose(`${tid('inspector-input-value')} select`, 'variable');
  await page.waitFor(`${text(`${tid('node-identity')} ${tid('input-value')}`)}.includes('limit')`, 'the node to show its variable binding');
  await page.waitFor(`${text(tid('toolbar-status'))}.includes('Valid')`, 'the workflow to be valid');
  check(
    (await page.evaluate(text(`${tid('inspector-output-result')} ${tid('port-type')}`))) === 'Float',
    'a generic node bound to a variable takes the type of the variable',
  );
  await page.click(tid('publish-result'));
  await page.waitFor(`${q(tid('workflow-output-identity_result'))} !== null`, 'the published output');
  const variableResult = `(${q(`${tid('result-identity_result')} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${variableResult} === '2.5'`, 'the run to publish the variable', 30_000);
  check(true, 'a variable binding executes: the published value is the value of the variable');

  await page.fill('[aria-label="Name of variable limit"]', 'Upper limit');
  await page.waitFor(`${text(`${tid('node-identity')} ${tid('input-value')}`)}.includes('Upper limit')`, 'the node to show the new name');
  check((await status()).includes('0 errors'), 'renaming a variable keeps its bindings: they refer to the identifier');

  await choose('[aria-label="Scope of limit"]', 'configuration');
  await page.waitFor(`${q('[aria-label="Run value of limit"]')} !== null`, 'the run value field');
  await page.fill('[aria-label="Run value of limit"]', '4');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${variableResult} === '4'`, 'the run with the configured value', 30_000);
  check((await page.evaluate(`${q('[aria-label="Default of limit"]')}.value`)) === '2.5', 'a run value overrides a configuration variable without changing its default');

  await page.click(tid('bottom-panel'));
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: CTRL });
  await page.waitFor(`${q('[aria-label="Scope of limit"]')}.value === 'constant'`, 'undo to restore the scope');
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: CTRL });
  await page.waitFor(`${text(`${tid('node-identity')} ${tid('input-value')}`)}.includes('limit')`, 'undo to restore the name');
  check(true, 'variable changes are undone step by step');
  await shot('5-variables');

  console.log('expressions');
  const valueRow = tid('inspector-input-value');
  const area = `${valueRow} textarea`;
  const write = async (value) => {
    await page.click(area);
    await page.evaluate(`${q(area)}.select()`);
    await page.send('Input.insertText', { text: value });
  };
  const problems = `[...document.querySelectorAll(${JSON.stringify(`${valueRow} ${tid('expression-problem')}`)})].map((e) => e.innerText).join(' | ')`;
  const exprType = `(${q(`${valueRow} ${tid('expression-type')}`)}?.innerText.trim() ?? '')`;
  await choose(`${valueRow} select`, 'expression');
  await page.waitFor(`${q(area)} !== null`, 'the expression editor');
  check((await page.evaluate(`${q(area)}.value`)) === 'limit', 'switching a port to an expression starts from what the port read before');

  await write('limit * 2 + nope');
  await page.waitFor(`${problems}.includes('nope')`, 'the backend to report the unknown name');
  check((await page.evaluate(problems)).includes('1:13'), 'an invalid expression is diagnosed with its position while it is typed');
  check((await page.evaluate(text(`${tid('node-identity')} ${tid('input-value')}`))).includes('limit'), 'typing does not change the workflow');

  await write('max(limit * 2, 1)');
  await page.waitFor(`${exprType} === 'Float' && ${problems} === ''`, 'the backend to type the expression');
  check(true, 'the editor shows the type the compiler inferred for the expression');
  await page.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${valueRow} button`)})].find((b) => b.innerText.trim() === 'Apply').click()`);
  await page.waitFor(`${text(`${tid('node-identity')} ${tid('input-value')}`)}.includes('max(limit * 2, 1)')`, 'the node to show its expression');
  check((await status()).includes('0 errors'), 'the workflow with the expression is valid');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${variableResult} === '5'`, 'the run to publish the value of the expression', 30_000);
  check(true, 'an expression binding executes: it calls a function on a variable');

  await page.click(tid('bottom-panel'));
  await page.key('z', { code: 'KeyZ', keyCode: 90, modifiers: CTRL });
  await page.waitFor(`!${text(`${tid('node-identity')} ${tid('input-value')}`)}.includes('max(')`, 'undo to restore the variable binding');
  await page.key('y', { code: 'KeyY', keyCode: 89, modifiers: CTRL });
  await page.waitFor(`${text(`${tid('node-identity')} ${tid('input-value')}`)}.includes('max(limit * 2, 1)')`, 'redo to bind the expression again');
  check(true, 'an expression binding is undone and redone');
  await shot('6-expressions');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  // What the window looked like when the check failed.
  if (page) writeFileSync(join(output, 'foreground-ratio-failed.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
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
