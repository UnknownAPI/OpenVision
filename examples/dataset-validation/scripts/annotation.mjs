#!/usr/bin/env node
// Demonstrations A and F: from pictures to a training dataset.
//
// Capsules of VisA are imported, marked by hand and by two workflows (one
// classical, one with learned features), reviewed, checked for duplicates,
// divided with the test partition locked, frozen, and written as training
// data for classification, detection and segmentation. Every export is read
// back and counted.
//
// The "person" is this script: it sends the changes the editor sends, and
// its review follows the rules written below, so that the example runs the
// same every time. Labels made this way are no ground truth. What comes from
// VisA (good or defective, the defect masks) is.
//
//   node scripts/annotation.mjs
import { copyFileSync, existsSync, mkdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { ask, edit, here, ov, readJson, record, visa, work } from './common.mjs';

const folder = join(visa, 'capsules');
if (!existsSync(folder)) {
  console.error('the images are missing: fetch them as examples/real-world-showcase/README.md says');
  process.exit(2);
}
const workflow = (name) => ({ path: join(here, 'workflows', `${name}.ovflow.json`) });
const assert = (ok, what) => {
  if (!ok) throw new Error(`not so: ${what}`);
  console.log(`  ok  ${what}`);
};
const PER_LABEL = 20;

// --- Import ------------------------------------------------------------------
const dataset = join(work, 'capsules');
const stage = join(work, 'stage-capsules');
const exported = join(work, 'training');
for (const made of ['capsules', 'stage-capsules', 'training', 'read-back']) rmSync(join(work, made), { recursive: true, force: true });
const { samples } = readJson(join(folder, 'evaluation.ovdata.json'));
const chosen = ['good', 'defective'].flatMap((label) => samples.filter((s) => s.expected === label).slice(0, PER_LABEL).map((s) => ({ ...s, label })));
for (const [label, sub] of [['good', 'images/good'], ['defective', 'images/defective'], ['', 'masks/defective']]) mkdirSync(join(stage, sub), { recursive: true });
for (const s of chosen) {
  copyFileSync(join(folder, s.path), join(stage, 'images', s.label, `${s.name}.jpg`));
  if (s.metadata.ground_truth_mask) copyFileSync(join(folder, s.metadata.ground_truth_mask), join(stage, 'masks/defective', `${s.name}.png`));
}
// A copy that came in twice, as happens when folders are merged.
copyFileSync(join(stage, 'images/good', `${chosen[0].name}.jpg`), join(stage, 'images/good', 'copy_of_the_first.jpg'));

ask(dataset, { op: 'create', name: 'Capsules', license: 'CC BY 4.0', description: 'Images and defect masks of VisA (Zou et al. 2022), category capsules; capsules marked by this example.' });
edit(dataset, {
  edit: 'set_schema',
  schema: {
    version: 1,
    single_label: true,
    classes: [
      { id: 'good', name: 'Good', role: 'label', acceptance: 'accept', color: '#009e73' },
      { id: 'defective', name: 'Defective', role: 'label', acceptance: 'reject', color: '#d55e00' },
      { id: 'capsule', name: 'Capsule', role: 'object', types: ['std.rectangle', 'std.rotated_rectangle'], color: '#56b4e9' },
      { id: 'damage', name: 'Damage', role: 'region', types: ['std.mask'], color: '#cc79a7' },
    ],
  },
});
const imported = ask(dataset, { op: 'import', source: stage, format: 'openvision.format.masks', parameters: { mode: 'binary', class: 'damage' }, state: 'accepted', duplicates: 'add' });
const rows = () => ov(['data', 'query', dataset, '--limit', '500', '--json']).rows;
const total = 2 * PER_LABEL + 1;
console.log('import');
assert(imported.report.added === total, `${total} pictures, ${imported.report.annotations} masks of VisA`);
// The folder a picture came from says what it shows.
for (const label of ['good', 'defective'])
  edit(dataset, { edit: 'label', samples: rows().filter((r) => r.origin.includes(`/${label}/`) || r.name.includes(`${label}/`) || (label === 'defective' ? /anomaly/ : /normal|copy/).test(r.name)).map((r) => r.id), class: label, present: true });

// --- By hand -----------------------------------------------------------------
console.log('by hand');
const first = rows().find((r) => /normal/.test(r.name)).id;
const of = (sample) => ask(dataset, { op: 'sample', sample });
const drawn = edit(dataset, { edit: 'draw', sample: first, class: 'capsule', type: 'std.rectangle', points: [[100, 100], [220, 160]] });
const box = drawn.annotations[0];
const geometry = () => of(first).annotations.find((a) => a.id === box)?.geometry.value;
assert(geometry().width === 120 && geometry().height === 60, 'a rectangle is drawn');
edit(dataset, { edit: 'change', sample: first, annotations: [box], change: { set: 'handle', handle: 'corner', to: [230, 170] } });
assert(geometry().width === 140 && geometry().height === 80, 'its corner is dragged');
ask(dataset, { op: 'undo' });
assert(geometry().width === 120, 'and undone');
// It marks nothing: it was only to show the tools.
edit(dataset, { edit: 'remove_annotations', sample: first, annotations: [box] });

// --- Proposals ---------------------------------------------------------------
console.log('proposals');
const classical = ask(dataset, {
  op: 'propose',
  workflow: workflow('capsules_classical'),
  request: { rules: [{ output: 'capsules', becomes: { as: 'annotations', class: 'capsule', type: 'std.rectangle', geometry: 'bounds' } }], existing: 'keep' },
  apply: true,
}, { agent: true, by: 'proposal run' }).proposal;
assert(classical.annotations > total, `the classical workflow proposes ${classical.annotations} capsules on ${classical.with_proposals} pictures`);
const defective = { condition: { is: 'annotations', filter: { class: 'defective' } } };
const learned = ask(dataset, {
  op: 'propose',
  workflow: workflow('capsules_learned'),
  request: { query: defective, rules: [{ output: 'mask', becomes: { as: 'annotations', class: 'damage' } }], existing: 'keep' },
  apply: true,
}, { agent: true, by: 'proposal run' }).proposal;
assert(learned.annotations > 0, `learned features propose ${learned.annotations} damaged areas`);

// A program proposes; it cannot decide.
let refused;
try {
  edit(dataset, { edit: 'review_proposals', samples: { query: {} }, state: 'accepted' }, { agent: true });
} catch (e) {
  refused = e.message;
}
assert(/person-required/.test(refused ?? ''), 'an agent cannot accept proposals');

// --- Review ------------------------------------------------------------------
console.log('review');
const counts = { accepted: 0, rejected: 0, corrected: 0 };
const boxes = rows().flatMap((r) => of(r.id).annotations.filter((a) => a.class === 'capsule').map((a) => ({ sample: r.id, id: a.id, ...a.geometry.value })));
const middle = boxes.map((b) => b.width * b.height).sort((a, b) => a - b)[Math.floor(boxes.length / 2)];
const reviews = [];
for (const sample of new Set(boxes.map((b) => b.sample))) {
  const here = boxes.filter((b) => b.sample === sample);
  // One whole capsule: about the usual area; what is smaller is a fragment
  // or dirt, what is larger are capsules that touch.
  const fine = here.filter((b) => b.width * b.height > 0.5 * middle && b.width * b.height < 1.6 * middle);
  const wrong = here.filter((b) => !fine.includes(b));
  if (fine.length) reviews.push({ edit: 'review', sample, annotations: fine.map((b) => b.id), state: 'accepted' });
  if (wrong.length) reviews.push({ edit: 'review', sample, annotations: wrong.map((b) => b.id), state: 'rejected', note: 'not one whole capsule' });
  counts.accepted += fine.length;
  counts.rejected += wrong.length;
}
edit(dataset, { edit: 'batch', summary: 'review of the capsules', edits: reviews });
// The damage VisA has masks of is known better than what was proposed.
edit(dataset, { edit: 'review_proposals', samples: { query: {} }, class: 'damage', source: 'model', state: 'rejected', note: 'the mask of VisA is kept' });
// One accepted box is corrected: the proposal stays in the history.
const some = boxes.find((b) => reviews.some((r) => r.state === 'accepted' && r.sample === b.sample && r.annotations.includes(b.id)));
edit(dataset, { edit: 'change', sample: some.sample, annotations: [some.id], change: { set: 'handle', handle: 'corner', to: [some.center.x + some.width / 2 + 2, some.center.y + some.height / 2 + 2] } });
edit(dataset, { edit: 'review', sample: some.sample, annotations: [some.id], state: 'accepted', note: 'two pixels larger' });
counts.corrected += 1;
const corrected = of(some.sample).annotations.find((a) => a.id === some.id);
assert(corrected.geometry.value.width === some.width + 4 && corrected.state === 'accepted', 'a proposal is corrected and accepted');
assert(corrected.source === 'classical' || corrected.provenance !== undefined, 'it is still known where it came from');

// --- Checks and partitions ---------------------------------------------------
console.log('checks');
const check = ask(dataset, { op: 'check' });
assert(check.errors === 0, `${check.findings?.length ?? 0} kinds of findings, no error`);
const twice = ask(dataset, { op: 'duplicates' });
assert(twice.group_count === 1, 'the picture that came in twice is found, and stays');
const pair = twice.groups[0].samples.map((s) => s.sample ?? s.id ?? s);
const divided = ask(dataset, {
  op: 'split',
  shares: [{ partition: 'train', share: 0.6 }, { partition: 'validation', share: 0.2 }, { partition: 'test', share: 0.2 }],
  method: { method: 'stratified', seed: 8, by: ['class'] },
});
const partition = new Map(rows().map((r) => [r.id, r.partition]));
assert(partition.get(pair[0]) === partition.get(pair[1]), 'both copies are in the same partition');
const leakage = ask(dataset, { op: 'leakage', near: {} });
assert(leakage.errors === 0, `no known way from one partition to another (looked at ${leakage.looked_at.length} of ${leakage.looked_at.length + leakage.not_looked_at.length} ways)`);
edit(dataset, { edit: 'lock_partition', partition: 'test', locked: true, reason: 'kept for M8.5' });
const version = ask(dataset, { op: 'freeze', message: 'capsules marked, reviewed and divided' });
assert(ask(dataset, { op: 'verify' }, { version: version.id }).problems.length === 0, `${version.id} is frozen and every file has its checksum`);

// --- Training data -----------------------------------------------------------
console.log('training data');
const part = (p) => ({ condition: { is: 'partition', partition: p } });
const TASKS = [
  ['classification', undefined, {}, {}],
  ['detection', 'openvision.format.yolo', { task: 'detection' }, { damage: null }],
  ['semantic_segmentation', undefined, {}, { capsule: null }],
];
const result = [];
for (const [task, format, parameters, classes] of TASKS) {
  const target = join(exported, task);
  const { contract, export: written } = ask(dataset, {
    op: 'prepare_training', task, version: version.id, target, training: part('train'), validation: part('validation'), test: ['test'], classes,
    ...(format ? { format, parameters } : {}),
  }, { version: version.id });
  // The same request gives the same files.
  const again = ask(dataset, {
    op: 'prepare_training', task, version: version.id, target: join(exported, `${task}-again`), training: part('train'), validation: part('validation'), test: ['test'], classes,
    ...(format ? { format, parameters } : {}),
  }, { version: version.id });
  assert(again.export.checksum === written.checksum, `${task}: written twice, the files are the same`);
  assert(JSON.stringify(contract.dataset).includes(version.id), `${task}: the contract names ${version.id}`);
  const back = join(work, 'read-back', task);
  mkdirSync(join(work, 'read-back'), { recursive: true });
  ask(back, { op: 'create', name: task });
  const read = ask(back, { op: 'import', source: target, format: contract.written_as, parameters: contract.parameters, duplicates: 'add' }).report;
  const tests = new Set(rows().filter((r) => r.partition === 'test').map((r) => r.sha256));
  const inside = ov(['data', 'query', back, '--limit', '500', '--json']).rows;
  assert(tests.size > 0 && inside.every((r) => !tests.has(r.sha256)), `${task}: no picture of the test partition is in it`);
  assert(read.added === written.samples, `${task}: ${written.samples} samples and ${written.annotations} annotations written as ${contract.written_as}, ${read.added} and ${read.annotations} read back`);
  result.push({ task, written_as: contract.written_as, samples: written.samples, annotations: written.annotations, read_back: read.annotations, classes: contract.classes.map((c) => c.name ?? c.id), losses: written.losses, warnings: contract.warnings });
}
const now = rows();
record('annotation', {
  about: 'Capsules of VisA (CC BY 4.0). The review follows rules written in scripts/annotation.mjs; what it accepted is an example, no ground truth.',
  version: { id: version.id, manifest: version.manifest, samples: version.samples, annotations: version.annotations },
  proposals: { classical: { pictures: classical.with_proposals, capsules: classical.annotations }, learned: { pictures: learned.with_proposals, areas: learned.annotations } },
  review: counts,
  check: { errors: check.errors, warnings: check.warnings },
  partitions: Object.fromEntries(['train', 'validation', 'test'].map((p) => [p, now.filter((r) => r.partition === p).length])),
  split: { seed: 8, by: 'class', units: divided.report.units },
  leakage: { errors: leakage.errors, warnings: leakage.warnings, looked_at: leakage.looked_at, not_looked_at: leakage.not_looked_at },
  training: result,
});
