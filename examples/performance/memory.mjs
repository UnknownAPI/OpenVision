// The most memory a process held while it ran a workload again and again, in two
// builds: the highest working set, as Windows counts it. It includes the
// program, its libraries and the models.
//
//   node memory.mjs before=path/to/ov after=path/to/other/ov [--rounds 3]
//
// Windows only. Writes results/memory.json.
import { spawn, spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { here, workloads } from './workloads.mjs';

/** Runs `program` and gives its highest working set in bytes. */
export const highest = (program, args) =>
  new Promise((done, failed) => {
    const child = spawn(program, args, { stdio: 'ignore' });
    let code = null;
    child.on('exit', (c) => (code = c));
    // `ov` may hand over to a process of its own: the largest of the family counts.
    const look = `$m = 0; $of = @(); while (Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue) {
      if ($of.Count -eq 0) { $of = @(Get-CimInstance Win32_Process -Filter 'ParentProcessId = ${child.pid}' | Where-Object Name -like 'ov*' | ForEach-Object ProcessId) }
      foreach ($p in @(Get-Process -Id (@(${child.pid}) + $of) -ErrorAction SilentlyContinue)) { if ($p.PeakWorkingSet64 -gt $m) { $m = $p.PeakWorkingSet64 } }
      Start-Sleep -Milliseconds 20 }; $m`;
    const watch = spawn('powershell', ['-NoProfile', '-Command', look]);
    let text = '';
    watch.stdout.on('data', (d) => (text += d));
    watch.on('error', failed);
    watch.on('close', () => {
      const bytes = Number(text.trim());
      if (code) failed(new Error(`${args.join(' ')} ended with ${code}`));
      else if (!(bytes > 0)) failed(new Error('the process ended before it was looked at'));
      else done(bytes);
    });
  });

/** How often to run a workload so that its process lives for some seconds. */
export const often = (program, args) => {
  const { stdout } = spawnSync(program, [...args, '--iterations', '5', '--warmup', '1', '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  return Math.max(40, Math.ceil(5e9 / JSON.parse(stdout).total.median_ns));
};

if (resolve(process.argv[1] ?? '') === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const rounds = args.includes('--rounds') ? Number(args[args.indexOf('--rounds') + 1]) : 3;
  const builds = args.filter((a) => /^\w+=/.test(a)).map((a) => [a.slice(0, a.indexOf('=')), a.slice(a.indexOf('=') + 1)]);
  const median = (v) => [...v].sort((a, b) => a - b)[v.length >> 1];
  const found = [];
  for (const w of workloads().filter((x) => !x.missing.length)) {
    const inputs = Object.entries(w.inputs).flatMap(([k, v]) => ['-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]);
    const iterations = String(Math.min(...builds.map(([, ov]) => often(ov, ['bench', w.workflow, ...inputs]))));
    const taken = Object.fromEntries(builds.map(([b]) => [b, []]));
    for (let round = 0; round < rounds; round++)
      for (const [b, ov] of round % 2 ? [...builds].reverse() : builds) taken[b].push((await highest(ov, ['bench', w.workflow, ...inputs, '--iterations', iterations, '--warmup', '0', '--diagnostics', 'off', '--json'])) / 1e6);
    const mb = Object.fromEntries(Object.entries(taken).map(([b, v]) => [b, median(v)]));
    found.push({ name: w.name, highest_working_set_mb: mb, raw: taken });
    console.log(w.name.padEnd(44), Object.entries(mb).map(([b, v]) => `${b} ${v.toFixed(0)} MB`).join('  '));
  }
  const short = (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toPrecision(5)) : v);
  writeFileSync(join(here, 'results/memory.json'), `${JSON.stringify({ schema: 'openvision.performance.memory', schema_version: 1, taken: new Date().toISOString(), processor: cpus()[0].model.trim(), method: { runs: 'as many as take the faster build some seconds, at least 40', rounds }, workloads: found }, short, 1)}\n`);
}
