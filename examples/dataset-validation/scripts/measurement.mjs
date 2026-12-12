#!/usr/bin/env node
// Demonstration D: the analysis of a measurement system, checked twice.
//
// 1. Readings made here from a part, operator, interaction and repeatability
//    variation that are known. The analysis of variance is computed again
//    below with nothing but sums, and over many such studies the estimates
//    must come out at the known variances on average.
// 2. Ninety simulated pictures of parts whose diameters are known, measured
//    by a calibrated workflow: bias, spread, linearity and whether the
//    uncertainty each measurement states covers its error.
//
// Both are statements about the arithmetic and about a simulation. Neither
// says what any real camera, part or person does:
// docs/physical-validation-protocol.md.
//
//   cargo run --release -p ov-calib-studio --example measurement_study -- examples/dataset-validation/work/holes
//   node examples/dataset-validation/scripts/measurement.mjs
import { existsSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { ask, edit, here, record, work } from './common.mjs';

/** Numbers from 0 to 1 that are the same on every computer (mulberry32). */
function random(seed) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const normal = (next) => Math.sqrt(-2 * Math.log(1 - next())) * Math.cos(2 * Math.PI * next());

const PARTS = 10;
const PEOPLE = 3;
const REPEATS = 3;
const SIGMA = { part: 0.2, operator: 0.04, interaction: 0.03, repeatability: 0.05 };
const BIAS = 0.015;

function readings(seed, sigma = SIGMA) {
  const next = random(seed);
  const deviate = (s) => s * normal(next);
  const parts = Array.from({ length: PARTS }, () => deviate(sigma.part));
  const people = Array.from({ length: PEOPLE }, () => deviate(sigma.operator));
  const rows = [];
  for (let p = 0; p < PARTS; p++)
    for (let o = 0; o < PEOPLE; o++) {
      const together = deviate(sigma.interaction);
      for (let r = 0; r < REPEATS; r++) rows.push({ p, o, r, reference: 25 + parts[p], y: 25 + parts[p] + BIAS + people[o] + together + deviate(sigma.repeatability) });
    }
  return rows;
}

/** Two-way crossed analysis of variance with random effects, by its textbook sums. */
function anova(rows) {
  const mean = (of) => of.reduce((s, r) => s + r.y, 0) / of.length;
  const all = mean(rows);
  const sum = (n, f) => Array.from({ length: n }, (_, i) => f(i)).reduce((a, b) => a + b, 0);
  const a = sum(PARTS, (p) => PEOPLE * REPEATS * (mean(rows.filter((r) => r.p === p)) - all) ** 2);
  const b = sum(PEOPLE, (o) => PARTS * REPEATS * (mean(rows.filter((r) => r.o === o)) - all) ** 2);
  const cells = sum(PARTS, (p) => sum(PEOPLE, (o) => REPEATS * (mean(rows.filter((r) => r.p === p && r.o === o)) - all) ** 2));
  const total = rows.reduce((s, r) => s + (r.y - all) ** 2, 0);
  const ss = { part: a, operator: b, interaction: cells - a - b, repeatability: total - cells, total };
  const df = { part: PARTS - 1, operator: PEOPLE - 1, interaction: (PARTS - 1) * (PEOPLE - 1), repeatability: PARTS * PEOPLE * (REPEATS - 1) };
  return { ss, df, ms: Object.fromEntries(Object.keys(df).map((k) => [k, ss[k] / df[k]])) };
}
/** Variances from the mean squares; with the interaction pooled into the error, or not. */
function components({ ss, df, ms }, pooled) {
  if (pooled) {
    const error = (ss.interaction + ss.repeatability) / (df.interaction + df.repeatability);
    return { repeatability: error, operator: (ms.operator - error) / (PARTS * REPEATS), interaction: 0, part: (ms.part - error) / (PEOPLE * REPEATS) };
  }
  return {
    repeatability: ms.repeatability,
    interaction: (ms.interaction - ms.repeatability) / REPEATS,
    operator: (ms.operator - ms.interaction) / (PARTS * REPEATS),
    part: (ms.part - ms.interaction) / (PEOPLE * REPEATS),
  };
}

const csv = (rows) => `part,operator,trial,measured,reference\n${rows.map((r) => `p${r.p},o${r.o},${r.r + 1},${r.y},${r.reference}`).join('\n')}\n`;
const NAMES = { part_to_part: 'part', operator: 'operator', operator_by_part: 'interaction', repeatability: 'repeatability' };
/** What `ov` makes of the same readings. `alpha` 1: the interaction is always kept. */
function analysed(rows, alpha) {
  const report = ask(work, {
    op: 'analyze_measurements',
    csv: csv(rows),
    quantity: 'width',
    unit: 'mm',
    analysis: { gauge: { factor: 'operator', layout: 'crossed', options: { interaction_alpha: alpha, tolerance: 1.2 } }, linearity: true },
  });
  return { report, gauge: report.gauge.done };
}
const of = (gauge, source) => gauge.components.find((c) => c.source === source);

let worst = 0;
const agree = (name, a, b) => {
  const apart = Math.abs(a - b) / Math.max(1e-12, Math.abs(b));
  worst = Math.max(worst, apart);
  // Also refuses what is no number: NaN is not greater than anything.
  if (!(apart <= 1e-9)) throw new Error(`${name}: ${a} is not ${b}`);
};
function compare(rows, alpha) {
  const own = anova(rows);
  const { gauge } = analysed(rows, alpha);
  for (const row of gauge.anova) {
    const key = { part: 'part', operator: 'operator', part_by_operator: 'interaction', repeatability: 'repeatability', total: 'total' }[row.source];
    if (!key) throw new Error(`unknown source ${row.source}`);
    agree(`sum of squares of ${key}`, row.sum_of_squares, own.ss[key]);
  }
  const expected = components(own, gauge.pooled_anova !== null);
  for (const [source, key] of Object.entries(NAMES)) {
    const found = of(gauge, source);
    if (!found) {
      if (key !== 'interaction') throw new Error(`no component ${source}: ${gauge.components.map((c) => c.source)}`);
      continue;
    }
    agree(`variance of ${key}`, found.variance, Math.max(0, expected[key]));
  }
  return { gauge, expected };
}

const STUDIES = 200;
const total = { part: 0, operator: 0, interaction: 0, repeatability: 0 };
for (let seed = 1; seed <= STUDIES; seed++) {
  const { expected } = compare(readings(seed), 1);
  // Without setting negative estimates to zero, which would push the mean up.
  for (const k of Object.keys(total)) total[k] += expected[k] / STUDIES;
}
const one = compare(readings(1), 0.25);
console.log(`${STUDIES} studies agree with the sums to ${worst.toExponential(1)} (relative)`);
const recovered = Object.fromEntries(Object.entries(SIGMA).map(([k, s]) => [k, { known_variance: s * s, mean_estimate: Number(total[k].toPrecision(5)), ratio: Number((total[k] / (s * s)).toFixed(3)) }]));
for (const [k, v] of Object.entries(recovered)) console.log(`  ${k.padEnd(14)} known ${v.known_variance.toFixed(5)}  mean estimate ${v.mean_estimate.toFixed(5)}`);
const grr = of(one.gauge, 'gauge_repeatability_reproducibility');

// --- 2. Pictures -------------------------------------------------------------
const pictures = join(work, 'holes');
if (!existsSync(join(pictures, 'records.jsonl'))) {
  console.error('the pictures are missing: see the first lines of this file');
  process.exit(2);
}
const dataset = join(work, 'holes-study');
rmSync(join(work, 'holes-study'), { recursive: true, force: true });
ask(dataset, { op: 'create', name: 'Holes of known diameter', description: 'Simulated pictures: ten parts, three people, three trials.' });
ask(dataset, { op: 'import', source: pictures, format: 'openvision.format.records', state: 'accepted', duplicates: 'skip' });
edit(dataset, { edit: 'set_partition', samples: { query: {} }, partition: 'test' });
ask(dataset, { op: 'freeze', message: 'simulated, the diameters are known' });
const study = ask(dataset, {
  op: 'create_study',
  run: true,
  definition: {
    name: 'Diameter of the hole',
    objective: 'Bias, spread and stated uncertainty of one calibrated measurement on a simulation.',
    version: 'v0001',
    query: {},
    predictions: {
      from: 'workflow',
      path: join(here, 'workflows', 'hole_diameter.ovflow.json'),
      outputs: [{ output: 'hole', becomes: { as: 'measurement', class: 'hole', quantity: 'diameter', unit: 'mm', value: 'value', uncertainty: 'uncertainty' } }],
      read: { decision: { output: 'outcome' } },
    },
  },
});
const measured = ask(dataset, {
  op: 'measurements',
  study: study.record.id,
  request: { class: 'hole', quantity: 'diameter', fields: { operator: 'operator', trial: 'trial' }, analysis: { gauge: { factor: 'operator', layout: 'crossed', options: {} }, linearity: true } },
});
const errors = measured.errors.done.all;
const gauge = measured.gauge.done;
// The bias again, from the readings alone.
const apart = measured.records.map((r) => r.measured - r.reference);
const bias = apart.reduce((a, b) => a + b, 0) / apart.length;
agree('bias', errors.bias.mean.value, bias);
const covered = measured.records.filter((r) => Math.abs(r.measured - r.reference) <= 2 * r.uncertainty).length;

const short = (c) => ({ standard_deviation: c.standard_deviation, percent_of_study_variation: c.percent_study_variation.value, percent_of_tolerance: c.percent_tolerance.value, truncated: c.truncated });
record('measurement', {
  about: 'Statistics checked on readings with known variances, and a calibrated measurement on simulated pictures. No statement about a physical measurement system.',
  statistics: {
    studies: STUDIES,
    layout: { parts: PARTS, operators: PEOPLE, repeats: REPEATS },
    greatest_relative_difference_from_independent_sums: Number(worst.toPrecision(2)),
    variances: recovered,
    example: { interaction_kept: one.gauge.pooled_anova === null, distinct_categories: one.gauge.distinct_categories, gauge: grr ? short(grr) : undefined },
  },
  pictures: {
    readings: measured.readings,
    missing: measured.missing,
    bias_mm: bias,
    root_mean_square_mm: errors.root_mean_square.value,
    largest_mm: errors.largest_absolute.value,
    within_two_stated_uncertainties: [covered, measured.records.length],
    median_stated_uncertainty_mm: measured.records.map((r) => r.uncertainty).sort((a, b) => a - b)[Math.floor(measured.records.length / 2)],
    linearity: measured.linearity?.done?.fit,
    components: Object.fromEntries(gauge.components.map((c) => [c.source, short(c)])),
    distinct_categories: gauge.distinct_categories,
    decisions: measured.conformity,
    notes: measured.notes,
  },
});
console.log(`pictures: ${measured.readings} readings, bias ${(bias * 1000).toFixed(1)} µm, RMS ${(errors.root_mean_square.value * 1000).toFixed(1)} µm, ${covered} of ${measured.records.length} errors within twice the stated uncertainty`);
