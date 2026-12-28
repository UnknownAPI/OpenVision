// The picture in the built application, by hand: looking (zoom about the
// pointer, moving, the whole window and back), shapes of a workflow (drawn,
// resized, moved, corners put in and taken out, given up, undone), and the
// annotation of a dataset (shapes, areas painted and erased, classes by their
// number, the brush, going from sample to sample, a shape used on another
// picture after a person said how it belongs there).
//
// What was made is read from the files: the saved workflow, and the dataset as
// `ov data … --json` tells it. One finished gesture is one change there.
//
// At the pace of a hand, so that a recording of it (`OV_E2E_RECORD`) can be
// followed. Windows only: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli, node e2e/picture.mjs
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { ov, scenario } from './app.mjs';
import { handOf } from './hand.mjs';
import { near, viewerTools } from './viewer.mjs';

const pictures = join(resolve(dirname(fileURLToPath(import.meta.url)), '../../..'), 'examples', 'industrial-inspection');
const NAMES = ['nominal', 'missing_screw', 'scratched', 'contaminated', 'small_hole', 'wide_slot', 'broken_bead', 'moved'];
const corners = [[120, 330], [240, 330], [240, 420], [120, 420]].map(([x, y]) => ({ x, y }));

await scenario(
  'picture',
  9392,
  (file) => {
    copyFileSync(join(pictures, 'nominal.pgm'), file('nominal.pgm'));
    writeFileSync(
      file('part.ovflow.json'),
      JSON.stringify({
        format: 'openvision.workflow', format_version: 5, name: 'Part',
        variables: { zone: { name: 'Zone', type: 'std.polygon', scope: 'configuration', value: { vertices: corners } } },
        nodes: {
          load: { type: 'std.image.load', type_version: 1, inputs: { path: { const: 'nominal.pgm' } } },
          box: { type: 'std.rectangle.fields', type_version: 1, inputs: { value: { const: { center: { x: 310, y: 217 }, width: 120, height: 80 } } } },
        },
      }),
    );
    mkdirSync(file('pictures'));
    NAMES.forEach((name, i) => copyFileSync(join(pictures, `${name}.pgm`), file(`pictures/${i + 1}_${name}.pgm`)));
    const dataset = file('parts');
    ov('data', 'create', dataset, '--name', 'Parts');
    ov('data', 'import', dataset, file('pictures'));
    const classes = [
      { id: 'good', name: 'Good', role: 'label', acceptance: 'accept' },
      { id: 'screw', name: 'Screw', role: 'object', color: '#e69f00' },
      { id: 'bead', name: 'Bead', role: 'region', color: '#56b4e9' },
    ];
    writeFileSync(file('schema.json'), JSON.stringify({ edit: 'set_schema', schema: { version: 1, classes } }));
    ov('data', 'edit', dataset, `@${file('schema.json')}`);
    return [file('part.ovflow.json')];
  },
  async ({ page, file, answer, tid, q, text, click, check, shot, there, has, until }) => {
    const viewer = viewerTools(page);
    const hand = handOf(page);
    const revision = () => page.evaluate(`Number(${q('status-bar')}.innerText.match(/Revision (\\d+)/)[1])`);
    const key = (name, keyCode, modifiers = 0, more = {}) => page.key(name, { keyCode, modifiers, ...more });
    const saved = async () => {
      await key('s', 83, 2, { code: 'KeyS' });
      await has('save-state', 'Saved');
      return JSON.parse(readFileSync(file('part.ovflow.json'), 'utf8'));
    };
    /** Does something, and says by how many revisions the workflow changed. */
    const changes = async (act) => {
      const before = await revision();
      await act();
      await viewer.settled('what was done to be applied');
      return (await revision()) - before;
    };

    console.log('looking');
    await page.waitFor(`document.querySelectorAll('.ov-node').length === 2`, 'the workflow');
    await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
    await page.click('[title="Run the workflow (F5)"]');
    let v = await viewer.settled('the picture', 'v.image?.width === 640', 60_000);
    const whole = v.view;
    const narrow = `v.area.width < ${v.area.width + 2}`;
    const spot = viewer.toScreen(v, 310, 217);
    await hand.go(spot);
    const [px, py] = [Math.round(hand.at.x), Math.round(hand.at.y)];
    await hand.go({ x: px, y: py }, 60);
    const under = viewer.toImage(v, px, py);
    for (let i = 0; i < 8; i++) {
      await page.wheel(px, py, -100);
      await page.pause(70);
    }
    v = await viewer.settled('the closer look', `v.view.scale > ${whole.scale * 3}`);
    const still = viewer.toImage(v, px, py);
    check(near(v.view.scale, whole.scale * 1.2 ** 8, 1e-6), 'eight notches of the wheel are eight steps');
    check(near(still.x, under.x, 1e-6) && near(still.y, under.y, 1e-6), 'what was under the pointer is still there');
    await shot('picture-1-zoomed');
    const before = v.view;
    await hand.drag({ x: px, y: py }, { x: px + 90, y: py + 60 }, 700);
    v = await viewer.settled('the moved picture');
    check(near(v.view.x - before.x, 90, 1.01) && near(v.view.y - before.y, 60, 1.01) && v.view.scale === before.scale, 'the picture goes with the hand, pixel for pixel');
    const middle = (s) => viewer.toImage(s, s.area.left + s.area.width / 2, s.area.top + s.area.height / 2);
    const kept = { view: v.view, middle: middle(v) };
    await page.click(tid('viewer-maximise'));
    v = await viewer.settled('the picture in the whole window', 'v.area.width > 1000');
    const large = middle(v);
    check(near(large.x, kept.middle.x, 2) && near(large.y, kept.middle.y, 2) && v.view.scale > kept.view.scale, `in the whole window the same part is larger (about ${large.x.toFixed(1)}, ${large.y.toFixed(1)}; before ${kept.middle.x.toFixed(1)}, ${kept.middle.y.toFixed(1)})`);
    await page.pause(600);
    await shot('picture-2-maximised');
    await page.click(tid('viewer-maximise'));
    v = await viewer.settled('the picture in its place', narrow);
    check(near(v.view.x, kept.view.x, 0.01) && near(v.view.y, kept.view.y, 0.01) && v.view.scale === kept.view.scale, 'and back it is as it was');
    await page.pause(400);
    await key('0', 48);
    v = await viewer.settled('the whole picture', `v.view.scale === ${whole.scale}`);

    console.log('a rectangle of the workflow');
    await page.click(`${tid('node-box')} .truncate`);
    await page.click(tid('edit-in-image-value'));
    await page.click(tid('viewer-maximise'));
    v = await viewer.settled('its handles, with room', `v.editing?.label === 'box.value' && v.handles.length > 0 && v.area.width > 1000`);
    const tol = () => 2 * viewer.pixel(v);
    const first = (await saved()).nodes.box.inputs.value.const;
    const grab = async (id, to, ms) => hand.drag(viewer.handle(await viewer.snapshot(), id).screen, viewer.toScreen(v, ...to), ms);
    check((await changes(() => grab('corner', [400, 280]))) === 1, 'resized by its corner: one change');
    let box = (await saved()).nodes.box.inputs.value.const;
    check(near(box.width, 180, 2 * tol()) && near(box.height, 126, 2 * tol()) && box.center.x === 310, 'as large as the hand made it, about the same middle');
    await shot('picture-3-rectangle');
    check((await changes(() => grab('center', [250, 200]))) === 1, 'moved: one change');
    // Given up in the middle.
    const given = await changes(async () => {
      v = await viewer.snapshot();
      await hand.go(viewer.handle(v, 'corner').screen);
      await hand.press();
      await hand.go(viewer.toScreen(v, 460, 380));
      await shot('picture-4-while-resizing');
      await key('Escape', 27);
      await hand.release();
    });
    const after = (await saved()).nodes.box.inputs.value.const;
    check(given === 0 && after.width === box.width, 'given up with Escape: no change');
    for (let i = 0; i < 2; i++) {
      await key('z', 90, 2, { code: 'KeyZ' });
      await page.pause(350);
    }
    await viewer.settled('both undone', `Math.abs(v.handles.find((h) => h.id === 'center').x - 310) < 1e-6`);
    box = (await saved()).nodes.box.inputs.value.const;
    // The values, whatever order the file names them in: `first` may be the
    // file as this scenario wrote it, before the application saved it.
    check(isDeepStrictEqual(box, first), 'two steps back it is exactly what it was');
    await page.click(tid('draw-tool'));
    v = await viewer.settled('the tool that draws', `v.analysis?.tool === 'draw'`);
    check((await changes(() => hand.drag(viewer.toScreen(v, 150, 120), viewer.toScreen(v, 330, 260), 800))) === 1, 'a new one drawn: one change');
    box = (await saved()).nodes.box.inputs.value.const;
    check(near(box.width, 180, 2 * tol()) && near(box.height, 140, 2 * tol()) && near(box.center.x, 240, tol()), 'from corner to corner');
    for (let i = 0; i < 6; i++) await key('ArrowRight', 39);
    await shot('picture-5-drawn');
    await page.click(tid('viewer-maximise'));

    console.log('a polygon of the workflow');
    await page.click(tid('view-workflow'));
    await page.click(tid('edit-variable-in-image-zone'));
    await page.click(tid('viewer-maximise'));
    v = await viewer.settled('its corners', `v.editing?.label === 'variable zone' && v.handles.length > 0 && v.area.width > 1000`);
    const zone = async () => (await saved()).variables.zone.value.vertices;
    const by = (role) => v.handles.filter((h) => h.role === role);
    const at = (x, y) => v.handles.find((h) => near(h.x, x, 1e-6) && near(h.y, y, 1e-6));
    check((await changes(() => grab(at(240, 330).id, [290, 310]))) === 1, 'a corner moved: one change');
    v = await viewer.snapshot();
    const between = by('insert').find((h) => near(h.x, 180, 12) && h.y > 400);
    check((await changes(() => grab(between.id, [180, 450]))) === 1 && (await zone()).length === 5, 'a corner put in between two others: one change');
    await shot('picture-6-polygon');
    v = await viewer.snapshot();
    const put = by('vertex').reduce((a, b) => (a.y > b.y ? a : b));
    await hand.tap(put.screen);
    check((await changes(() => key('Delete', 46))) === 1 && (await zone()).length === 4, 'and taken out again with Delete');
    check((await page.evaluate(`document.querySelectorAll('.svelte-flow__node').length`)) === 2, 'the graph has kept its nodes');
    await key('Escape', 27);
    v = await viewer.snapshot();
    const [a, b] = await zone();
    const edge = [(a.x + b.x) / 2 + 12, (a.y + b.y) / 2 + ((b.y - a.y) * 12) / (b.x - a.x)];
    const was = await zone();
    check((await changes(() => hand.drag(viewer.toScreen(v, ...edge), viewer.toScreen(v, edge[0] + 60, edge[1] - 40), 700))) === 1, 'taken by its outline: one change');
    const moved = await zone();
    check(moved.every((p, i) => near(p.x - was[i].x, 60, tol()) && near(p.y - was[i].y, -40, tol())), 'every corner went the same way');
    v = await viewer.snapshot();
    // Over the opposite side: the outline would cross itself.
    const [c0, , c2] = moved;
    const refused = await changes(() => grab(v.handles.find((h) => h.role === 'vertex' && near(h.x, c0.x, 1e-6) && near(h.y, c0.y, 1e-6)).id, [c2.x + 60, c2.y - 50], 700));
    check(refused === 0 && JSON.stringify(await zone()) === JSON.stringify(moved), 'a corner that would make it cross itself goes back');
    await page.click(tid('viewer-maximise'));

    console.log('annotating');
    const dataset = file('parts');
    const rows = ov('data', 'query', dataset).rows;
    const of = (name) => rows.find((r) => r.name.includes(name)).id;
    const known = (name) => ov('data', 'show', dataset, of(name)).annotations ?? [];
    const stored = () => ov('data', 'info', dataset).revision;
    const storing = async (what, act, count = 1) => {
      const from = stored();
      await act();
      await until(what, () => stored() >= from + count, 20_000);
      await page.pause(250);
      check(stored() === from + count, `${what}: ${count === 1 ? 'one change' : `${count} changes`}`);
    };
    await click('open-data');
    await there('dataset-studio');
    answer(dataset);
    await click('data-open');
    await click('data-tab-samples');
    await has('data-total', '8 of 8');
    const tile = `[data-testid="data-sample"][data-sample="${of('nominal')}"]`;
    await page.waitFor(`document.querySelector('${tile}') !== null`, 'the samples');
    const { x, y } = await page.centre(tile);
    await hand.go({ x, y });
    for (const clickCount of [1, 2]) {
      await page.mouse('mousePressed', x, y, { clickCount });
      await page.mouse('mouseReleased', x, y, { clickCount });
    }
    const canvas = () => page.evaluate(`(() => { const c = ${q('data-canvas')}, r = c.getBoundingClientRect(); return { left: r.left, top: r.top, scale: +c.dataset.scale, x: +c.dataset.x, y: +c.dataset.y, clicked: +c.dataset.clicked }; })()`);
    const ready = async () => {
      try {
        await page.waitFor(`${q('data-canvas')}?.dataset.ready === 'true'`, 'the picture of the sample', 30_000);
      } catch (error) {
        // What the canvas says about it, if anything: the failure stays a failure.
        const said = await page.evaluate(`${q('data-canvas')}?.dataset.problem ?? 'the canvas says no problem'`);
        throw new Error(`${error.message} (${said})`);
      }
    };
    await ready();
    await page.pause(300);
    const on = async ([u, w]) => {
      const c = await canvas();
      return { x: c.left + c.x + u * c.scale, y: c.top + c.y + w * c.scale };
    };
    const shape = async (id) => {
      if (!(await page.evaluate(`${q(`tool-${id}`)} !== null`))) await click('tool-shapes');
      await page.pause(150);
      await click(`tool-${id}`);
    };
    const pixel = 1 / (await canvas()).scale;

    await click('class-screw');
    await shape('std.rectangle');
    await storing('a rectangle', async () => hand.drag(await on([100, 60]), await on([180, 130]), 700));
    const [drawn] = known('nominal');
    check(drawn.class === 'screw' && near(drawn.geometry.value.width, 80, 2 * pixel) && near(drawn.geometry.value.height, 70, 2 * pixel), 'in pixels of the image');
    await key('v', 86, 0, { code: 'KeyV' });
    await storing('its corner', async () => hand.drag(await on([180, 130]), await on([200, 140]), 600));
    await storing('all of it', async () => hand.drag(await on([120, 60 - 10]), await on([170, 80]), 600));
    await storing('five presses of an arrow', async () => {
      for (let i = 0; i < 5; i++) await key('ArrowRight', 39);
    });
    await shape('std.polygon');
    for (const p of [[320, 80], [450, 80], [450, 180]]) await hand.tap(await on(p), 350);
    await hand.go(await on([400, 40]), 450);
    await has('annotate-live', 'crosses itself');
    await shot('picture-7-crossing');
    await hand.tap(await on([400, 40]), 60);
    check((await canvas()).clicked === 3, 'an edge that would cross another is not made');
    await hand.tap(await on([330, 190]), 400);
    await hand.go(await on([320, 80]), 450);
    await has('annotate-live', 'closes it');
    await storing('a polygon, closed at its first corner', async () => hand.tap(await on([320, 80]), 60));
    const polygon = known('nominal').find((a) => a.geometry?.type === 'std.polygon');
    check(polygon.geometry.value.vertices.length === 4, 'with its four corners');
    for (const p of [[500, 300], [560, 300]]) await hand.tap(await on(p), 300);
    await key('Escape', 27);
    check((await canvas()).clicked === 0 && known('nominal').length === 2, 'one given up with Escape leaves nothing');

    await key('2', 50);
    await page.pause(200);
    await click('tool-brush');
    const wide = () => page.evaluate(`Number(${q('brush-radius')}.value)`);
    const thin = await wide();
    await hand.go(await on([200, 300]));
    for (let i = 0; i < 4; i++) {
      await page.evaluate(`${q('data-canvas')}.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, ctrlKey: true, bubbles: true, cancelable: true }))`);
      await page.pause(120);
    }
    check((await wide()) > thin * 2, 'the wheel with Ctrl makes the brush larger');
    await shot('picture-8-brush');
    await storing('three strokes, faster than the answers', async () => {
      for (const w of [300, 320, 340]) {
        hand.at.x = (await on([200, w])).x;
        hand.at.y = (await on([200, w])).y;
        await hand.press();
        await hand.go(await on([380, w]), 260);
        await hand.release();
      }
    }, 3);
    const painted = known('nominal').filter((a) => a.class === 'bead');
    check(painted.length === 1 && painted[0].geometry.type === 'std.mask', 'are one area');
    // What the brush showed is what was painted: the area is as high as the circle and the way between the strokes.
    await page.pause(300);
    const high = await page.evaluate(`(() => {
      const top = ${q('data-canvas')};
      const areas = [...top.parentElement.querySelectorAll('canvas')].filter((c) => c !== top)[1];
      const ratio = areas.width / areas.getBoundingClientRect().width;
      const column = Math.round((+top.dataset.x + 290 * +top.dataset.scale) * ratio);
      const line = areas.getContext('2d').getImageData(column, 0, 1, areas.height).data;
      let n = 0;
      for (let i = 3; i < line.length; i += 4) if (line[i] > 0) n++;
      return n / ratio / +top.dataset.scale;
    })()`);
    const expected = 2 * (await wide()) + 40;
    check(near(high, expected, 2 + 2 * pixel), `the area is as wide as the circle of the brush said (${high.toFixed(1)} and ${expected.toFixed(1)} px)`);
    await key('e', 69, 0, { code: 'KeyE' });
    await storing('erasing', async () => hand.drag(await on([290, 270]), await on([290, 370]), 500));
    const left = JSON.stringify(known('nominal').find((a) => a.class === 'bead').geometry);
    check(left !== JSON.stringify(painted[0].geometry), 'takes from the same area');
    await shot('picture-9-erased');
    await storing('one step back', () => key('z', 90, 2, { code: 'KeyZ' }));
    check(JSON.stringify(known('nominal').find((a) => a.class === 'bead').geometry) === JSON.stringify(painted[0].geometry), 'and the stroke of the eraser is gone');

    console.log('from sample to sample');
    const before2 = stored();
    const name = () => text('annotate-sample');
    const start = await page.evaluate(`Number((${q('data-annotate-view')}.innerText.match(/(\\d+) of 8/) ?? [])[1])`);
    for (let i = 0; i < 3; i++) await key('n', 78, 0, { code: 'KeyN' });
    await until('the third sample from there', () => page.evaluate(`${q('data-annotate-view')}.innerText.includes('${start + 3} of 8')`));
    check((await name()) !== '' && !(await name()).includes('nominal'), 'three presses, three samples further');
    await ready();
    await key('1', 49);
    check((await page.evaluate(`document.querySelector('[data-testid="tool-std.polygon"]')?.getAttribute('aria-pressed') ?? null`)) === 'true', 'the class of shapes has the tool it was drawn with last');
    for (let i = 0; i < 3; i++) {
      await key('p', 80, 0, { code: 'KeyP' });
      await page.pause(250);
    }
    await until('the first one again', async () => (await name()).includes('nominal'));
    check(stored() === before2, 'going about changes nothing');
    await shot('picture-10-back');

    console.log('a shape for another sample');
    // Both pictures are 640 × 480, and nothing says that they show one place.
    await click(`annotation-${drawn.id}`);
    await click('annotation-use');
    await key('n', 78, 0, { code: 'KeyN' });
    await until('the next sample', async () => !(await name()).includes('nominal'));
    await ready();
    const there2 = rows.find((r) => r.name.includes('missing_screw')).id;
    check((await name()).includes('missing_screw'), 'the next sample is another picture of the same size');
    await click('propose-aside');
    await there('shape-question');
    check((await text('shape-problem')) !== '', `it is asked, not assumed: ${await text('shape-problem')}`);
    await shot('picture-11-asked');
    await click('assume-nothing');
    await until('the question to be gone', () => page.evaluate(`${q('shape-question')} === null`));
    check(stored() === before2, 'left, nothing is changed');
    await click('propose-aside');
    await there('shape-question');
    await storing('a shape a person placed', () => click('assume-same_pixels'));
    const [from] = ov('data', 'show', dataset, of('nominal')).annotations.filter((a) => a.id === drawn.id);
    const proposed = ov('data', 'show', dataset, there2).annotations ?? [];
    check(proposed.length === 1 && isDeepStrictEqual(proposed[0].geometry, from.geometry), 'it is there as it was drawn');
    check(proposed[0].state === 'proposed' && JSON.stringify(proposed[0]).includes('same_pixels'), 'as a proposal that says what was assumed');
    await shot('picture-12-proposed');
  },
);
