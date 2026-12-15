// End-to-end scenario: the viewer at several device-pixel ratios and
// window sizes, in the built application, with real mouse and keyboard
// input.
//
// Each configuration sets the page's size and device scale factor through
// the DevTools protocol: 1 and 2 are emulated; `native` removes the
// override, so the web view uses the ratio it gets from the system. What
// the page reports (`window.devicePixelRatio`) is printed and checked
// against the viewer: system scaling alone does not decide it.
//
// Part 1, a generated 160 × 120 image whose pixel (x, y) is (7x + 13y)
// mod 251, at even and odd window sizes:
// - the canvas covers exactly the device pixels of its panel;
// - at 100 % every canvas pixel shows its source pixel (corners, centre);
// - the readout names the pixel under the pointer, with the drawn value;
// - after zooming with the wheel and panning with the keyboard, the pixel
//   under the pointer is still the one drawn there;
// - after a panel resize the image stays exact;
// - handles are drawn where the viewer reports them, a drag lands where
//   it was dropped, one undo restores it;
// - the run overlay of the rectangle's centre point is drawn where the
//   point is, and a click on it picks it (hit testing);
// - the workflow panel does not scroll sideways and the viewer's status
//   line is not clipped.
//
// Part 2, the vision-studio workflow: a region in frame `part` is dragged
// over the image through the fixture the run found, at ratio 2 and at the
// native ratio, and keeps its frame.
//
// Part 3, the foreground-ratio graph at ratio 2 (even and odd window sizes): a
// node dragged ends where it was dropped within three window pixels, and a
// wire drawn from gray's image to threshold's image connects those two ports.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/hidpi.mjs

import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { layoutProblems, near, viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9359);
const output = join(here, 'output');
const WIDTH = 160;
const HEIGHT = 120;
const value = (x, y) => (7 * x + 13 * y) % 251;

/** Emulated ratios at even and odd sizes, then the system's own ratio. */
const CONFIGS = [
  { scale: '1', width: 1440, height: 900 },
  { scale: '1', width: 1441, height: 901 },
  { scale: '2', width: 1440, height: 900 },
  { scale: '2', width: 1441, height: 901 },
  { scale: 'native', width: 1440, height: 900 },
  { scale: 'native', width: 1441, height: 901 },
];

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

mkdirSync(output, { recursive: true });
const work = mkdtempSync(join(tmpdir(), 'ov-e2e-hidpi-'));

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}

const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const tid = (id) => `[data-testid="${id}"]`;

/** Starts the application on a workflow in its own profile; returns it and its page. */
async function launch(name, workflowPath) {
  const port = PORT + ({ studio: 1, graph: 2 }[name] ?? 0);
  const app = spawn(APP, [workflowPath], {
    env: {
      ...process.env,
      WEBVIEW2_USER_DATA_FOLDER: join(work, `webview-${name}`),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      OV_E2E_DEVTOOLS_PORT: String(port),
    },
    stdio: 'ignore',
  });
  try {
    const page = await connect(port);
    return { app, page };
  } catch (error) {
    app.kill();
    throw error;
  }
}

/** Whether `rgb` is drawn within `tolerance` anywhere in the 5 × 5 device pixels around a window position. */
function colourNear(page, point, colour, tolerance = 48) {
  return page.evaluate(`(() => {
    const canvas = document.querySelector('[data-testid="image-viewer"] canvas');
    const box = canvas.getBoundingClientRect();
    const ratio = canvas.width / box.width;
    const probe = document.createElement('canvas').getContext('2d');
    probe.fillStyle = ${JSON.stringify(colour)};
    probe.fillRect(0, 0, 1, 1);
    const [r, g, b] = probe.getImageData(0, 0, 1, 1).data;
    const cx = Math.floor((${point.x} - box.left) * ratio);
    const cy = Math.floor((${point.y} - box.top) * ratio);
    const data = canvas.getContext('2d').getImageData(cx - 2, cy - 2, 5, 5).data;
    for (let i = 0; i < data.length; i += 4) {
      if (Math.abs(data[i] - r) <= ${tolerance} && Math.abs(data[i + 1] - g) <= ${tolerance} && Math.abs(data[i + 2] - b) <= ${tolerance}) return true;
    }
    return false;
  })()`);
}

