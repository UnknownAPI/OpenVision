// The workflows the performance of OpenVision is measured with. Real pictures
// come from the showcase and the training examples and are not in the
// repository: a workload whose files are missing is left out and named.
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const here = dirname(fileURLToPath(import.meta.url));
export const repo = resolve(here, '../..');
export const cache = join(here, 'cache');
const example = (...p) => join(repo, 'examples', ...p);
const showcase = example('real-world-showcase');
const visa = (category, file) => join(showcase, 'cache/visa/extracted', category, 'Data/Images', file);
const json = (path) => JSON.parse(readFileSync(path, 'utf8'));
const write = (name, value) => {
  mkdirSync(cache, { recursive: true });
  const path = join(cache, name);
  const bytes = Buffer.isBuffer(value) ? value : Buffer.from(typeof value === 'string' ? value : JSON.stringify(value, null, 1));
  // A file written a moment ago is not used again by the engine: leave those
  // that are right alone.
  if (!existsSync(path) || !readFileSync(path).equals(bytes)) writeFileSync(path, bytes);
  return path;
};
export const sizes = { '640x480': [640, 480], '1920x1200': [1920, 1200], '4096x3000': [4096, 3000] };

function pgm(path) {
  const bytes = readFileSync(path);
  const header = /^P5\s+(\d+)\s+(\d+)\s+255\s/.exec(bytes.subarray(0, 40).toString('latin1'));
  return { width: +header[1], height: +header[2], data: bytes.subarray(header[0].length) };
}
function canvas(name, [width, height], paint, background) {
  const data = Buffer.alloc(width * height, background);
  paint(data, width, height);
  return write(name, Buffer.concat([Buffer.from(`P5\n${width} ${height}\n255\n`), data]));
}
/** A picture of an example in the middle of a larger, empty one. */
function centred(source, size, name) {
  const part = pgm(source);
  if (part.width === size[0] && part.height === size[1]) return source;
  return canvas(name, size, (data, width, height) => {
    const [x0, y0] = [(width - part.width) >> 1, (height - part.height) >> 1];
    for (let y = 0; y < part.height; y++) part.data.copy(data, (y0 + y) * width + x0, y * part.width, (y + 1) * part.width);
  }, part.data[0]);
}
/** Plates of 60 x 30 px with a hole, `columns` by `rows` over the picture. */
const plates = (size, columns, rows) => canvas(`plates-${size.join('x')}-${columns}x${rows}.pgm`, size, (data, width, height) => {
  for (let r = 0; r < rows; r++) for (let c = 0; c < columns; c++) {
    const [x0, y0] = [((c + 0.5) * width / columns - 30) | 0, ((r + 0.5) * height / rows - 15) | 0];
    for (let y = 0; y < 30; y++) for (let x = 0; x < 60; x++) {
      if ((x - 29.5) ** 2 + (y - 14.5) ** 2 > 16) data[(y0 + y) * width + x0 + x] = 200;
    }
  }
}, 40);
/** The same inspection for more components than the example allows. */
function components(limit) {
  const workflow = json(example('multi-component/multi_component.ovflow.json'));
  for (const node of Object.values(workflow.nodes)) if (node.max_iterations) node.max_iterations = limit;
  for (const node of Object.values(workflow.nodes)) for (const v of Object.values(node)) if (v?.max_iterations) v.max_iterations = limit;
  return write(`components-${limit}.ovflow.json`, workflow);
}

const value = (type, inputs) => ({ type, type_version: 1, inputs });
const constant = (c) => ({ const: c });
const from = (node, port) => ({ connection: { node, port } });
/** `count` additions in `lanes` independent chains: what the engine itself costs. */
function additions(count, lanes) {
  const nodes = {};
  for (let i = 0; i < count; i++) nodes[`n${i}`] = value('std.math.add', { a: i < lanes ? { input: 'x' } : from(`n${i - lanes}`, 'result'), b: constant(1) });
  return write(`additions-${count}-${lanes}.ovflow.json`, {
    format: 'openvision.workflow', format_version: 5, name: `${count} additions`,
    inputs: { x: { type: 'core.float', default: 0 } },
    outputs: { last: { type: 'core.float', source: { node: `n${count - 1}`, port: 'result' } } },
    nodes,
  });
}
/** Independent filters of one picture: what can run at the same time. */
function branches(count) {
  const nodes = { load: value('std.image.load', { path: { input: 'image_path' } }) };
  const outputs = {};
  for (let i = 0; i < count; i++) {
    nodes[`blur${i}`] = value('std.image.resize', { image: from('load', 'image'), width: constant(900 + 10 * i), height: constant(700 + 10 * i) });
    nodes[`threshold${i}`] = value('std.image.threshold', { image: from(`blur${i}`, 'image'), threshold: constant(100 + i) });
    nodes[`count${i}`] = value('std.image.count_nonzero', { image: from(`threshold${i}`, 'image') });
    outputs[`count${i}`] = { type: 'core.int', source: { node: `count${i}`, port: 'count' } };
  }
  return write(`branches-${count}.ovflow.json`, { format: 'openvision.workflow', format_version: 5, name: `${count} independent branches`, inputs: { image_path: { type: 'core.string' } }, outputs, nodes });
}

