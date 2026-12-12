#!/usr/bin/env node
// The showcase's PCB inspections (examples/real-world-showcase) as workflows
// a dataset study can run: the image is an input instead of a path, and the
// areas found are also published in the frame of the image. Thresholds are
// the showcase's, chosen on its tuning images only; nothing that decides is
// changed. The showcase's own files are read and never written.
//
//   node scripts/derive-workflows.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { here, ov, work } from './common.mjs';

const showcase = join(here, '..', 'real-world-showcase');
const read = (f) => JSON.parse(readFileSync(join(showcase, f), 'utf8'));
const from = (node, port) => ({ connection: { node, port } });
const node = (type, inputs) => ({ type, type_version: 1, inputs });
const output = (type, n, port, description) => ({ type, description, source: { node: n, port } });
const IMAGE = 'core.image';

/** The same workflow with an input `image` in the place of `load`. */
function onImage(w, name, defaults) {
  w.name = name;
  w.description = `Derived by scripts/derive-workflows.mjs. ${w.description ?? ''}`.trim();
  delete w.nodes.load;
  const swap = (v) => {
    if (Array.isArray(v)) return v.map(swap);
    if (v === null || typeof v !== 'object') return v;
    if (v.connection?.node === 'load') return { input: 'image' };
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, swap(x)]));
  };
  w.nodes = swap(w.nodes);
  delete w.inputs.image_path;
  w.inputs.image = { type: IMAGE, description: 'The image to inspect.' };
  for (const [id, value] of Object.entries(defaults)) w.inputs[id].default = value;
  for (const input of Object.values(w.inputs))
    if (typeof input.default === 'string' && input.default.startsWith('../cache/')) input.default = `../../real-world-showcase/${input.default.slice(3)}`;
  return w;
}
/** Only these outputs, and nothing that was only drawn. */
function publish(w, outputs, without = []) {
  w.outputs = outputs;
  for (const id of without) delete w.nodes[id];
  return w;
}
/** Leaves out the nodes, and then the inputs, variables and subgraphs, that `ends` do not need. */
function prune(w, ends) {
  const kept = new Set();
  const keep = (id) => {
    if (kept.has(id)) return;
    kept.add(id);
    const text = JSON.stringify(w.nodes[id]);
    for (const other of Object.keys(w.nodes)) if (text.includes(`"node":"${other}"`) || new RegExp(`\\$${other}\\b`).test(text)) keep(other);
  };
  ends.forEach(keep);
  const only = (of, text) => Object.fromEntries(Object.entries(of ?? {}).filter(([id]) => new RegExp(`\\b${id}\\b`).test(text)));
  w.nodes = Object.fromEntries(Object.entries(w.nodes).filter(([id]) => kept.has(id)));
  const all = w.subgraphs ?? {};
  let called = only(all, JSON.stringify(w.nodes));
  for (let before = -1; before < Object.keys(called).length; ) {
    before = Object.keys(called).length;
    called = { ...called, ...only(all, JSON.stringify(Object.values(called).map((g) => g.nodes))) };
  }
  w.subgraphs = called;
  const used = JSON.stringify([w.nodes, w.subgraphs]);
  w.variables = only(w.variables, used);
  w.inputs = only(w.inputs, used);
}
const write = (w, name) => {
  const file = join(here, 'workflows', `${name}.ovflow.json`);
  writeFileSync(file, JSON.stringify({ ...w, name: '' }));
  // Through the editor: checked, and written the way it writes.
  const patch = join(work, 'patch.json');
  const operations = [{ op: 'set_metadata', name: w.name, description: w.description }];
  writeFileSync(patch, JSON.stringify({ format: 'openvision.patch', format_version: 1, policy: 'executable', operations }));
  ov(['patch', file, patch, '--json']);
};

