// Demonstration B: a detector of the components of a board, which the
// general detector of the showcase does not know.
//
// Nobody has drawn boxes of VisA's components, so none are claimed: a
// classical workflow says where they are on good boards, as proposals with a
// score, and the detector learns from them as *weak labels*. What it is
// worth is judged with something else:
//   - where it agrees with the classical workflow on good boards it never
//     saw. That is agreement of two methods, not accuracy;
//   - what VisA's people marked as missing. That is ground truth;
//   - whether the positions it finds are good enough for a fixture in which
//     classical calipers fit the rims of the two transducers.
//
//   node components.mjs
import { execFileSync } from 'node:child_process';
import { join, resolve } from 'node:path';
import { exported, here, json, keep, ov, OV, plain, python, ran, results, save, say, train, variations, visa, visaDataset, visaParts } from './lib.mjs';
import { c, e, inp, k, list, opt, Workflow } from '../real-world-showcase/scripts/wf.mjs';
import { locateBoard } from '../real-world-showcase/scripts/library.mjs';

const category = 'pcb1';
const { good, defective, held } = visaParts(category);
const as = (p, list) => list.map((sample) => ({ category, sample, part: p }));
const classes = ['transducer', 'crystal', 'pin'];
const there = keep && json_of('components-pcb1');
const dataset = visaDataset('components-pcb1', [...as('train', good.slice(0, 160)), ...as('validation', good.slice(160, 190)), ...as('test', [...defective, ...held])], { masks: true, freeze: false, classes: classes.map((id) => ({ id, name: id, role: 'object' })) });
if (!there) {
  const rules = classes.flatMap((id) => ['--rule', JSON.stringify({ output: id, becomes: { as: 'annotations', class: id } })]);
  const proposed = ov('data', 'propose', dataset, join(here, 'propose_components.ovflow.json'), ...rules, '--where', JSON.stringify({ is: 'partition', partition: 'train' }), '--by', 'classical workflow');
  say('proposed', proposed.applied.annotations.length);
  ov('data', 'freeze', dataset, '-m', 'proposed by a classical workflow', '--allow-errors', '--by', 'demonstration');
}
function json_of(name) {
  try {
    return json(join(here, 'cache', name, 'dataset.ovset.json'));
  } catch {
    return null;
  }
}
const trained = train(dataset, 'detection', 'openvision.torch.detector', {
  // VisA photographed the boards either way up, and the good ones mostly one
  // way: what learned only that way misses a fifth of the parts on the others.
  ...variations(180),
  name: 'Components, any way up',
  'data.trust.weak': { minimum_score: 0.3, weight: 1 },
  'data.validation': null,
  'data.classes': { defect: null },
  'parameters.epochs': 24,
  'parameters.width': 24,
  'parameters.batch_size': 6,
  'picture.width': 512,
  'picture.height': 384,
});
const model = exported(dataset, trained.id);
const folder = join(dataset, model.workflow, '..');

// 1. What both say of every board held back, good or not.
const boards = [...held, ...defective].map((s) => ({ ...s, image: join(visa, category, s.path) }));
const classical = json(join(here, 'propose_components.ovflow.json'));
for (const inputs of Object.values(classical.nodes).map((n) => n.inputs ?? {})) for (const [port, from] of Object.entries(inputs)) if (from.input === 'image') inputs[port] = { connection: { node: 'load', port: 'image' } };
delete classical.inputs.image;
classical.inputs.image_path = { type: 'core.string' };
classical.inputs.pattern_path.default = resolve(here, classical.inputs.pattern_path.default).replaceAll('\\', '/');
classical.nodes.load = { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } };
const places = (await ran(boards, save(join(folder, 'expected.ovflow.json'), classical))).map((o) => o && classes.flatMap((id) => plain(o[id]).map((d) => ({ class: id, ...d.rectangle, angle: d.rectangle.angle?.value ?? d.rectangle.angle }))));
const finds = (await ran(boards, join(dataset, model.workflow))).map((o) => o && plain(o.detections).filter((d) => d.score >= 0.5));
save(join(folder, 'seen.json'), { places, finds });