const trained = (set, file) => {
  const folder = example('model-training/cache', set, 'experiments/models');
  if (!existsSync(folder)) return null;
  for (const model of readdirSync(folder)) {
    const found = readdirSync(join(folder, model)).find((name) => (file ? name === file : /\.ov(flow|wf)\.json$/.test(name) && !/measure|whole|from-/.test(name)));
    if (found) return join(folder, model, found);
  }
  return null;
};
const statistics = (set) => Object.fromEntries(['mean', 'std'].map((of) => [`${of}_path`, join(showcase, `cache/statistics/${set}/${of}.ovtensor.json`)]));

/** `kind` says what a workload is for; `files` have to be there. */
export function workloads() {
  const list = [];
  const add = (name, kind, workflow, inputs = {}, files = []) => list.push({ name, kind, workflow, inputs, files });
  for (const [size, wh] of Object.entries(sizes)) {
    const part = example('industrial-inspection/nominal.pgm');
    add(`industrial inspection ${size}`, 'localisation, calipers, fits, surface, code', example('industrial-inspection/industrial_inspection.ovflow.json'), { image_path: centred(part, wh, `part-${size}.pgm`) });
    add(`multiple components ${size}`, 'segmentation, contours, a function per component', example('multi-component/multi_component.ovflow.json'), { image_path: plates(wh, wh[0] < 1000 ? 6 : 10, wh[0] < 1000 ? 5 : 6) });
  }
  add('1000 components 4096x3000', 'much geometry, a function per component', components(2000), { image_path: plates(sizes['4096x3000'], 40, 25) });
  add('precision measurement', 'calipers, line, circle and ellipse fits', example('precision-measurement/precision_measurement.ovflow.json'));
  add('edge localization', 'pattern by edges, fixture, calipers', example('industrial-localization/edge_localization.ovflow.json'));
  add('calibrated measurement', 'calibration, lens, physical units', example('calibration/part_inspection.ovflow.json'));
  add('raster overlays', 'masks and fields', example('raster-overlays/raster_overlays.ovflow.json'));
  add('nested functions', 'functions, branches and loops without pictures', example('component-inspection/component_inspection.ovflow.json'));
  const board = visa('pcb1', 'Normal/0000.JPG');
  add('PCB, classical', 'pattern at any angle, golden comparison', join(showcase, 'pcb-inspection/inspect_pcb.ovflow.json'), { image_path: board });
  add('PCB, fixed statistics', 'network, anomaly map', join(showcase, 'anomaly-inspection/inspect_anomalies.ovflow.json'), { image_path: board, ...statistics('pcb1') });
  add('PCB, hybrid with fixed statistics', 'pattern, alignment, network, blobs', join(showcase, 'hybrid-inspection/inspect_hybrid.ovflow.json'), { image_path: board });
  add('PCB, trained hybrid', 'pattern, alignment, trained PaDiM', trained('aligned-pcb1', 'whole.ovflow.json'), { image_path: board });
  add('candle, trained anomaly model', 'trained model alone', trained('anomaly-candle'), { image_path: visa('candle', 'Normal/0000.JPG') });
  add('capsules', 'watershed, a function per capsule', join(showcase, 'multi-component/inspect_capsules.ovflow.json'), { image_path: visa('capsules', 'Normal/000.JPG') });
  add('surface of macaroni', 'background, surface inspection', join(showcase, 'surface-inspection/inspect_surface.ovflow.json'), { image_path: visa('macaroni1', 'Normal/0000.JPG') });
  add('marking of a board', 'pattern, OCR', join(showcase, 'identification/read_board_marking.ovflow.json'), { image_path: visa('pcb1', 'Anomaly/039.JPG') });
  add('1000 additions in 10 chains', 'the engine alone', additions(1000, 10));
  add('8 independent branches 4096x3000', 'work that can run at the same time', branches(8), { image_path: centred(example('industrial-inspection/nominal.pgm'), sizes['4096x3000'], 'part-4096x3000.pgm') });
  return list.map((w) => {
    const missing = [w.workflow, ...Object.values(w.inputs), ...w.files].filter((p) => p === null || (typeof p === 'string' && /[\\/]/.test(p) && !existsSync(p)));
    return { ...w, missing };
  });
}
export { json };
