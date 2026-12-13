// Measures workflows with one or several builds of `ov`, so that "before" and
// "after" are taken on the same day, in turns, on a machine that does nothing
// else. Raw numbers of every round are kept.
//
//   node measure.mjs <name of the result> before=path/to/ov after=path/to/ov
//        [--rounds 7] [--iterations 15] [--only <text>] [--with after=--workers,8]
//
// One round: a new process of one build, 3 runs to warm up, then the measured
// ones; its median is one number. Builds take turns, and who begins changes.
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { cpus, freemem, platform, release, totalmem } from 'node:os';
import { join } from 'node:path';
import { here, repo, workloads } from './workloads.mjs';

const args = process.argv.slice(2);
const option = (name, usual) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? usual : args.splice(at, 2)[1];
};
const rounds = Number(option('rounds', 7));
const iterations = Number(option('iterations', 15));
const only = option('only', '');
const extra = Object.fromEntries(option('with', '').split(';').filter(Boolean).map((t) => [t.slice(0, t.indexOf('=')), t.slice(t.indexOf('=') + 1).split(',')]));
const [name, ...given] = args;
const builds = Object.fromEntries(given.map((t) => [t.slice(0, t.indexOf('=')), t.slice(t.indexOf('=') + 1)]));
if (!name || !given.length) throw new Error('node measure.mjs <name> <label>=<path to ov> …');

const sorted = (list) => [...list].sort((a, b) => a - b);
const median = (list) => sorted(list)[list.length >> 1];
/** Two-sided Mann-Whitney U test, exact for small samples without ties. */
export function mannWhitney(a, b) {
  const u = a.reduce((sum, x) => sum + b.reduce((s, y) => s + (x < y ? 1 : x === y ? 0.5 : 0), 0), 0);
  const ways = Array.from({ length: a.length + 1 }, () => Array.from({ length: b.length + 1 }, () => null));
  const count = (m, n) => (ways[m][n] ??= m === 0 || n === 0 ? [1] : (() => {
    const [x, y] = [count(m - 1, n), count(m, n - 1)];
    return Array.from({ length: m * n + 1 }, (_, i) => (x[i - n] ?? 0) + (y[i] ?? 0));
  })());
  const all = count(a.length, b.length);
  const total = all.reduce((s, v) => s + v, 0);
  const low = Math.min(u, a.length * b.length - u);
  return Math.min(1, (2 * all.slice(0, Math.floor(low) + 1).reduce((s, v) => s + v, 0)) / total);
}
const inputs = (w) => Object.entries(w.inputs).flatMap(([k, v]) => ['-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]);
function bench(ov, w, more) {
  const { status, stdout, stderr } = spawnSync(ov, ['bench', w.workflow, ...inputs(w), '--iterations', String(iterations), '--warmup', '3', '--diagnostics', 'off', '--json', ...more], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(`${w.name}: ${stderr.slice(0, 800) || stdout.slice(0, 800)}`);
  return JSON.parse(stdout);
}
const cold = (ov, w, more) => {
  const started = performance.now();
  const { status } = spawnSync(ov, ['run', w.workflow, ...inputs(w), '--trace', 'minimal', ...more], { stdio: 'ignore' });
  return status === 2 ? null : performance.now() - started;
};

const found = [];
const left = [];
for (const w of workloads().filter((x) => x.name.includes(only))) {
  if (w.missing.length) {
    left.push({ name: w.name, missing: w.missing.length });
    console.log(`${w.name}: left out, files are missing`);
    continue;
  }
  const taken = Object.fromEntries(Object.keys(builds).map((b) => [b, { rounds: [], cold: [] }]));
  const order = Object.keys(builds);
  for (let round = 0; round < rounds; round++) {
    for (const build of round % 2 ? [...order].reverse() : order) {
      const more = extra[build] ?? [];
      const report = bench(builds[build], w, more);
      taken[build].rounds.push({ total: report.total, overhead: report.overhead, nodes: report.nodes.map((n) => [n.node, n.node_type, n.stats.median_ns]), memory: report.memory ?? undefined });
      if (round < 3) taken[build].cold.push(cold(builds[build], w, more.filter((x) => !x.startsWith('--iter'))));
    }
  }
  const summary = Object.fromEntries(order.map((b) => {
    const medians = taken[b].rounds.map((r) => r.total.median_ns / 1e6);
    const nodes = taken[b].rounds[0].nodes.map(([node, type], i) => ({ node, type, ms: median(taken[b].rounds.map((r) => r.nodes[i][2] / 1e6)) })).sort((x, y) => y.ms - x.ms);
    return [b, { median_ms: median(medians), lowest_ms: Math.min(...medians), highest_ms: Math.max(...medians), p95_ms: median(taken[b].rounds.map((r) => r.total.p95_ns / 1e6)), overhead_ms: median(taken[b].rounds.map((r) => r.overhead.median_ns / 1e6)), cold_process_ms: median(taken[b].cold), slowest: nodes.slice(0, 6) }];
  }));
  if (order.length === 2) {
    const [a, b] = order.map((x) => taken[x].rounds.map((r) => r.total.median_ns));
    const p = mannWhitney(a, b);
    summary.comparison = { ratio: summary[order[1]].median_ms / summary[order[0]].median_ms, p, says: p < 0.05 ? (median(b) < median(a) ? `${order[1]} is faster` : `${order[1]} is slower`) : 'no difference shown' };
  }
  found.push({ name: w.name, kind: w.kind, summary, raw: taken });
  console.log(w.name, order.map((b) => `${b} ${summary[b].median_ms.toFixed(2)} ms`).join('  '), summary.comparison ? `x${summary.comparison.ratio.toFixed(3)} p=${summary.comparison.p.toFixed(3)} ${summary.comparison.says}` : summary[order[0]].slowest.slice(0, 3).map((n) => `${n.node} ${n.ms.toFixed(1)}`).join(', '));
}
const git = (...a) => execFileSync('git', ['-C', repo, ...a], { encoding: 'utf8' }).trim();
const report = {
  schema: 'openvision.performance',
  schema_version: 1,
  taken: new Date().toISOString(),
  machine: { system: `${platform()} ${release()}`, processor: cpus()[0].model.trim(), logical_processors: cpus().length, memory_gib: +(totalmem() / 2 ** 30).toFixed(1), free_memory_gib: +(freemem() / 2 ** 30).toFixed(1) },
  builds: Object.fromEntries(Object.entries(builds).map(([b, path]) => [b, { version: execFileSync(path, ['--version'], { encoding: 'utf8' }).trim(), options: extra[b] ?? [] }])),
  commit: git('rev-parse', 'HEAD'),
  method: { rounds, iterations, warmup: 3, diagnostics: 'off', profile: 'release, features opencv,onnx', number: 'median of the rounds; a round is the median of its runs in a process of its own', test: 'Mann-Whitney, two-sided, over the rounds' },
  left_out: left,
  workloads: found,
};
mkdirSync(join(here, 'results'), { recursive: true });
writeFileSync(join(here, 'results', `${name}.json`), `${JSON.stringify(report)}\n`);