const describe = (c) => `${c.scale === 'native' ? 'native ratio' : `ratio ${c.scale}`}, ${c.width}×${c.height}`;
const ratios = {};

async function part1(page) {
  const viewer = viewerTools(page);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const key = (name, code, keyCode, text) => page.key(name, { code, keyCode, text });
  const workflowPath = join(work, 'roi_editing.ovflow.json');
  const saved = async () => {
    await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the change to reach the document');
    await page.click('[aria-label="Save"]');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Saved') && !${text(tid('status-bar'))}.includes('Modified')`, 'the save to finish');
    return JSON.parse(readFileSync(workflowPath, 'utf8'));
  };
  /** Clicks without moving: focuses the viewer (and picks what is under the pointer). */
  /**
   * Moves the pointer to `point` from a few pixels away: a move to where the
   * pointer already is fires no event, and the viewer may have cleared its
   * readout since (a resize, a pointer leaving the panel).
   */
  const hover = async (point) => {
    await page.mouse('mouseMoved', point.x - 5, point.y - 5, { buttons: 0 });
    await page.mouse('mouseMoved', point.x, point.y, { buttons: 0 });
  };
  const tap = async (point) => {
    await page.mouse('mouseMoved', point.x, point.y, { buttons: 0 });
    await page.mouse('mousePressed', point.x, point.y);
    await page.mouse('mouseReleased', point.x, point.y);
  };
  /** The canvas shows source pixel (x, y) at its centre. */
  const exact = async (v, x, y) => {
    const at = viewer.toScreen(v, x + 0.5, y + 0.5);
    const [grey, , , alpha] = await viewer.canvasPixel(at.x, at.y);
    return grey === value(x, y) && alpha === 255;
  };
  const allExact = async (v) => {
    const failed = [];
    for (const [x, y] of [[0, 0], [WIDTH - 1, 0], [0, HEIGHT - 1], [WIDTH - 1, HEIGHT - 1], [80, 60], [37, 51]]) {
      if (!(await exact(v, x, y))) failed.push(`(${x}, ${y})`);
    }
    return failed;
  };

  await page.waitFor(`document.querySelectorAll('.ov-node').length === 5`, 'the five nodes of the workflow');
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface of the debug build');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${q('[aria-label="Image output"]')} !== null`, 'the run to show its image');

  for (const config of CONFIGS) {
    console.log(describe(config));
    await page.emulate(config);
    const ratio = await page.evaluate('window.devicePixelRatio');
    ratios[describe(config)] = ratio;
    if (config.scale !== 'native') check(ratio === Number(config.scale), `the page reports a device-pixel ratio of ${ratio}`);
    else console.log(`      the web view reports a device-pixel ratio of ${ratio} without emulation`);
    let v = await viewer.settled(
      `the viewer at ${describe(config)}`,
      // The window first takes the size asked for: until then the panel has the previous configuration's size.
      `innerWidth === ${config.width} && innerHeight === ${config.height} && v.devicePixelRatio === ${ratio} && v.image?.width === ${WIDTH} && Math.abs(v.canvas.width - v.area.width * ${ratio}) <= 1 && Math.abs(v.canvas.height - v.area.height * ${ratio}) <= 1`,
    );
    check(true, `the canvas covers the panel's device pixels: ${v.canvas.width}×${v.canvas.height} for ${v.area.width}×${v.area.height} CSS px`);

    const middle = { x: v.area.left + v.area.width / 2, y: v.area.top + v.area.height / 2 };
    await tap(middle);
    await key('1', 'Digit1', 49, '1');
    v = await viewer.settled('100 %', `Math.abs(v.view.scale * v.devicePixelRatio - 1) < 1e-9`);
    check(near(v.view.x * ratio, Math.round(v.view.x * ratio), 1e-6) && near(v.view.y * ratio, Math.round(v.view.y * ratio), 1e-6), `at 100 % the image starts on a device pixel (${v.view.x}, ${v.view.y})`);
    let failed = await allExact(v);
    check(failed.length === 0, `at 100 % the canvas shows every probed source pixel exactly${failed.length ? `; not: ${failed.join(' ')}` : ''}`);

    // The readout follows the pointer and agrees with what is drawn.
    const probe = viewer.toScreen(v, 37.5, 51.5);
    await hover(probe);
    v = await viewer.settled('the readout', `v.sample?.x === 37 && v.sample?.y === 51 && v.sample.values !== null`);
    check(v.sample.values[0] === value(37, 51) && (await viewer.canvasPixel(probe.x, probe.y))[0] === value(37, 51), 'the readout names the drawn pixel under the pointer and its source value');

    // Zoom about the pointer and pan: the pixel under the pointer is still the one drawn there.
    for (let i = 0; i < 4; i++) await page.wheel(probe.x, probe.y, -100);
    v = await viewer.settled('the zoomed view', `v.view.scale * v.devicePixelRatio > 2`);
    await key('ArrowLeft', 'ArrowLeft', 37);
    const panned = v.view.x;
    v = await viewer.settled('the panned view', `Math.abs(v.view.x - ${panned + 40}) < 1e-6`);
    const target = viewer.toScreen(v, 60.5, 45.5);
    check(target.x > v.area.left && target.x < v.area.left + v.area.width && target.y > v.area.top && target.y < v.area.top + v.area.height, 'pixel (60, 45) is in view after zooming and panning');
    await hover(target);
    v = await viewer.settled('the readout after zoom and pan', `v.sample?.x === 60 && v.sample?.y === 45 && v.sample.values !== null`);
    check((await viewer.canvasPixel(target.x, target.y))[0] === value(60, 45), `zoomed to ${Math.round(v.view.scale * ratio * 100)} % and panned, the readout and the drawn pixel agree`);

    // A narrower window resizes the panels: the image stays exact.
    await key('1', 'Digit1', 49, '1');
    v = await viewer.settled('100 % again', `Math.abs(v.view.scale * v.devicePixelRatio - 1) < 1e-9`);
    const before = v.area.width;
    await page.emulate({ ...config, width: config.width - 167, height: config.height - 31 });
    v = await viewer.settled(
      'the resized panel',
      `innerWidth === ${config.width - 167} && innerHeight === ${config.height - 31} && v.area.width !== ${before} && Math.abs(v.canvas.width - v.area.width * ${ratio}) <= 1 && Math.abs(v.canvas.height - v.area.height * ${ratio}) <= 1`,
    );
    failed = await allExact(v);
    check(failed.length === 0, `after resizing the panel to ${v.area.width}×${v.area.height} px the image is still exact${failed.length ? `; not: ${failed.join(' ')}` : ''}`);
    const narrow = await page.evaluate(layoutProblems);
    check(narrow.length === 0, `in a ${config.width - 167}×${config.height - 31} window nothing is clipped or scrolled sideways${narrow.length ? `: ${narrow.join('; ')}` : ''}`);
    await page.emulate(config);
    await page.waitFor(`innerWidth === ${config.width} && innerHeight === ${config.height}`, 'the window size back');
    await key('0', 'Digit0', 48, '0');
    v = await viewer.settled('fitted', `v.view.scale * v.devicePixelRatio > 1`);

    // Handles: drawn where reported; a drag lands where it was dropped.
    await page.click(`${tid('node-box')} .truncate`);
    await page.click(tid('edit-in-image-value'));
    v = await viewer.settled('the handles of box', `v.editing?.label === 'box.value' && v.handles.length > 0`);
    check(
      (await viewer.editColourAt(viewer.handle(v, 'center').screen)) && (await viewer.editColourAt(viewer.handle(v, 'corner').screen)),
      'the centre and corner handles are drawn where the viewer reports them',
    );
    const tol = 2 * viewer.pixel(v);
    v = await viewer.dragHandle('center', 52, 47, 'the rectangle moved');
    let box = (await saved()).nodes.box.inputs.value.const;
    check(near(box.center.x, 52, tol) && near(box.center.y, 47, tol) && box.width === 30, `the dragged centre is saved at (${box.center.x.toFixed(2)}, ${box.center.y.toFixed(2)}), the drop point`);
    check(await viewer.editColourAt(viewer.handle(v, 'center').screen), 'and the handle is drawn there');
    const problems = await page.evaluate(layoutProblems);
    check(problems.length === 0, `while editing, no panel scrolls sideways and the status line is whole${problems.length ? `: ${problems.join('; ')}` : ''}`);
    if (config.width === 1441) await shot(`80-hidpi-${config.scale}`);
    await page.click('[aria-label="Undo"]');
    v = await viewer.settled('the undone drag', viewer.handleAt('center', 40, 40, tol));
    box = (await saved()).nodes.box.inputs.value.const;
    check(box.center.x === 40 && box.center.y === 40, 'one undo restores the rectangle exactly');
    await page.click(`${tid('edit-done')}`);
    await page.waitFor(`${q(tid('overlay-editing'))} === null`, 'editing in the image to end');

    // A run overlay is drawn on its point; a click on it picks it.
    await page.click(tid('overlay-toggle-center'));
    v = await viewer.settled('the run overlay of box.center', `v.layers.length === 1 && v.layers[0].overlays === 1`);
    const edge = viewer.toScreen(v, 40, 40);
    check(await colourNear(page, edge, v.layers[0].style.color), `the overlay of the centre point is drawn at (40, 40), in its layer colour ${v.layers[0].style.color}`);
    console.log('DIAG', JSON.stringify({ edge, layers: v.layers, view: v.view, area: v.area, mode: v.mode, picked: v.picked }));
    await tap(edge);
    v = await viewer.settled('the picked overlay', `v.picked !== null`);
    check(v.picked === v.layers[0].key, 'a click on it picks the overlay');
    await page.click(tid('overlay-toggle-center'));
    await viewer.settled('only the selected node’s overlays', 'v.layers.every((layer) => layer.selection)');
  }

  console.log('maximised in the window');
  const panel = (await viewer.settled('the viewer in its panel', 'v.image !== null')).area.width;
  await page.click(tid('viewer-maximise'));
  let v = await viewer.settled('the whole window', `Math.abs(v.area.width - innerWidth) <= 1 && Math.abs(v.canvas.width - v.area.width * v.devicePixelRatio) <= 1`);
  check(v.area.width > 2 * panel, `the picture has the width of the window: ${v.area.width} instead of ${panel} CSS px`);
  await page.click('[aria-label="Fit"]');
  v = await viewer.settled('the picture fitted', `v.view.scale * ${WIDTH} > v.area.width / 3`);
  const there = viewer.toScreen(v, 37.5, 51.5);
  await hover(there);
  v = await viewer.settled('the readout', `v.sample?.x === 37 && v.sample?.y === 51 && v.sample.values !== null`);
  check(v.sample.values[0] === value(37, 51), 'the pointer still names the pixel under it');
  await shot('82-maximised');
  await key('Escape', 'Escape', 27);
  await viewer.settled('the panel again', `v.area.width === ${panel}`);
  check(true, 'Escape brings the rest of the window back');
}

