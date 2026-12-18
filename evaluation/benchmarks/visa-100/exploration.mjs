// Where the calls of the recorded runs went, from the run records alone
// (results/*.json): reading and searching, building, running, looking at
// images, datasets. For the question why agents explored the catalog
// instead of constructing workflows (docs/m9.5-real-model-campaign.md).
//
//     node evaluation/benchmarks/visa-100/exploration.mjs
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const folder = join(here, 'results');
const KIND = [
  ['build', /^(new_workflow|edit_workflow|create_starter_workflow|propose_change|save_workflow|set_binding|create_resource)$/],
  ['run', /^(run_workflow|run_samples|run_test|validate_workflow|check_workflow|run_batch)$/],
  ['look', /(get_image|get_output|sample_values|sample_image|image_|measure)/],
  ['data', /^(data_|eval_|study|train_|optimize_)/],
  ['explore', /./],
];
const kind = (tool) => KIND.find(([, re]) => re.test(tool))[0];

const runs = [];
const explored = {};
for (const name of readdirSync(folder).filter((f) => /-stage\d+-/.test(f) && !f.includes('reference'))) {
  const r = JSON.parse(readFileSync(join(folder, name), 'utf8'));
  const calls = r.calls ?? [];
  const first = calls.findIndex((c) => kind(c.tool) === 'build');
  const by = {};
  for (const c of calls) by[kind(c.tool)] = (by[kind(c.tool)] ?? 0) + 1;
  const before = first < 0 ? calls : calls.slice(0, first);
  for (const c of before) if (kind(c.tool) === 'explore') explored[c.tool] = (explored[c.tool] ?? 0) + 1;
  runs.push({
    run: name.slice(0, 17),
    stage: r.stage,
    model: r.model,
    calls: calls.length,
    ...by,
    first_build: first < 0 ? null : first,
    bytes_before_build: before.reduce((a, c) => a + (c.result_bytes ?? 0), 0),
    refused: calls.filter((c) => !c.ok).length,
    refused_before_build: before.filter((c) => !c.ok).length,
    passed: r.check?.passed ?? null,
  });
}
const building = runs.filter((r) => [5, 7, 8, 11].includes(Number(r.stage)));
const summary = {
  runs: runs.length,
  building_stages: {
    runs: building.length,
    never_built: building.filter((r) => r.first_build === null).length,
    calls: building.reduce((a, r) => a + r.calls, 0),
    calls_before_first_build: building.reduce((a, r) => a + (r.first_build ?? r.calls), 0),
    refused_before_first_build: building.reduce((a, r) => a + r.refused_before_build, 0),
    result_kb_before_first_build: Math.round(building.reduce((a, r) => a + r.bytes_before_build, 0) / 1024),
  },
  explored_before_building: Object.entries(explored).sort((a, b) => b[1] - a[1]).slice(0, 15),
  runs_table: runs,
};
console.log(JSON.stringify(summary, null, 2));
