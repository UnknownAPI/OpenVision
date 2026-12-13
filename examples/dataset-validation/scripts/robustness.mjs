#!/usr/bin/env node
// Demonstration E: what happens to the inspections when the picture is
// turned, moved, darkened, blurred, noisy or partly covered. The defect masks
// move with the picture; every condition has its own numbers, and a changed
// picture is never one more sample.
//
//   node scripts/pcb.mjs && node scripts/robustness.mjs     # about fifteen minutes
import { join } from 'node:path';
import { ask, here, metric, ov, record, work } from './common.mjs';

const dataset = join(work, 'pcb1');
const version = 'v0001';
const PER_CLASS = 20;
const rows = ov(['data', 'query', dataset, '--version', version, '--where', JSON.stringify({ is: 'partition', partition: 'test' }), '--limit', '500', '--json']).rows;
// The first of each label by id: chosen before any result was seen.
const samples = ['good', 'defective'].flatMap((cls) => rows.filter((r) => r.annotations.some((a) => a.class === cls)).map((r) => r.id).sort().slice(0, PER_CLASS));

const SWEEPS = [
  ['rotation', 'openvision.rotate', 'angle', [2, 10, 45, 90], {}],
  ['translation', 'openvision.translate', 'x', [40, 160], {}],
  ['brightness', 'openvision.brightness', 'offset', [-0.3, -0.15, 0.15, 0.3], {}],
  ['blur', 'openvision.blur', 'sigma', [1, 2, 4], {}],
  ['noise', 'openvision.noise', 'deviation', [0.02, 0.05, 0.1], {}],
  ['occlusion', 'openvision.occlude', 'share', [0.05, 0.15], { x: 0.5, y: 0.5, gray: 0 }],
];
const levels = [{ name: 'as it is', recipe: { steps: [] } }];
for (const [name, transformation, parameter, values, rest] of SWEEPS)
  for (const value of values) levels.push({ name: `${name} ${value}`, value, recipe: { steps: [{ transformation, parameters: { ...rest, [parameter]: value } }], seed: 8 } });

const labelled = { good: 'good', bad: 'defective', manual_review: 'manual_review', unknown: 'unknown' };
const existing = new Map(ask(dataset, { op: 'studies' }).studies.map((s) => [s.definition.name, s]));
const METRICS = ['execution.invalid', 'labels.balanced_accuracy', 'acceptance.false_acceptance', 'acceptance.false_rejection', 'acceptance.undecided', 'score.auroc', 'areas.dice.defect', 'areas.region_recall', 'time.median'];
const result = { about: `${PER_CLASS} good and ${PER_CLASS} defective held-out boards; 95 % intervals`, samples, inspections: {} };

for (const [name, score] of [['classical', false], ['hybrid', true]]) {
  const title = `${name}, under other conditions`;
  let id = existing.get(title)?.status === 'completed' ? existing.get(title).id : undefined;
  if (!id) {
    console.log(`evaluating ${name} under ${levels.length} conditions`);
    const started = performance.now();
    const made = ask(dataset, {
      op: 'create_study',
      run: true,
      definition: {
        name: title,
        objective: 'Which conditions does the inspection bear, and what gives way first?',
        version,
        query: { condition: { is: 'listed', samples } },
        predictions: {
          from: 'workflow',
          path: join(here, 'workflows', `pcb_${name}.ovflow.json`),
          outputs: [
            { output: 'outcome', becomes: { as: 'annotations', classes: labelled } },
            { output: 'mask', becomes: { as: 'annotations', class: 'defect' } },
          ],
          read: { values: { localized: { output: 'localized' } }, ...(score ? { score: { output: 'score' } } : {}) },
        },
        levels,
        options: { abstentions: ['unknown', 'manual_review'], confidence: { resamples: 1000, seed: 7 } },
      },
    });
    id = made.record.id;
    console.log(`  ${((performance.now() - started) / 1000).toFixed(0)} s`);
  }
  const study = ask(dataset, { op: 'study', study: id });
  result.inspections[name] = levels.map((l, level) => {
    let found = 0;
    for (const sample of samples) {
      const { result: seen } = ask(dataset, { op: 'result', study: id, sample, level });
      found += seen.values?.localized === true ? 1 : 0;
    }
    const summary = study.summary.levels[level];
    return { condition: l.name, boards_found: [found, samples.length], states: summary.states, left_out: summary.left_out, metrics: Object.fromEntries(METRICS.map((m) => [m, metric(study, m, level)]).filter(([, v]) => v)) };
  });
  for (const l of result.inspections[name]) console.log(name.padEnd(10), l.condition.padEnd(18), 'found', l.boards_found.join('/'), 'bal.acc', l.metrics['labels.balanced_accuracy']?.value, 'FA', l.metrics['acceptance.false_acceptance']?.value, 'AUROC', l.metrics['score.auroc']?.value, 'Dice', l.metrics['areas.dice.defect']?.value);
}
record('robustness', result);