async function part2(page) {
  const viewer = viewerTools(page);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  await page.waitFor(`document.querySelectorAll('.ov-node').length === 9`, 'the nine nodes of the demonstration');
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface of the debug build');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${q('[aria-label="Image output"]')} !== null`, 'the run to show its image');
  for (const config of [CONFIGS[3], CONFIGS[4]]) {
    console.log(`a part-frame region through the fixture, ${describe(config)}`);
    await page.emulate(config);
    const ratio = await page.evaluate('window.devicePixelRatio');
    let v = await viewer.settled(`the viewer at ${describe(config)}`, `innerWidth === ${config.width} && innerHeight === ${config.height} && v.devicePixelRatio === ${ratio} && Math.abs(v.canvas.width - v.area.width * ${ratio}) <= 1`);
    await page.click(tid('edit-variable-in-image-block_roi'));
    v = await viewer.settled('the placed handles', `v.editing?.placement === 'locate.fixture' && v.editing?.frame === 'part' && v.handles.length > 0`, 30_000);
    const start = viewer.handle(v, 'center');
    check(await viewer.editColourAt(start.screen), 'the handles of the part-frame region are drawn where the viewer reports them');
    const problems = await page.evaluate(layoutProblems);
    check(problems.length === 0, `while editing the region variable, no panel scrolls sideways and the status line is whole${problems.length ? `: ${problems.join('; ')}` : ''}`);
    // 6 image pixels along x, in the image frame.
    v = await viewer.dragHandle('center', start.x + 6, start.y, 'the region dragged through the fixture');
    check(near(viewer.handle(v, 'center').x, start.x + 6, 2 * viewer.pixel(v)), 'the handle lands at the drop point in the image');
    check(await viewer.editColourAt(viewer.handle(v, 'center').screen), 'and is drawn there');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the change to reach the document');
    await page.click('[aria-label="Save"]');
    await page.waitFor(`!${text(tid('status-bar'))}.includes('Modified')`, 'the save to finish');
    const roi = JSON.parse(readFileSync(join(work, 'part_check.ovflow.json'), 'utf8')).variables.block_roi.value;
    check(roi.center.frame === 'part', 'the region keeps its frame part');
    await shot(`81-hidpi-fixture-${config.scale}`);
    await page.click('[aria-label="Undo"]');
    await viewer.settled('the undone drag', viewer.handleAt('center', start.x, start.y, 2 * viewer.pixel(v)));
    check(true, 'one undo puts it back');
    // Saved, so that the next configuration starts from a saved document:
    // its drag may well produce the content saved here before.
    await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the undo to reach the document');
    await page.click('[aria-label="Save"]');
    await page.waitFor(`!${text(tid('status-bar'))}.includes('Modified')`, 'the save to finish');
    await page.click(tid('edit-variable-in-image-block_roi'));
    await page.waitFor(`${q(tid('overlay-editing'))} === null`, 'editing in the image to end');
  }
}

