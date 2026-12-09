// End-to-end test of editing regions of interest with the mouse in the
// built desktop application.
//
// Opens `e2e/workflows/roi_editing.ovflow.json` (an axis-aligned
// rectangle, a rotated rectangle and a circle bound to node inputs and a
// rectangle held by a variable, over one image) and drags their handles
// with real mouse input: translation, resizing, rotation, the radius, drawing
// a new circle with the draw tool, a
// variable's region, one undo and one redo per drag, editing after zooming
// with the wheel and panning, and editing at a device-pixel ratio of 2.
// After each drag it checks what the viewer draws (the edit colour on the
// canvas where the handles now are) and what the backend holds (the saved
// workflow file).
//
// Where handles are comes from the application's read-only test interface
// (`window.__openvisionTest`, debug builds started with
// OV_E2E_DEVTOOLS_PORT only); everything else is mouse and keyboard input.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/roi-editing.mjs

import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { near, viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9355);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-roi-'));
const workflowPath = join(work, 'roi_editing.ovflow.json');
writeFileSync(workflowPath, readFileSync(join(here, 'workflows', 'roi_editing.ovflow.json')));
writeFileSync(join(work, 'nominal.pgm'), readFileSync(join(root, 'examples', 'fixtured-inspection', 'nominal.pgm')));
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'),
    OV_E2E_DEVTOOLS_PORT: String(PORT),
  },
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
const tid = (id) => `[data-testid="${id}"]`;
/** The magnitude of a number or of a quantity literal ({value, unit}). */
const magnitude = (v) => (typeof v === 'object' && v !== null ? v.value : v);

let page = null;