// 2. Which of the expected places are marked as missing by VisA (value 4 of
// its masks: the same in every picture with that label only).
const shares = JSON.parse(execFileSync(python, [join(here, 'marked.py')], { input: JSON.stringify(boards.map((b, i) => ({ mask: b.metadata.ground_truth_mask ? join(visa, category, b.metadata.ground_truth_mask) : null, places: places[i] ?? [] }))), encoding: 'utf8', maxBuffer: 1 << 28 }));
const count = { agreement: { boards: 0, expected: 0, found: 0, other: 0, distance: [], size: [] }, missing: { not_reported: 0, reported_anyway: 0 }, beside: { found: 0, not_found: 0 }, unclear: 0, not_located: 0 };
const missed = [];
boards.forEach((board, i) => {
  if (!places[i]?.length) {
    count.not_located += 1;
    return;
  }
  const free = [...finds[i]];
  const matched = places[i].map((p) => {
    const near = free.map((d, at) => ({ at, d, far: Math.hypot(d.center.x - p.center.x, d.center.y - p.center.y) })).filter(({ d, far }) => d.label === p.class && far <= Math.min(p.width, p.height) / 2).sort((a, b) => a.far - b.far)[0];
    if (near) free.splice(near.at, 1);
    return near;
  });
  if (board.expected === 'good') {
    const a = count.agreement;
    a.boards += 1;
    a.expected += places[i].length;
    a.found += matched.filter(Boolean).length;
    a.other += free.length;
    a.distance.push(...matched.filter(Boolean).map((m) => m.far));
    return;
  }
  places[i].forEach((p, n) => {
    const { missing, marked } = shares[i][n];
    if (missing >= 0.5) {
      count.missing[matched[n] ? 'reported_anyway' : 'not_reported'] += 1;
      if (matched[n]) missed.push({ board: board.metadata.visa_id, component: p.class, score: matched[n].d.score });
    } else if (marked > 0.02) count.unclear += 1;
    else count.beside[matched[n] ? 'found' : 'not_found'] += 1;
  });
});
const sorted = count.agreement.distance.sort((a, b) => a - b);
count.agreement.distance = { median: sorted[sorted.length >> 1], p95: sorted[Math.floor(sorted.length * 0.95)], largest: sorted.at(-1) };
delete count.agreement.size;
say(JSON.stringify(count));