/**
 * Part 3, the graph at ratio 2: a node dragged ends where it was dropped
 * (within three window pixels, the rule of interaction.mjs), and a wire
 * drawn from one port to another connects exactly those two.
 */
async function part3(page) {
  const flowNode = (id) => `.svelte-flow__node[data-id="${id}"]`;
  const place = (id) => page.evaluate(`(() => { const m = /translate\\(([-\\d.]+)px, ?([-\\d.]+)px\\)/.exec(${q(flowNode(id))}?.style.transform ?? ''); return m ? { x: +m[1], y: +m[2] } : null; })()`);
  const zoom = () => page.evaluate(`(() => { const m = /scale\\(([-\\d.]+)\\)/.exec(${q('.svelte-flow__viewport')}?.style.transform ?? ''); return m ? +m[1] : null; })()`);
  const handle = (side, node, port) => page.evaluate(`(() => { const b = ${q(`.svelte-flow__handle.${side}[data-nodeid="${node}"][data-handleid="${port}"]`)}.getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; })()`);
  const workflowPath = join(work, 'foreground_ratio.ovflow.json');
  const save = async () => {
    await page.waitFor(`${text(tid('status-bar'))}.includes('Modified')`, 'the change to reach the document');
    await page.click('[aria-label="Save"]');
    await page.waitFor(`!${text(tid('status-bar'))}.includes('Modified')`, 'the save to finish');
    return JSON.parse(readFileSync(workflowPath, 'utf8'));
  };
  await page.waitFor(`document.querySelectorAll('.ov-node').length === 7`, 'the seven nodes of the workflow', 30_000);
  for (const config of [CONFIGS[2], CONFIGS[3]]) {
    console.log(`dragging on the graph, ${describe(config)}`);
    await page.emulate(config);
    await page.waitFor(`innerWidth === ${config.width} && innerHeight === ${config.height}`, 'the window size');
    const ratio = await page.evaluate('window.devicePixelRatio');
    check(ratio === 2, `the page reports a device-pixel ratio of ${ratio}`);
    await page.click(tid('fit-view'));
    await page.pause(400);

    const before = await place('gray');
    const z = await zoom();
    const from = await page.centre(`${tid('node-gray')} .truncate`);
    await page.drag(from, { x: from.x + 90, y: from.y + 45 }, 10);
    await page.pause(300);
    const after = await place('gray');
    check(
      near(after.x - before.x, 90 / z, 3 / z) && near(after.y - before.y, 45 / z, 3 / z),
      `at ratio 2 the node ends where it was dropped (${((after.x - before.x) * z).toFixed(1)}, ${((after.y - before.y) * z).toFixed(1)} window px for 90, 45)`,
    );
    await page.click('[aria-label="Undo"]');
    await page.waitFor(`(() => { const m = /translate\\(([-\\d.]+)px, ?([-\\d.]+)px\\)/.exec(${q(flowNode('gray'))}?.style.transform ?? ''); return m && Math.round(+m[1]) === ${Math.round(before.x)} && Math.round(+m[2]) === ${Math.round(before.y)}; })()`, 'undo to put the node back');
    check(true, 'one undo puts it back');

    // gray's image straight to threshold, in place of invert's.
    await page.pause(300);
    const out = await handle('source', 'gray', 'image');
    const into = await handle('target', 'threshold', 'image');
    await page.drag(out, into, 12);
    let saved = await save();
    check(saved.nodes.threshold.inputs.image.connection?.node === 'gray', `at ratio 2 a wire dropped on a port connects exactly that port (threshold.image from ${JSON.stringify(saved.nodes.threshold.inputs.image)})`);
    await page.click('[aria-label="Undo"]');
    saved = await save();
    check(saved.nodes.threshold.inputs.image.connection?.node === 'invert', 'one undo takes the wire back');
  }
}

