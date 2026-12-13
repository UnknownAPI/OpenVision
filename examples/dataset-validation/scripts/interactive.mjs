#!/usr/bin/env node
// Interactive segmentation with a trained model: MobileSAM as an assistant
// for annotation, driven through `ov-mcp` in one process, as an agent or the
// editor's backend would. The pictures are VisA's, nothing is tuned on them.
//
//   node fixtures/pretrained/fetch.mjs mobilesam
//   node examples/dataset-validation/scripts/interactive.mjs
//
// What is checked: that prompts arrive where they were set, that the image is
// encoded once, that another image is never answered with an earlier one, and
// that a suggestion stays a proposal. What is measured: overlaps with VisA's
// own defect masks where the prompt asks for the same thing, and with a plain
// brightness threshold where the object is separated by it (a check of
// geometry, not ground truth). The last step confirms a proposal as a
// "person": a script did it, so it verifies the protocol and is no review.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { McpClient } from '../../real-world-showcase/scripts/mcp-client.mjs';
import { OV, ask, record, root, visa, work } from './common.mjs';
import { readPng, writePng } from './png.mjs';

const server = process.env.OV_MCP ?? join(dirname(OV), process.platform === 'win32' ? 'ov-mcp.exe' : 'ov-mcp');
for (const f of [server, visa, join(root, 'fixtures/pretrained/cache/mobilesam')]) if (!existsSync(f)) throw new Error(`${f} is missing`);
const folder = join(work, 'interactive');
rmSync(folder, { recursive: true, force: true });
mkdirSync(join(folder, 'pictures'), { recursive: true });
const pictures = {
  candle: 'candle/Data/Images/Normal/0000.JPG',
  capsules: 'capsules/Data/Images/Normal/000.JPG',
  macaroni: 'macaroni1/Data/Images/Normal/0000.JPG',
  pcb: 'pcb1/Data/Images/Normal/0000.JPG',
  pcb_defect: 'pcb1/Data/Images/Anomaly/043.JPG',
  capsule_defect: 'capsules/Data/Images/Anomaly/057.JPG',
};
for (const [name, file] of Object.entries(pictures)) cpSync(join(visa, file), join(folder, 'pictures', `${name}.jpg`));

const round = (v, digits = 4) => Number(v.toPrecision(digits));
const dataset = join(folder, 'set');
const start = () => McpClient.start(server, ['--root', root, '--profile', 'write']);
let mcp = await start();
const call = async (tool, request) => (await mcp.call(tool, { dataset, request })).answer;
await call('data_change', { op: 'create', name: 'Interactive segmentation' });
await call('data_change', { op: 'import', source: join(folder, 'pictures') });
await call('data_change', {
  op: 'edit',
  edit: { edit: 'set_schema', schema: { version: 1, classes: [{ id: 'part', name: 'Part', role: 'region', types: ['std.mask'] }] } },
});
const page = await call('data_ask', { op: 'page', limit: 50 });
const id = Object.fromEntries(page.rows.map((r) => [r.name, r.id]));
assert.equal(Object.keys(id).length, 6, JSON.stringify(page).slice(0, 800));
const images = {};
for (const name of Object.keys(pictures)) {
  const seen = await mcp.call('data_image', { dataset, sample: id[name], max_dimension: 1024 });
  images[name] = { ...readPng(Buffer.from(mcp.lastImages[0], 'base64')), step: seen.step, full: [seen.source_width, seen.source_height] };
}

const workflow = {
  path: join(root, 'fixtures/pretrained/workflows/segment_mobilesam.ovflow.json'),
  setup: {
    inputs: {
      image: { from: 'image' }, positive: { from: 'positive_points' }, negative: { from: 'negative_points' },
      box: { from: 'box' }, mask: { from: 'mask' },
    },
  },
};
const assist = (name, prompts) =>
  call('data_run', {
    op: 'assist', workflow,
    request: { sample: id[name], prompts, rules: [{ output: 'mask', becomes: { as: 'annotations', class: 'part' } }] },
  });

