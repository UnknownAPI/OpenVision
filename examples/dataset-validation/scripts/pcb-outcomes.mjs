#!/usr/bin/env node
// What became of every one of the 100 held-out boards, counted again without
// OpenVision's metrics: from the stored outcomes of the studies of pcb.mjs
// (`results.jsonl`) and the labels in VisA's own table. Nothing is run again
// and nothing is tuned; `results/pcb.json` stays as it was published.
//
//   node scripts/pcb-outcomes.mjs        # after scripts/pcb.mjs
//
// The studies called the classes good, defective, manual_review and unknown.
// Only good is accepting and only defective rejecting. manual_review and
// unknown are neither: a decision is missing, so they are in every
// denominator that says "of all" and in none that says "of the decided".
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { ov, readJson, record, visa, work } from './common.mjs';

const dataset = join(work, 'pcb1');
const lines = (file) => readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
// VisA: `object,split,image,label,mask` or a list of defects; "normal" is good.
const table = new Map(
  readFileSync(join(visa, 'pcb1/image_anno.csv'), 'utf8').trim().split(/\r?\n/).slice(1)
    .map((l) => [l.slice(0, l.indexOf(',')), l.slice(l.indexOf(',') + 1)])
    .map(([image, rest]) => [image.split('/').slice(-2).join('/'), /^"?normal"?(,|$)/.test(rest) ? 'good' : 'defective']),
);
const held = readJson(join(visa, 'pcb1/evaluation.ovdata.json')).samples;
/** VisA's label by the content of the image: samples are found again by their SHA-256. */
const truth = new Map(held.map((s) => [createHash('sha256').update(readFileSync(join(visa, 'pcb1', s.path))).digest('hex'), table.get(s.path.split('/').slice(-2).join('/'))]));
const samples = new Map(ov(['data', 'query', dataset, '--version', 'v0001', '--limit', '500', '--json']).rows.map((r) => [r.id, r.sha256]));
assert.equal(truth.size, 100);
assert.ok([...truth.values()].every(Boolean), 'an image is not in the table of VisA');
assert.ok(held.every((s) => s.expected === table.get(s.path.split('/').slice(-2).join('/'))), 'the showcase says otherwise than VisA');

const round = (v) => (v === undefined ? undefined : Number(v.toPrecision(6)));
const share = (n, of) => ({ count: n, of, value: of ? round(n / of) : `undefined: nothing to divide by` });
const SAID = ['good', 'defective', 'manual_review', 'unknown', 'no_outcome', 'invalid', 'missing'];
const result = {};
for (const [name, id] of [['orientation_only', 'e0001'], ['classical', 'e0002'], ['learned', 'e0003'], ['hybrid', 'e0004']]) {
  const study = readJson(join(dataset, 'studies', id, 'study.json'));
  assert.equal((study.definition ?? study).name, name);
  const rows = lines(join(dataset, 'studies', id, 'results.jsonl'));
  const matrix = Object.fromEntries(['good', 'defective'].map((t) => [t, Object.fromEntries(SAID.map((s) => [s, 0]))]));
  const seen = new Set();
  for (const r of rows) {
    const sample = samples.get(r.sample);
    const expected = truth.get(sample);
    assert.ok(expected, `${r.sample} is none of the held-out boards`);
    assert.ok(!seen.has(sample), `${sample} twice`);
    seen.add(sample);
    const said = r.state !== 'valid' ? 'invalid' : (r.predicted.find((p) => p.class !== 'defect')?.class ?? 'no_outcome');
    matrix[expected][said]++;
  }
  for (const [sample, expected] of truth) if (!seen.has(sample)) matrix[expected].missing++;
  const of = (t) => SAID.reduce((s, k) => s + matrix[t][k], 0);
  const both = (k) => matrix.good[k] + matrix.defective[k];
  const decided = (t) => matrix[t].good + matrix[t].defective;
  assert.equal(of('good') + of('defective'), 100);
  const recall = { good: share(matrix.good.good, of('good')), defective: share(matrix.defective.defective, of('defective')) };
  const recallDecided = { good: share(matrix.good.good, decided('good')), defective: share(matrix.defective.defective, decided('defective')) };
  const balanced = (r) => round((r.good.value + r.defective.value) / 2);
  const counted = {
    expected: { good: of('good'), defective: of('defective') },
    confusion: matrix,
    outcomes: { accepted: both('good'), rejected: both('defective'), manual_review: both('manual_review'), unknown: both('unknown'), no_outcome: both('no_outcome'), invalid: both('invalid'), missing: both('missing') },
    coverage: share(decided('good') + decided('defective'), 100),
    of_all_boards: {
      defective_accepted: share(matrix.defective.good, of('defective')),
      good_rejected: share(matrix.good.defective, of('good')),
      defective_not_rejected: share(of('defective') - matrix.defective.defective, of('defective')),
      recognised: recall,
      balanced_accuracy: balanced(recall),
    },
    of_the_decided: {
      defective_accepted: share(matrix.defective.good, decided('defective')),
      good_rejected: share(matrix.good.defective, decided('good')),
      recognised: recallDecided,
      balanced_accuracy: balanced(recallDecided),
    },
  };
  // Against what the study said, number by number.
  const summary = readJson(join(dataset, 'studies', id, 'summary.json'));
  const stored = (metric) => summary.levels[0].metrics.find((m) => m.id === metric)?.value.value;
  for (const [metric, mine] of [
    ['labels.balanced_accuracy', counted.of_all_boards.balanced_accuracy],
    ['acceptance.false_acceptance', counted.of_all_boards.defective_accepted.value],
    ['acceptance.false_rejection', counted.of_all_boards.good_rejected.value],
    ['labels.accuracy_decided', round((matrix.good.good + matrix.defective.defective) / (decided('good') + decided('defective')))],
    ['acceptance.undecided', round(1 - counted.coverage.value)],
    ['execution.invalid', (both('invalid') + both('missing')) / 100],
  ])
    assert.ok(Math.abs(stored(metric) - mine) < 1e-5, `${name}: ${metric} is ${stored(metric)} in the study and ${mine} here`);
  result[name] = { study: id, ...counted };
  console.log(name, JSON.stringify(counted.outcomes), JSON.stringify(matrix), counted.of_all_boards.balanced_accuracy, counted.of_the_decided.balanced_accuracy);
}
record('pcb-outcomes', {
  about: 'The 100 held-out boards of VisA PCB1 (50 good, 50 defective by VisA\'s table) in the four studies of pcb.json, counted without OpenVision. The six metrics of every study agree with these counts.',
  mapping: { accepted: ['good'], rejected: ['defective'], neither: ['manual_review', 'unknown', 'no_outcome', 'invalid', 'missing'] },
  inspections: result,
});
