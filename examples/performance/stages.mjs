// Where the time of the trained board inspection goes, stage by stage, in two
// builds, each with the threads it takes by itself; the steps of this workflow
// wait for each other, so that stages hardly overlap. M9 also with one thread.
//
//   node stages.mjs before=path/to/ov after=path/to/other/ov [--rounds 5]
//
// Nothing else may be running. Writes results/stages.json.
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join } from 'node:path';
import { here, workloads } from './workloads.mjs';

const args = process.argv.slice(2);
const rounds = args.includes('--rounds') ? Number(args[args.indexOf('--rounds') + 1]) : 5;
const builds = Object.entries(Object.fromEntries(args.filter((a) => /^\w+=/.test(a)).map((a) => [a.slice(0, a.indexOf('=')), a.slice(a.indexOf('=') + 1)])));
const work = workloads().find((w) => w.name === 'PCB, trained hybrid');
if (work.missing.length) throw new Error(`missing: ${work.missing.join(', ')}`);
const inputs = Object.entries(work.inputs).flatMap(([k, v]) => ['-i', `${k}=${v}`]);

const STAGES = [
  ['reading the picture', (n) => n.node_type === 'std.image.load'],
  ['localization', (n) => /^(gray|pattern|locate)$/.test(n.node)],
  ['alignment', (n) => /^(board|pose)$/.test(n.node)],
  ['opening the model', (n) => /^ai\.model/.test(n.node_type)],
  ['preprocessing', (n) => /preprocess|from_image/.test(n.node_type)],
  ['inference', (n) => n.node_type === 'ai.infer'],
  ['postprocessing and region analysis', (n) => /anomal|segment|threshold|region|blob|contour|tensor|resize|field/.test(`${n.node_type} ${n.node}`)],
  ['everything else', () => true],
];
const median = (v) => [...v].sort((a, b) => a - b)[v.length >> 1];
const bench = (ov, ...more) => {
  const { stdout, stderr, status } = spawnSync(ov, ['bench', work.workflow, ...inputs, '--iterations', '25', '--warmup', '3', '--json', ...more], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(stderr.slice(0, 800));
  return JSON.parse(stdout);
};
const knows = (ov, flag) => spawnSync(ov, ['bench', '--help'], { encoding: 'utf8' }).stdout.includes(flag);

const results = {};
for (const [name] of builds) results[name] = { whole_ms: [], one_thread_ms: [], engine_ms: [], diagnostics_full_ms: [], stages: Object.fromEntries(STAGES.map(([s]) => [s, []])), nodes: {} };
for (let round = 0; round < rounds; round++) {
  for (const [name, ov] of round % 2 ? [...builds].reverse() : builds) {
    const r = results[name];
    const all = bench(ov, '--diagnostics', 'off');
    r.whole_ms.push(all.total.median_ns / 1e6);
    r.engine_ms.push(all.overhead.median_ns / 1e6);
    r.diagnostics_full_ms.push(bench(ov, '--diagnostics', 'full').total.median_ns / 1e6);
    if (knows(ov, '--threads')) r.one_thread_ms.push(bench(ov, '--diagnostics', 'off', '--threads', '1').total.median_ns / 1e6);
    const sums = Object.fromEntries(STAGES.map(([s]) => [s, 0]));
    for (const n of all.nodes) {
      const [stage] = STAGES.find(([, is]) => is(n));
      sums[stage] += n.stats.median_ns / 1e6;
      r.nodes[n.node] = { type: n.node_type, stage };
    }
    for (const [s, ms] of Object.entries(sums)) r.stages[s].push(ms);
  }
}
const summary = Object.fromEntries(Object.entries(results).map(([name, r]) => [name, { whole_ms: median(r.whole_ms), one_thread_ms: r.one_thread_ms.length ? median(r.one_thread_ms) : null, engine_ms: median(r.engine_ms), diagnostics_full_ms: median(r.diagnostics_full_ms), stages_ms: Object.fromEntries(Object.entries(r.stages).map(([s, v]) => [s, median(v)])), nodes: r.nodes }]));
const short = (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toPrecision(5)) : v);
writeFileSync(join(here, 'results/stages.json'), `${JSON.stringify({ schema: 'openvision.performance.stages', schema_version: 1, taken: new Date().toISOString(), workload: work.name, processor: cpus()[0].model.trim(), method: { rounds, iterations: 25, warmup: 3, stages: 'medians of the nodes; they need not add up to the median of the whole' }, summary, raw: results }, short, 1)}\n`);
console.log(JSON.stringify(summary, short, 1));
