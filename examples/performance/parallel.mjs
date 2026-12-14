// The same inspection with more and more threads: is the result the same, how
// long does it take, what does it hold in memory, and how soon does it stop.
//
//   node parallel.mjs path/to/ov [--rounds 5] [--iterations 15]
//
// Nothing else may be running. Windows only for the memory (the highest
// working set of the process). Writes results/parallel.json.
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join } from 'node:path';
import { highest, often } from './memory.mjs';
import { here, workloads } from './workloads.mjs';

const args = process.argv.slice(2);
const option = (name, usual) => (args.includes(name) ? Number(args[args.indexOf(name) + 1]) : usual);
const ov = args[0];
const [rounds, iterations] = [option('--rounds', 5), option('--iterations', 15)];
const THREADS = [1, 2, 4, 8, 16];
// What the pieces are, and how many: for the throughput of pieces.
const PIECES = { 'multiple components 4096x3000': 60, '1000 components 4096x3000': 1000, capsules: null, 'PCB, trained hybrid': null, 'industrial inspection 4096x3000': null, '8 independent branches 4096x3000': 8, 'nested functions': null };

const inputs = (w) => Object.entries(w.inputs).flatMap(([k, v]) => ['-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]);
const call = (...given) => {
  const { stdout, stderr } = spawnSync(ov, given.map(String), { encoding: 'utf8', maxBuffer: 1 << 30 });
  try {
    return JSON.parse(stdout);
  } catch {
    throw new Error(stderr.slice(0, 600));
  }
};
/** Everything a run says except times and which thread did it. */
const passing = new Set(['thread', 'copies', 'cache', 'skipped', 'partial', 'nested_omitted']);
const lasting = (v) => (Array.isArray(v) ? v.map(lasting) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).filter(([k]) => !k.endsWith('_ns') && !passing.has(k)).map(([k, x]) => [k, lasting(x)])) : v);
const median = (v) => [...v].sort((a, b) => a - b)[v.length >> 1];

const memory = (w, threads) => highest(ov, ['bench', w.workflow, ...inputs(w), '--iterations', String((w.often ??= often(ov, ['bench', w.workflow, ...inputs(w)]))), '--warmup', '0', '--diagnostics', 'off', '--threads', String(threads), '--json']);

const found = [];
for (const w of workloads().filter((x) => x.name in PIECES && !x.missing.length)) {
  const reports = THREADS.map((n) => lasting(call('run', w.workflow, ...inputs(w), '--json', '--trace', 'debug', '--threads', n)));
  const equal = reports.map((r) => JSON.stringify(r) === JSON.stringify(reports[0]));
  const taken = Object.fromEntries(THREADS.map((n) => [n, []]));
  for (let round = 0; round < rounds; round++) {
    for (const n of round % 2 ? [...THREADS].reverse() : THREADS) {
      const { total } = call('bench', w.workflow, ...inputs(w), '--iterations', iterations, '--warmup', 3, '--diagnostics', 'off', '--threads', n, '--json');
      taken[n].push({ median_ms: total.median_ns / 1e6, p95_ms: total.p95_ns / 1e6 });
    }
  }
  const one = median(taken[1].map((r) => r.median_ms));
  const rows = [];
  for (const [i, n] of THREADS.entries()) {
    const ms = median(taken[n].map((r) => r.median_ms));
    rows.push({ threads: n, same_report_as_one_thread: equal[i], median_ms: ms, lowest_ms: Math.min(...taken[n].map((r) => r.median_ms)), highest_ms: Math.max(...taken[n].map((r) => r.median_ms)), p95_ms: median(taken[n].map((r) => r.p95_ms)), times_one_thread: one / ms, per_second: 1000 / ms, ...(PIECES[w.name] ? { pieces_per_second: (1000 * PIECES[w.name]) / ms } : {}), highest_working_set_mb: (await memory(w, n)) / 1e6 });
  }
  // Told to stop in the middle: how long after the limit does it answer?
  const limit = Math.max(1, Math.round(one / 4));
  const stopped = [1, 16].map((n) => {
    const late = [];
    let status = null;
    for (let i = 0; i < 7; i++) {
      const report = call('run', w.workflow, ...inputs(w), '--json', '--trace', 'minimal', '--threads', n, '--max-duration-ms', limit);
      status = report.status ?? report.report?.status;
      late.push((report.total_duration_ns ?? report.report?.total_duration_ns) / 1e6 - limit);
    }
    return { threads: n, limit_ms: limit, status, answered_after_the_limit_ms: median(late), at_most_ms: Math.max(...late) };
  });
  found.push({ name: w.name, rows, stopped });
  console.log(w.name);
  for (const r of rows) console.log(`  ${String(r.threads).padStart(2)} threads ${r.median_ms.toFixed(2).padStart(8)} ms  x${r.times_one_thread.toFixed(2)}  ${r.highest_working_set_mb.toFixed(0)} MB  ${r.same_report_as_one_thread ? 'same report' : 'ANOTHER REPORT'}`);
  for (const s of stopped) console.log(`  stopped after ${s.limit_ms} ms with ${s.threads} threads: ${s.status}, ${s.answered_after_the_limit_ms.toFixed(1)} ms later (at most ${s.at_most_ms.toFixed(1)})`);
}
mkdirSync(join(here, 'results'), { recursive: true });
const short = (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toPrecision(5)) : v);
writeFileSync(join(here, 'results/parallel.json'), `${JSON.stringify({ schema: 'openvision.performance.parallel', schema_version: 1, taken: new Date().toISOString(), processor: cpus()[0].model.trim(), logical_processors: cpus().length, method: { rounds, iterations, warmup: 3, diagnostics: 'off' }, workloads: found }, short, 1)}\n`);
