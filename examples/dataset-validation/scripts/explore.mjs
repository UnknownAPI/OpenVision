#!/usr/bin/env node
// Which pictures are alike, and what does "alike" mean? The boards of the
// reference and the development partition, by simple image values, by small
// pictures and by the features of a network. The test partition is not
// looked at. Needs the data set pcb.mjs makes.
//
//   node scripts/explore.mjs
import { join } from 'node:path';
import { ask, here, ov, record, work } from './common.mjs';

const dataset = join(work, 'pcb1');
const version = 'v0001';
const query = { condition: { is: 'any', of: ['reference', 'development'].map((partition) => ({ is: 'partition', partition })) } };
const rows = ov(['data', 'query', dataset, '--version', version, '--where', JSON.stringify(query.condition), '--limit', '500', '--json']).rows;
const ids = new Set(rows.map((r) => r.id));
const SOURCES = {
  image_values: { vectors: { kind: 'image_values' } },
  picture: { vectors: { kind: 'picture' } },
  network: { vectors: { kind: 'output', output: 'embedding' }, distance: 'cosine', workflow: { path: join(here, 'workflows/picture_features.ovflow.json') } },
};
const first = rows[0].id;
const results = {};
for (const [name, { workflow, ...request }] of Object.entries(SOURCES)) {
  const before = performance.now();
  const found = ask(dataset, { op: 'explore', request: { query, similar_to: first, listed: 500, diverse: 8, ...request }, ...(workflow ? { workflow } : {}) }, { version });
  if (found.points.length !== rows.length || found.points.some((p) => !ids.has(p.sample))) throw new Error(`${name}: ${found.points.length} of ${rows.length} pictures`);
  const labels = Object.groupBy(found.points, (p) => p.label ?? 'none');
  results[name] = {
    dimensions: found.dimensions,
    distance: request.distance ?? 'euclidean',
    variance_shown_by_the_map: Number(found.shown_variance.toFixed(3)),
    like_the_first: found.similar.slice(0, 5).map((s) => s.sample),
    most_unusual: found.unusual.slice(0, 5).map((s) => s.sample),
    diverse: found.diverse,
    // Labels most of the five nearest pictures do not have.
    unlike_their_neighbours: Object.fromEntries(Object.entries(labels).map(([label, all]) => [label, { pictures: found.doubtful.filter((d) => d.label === label).length, of: all.length }])),
    notes: found.notes,
  };
  console.log(`${name}: ${found.dimensions} numbers, ${JSON.stringify(results[name].unlike_their_neighbours)} (${((performance.now() - before) / 1000).toFixed(1)} s)`);
}
record('explore', { dataset: 'VisA PCB1, reference and development partitions', pictures: rows.length, first, sources: results });