/** The run lengths of `std.mask`: signed numbers of 5-bit digits. */
function runs(text) {
  const out = [];
  let value = 0;
  let scale = 1;
  for (const c of text) {
    const digit = c.charCodeAt(0) - 48;
    value += (digit & 31) * scale;
    scale *= 32;
    if (digit & 32) continue;
    out.push(digit & 16 ? value - scale : value);
    value = 0;
    scale = 1;
  }
  return out;
}
/** The suggested mask as one byte per pixel of the whole image. */
function pixels(answer, [width, height]) {
  assert.deepEqual(answer.problems, []);
  const out = new Uint8Array(width * height);
  if (!answer.annotations.length) return out;
  const mask = answer.annotations[0].geometry.value;
  let at = 0;
  runs(mask.runs).forEach((length, i) => {
    if (i % 2)
      for (let k = at; k < at + length; k++) {
        const x = (k % mask.width) + mask.x;
        const y = Math.floor(k / mask.width) + mask.y;
        out[y * width + x] = 1;
      }
    at += length;
  });
  return out;
}
const area = (m) => m.reduce((s, v) => s + v, 0);
function iou(a, b) {
  let both = 0;
  let any = 0;
  for (let i = 0; i < a.length; i++) {
    both += a[i] & b[i];
    any += a[i] | b[i];
  }
  return any ? both / any : 1;
}
/** The 4-connected pixels of `inside` around a place. */
function flood(inside, width, height, [x, y]) {
  const out = new Uint8Array(width * height);
  const stack = [y * width + x];
  while (stack.length) {
    const i = stack.pop();
    if (out[i] || !inside(i)) continue;
    out[i] = 1;
    if (i % width) stack.push(i - 1);
    if ((i + 1) % width) stack.push(i + 1);
    if (i >= width) stack.push(i - width);
    if (i < width * (height - 1)) stack.push(i + width);
  }
  return out;
}
/** Regions of unset pixels that do not reach the border, of at least 20. */
function holes(m, width, height) {
  const seen = new Uint8Array(m);
  let count = 0;
  for (let i = 0; i < m.length; i++) {
    if (seen[i]) continue;
    const region = flood((k) => !seen[k], width, height, [i % width, Math.floor(i / width)]);
    let border = false;
    let size = 0;
    for (let k = 0; k < m.length; k++)
      if (region[k]) {
        seen[k] = 1;
        size++;
        const x = k % width;
        border ||= x === 0 || x === width - 1 || k < width || k >= width * (height - 1);
      }
    if (!border && size >= 20) count++;
  }
  return count;
}
function draw(file, name, mask, prompts) {
  const { width, height, channels, data, step, full } = images[name];
  const out = new Uint8Array(width * height * 3);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      const on = mask[Math.min(full[1] - 1, y * step) * full[0] + Math.min(full[0] - 1, x * step)];
      for (let c = 0; c < 3; c++) {
        const v = data[i * channels + Math.min(c, channels - 1)];
        out[i * 3 + c] = on ? v * 0.5 + [255, 0, 200][c] * 0.5 : v;
      }
    }
  const dot = ([x, y], colour) => {
    for (let dy = -5; dy <= 5; dy++)
      for (let dx = -5; dx <= 5; dx++) {
        const [u, v] = [Math.round(x / step) + dx, Math.round(y / step) + dy];
        if (dx * dx + dy * dy <= 25 && u >= 0 && v >= 0 && u < width && v < height) out.set(colour, (v * width + u) * 3);
      }
  };
  (prompts.positive ?? []).forEach((p) => dot(p, [0, 255, 0]));
  (prompts.negative ?? []).forEach((p) => dot(p, [255, 0, 0]));
  (prompts.corners ?? []).forEach((p) => dot(p, [255, 255, 0]));
  writeFileSync(join(folder, `${file}.png`), writePng(width, height, out));
}