{
  const w = onImage(read('pcb-inspection/inspect_pcb.ovflow.json'), 'PCB, classical', {});
  const { inspect_board: board, not_localized: lost } = w.subgraphs;
  board.nodes.nothing = node('std.image.threshold', { image: from('aligned', 'aligned'), threshold: { const: 255 } });
  board.nodes.defects = node('std.optional.unwrap_or', { optional: from('golden', 'defects'), fallback: from('nothing', 'image') });
  board.nodes.on_image = node('std.image.map_frame', { image: from('defects', 'value'), transform: { input: 'pose' } });
  board.outputs.mask = output(IMAGE, 'on_image', 'image', 'Differences, placed on the image.');
  lost.nodes.nothing = node('std.image.threshold', { image: { input: 'gray' }, threshold: { const: 255 } });
  lost.outputs.mask = output(IMAGE, 'nothing', 'image', 'Nothing: the board was not found.');
  publish(
    w,
    {
      outcome: output('core.string', 'inspect', 'outcome', 'good, manual_review, bad or unknown.'),
      mask: output(IMAGE, 'inspect', 'mask', 'What differs from the reference board.'),
      localized: output('core.bool', 'locate', 'found', 'The board was found.'),
      findings: output({ type: 'core.list', args: ['core.string'] }, 'inspect', 'findings', 'Why.'),
    },
    ['board_axes', 'regions_drawn'],
  );
  write(w, 'pcb_classical');
}
for (const [category, title, file] of [['pcb1', 'PCB, learned features only', 'pcb_learned'], ['capsules', 'Capsules, learned features', 'capsules_learned']]) {
  // The thresholds of the showcase's reports, chosen on its tuning images.
  const { thresholds } = read(`reports/results/anomaly-${category}-evaluation.json`);
  const w = onImage(read('anomaly-inspection/inspect_anomalies.ovflow.json'), title, {
    epsilon: thresholds.epsilon,
    image_threshold: thresholds.image,
    pixel_threshold: thresholds.pixel,
    mean_path: `../cache/statistics/${category}/mean.ovtensor.json`,
    std_path: `../cache/statistics/${category}/std.ovtensor.json`,
  });
  publish(
    w,
    {
      outcome: output('core.string', 'outcome', 'result', 'good, manual_review or bad.'),
      score: output('core.float', 'decode', 'raw_score', 'Higher: more unlike the good boards.'),
      mask: output(IMAGE, 'decode', 'mask', 'Cells unlike the good boards.'),
    },
    ['heatmap', 'outlines', 'regions', 'labels', 'map_source', 'source_size', 'source_pixels'],
  );
  write(w, file);
  if (category !== 'pcb1') continue;
  // One vector for a picture: the mean of every feature over the cells.
  const v = JSON.parse(JSON.stringify(w));
  v.name = 'Features of a picture';
  v.description = 'Derived by scripts/derive-workflows.mjs: the mean of each of the 384 features over the picture, to compare pictures with. It judges nothing.';
  v.nodes.vector = node('std.tensor.reduce', { tensor: from('features', 'features'), reduction: { const: 'mean' }, axes: { const: [0, 2, 3] } });
  v.nodes.embedding = node('ai.embedding.from_tensor', { tensor: from('vector', 'tensor'), model: { const: 'squeezenet_features 1.0.0' } });
  publish(v, { embedding: output('ai.embedding', 'embedding', 'embedding', '384 numbers: what the network sees in the picture as a whole.') });
  prune(v, ['embedding']);
  write(v, 'picture_features');
}
{
  const w = onImage(read('hybrid-inspection/inspect_hybrid.ovflow.json'), 'PCB, aligned and then learned features', {});
  const { inspect_aligned: board, not_localized: lost } = w.subgraphs;
  board.nodes.on_image = node('std.image.map_frame', { image: from('decode', 'mask'), transform: { input: 'pose' } });
  board.outputs.placed = output(IMAGE, 'on_image', 'image', 'Anomalous cells, placed on the image.');
  lost.nodes.nothing = node('std.image.threshold', { image: from('gray', 'image'), threshold: { const: 255 } });
  lost.outputs.placed = output(IMAGE, 'nothing', 'image', 'Nothing: the board was not found.');
  // As in the showcase: a board that was not found ranks as most anomalous.
  w.nodes.rank = node('std.value.identity', { value: { expression: 'if $locate.found then $inspect.score else 1000.0' } });
  publish(
    w,
    {
      outcome: output('core.string', 'inspect', 'outcome', 'good, manual_review, bad or unknown.'),
      score: output('core.float', 'rank', 'result', 'Higher: more unlike the good boards; 1000: not found.'),
      mask: output(IMAGE, 'inspect', 'placed', 'What is unlike the good boards.'),
      localized: output('core.bool', 'locate', 'found', 'The board was found.'),
    },
    ['heatmap', 'outlines'],
  );
  write(w, 'pcb_hybrid');
  // How the board lies: an attribute of the picture, no evidence of a defect.
  const o = JSON.parse(JSON.stringify(w));
  o.name = 'How the board lies';
  o.description = 'Derived by scripts/derive-workflows.mjs: the localisation of the showcase alone. `upside_down` and `not_found` say nothing about a defect.';
  o.subgraphs = { locate_board: o.subgraphs.locate_board };
  o.inputs = Object.fromEntries(['image', 'min_score', 'pattern_path'].map((k) => [k, o.inputs[k]]));
  o.nodes = Object.fromEntries(['gray', 'pattern', 'locate', 'pose'].map((k) => [k, o.nodes[k]]));
  o.nodes.fields = node('std.transform2d.fields', { value: from('pose', 'value') });
  o.nodes.degrees = node('std.angle.to_number', { value: from('fields', 'angle'), unit: { const: 'deg' } });
  o.nodes.lies = node('std.value.identity', {
    value: { expression: 'if not $locate.found then "not_found" else if $degrees.number > 90.0 or $degrees.number < -90.0 then "upside_down" else "upright"' },
  });
  publish(o, { orientation: output('core.string', 'lies', 'result', 'upright, upside_down or not_found.') });
  write(o, 'board_orientation');
}
{
  const w = onImage(read('multi-component/inspect_capsules.ovflow.json'), 'Find capsules', {});
  publish(w, { capsules: output({ type: 'core.list', args: ['std.blob'] }, 'components', 'blobs', 'Everything that stands out from the background, touching capsules separated.') });
  prune(w, ['components']);
  write(w, 'capsules_classical');
}
{
  // The part inspection of examples/calibration, for one hole. Nodes no
  // output needs are left out.
  const source = readFileSync(join(here, '../calibration/part_inspection.ovflow.json'), 'utf8');
  const w = JSON.parse(source);
  const { image: load, ...others } = w.nodes;
  w.nodes = { ...JSON.parse(JSON.stringify(others).replaceAll('"node":"image"', '"node":"load"')), load };
  onImage(w, 'The hole of 10 mm', { calibration_path: '../../calibration/bench.ovcalib.json' });
  w.nodes.taught.inputs.path = { const: '../../calibration/part_good.png' };
  publish(w, {
    hole: output('calib.length_result', 'hole_a', 'measurement', 'The diameter in millimetres with its uncertainty.'),
    outcome: output('calib.outcome', 'judge_a', 'outcome', '10 ± 0.2 mm, the uncertainty considered.'),
  });
  w.nodes.judge_a.inputs.lower = { const: { value: 9.8, unit: 'mm' } };
  w.nodes.judge_a.inputs.upper = { const: { value: 10.2, unit: 'mm' } };
  prune(w, ['hole_a', 'judge_a']);
  write(w, 'hole_diameter');
}