// 3. The detector holds the calipers: from the transducers and the crystal
// comes a frame, in it the rims are fitted as the showcase does in the
// frame of the board pattern. Both ways in one workflow, to compare.
const w = new Workflow('Rims of the transducers, held by a detector', 'A trained detector says where the two transducers are and which way up the board is. In that frame classical calipers fit the rim of each. The same is done in the frame of the board pattern, to compare.');
w.input('image_path', 'core.string', '').input('pattern_path', 'core.string', '', classical.inputs.pattern_path.default);
locateBoard(w);
const CIRCLE = (x, y, frame) => k({ center: { x, y, frame }, radius: 172 });
w.subgraph('rims', 'Rims', 'One caliper circle per transducer.', (g) => {
  g.input('gray', 'core.image', '').input('fixture', 'std.fixture', '').input('left', 'std.circle', '').input('right', 'std.circle', '');
  g.node('held', 'std.value.identity', { value: inp('fixture') });
  const how = { calipers: k(36), search_length: k(40), direction: k('outward'), transition: k('light_to_dark'), min_contrast: k(15), inlier_distance: k(2) };
  for (const side of ['left', 'right']) {
    g.node(side, 'std.find.circle', { image: inp('gray'), region: inp(side), fixture: e('$held.result'), ...how });
    g.node(`${side}_circle`, 'std.optional.unwrap_or', { optional: c(`${side}.circle`), fallback: k({ center: { x: 0, y: 0, frame: 'image' }, radius: 0 }) });
  }
  g.node('distance', 'std.geometry.distance', { a: e('$left_circle.value.center'), b: e('$right_circle.value.center') });
  g.node('spacing', 'std.value.identity', { value: e('if $left.valid and $right.valid then $distance.distance else -1.0') });
  g.output('spacing', 'core.float', 'spacing.result', 'Pixels between the centres; -1 when a rim was not found.');
});
w.subgraph('nothing', 'Not measured', '', (g) => {
  g.node('none', 'std.value.identity', { value: k(-1.0) });
  g.output('spacing', 'core.float', 'none.result', '');
});
const DETECTIONS = list('ai.detection');
for (const id of ['transducer', 'crystal']) {
  w.subgraph(`is_${id}`, `Is it a ${id}?`, '', (g) => {
    g.input('detection', 'ai.detection', '');
    g.node('yes', 'std.value.identity', { value: e(`@detection.label == "${id}" and @detection.score >= 0.5`) });
    g.output('yes', 'core.bool', 'yes.result', '');
  });
}
w.subgraph('by_detection', 'In the frame of the detections', '', (g) => {
  g.input('gray', 'core.image', '').input('transducers', DETECTIONS, '').input('crystals', DETECTIONS, '');
  g.node('a', 'std.value.identity', { value: e('@transducers[0].center') });
  g.node('b', 'std.value.identity', { value: e('@transducers[1].center') });
  g.node('crystal', 'std.value.identity', { value: e('@crystals[0].center') });
  // The crystal is on the near side: that says which transducer is which.
  g.node('turned', 'std.value.identity', { value: e('($b.result.x - $a.result.x) * ($crystal.result.y - $a.result.y) - ($b.result.y - $a.result.y) * ($crystal.result.x - $a.result.x) < 0.0') });
  g.node('left', 'std.value.identity', { value: e('if $turned.result then $b.result else $a.result') });
  g.node('right', 'std.value.identity', { value: e('if $turned.result then $a.result else $b.result') });
  g.node('pose', 'std.transform.from_points', { origin: c('left.result'), x_axis: c('right.result'), frame: k('transducers') });
  g.node('fixture', 'std.fixture.found_in', { pose: c('pose.transform'), image: inp('gray') });
  g.op('rims', { call: 'rims' }, { gray: inp('gray'), fixture: c('fixture.fixture'), left: CIRCLE(-4, 36, 'transducers'), right: CIRCLE(557, 31, 'transducers') });
  g.output('spacing', 'core.float', 'rims.spacing', '');
});
w.subgraph('by_pattern', 'In the frame of the board pattern', '', (g) => {
  g.input('gray', 'core.image', '').input('pose', opt('std.transform2d'), '');
  g.node('pose', 'std.optional.require', { optional: inp('pose') });
  g.node('fixture', 'std.fixture.found_in', { pose: c('pose.value'), image: inp('gray') });
  g.op('rims', { call: 'rims' }, { gray: inp('gray'), fixture: c('fixture.fixture'), left: CIRCLE(-276, 60, 'board'), right: CIRCLE(285, 55, 'board') });
  g.output('spacing', 'core.float', 'rims.spacing', '');
});
for (const [id, node] of Object.entries(json(join(dataset, model.workflow)).nodes)) w.node(id, node.type, node.inputs);
w.node('gray', 'std.image.to_grayscale', { image: c('load.image') });
w.node('pattern', 'std.pattern.load', { path: inp('pattern_path') });
w.op('transducers', { for_each: { body: 'is_transducer', item: 'detection', max_iterations: 100, keep: 'yes' } }, { items: c('decode.detections') });
w.op('crystals', { for_each: { body: 'is_crystal', item: 'detection', max_iterations: 100, keep: 'yes' } }, { items: c('decode.detections') });
w.op('locate', { call: 'locate_board' }, { image: c('gray.image'), model: c('pattern.model'), min_score: k(0.3) });
w.op('detected', { if: { then: 'by_detection', else: 'nothing' } }, { condition: e('length($transducers.kept) == 2 and length($crystals.kept) >= 1'), gray: c('gray.image'), transducers: c('transducers.kept'), crystals: c('crystals.kept') });
w.op('patterned', { if: { then: 'by_pattern', else: 'nothing' } }, { condition: c('locate.found'), gray: c('gray.image'), pose: c('locate.pose') });
w.output('by_detection', 'core.float', 'detected.spacing', 'Pixels; -1: not measured.').output('by_pattern', 'core.float', 'patterned.spacing', 'Pixels; -1: not measured.');
const measure = join(folder, 'measure.ovflow.json');
w.write(measure, OV);
const fine = boards.filter((b) => b.expected === 'good');
const spacing = (await ran(fine, measure)).map((o) => o && { detection: plain(o.by_detection), pattern: plain(o.by_pattern) });
const both = spacing.filter((s) => s && s.detection > 0 && s.pattern > 0);
const differ = both.map((s) => Math.abs(s.detection - s.pattern)).sort((a, b) => a - b);
const mean = (l) => l.reduce((a, b) => a + b, 0) / l.length;
const deviation = (l) => Math.sqrt(mean(l.map((v) => (v - mean(l)) ** 2)));
const calipers = {
  boards: fine.length,
  failed: spacing.filter((s) => !s).length,
  measured: { by_detection: spacing.filter((s) => s?.detection > 0).length, by_pattern: spacing.filter((s) => s?.pattern > 0).length, by_both: both.length },
  spacing_px: { by_detection: { mean: mean(both.map((s) => s.detection)), deviation: deviation(both.map((s) => s.detection)) }, by_pattern: { mean: mean(both.map((s) => s.pattern)), deviation: deviation(both.map((s) => s.pattern)) } },
  difference_px: { median: differ[differ.length >> 1], largest: differ.at(-1) },
};
say(JSON.stringify(calipers));
results('components-pcb1', {
  category,
  labels: 'weak: proposed by a classical workflow, reviewed by nobody',
  data: { pictures: 160, proposals: trained.state.data ?? null, held_back: { good: 50, defective: 100 } },
  picture: [512, 384],
  training_seconds: trained.seconds,
  bytes: model.bytes,
  largest_difference: model.verification.outputs,
  agreement_with_the_classical_workflow: count.agreement,
  against_visa: { missing_components: count.missing, other_components_of_defective_boards: count.beside, partly_marked_left_out: count.unclear, boards_not_located: count.not_located, reported_though_missing: missed },
  calipers,
});