const results = [];
/** Runs one prompt and notes what came of it. */
async function segment(step, name, prompts, checks = {}) {
  const began = performance.now();
  const answer = await assist(name, prompts);
  const ms = performance.now() - began;
  const [w, h] = images[name].full;
  const mask = pixels(answer, [w, h]);
  const { mask: before, ...shown } = prompts;
  draw(step, name, mask, prompts);
  const at = ([x, y]) => mask[Math.floor(y) * w + Math.floor(x)] === 1;
  const found = {
    step, picture: pictures[name], prompts: { ...shown, ...(before ? { mask: 'the previous suggestion' } : {}) },
    area: area(mask), holes: holes(mask, w, h),
    positive_inside: (prompts.positive ?? []).every(at), negative_outside: !(prompts.negative ?? []).some(at),
    run_ms: Math.round(answer.duration_ms), answered_after_ms: Math.round(ms),
  };
  for (const [key, of] of Object.entries(checks)) found[key] = round(iou(mask, typeof of === 'function' ? of(w, h) : of));
  results.push(found);
  console.log(JSON.stringify(found));
  return { mask, geometry: answer.annotations[0]?.geometry, annotation: answer.annotations[0], found };
}
const masks = (file, value) => {
  const png = readPng(readFileSync(join(visa, file)));
  return Uint8Array.from({ length: png.width * png.height }, (_, i) => (value ? +(png.data[i * png.channels] === value) : +(png.data[i * png.channels] > 0)));
};


/** A check of geometry, by hand: the connected pixels brighter than a level. */
const brighter = (name, place, level) => (w, h) => {
  const { step, data, channels, width, height } = images[name];
  const small = flood((i) => data[i * channels] + data[i * channels + 1] + data[i * channels + 2] > level * 3, width, height, place.map((v) => Math.round(v / step)));
  return Uint8Array.from({ length: w * h }, (_, i) => small[Math.min(height - 1, Math.floor(Math.floor(i / w) / step)) * width + Math.min(width - 1, Math.floor((i % w) / step))]);
};

// 1. A part that stands apart.
const candle = await segment('separated', 'candle', { positive: [[250, 180]] }, { brighter_than_100: brighter('candle', [250, 180], 100) });
await segment('separated_on_the_wick', 'candle', { positive: [[343, 330]] }, { same_as_before: candle.mask });
// 2. One of many, 3. two that all but touch.
await segment('adjacent', 'capsules', { positive: [[510, 465]] });
const upper = await segment('touching_upper', 'capsules', { positive: [[930, 145]] });
await segment('touching_lower', 'capsules', { positive: [[1020, 330]] }, { overlap_with_upper: upper.mask });
// 4. Holes: the ring around a transducer, and the board with its bores.
const disc = await segment('ring_first', 'pcb', { positive: [[238, 560]] });
await segment('ring_hole', 'pcb', { positive: [[238, 560], [553, 575]], negative: [[395, 580]], mask: disc.geometry });
// 5. No clear edge: the shadow of a part.
await segment('ambiguous_shadow', 'macaroni', { positive: [[330, 360]] });
await segment('macaroni', 'macaroni', { positive: [[500, 330]] });
// 6. A negative point takes a region away, 7. step by step.
const board = await segment('board', 'pcb', { corners: [[188, 318], [1143, 738]] });
const without = await segment('board_without_sensor', 'pcb', { positive: [[640, 540], [400, 570]], negative: [[945, 560]] });
const refined = await segment('board_refined', 'pcb', { positive: [[640, 540], [400, 570]], negative: [[945, 560], [1112, 350]], mask: without.geometry }, { before: without.mask });
assert.ok(area(without.mask) < 0.8 * area(board.mask), 'the negative point took nothing away');
// Against the masks of VisA's authors.
await segment('melted_capsule', 'capsule_defect', { corners: [[324, 141], [501, 368]] }, { visa: masks('capsules/Data/Masks/Anomaly/057.png') });
await segment('transducer_left', 'pcb_defect', { positive: [[405, 535]] });
await segment('both_transducers_by_box', 'pcb_defect', { corners: [[239, 361], [1133, 717]] }, { visa: masks('pcb1/Data/Masks/Anomaly/043.png') });