async function main() {
  page = await connect(PORT);
  const viewer = viewerTools(page);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const status = () => page.evaluate(text(tid('status-bar')));
  const run = () => page.click('[title="Run the workflow (F5)"]');
  /** Saves with the toolbar button and returns the workflow file as saved. */
  const saved = async () => {
    await page.click('[aria-label="Save"]');
    await page.waitFor(`${text(tid('status-bar'))}.includes('Saved')`, 'the save to finish');
    return JSON.parse(readFileSync(workflowPath, 'utf8'));
  };
  /** Starts editing the constant of `node`'s input `value` in the image. */
  const editNode = async (node) => {
    await page.click(`${tid(`node-${node}`)} .truncate`);
    await page.click(tid('edit-in-image-value'));
    return viewer.settled(`the handles of ${node}`, `v.editing?.label === '${node}.value' && v.handles.length > 0`);
  };

  console.log('open, run, and show the image');
  await page.waitFor(`document.querySelectorAll('.ov-node').length === 5`, 'the five nodes of the workflow');
  await page.waitFor(
    `[...document.querySelectorAll('.svelte-flow__node')].every((n) => getComputedStyle(n).visibility === 'visible')`,
    'the nodes to be laid out',
  );
  // The interface is installed once the application has asked the backend,
  // just after the document has loaded.
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface of the debug build');
  check(true, 'the debug build offers the read-only test interface');
  check((await status()).includes('0 errors'), 'the document is valid');
  await run();
  await page.waitFor(`${q('[aria-label="Image output"]')} !== null`, 'the run to show its image');

  console.log('an axis-aligned rectangle: translate, resize, undo, redo');
  let v = await editNode('box');
  check(v.image.frame === 'image' && v.image.width === 160 && v.image.height === 120, 'the 160×120 image of frame image is shown');
  check(
    near(viewer.handle(v, 'center').x, 40, 1e-9) && near(viewer.handle(v, 'corner').x, 55, 1e-9),
    'the rectangle has its centre and corner handles where the backend puts them',
  );
  check(
    await viewer.editColourAt(viewer.handle(v, 'corner').screen),
    'the corner handle is drawn on the canvas where the viewer reports it',
  );
  const tol = 2 * viewer.pixel(v);
  v = await viewer.dragHandle('center', 50, 45, 'the moved rectangle');
  let file = await saved();
  let box = file.nodes.box.inputs.value.const;
  check(
    near(box.center.x, 50, tol) && near(box.center.y, 45, tol) && box.width === 30 && box.height === 20,
    'dragging the centre moves the rectangle in the backend, size unchanged',
  );
  check((box.center.frame ?? 'image') === 'image', 'the moved rectangle keeps its frame');
  check(await viewer.editColourAt(viewer.handle(v, 'center').screen), 'the centre handle is drawn where it was dropped');
  v = await viewer.dragHandle('corner', 70, 60, 'the resized rectangle');
  file = await saved();
  box = file.nodes.box.inputs.value.const;
  check(
    near(box.width, 40, 2 * tol) && near(box.height, 30, 2 * tol) && near(box.center.x, 50, tol),
    'dragging the corner resizes the rectangle about its centre',
  );
  check(await viewer.editColourAt(viewer.handle(v, 'corner').screen), 'the corner handle is drawn where it was dropped');
  await shot('40-rectangle-resized');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the undone resize', viewer.handleAt('corner', 65, 55, tol));
  check(true, 'one undo step reverts the whole resize drag');
  await page.click('[aria-label="Redo"]');
  v = await viewer.settled('the redone resize', viewer.handleAt('corner', 70, 60, tol));
  check(true, 'redo applies the drag again');

  console.log('constrained, typed and nudged edits of the rectangle');
  // Shift keeps a moved handle on the axis it moved most along.
  const startY = viewer.handle(v, 'center').y;
  v = await viewer.dragHandle('center', 62, 49, 'the constrained move', {
    modifiers: 8,
    until: `Math.abs(v.handles.find((h) => h.id === 'center').x - 62) < 1 && v.handles.find((h) => h.id === 'center').y === ${startY}`,
  });
  file = await saved();
  box = file.nodes.box.inputs.value.const;
  check(box.center.y === startY && near(box.center.x, 62, tol), 'a drag with Shift moves the centre along x only');
  check(v.editing.selected === 'center', 'the dragged handle is selected');
  // Shift on a size handle keeps the proportions.
  const proportion = box.width / box.height;
  v = await viewer.dragHandle('corner', 92, 63, 'the proportional resize', {
    modifiers: 8,
    until: `Math.abs(v.handles.find((h) => h.id === 'corner').x - 82) > 1`,
  });
  file = await saved();
  box = file.nodes.box.inputs.value.const;
  check(near(box.width / box.height, proportion, 1e-6) && box.width > 40, 'a size drag with Shift keeps width : height');
  check(v.editing.selected === 'corner', 'the last handle grabbed is the selected one');
  // A click on a handle selects it without changing the value.
  const revisionShown = `document.querySelector('[data-testid="status-bar"]').innerText.match(/Revision (\\d+)/)[1]`;
  const revision = await page.evaluate(revisionShown);
  await page.drag(viewer.handle(v, 'center').screen, viewer.handle(v, 'center').screen, 1);
  v = await viewer.settled('the centre to be selected', "v.editing.selected === 'center'");
  check(
    (await page.evaluate(revisionShown)) === revision,
    'clicking a handle selects it and changes nothing',
  );
  // Typed coordinates go through the same backend move as a drag.
  await page.fill('[data-testid="handle-entry"] [data-testid="handle-x"]', '33');
  v = await viewer.settled('the typed x', `v.handles.find((h) => h.id === 'center').x === 33`);
  file = await saved();
  check(file.nodes.box.inputs.value.const.center.x === 33, 'typing x puts the centre at exactly 33');
  check(file.nodes.box.inputs.value.const.width === box.width, 'and leaves the size as it was');
  // The arrow keys move the selected handle by one image pixel, ten with Shift.
  await page.evaluate(`document.querySelector('[aria-roledescription="image viewer"]').focus()`);
  await page.key('ArrowRight', { keyCode: 39 });
  v = await viewer.settled('the nudge right', `v.handles.find((h) => h.id === 'center').x === 34`);
  await page.key('ArrowDown', { keyCode: 40, modifiers: 8 });
  v = await viewer.settled('the nudge down', `v.handles.find((h) => h.id === 'center').y === ${startY + 10}`);
  file = await saved();
  box = file.nodes.box.inputs.value.const;
  check(box.center.x === 34 && box.center.y === startY + 10, 'arrow keys move the selected centre by 1 and, with Shift, by 10 pixels');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the undone nudge', `v.handles.find((h) => h.id === 'center').y === ${startY}`);
  check(viewer.handle(v, 'center').x === 34, 'each nudge is one undo step');
  await page.evaluate(`document.querySelector('[aria-roledescription="image viewer"]').focus()`);
  await page.key('Escape', { keyCode: 27 });
  v = await viewer.settled('the released selection', 'v.editing.selected === null');
  check(true, 'Escape lets the handle go');
  await page.click('[aria-label="Undo"]');
  await page.click('[aria-label="Undo"]');
  await page.click('[aria-label="Undo"]');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the rectangle before constrained edits', viewer.handleAt('corner', 70, 60, tol));
  check(true, 'undo takes back typed and constrained edits one by one');

  console.log('a rotated rectangle: rotate by its rotate handle');
  v = await editNode('tilted');
  check(near(viewer.handle(v, 'rotate').x, 125, 1e-9), 'the rotate handle is on the rectangle’s x axis');
  const angle = Math.PI / 4;
  v = await viewer.dragHandle('rotate', 110 + 20 * Math.cos(angle), 40 + 20 * Math.sin(angle), 'the rotated rectangle');
  file = await saved();
  const tilted = file.nodes.tilted.inputs.value.const;
  check(
    near(magnitude(tilted.angle), 45, 1.5) && near(tilted.width, 40, 2 * tol) && tilted.height === 16,
    'dragging the rotate handle turns the rectangle to 45° and sets its width',
  );
  check(near(tilted.center.x, 110, 1e-9) && near(tilted.center.y, 40, 1e-9), 'rotation keeps the centre');
  check(await viewer.editColourAt(viewer.handle(v, 'rotate').screen), 'the rotate handle is drawn where it was dropped');
  await shot('41-rotated-rectangle');

  console.log('a circle: translate and resize');
  v = await editNode('spot');
  v = await viewer.dragHandle('center', 45, 85, 'the moved circle');
  v = await viewer.dragHandle('radius', 45 + 20, 85, 'the larger circle');
  file = await saved();
  const spot = file.nodes.spot.inputs.value.const;
  check(near(spot.center.x, 45, tol) && near(spot.center.y, 85, tol), 'dragging the centre moves the circle');
  check(near(spot.radius, 20, 2 * tol), 'dragging the radius handle sets the radius');
  check(await viewer.editColourAt(viewer.handle(v, 'radius').screen), 'the radius handle is drawn where it was dropped');

  console.log('drawing a new circle with the draw tool');
  await page.click(tid('draw-tool'));
  {
    const before = await viewer.settled('the draw tool', `v.analysis?.tool === 'draw'`);
    await page.drag(viewer.toScreen(before, 100, 30), viewer.toScreen(before, 115, 30), 12);
    v = await viewer.settled('the drawn circle', `v.analysis?.tool === 'navigate' && ${viewer.handleAt('center', 100, 30, 2 * viewer.pixel(before))} && ${viewer.handleAt('radius', 115, 30, 3 * viewer.pixel(before))}`);
  }
  file = await saved();
  const drawn = file.nodes.spot.inputs.value.const;
  check(near(drawn.center.x, 100, tol) && near(drawn.center.y, 30, tol), 'dragging with the draw tool creates a circle centred where the drag began');
  check(near(drawn.radius, 15, 2 * tol), 'and reaching to where it ended');
  await shot('43-circle-drawn');
  await page.click('[aria-label="Undo"]');
  v = await viewer.settled('the undone drawing', viewer.handleAt('center', 45, 85, tol));
  check(true, 'one undo step removes the drawn circle and restores the previous one');
  await page.click('[aria-label="Redo"]');
  v = await viewer.settled('the redone drawing', viewer.handleAt('center', 100, 30, tol));
  check(true, 'redo draws it again');

  console.log('a region held by a variable');
  await page.click(tid('edit-variable-in-image-roi'));
  v = await viewer.settled('the handles of variable roi', `v.editing?.label === 'variable roi' && v.handles.length > 0`);
  v = await viewer.dragHandle('corner', 110 + 20, 90 + 12, 'the resized variable region');
  file = await saved();
  check(
    near(file.variables.roi.value.width, 40, 2 * tol) && near(file.variables.roi.value.height, 24, 2 * tol),
    'dragging changes the variable’s value, not a node',
  );
  check(file.nodes.zone.inputs.value.variable === 'roi', 'the node still reads the variable');

  console.log('editing after zooming and panning');
  v = await editNode('box');
  // Mouse input arrives in whole CSS pixels: zoom about a whole pixel.
  const near30 = viewer.toScreen(v, 30, 30);
  const at = { x: Math.round(near30.x), y: Math.round(near30.y) };
  const under = viewer.toImage(v, at.x, at.y);
  const scale = v.view.scale;
  const hit = await page.evaluate(
    `(() => { const e = document.elementFromPoint(${at.x}, ${at.y}); return e ? e.tagName + (e.getAttribute('data-testid') ? '#' + e.getAttribute('data-testid') : '') + '.' + String(e.className).slice(0, 60) : null; })()`,
  );
  console.log(`      under the pointer: ${hit}`);
  await page.evaluate(`(() => { window.__wheelSeen = 0; addEventListener('wheel', () => window.__wheelSeen++, { capture: true }); })()`);
  for (let i = 0; i < 3; i++) {
    // A wheel event is now and then lost on the runner (no known cause):
    // send it again when the view did not change, at most three times.
    let before = (await viewer.snapshot()).view.scale;
    for (let attempt = 0; attempt < 3; attempt++) {
      await page.wheel(at.x, at.y, -100);
      await page.pause(80);
      const after = (await viewer.snapshot()).view.scale;
      if (after !== before) break;
      console.log(`      wheel step ${i + 1} attempt ${attempt + 1} left the scale at ${after}`);
      before = after;
    }
    const now = await viewer.snapshot();
    const seen = await page.evaluate('window.__wheelSeen');
    console.log(`      after wheel step ${i + 1}: scale ${now.view.scale}; wheel events seen by the window ${seen}, by the viewer ${JSON.stringify(now.wheels)}`);
  }
  v = await viewer.settled('the zoomed view', `v.view.scale > ${scale * 1.5}`);
  const still = viewer.toImage(v, at.x, at.y);
  check(near(v.view.scale, scale * 1.2 ** 3, 1e-6), 'three wheel steps zoom in by 1.2 each');
  check(near(still.x, under.x, 1e-6) && near(still.y, under.y, 1e-6), 'zooming keeps the image point under the pointer in place');
  // Pan from a point of the image near the zoom centre, away from every
  // handle (the rectangle spans 30–70 × 30–60).
  const grab = viewer.toScreen(v, 15, 15);
  const { x: vx, y: vy } = v.view;
  await page.drag(grab, { x: grab.x + 60, y: grab.y - 40 }, 8);
  v = await viewer.settled('the panned view', `Math.abs(v.view.x - ${vx + 60}) < 1 && Math.abs(v.view.y - ${vy - 40}) < 1`);
  check(true, 'dragging the image away from the handles pans the view');
  v = await viewer.dragHandle('center', 44, 42, 'the rectangle moved at high zoom');
  file = await saved();
  box = file.nodes.box.inputs.value.const;
  check(
    near(box.center.x, 44, 2 * viewer.pixel(v)) && near(box.center.y, 42, 2 * viewer.pixel(v)),
    'a handle dragged after zooming and panning lands where it was dropped',
  );
  check(await viewer.editColourAt(viewer.handle(v, 'center').screen), 'and is drawn there');
  await shot('42-zoomed-edit');

  console.log('a device-pixel ratio of 2');
  await page.send('Emulation.setDeviceMetricsOverride', {
    width: 1440,
    height: 900,
    deviceScaleFactor: 2,
    mobile: false,
  });
  v = await viewer.settled(
    'the viewer at ratio 2',
    // The canvas is sized from the panel's whole-pixel client width; its
    // bounding box can be fractional (359.5 px): allow that rounding.
    `v.devicePixelRatio === 2 && Math.abs(v.canvas.width - v.area.width * 2) <= 2`,
  );
  check(true, 'the canvas has two device pixels per CSS pixel');
  check(await viewer.editColourAt(viewer.handle(v, 'center').screen), 'handles are drawn where the viewer reports them at ratio 2');
  v = await viewer.dragHandle('corner', 60, 55, 'the rectangle resized at ratio 2');
  file = await saved();
  box = file.nodes.box.inputs.value.const;
  check(
    near(box.width, 32, 4 * viewer.pixel(v)) && near(box.height, 26, 4 * viewer.pixel(v)),
    'a drag at ratio 2 changes the backend geometry as at ratio 1',
  );
  await shot('43-ratio-2');
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  // Whether the application itself had ended when the scenario failed.
  failure.message += `
application: ${app.exitCode === null && app.signalCode === null ? 'running' : `exited (code ${app.exitCode}, signal ${app.signalCode})`}`;
  if (page) writeFileSync(join(output, 'roi-failure.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
}
app.kill();
await new Promise((resolve) => setTimeout(resolve, 300));
try {
  rmSync(work, {
    recursive: true,
    force: true,
    maxRetries: 10,
    retryDelay: 300,
  });
} catch {
  // The profile can stay locked for a moment after the application exits.
}
if (failure) {
  console.error(`\n${failure.message}\n(${passed} checks passed before the failure)`);
  process.exit(1);
}
console.log(`\n${passed} checks passed`);
