#!/usr/bin/env node
// Demonstrations B and C: what a data set of circuit boards gives away
// without looking at a defect, and three inspections compared on the same
// frozen version. The showcase's published results are read for comparison
// and never written.
//
//   node scripts/pcb.mjs            # about five minutes the first time
import { linkSync, copyFileSync, existsSync, mkdirSync, rmSync } from 'node:fs';
import { basename, join } from 'node:path';
import { ask, edit, here, metric, ov, readJson, record, visa, work } from './common.mjs';

const dataset = join(work, 'pcb1');
const folder = join(visa, 'pcb1');
const workflow = (name) => ({ path: join(here, 'workflows', `${name}.ovflow.json`) });
const PROFILES = { references: 'reference', tuning: 'development', evaluation: 'test' };

if (!existsSync(folder)) {
  console.error('the images are missing: fetch them as examples/real-world-showcase/README.md says');
  process.exit(2);
}

function build() {
  rmSync(dataset, { recursive: true, force: true });
  ask(dataset, { op: 'create', name: 'VisA PCB1', license: 'CC BY 4.0', description: 'Images, labels and defect masks of VisA (Zou et al. 2022), category pcb1, in the profiles of the showcase.' });
  edit(dataset, {
    edit: 'set_schema',
    schema: {
      version: 1,
      single_label: true,
      classes: [
        { id: 'good', name: 'Good', role: 'label', acceptance: 'accept', color: '#009e73' },
        { id: 'defective', name: 'Defective', role: 'label', acceptance: 'reject', color: '#d55e00' },
        // What an inspection may say and the data set does not.
        { id: 'manual_review', name: 'Manual review', role: 'label', acceptance: 'review', color: '#e69f00' },
        { id: 'unknown', name: 'Unknown', role: 'label', acceptance: 'undecided', color: '#999999' },
        { id: 'defect', name: 'Defect', role: 'region', types: ['std.mask'], color: '#cc79a7' },
      ],
    },
  });
  edit(dataset, { edit: 'set_fields', fields: [{ id: 'orientation', name: 'How the board lies', kind: 'choice', allowed: ['upright', 'upside_down', 'not_found'] }] });
  for (const [profile, partition] of Object.entries(PROFILES)) {
    const stage = join(work, 'stage', profile);
    rmSync(stage, { recursive: true, force: true });
    mkdirSync(join(stage, 'images'), { recursive: true });
    mkdirSync(join(stage, 'masks'));
    const link = (a, b) => {
      try {
        linkSync(a, b);
      } catch {
        copyFileSync(a, b);
      }
    };
    const labels = { good: [], defective: [] };
    const { samples } = readJson(join(folder, `${profile}.ovdata.json`));
    for (const s of samples) {
      link(join(folder, s.path), join(stage, 'images', `${s.name}.jpg`));
      if (s.metadata.ground_truth_mask) link(join(folder, s.metadata.ground_truth_mask), join(stage, 'masks', `${s.name}.png`));
      labels[s.expected].push(s.name);
    }
    // Good boards have no mask; where a profile has none at all it is a folder of images.
    const masks = labels.defective.length > 0;
    const report = ask(dataset, {
      op: 'import',
      source: masks ? stage : join(stage, 'images'),
      ...(masks ? { format: 'openvision.format.masks', parameters: { mode: 'binary', class: 'defect' } } : {}),
      partition,
      duplicates: 'skip',
      state: 'accepted', // the ground truth of VisA: reviewed there, not here
    });
    const rows = ov(['data', 'query', dataset, '--where', JSON.stringify({ is: 'partition', partition }), '--limit', '500', '--json']).rows;
    const id = new Map(rows.map((r) => [basename(r.name).replace(/\.jpg$/, ''), r.id]));
    for (const [cls, names] of Object.entries(labels)) {
      const known = names.map((n) => id.get(n)).filter(Boolean);
      if (known.length < names.length) console.log(`  ${names.length - known.length} ${cls} images of ${profile} are already there`);
      if (known.length) edit(dataset, { edit: 'label', samples: known, class: cls, present: true });
    }
    console.log(`${profile}: ${rows.length} images into ${partition}${report.problems?.length ? `, ${report.problems.length} notes` : ''}`);
  }

  const made = ask(dataset, {
    op: 'propose',
    workflow: workflow('board_orientation'),
    request: { rules: [{ output: 'orientation', becomes: { as: 'field', field: 'orientation' } }] },
    apply: true,
  });
  console.log(`orientation found for ${made.proposal.values} of ${made.proposal.samples} images`);
  edit(dataset, { edit: 'lock_partition', partition: 'test', locked: true, reason: 'held-out images of the showcase: evaluated, never tuned on' });
  ask(dataset, { op: 'freeze', message: 'VisA PCB1 as the showcase divides it, with the orientation of every board' });
}