// Another picture is never answered with an earlier one, and the same
// question gets the same answer, whether the picture was encoded anew or not.
const digest = (m) => createHash('sha256').update(m).digest('hex').slice(0, 16);
const alone = {};
for (const name of ['candle', 'capsules', 'pcb']) alone[name] = digest(pixels(await assist(name, { positive: [[510, 465]] }), images[name].full));
const switching = [];
for (const name of ['pcb', 'candle', 'capsules', 'pcb', 'capsules', 'candle', 'macaroni', 'pcb_defect', 'capsule_defect', 'candle']) {
  const answer = await assist(name, { positive: [[510, 465]] });
  const same = alone[name] === undefined || digest(pixels(answer, images[name].full)) === alone[name];
  switching.push({ picture: name, ms: Math.round(answer.duration_ms), same });
  assert.ok(same, `${name}: another mask than before`);
}
// Both at once: neither may get the other's picture.
const together = await Promise.all(['candle', 'capsules', 'pcb', 'candle'].map(async (name) => digest(pixels(await assist(name, { positive: [[510, 465]] }), images[name].full)) === alone[name]));
assert.deepEqual(together, [true, true, true, true]);

/** Megabytes the server holds in memory. */
const memory = () =>
  process.platform === 'win32'
    ? Number(execFileSync('tasklist', ['/FI', `PID eq ${mcp.child.pid}`, '/FO', 'CSV', '/NH'], { encoding: 'utf8' }).split('","').pop().replace(/\D/g, '')) / 1024
    : Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${mcp.child.pid}/status`, 'utf8'))[1]) / 1024;

// How long an answer takes once the picture is known.
const later = [];
for (let i = 0; i < 20; i++) later.push((await assist('pcb', { positive: [[300 + i * 30, 540]] })).duration_ms);
later.sort((a, b) => a - b);
const afterMany = memory();
await mcp.close();
mcp = await start();
const idle = memory();
const cold = (await assist('pcb', { positive: [[640, 540]] })).duration_ms;
const one = memory();
const warm = (await assist('candle', { positive: [[640, 540]] })).duration_ms;

// An agent stores a suggestion: it stays a proposal, and no tool of the
// agent makes it more.
await call('data_change', { op: 'edit', edit: { edit: 'annotate', sample: id.pcb, annotations: [refined.annotation] } });
const refused = await call('data_change', { op: 'edit', edit: { edit: 'review_proposals', samples: [id.pcb], state: 'accepted' } }).then(() => 'accepted', (e) => e.code);
assert.equal(refused, 'person-required');
await mcp.close();
mcp = await start();
const reopened = (await call('data_ask', { op: 'sample', sample: id.pcb })).annotations;
assert.equal(reopened.length, 1);
assert.equal(reopened[0].state, 'proposed');
assert.deepEqual(reopened[0].geometry, refined.geometry, 'another mask after reopening');
const provenance = reopened[0].provenance;
await mcp.close();
// The protocol of a person's decision, carried out by a script.
ask(dataset, { op: 'edit', edit: { edit: 'review_proposals', samples: [id.pcb], state: 'accepted' } }, { by: 'a script standing in for a person' });
const decided = ask(dataset, { op: 'sample', sample: id.pcb }).annotations[0];
assert.equal(decided.state, 'accepted');
assert.deepEqual(decided.geometry, refined.geometry);

record('interactive', {
  about: 'MobileSAM as an assistant for annotation on pictures of VisA (CC BY 4.0), through ov-mcp. Overlaps with the masks of VisA\'s authors (visa) are against an independent reference; brighter_than_100 is a check of geometry against a threshold; the other figures are descriptions. No person reviewed these masks.',
  steps: results,
  switching,
  asked_at_once: 'four questions about three pictures at once: each got the mask of its own picture',
  latency_ms: {
    first_after_start: Math.round(cold), another_picture: Math.round(warm),
    known_picture: { median: Math.round((later[9] + later[10]) / 2), slowest_of_20: Math.round(later[19]) },
    with: 'ONNX Runtime on the CPU, release build, one machine; the first answer also reads the models and makes their sessions',
  },
  memory_mb: { before_the_first_question: Math.round(idle), after_one_picture: Math.round(one), after_six_pictures: Math.round(afterMany) },
  proposal: {
    stored_by_the_agent: 'proposed', accepting_as_the_agent: refused, after_reopening: 'the same mask, still proposed',
    accepted: 'by a script with the name of a person: the protocol was checked, nobody looked at the mask',
    provenance: { source: reopened[0].source, resources: provenance?.resources?.map(({ kind, name, checksum }) => ({ kind, name, checksum })), configuration: provenance?.configuration },
  },
});