// Part 1's files: the ROI editing workflow over the generated image.
const roiWorkflow = JSON.parse(readFileSync(join(here, 'workflows', 'roi_editing.ovflow.json'), 'utf8'));
roiWorkflow.nodes.load.inputs.path.const = 'formula.pgm';
writeFileSync(join(work, 'roi_editing.ovflow.json'), JSON.stringify(roiWorkflow, null, 2));
const pixels = Buffer.alloc(WIDTH * HEIGHT);
for (let y = 0; y < HEIGHT; y++) for (let x = 0; x < WIDTH; x++) pixels[y * WIDTH + x] = value(x, y);
writeFileSync(join(work, 'formula.pgm'), Buffer.concat([Buffer.from(`P5\n${WIDTH} ${HEIGHT}\n255\n`, 'ascii'), pixels]));
// Part 2's: the vision-studio example.
const example = join(root, 'examples', 'vision-studio');
for (const file of readdirSync(example)) {
  if (file.endsWith('.pgm') || file.endsWith('.json')) cpSync(join(example, file), join(work, file));
}
// Part 3's: the foreground-ratio example.
for (const file of ['foreground_ratio.ovflow.json', 'foreground_ratio.ovflow.layout.json', 'sample.ppm']) cpSync(join(root, 'examples', 'foreground-ratio', file), join(work, file));

let failure = null;
for (const [name, file, part] of [
  ['formula', 'roi_editing.ovflow.json', part1],
  ['studio', 'part_check.ovflow.json', part2],
  ['graph', 'foreground_ratio.ovflow.json', part3],
]) {
  if (failure) break;
  let session = null;
  try {
    session = await launch(name, join(work, file));
    await part(session.page);
    session.page.close();
  } catch (error) {
    failure = error;
    if (session) writeFileSync(join(output, 'hidpi-failure.png'), await session.page.screenshot().catch(() => Buffer.alloc(0)));
  }
  session?.app.kill();
  await new Promise((resolve) => setTimeout(resolve, 300));
}
try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // The profile can stay locked for a moment after the application exits.
}
console.log(`\nreported device-pixel ratios: ${JSON.stringify(ratios)}`);
if (failure) {
  console.error(`\n${failure.message}\n(${passed} checks passed before the failure)`);
  process.exit(1);
}
console.log(`\n${passed} checks passed`);