const version = 'v0001';
if (!existsSync(join(dataset, 'versions', `${version}.json`))) build();
const test = { is: 'partition', partition: 'test' };
const labelled = { good: 'good', bad: 'defective', manual_review: 'manual_review', unknown: 'unknown' };
const inspection = (name, score) => ({
  from: 'workflow',
  ...workflow(name),
  outputs: [
    { output: 'outcome', becomes: { as: 'annotations', classes: labelled } },
    { output: 'mask', becomes: { as: 'annotations', class: 'defect' } },
  ],
  read: score ? { score: { output: 'score' } } : {},
});
const STUDIES = {
  orientation_only: {
    objective: 'How far does one get without looking at a defect? A board that does not lie upright is called defective.',
    predictions: {
      from: 'workflow',
      ...workflow('board_orientation'),
      outputs: [{ output: 'orientation', becomes: { as: 'annotations', classes: { upright: 'good', upside_down: 'defective', not_found: 'defective' } } }],
    },
  },
  classical: { objective: 'Localisation, comparison with a reference board, presence and geometry.', predictions: inspection('pcb_classical', false) },
  learned: { objective: 'Features of a network against the statistics of 100 good boards, on the image as it is.', predictions: inspection('pcb_learned', true) },
  hybrid: { objective: 'The same on the board turned upright first.', predictions: inspection('pcb_hybrid', true) },
};
const existing = new Map(ask(dataset, { op: 'studies' }).studies.map((s) => [s.definition.name, s]));
const study = (name, definition, query) => {
  const known = existing.get(name);
  if (known?.status === 'completed') return ask(dataset, { op: 'study', study: known.id });
  console.log(`evaluating ${name}`);
  const before = performance.now();
  const made = ask(dataset, {
    op: 'create_study',
    run: true,
    definition: {
      name,
      version,
      query: { condition: query },
      ...definition,
      options: { abstentions: ['unknown', 'manual_review'], confidence: { resamples: 2000, seed: 7 } },
      gates: [{ metric: 'acceptance.false_acceptance', maximum: 0.05, basis: 'interval', fewest: 30 }],
    },
  });
  console.log(`  ${((performance.now() - before) / 1000).toFixed(1)} s`);
  return ask(dataset, { op: 'study', study: made.record?.id ?? made.id });
};

const METRICS = [
  'execution.invalid', 'labels.accuracy', 'labels.balanced_accuracy', 'acceptance.false_acceptance', 'acceptance.false_rejection',
  'acceptance.undecided', 'score.auroc', 'score.average_precision', 'areas.dice.defect', 'areas.iou.defect', 'areas.recall.defect', 'areas.region_recall',
  'areas.false_regions_per_image', 'time.median',
];
const numbers = (s, level) => Object.fromEntries(METRICS.map((id) => [id, metric(s, id, level)]).filter(([, v]) => v !== undefined));
const done = Object.fromEntries(Object.entries(STUDIES).map(([name, definition]) => [name, study(name, definition, test)]));

// Boards that lie the same way: what is left when the orientation says nothing.
const same = {};
for (const name of ['learned', 'hybrid'])
  same[name] = study(`${name}, boards lying upside down`, STUDIES[name], { is: 'all', of: [test, { is: 'field', field: 'orientation', value: { test: 'one_of', values: ['upside_down'] } }] });

const compare = (a, b) => {
  const c = ask(dataset, { op: 'compare_studies', first: done[a].record.id, second: done[b].record.id });
  return Object.fromEntries(
    c.metrics.filter((m) => METRICS.includes(m.id) && m.interval).map((m) => [m.id, { difference: m.difference.value, interval: [m.interval.lower, m.interval.upper], verdict: m.verdict }]),
  );
};

// What the showcase published, counted there by other code.
const published = (f) => readJson(join(here, '../real-world-showcase/reports/results', `${f}.json`));
const before = { orientation_only: published('orientation-baseline-pcb1-evaluation'), classical: published('pcb-pcb1-evaluation').best, learned: published('anomaly-pcb1-evaluation'), hybrid: published('hybrid-pcb1-evaluation') };
const outcomes = (s) => {
  const { results } = ask(dataset, { op: 'results', study: s.record.id, request: { limit: 500 } });
  const counts = {};
  for (const r of results) {
    const said = r.predicted.find((c) => c !== 'defect') ?? 'nothing';
    const key = `${r.expected.find((c) => c !== 'defect')} → ${said}`;
    counts[key] = (counts[key] ?? 0) + 1;
  }
  return Object.fromEntries(Object.entries(counts).sort());
};
const found = ask(dataset, { op: 'associations', target: 'label', query: { condition: test } }, { version });
const value = (v) => (v?.value === undefined ? undefined : Number(v.value.toPrecision(4)));
const associated = found.associations.map((a) => ({
  with: a.variable.id,
  measure: a.measure,
  effect: value(a.effect),
  p: value(a.p_value),
  balanced_accuracy_of_a_simple_rule: value(a.predicted?.balanced_accuracy.estimate),
  interval: a.predicted && [value(a.predicted.balanced_accuracy.lower), value(a.predicted.balanced_accuracy.upper)],
}));
const result = {
  about: 'VisA PCB1 (CC BY 4.0), the 50 good and 50 defective held-out images of the showcase. Intervals: 95 %, cluster bootstrap over images.',
  dataset: { version, samples: ask(dataset, { op: 'overview' }).samples, manifest: ask(dataset, { op: 'overview' }).versions[0].manifest },
  association_with_the_label: { notes: found.notes, factors: associated },
  studies: Object.fromEntries(Object.entries(done).map(([name, s]) => [name, { study: s.record.id, metrics: numbers(s), outcomes: outcomes(s), gates: s.summary.gates.map((g) => [g.verdict, g.reason]) }])),
  boards_lying_upside_down: Object.fromEntries(Object.entries(same).map(([name, s]) => [name, numbers(s)])),
  comparisons: { 'learned to hybrid': compare('learned', 'hybrid'), 'classical to hybrid': compare('classical', 'hybrid'), 'orientation_only to hybrid': compare('orientation_only', 'hybrid') },
  published_by_the_showcase: {
    orientation_only: { balanced_accuracy: before.orientation_only.balanced_accuracy, table: before.orientation_only.table },
    classical: { outcomes: before.classical.outcomes },
    learned: { auroc: before.learned.image_auroc, outcomes: before.learned.outcomes, pixel_dice: before.learned.pixel.dice },
    hybrid: { auroc: before.hybrid.image_auroc, outcomes: before.hybrid.outcomes, pixel_dice: before.hybrid.pixel.dice, note: 'Pixels were counted there on the aligned board, here on the image.' },
  },
};
record('pcb', result);
for (const [name, s] of Object.entries(result.studies)) console.log(name, JSON.stringify(s.metrics['labels.balanced_accuracy']), JSON.stringify(s.metrics['score.auroc']), JSON.stringify(s.outcomes));
