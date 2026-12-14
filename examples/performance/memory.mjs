// The most memory a process held while it ran a workload 40 times, in two
// builds: the highest working set, as Windows counts it. It includes the
// program, its libraries and the models.
//
//   node memory.mjs before=path/to/ov after=path/to/other/ov [--rounds 3]
//
// Windows only. Writes results/memory.json.
import { spawn } from 'node:child_process';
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
    const watch = spawn('powershell', ['-NoProfile', '-Command', `$m = 0; while ($p = Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue) { if ($p.PeakWorkingSet64 -gt $m) { $m = $p.PeakWorkingSet64 }; Start-Sleep -Milliseconds 20 }; $m`]);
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

if (resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const rounds = args.includes('--rounds') ? Number(args[args.indexOf('--rounds') + 1]) : 3;
  const builds = args.filter((a) => /^\w+=/.test(a)).map((a) => [a.slice(0, a.indexOf('=')), a.slice(a.indexOf('=') + 1)]);
  const median = (v) => [...v].sort((a, b) => a - b)[v.length >> 1];
  const found = [];
  for (const w of workloads().filter((x) => !x.missing.length)) {
    const inputs = Object.entries(w.inputs).flatMap(([k, v]) => ['-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]);
    const taken = Object.fromEntries(builds.map(([b]) => [b, []]));
    for (let round = 0; round < rounds; round++)
      for (const [b, ov] of round % 2 ? [...builds].reverse() : builds) taken[b].push((await highest(ov, ['bench', w.workflow, ...inputs, '--iterations', '40', '--warmup', '0', '--diagnostics', 'off', '--json'])) / 1e6);
    const mb = Object.fromEntries(Object.entries(taken).map(([b, v]) => [b, median(v)]));
    found.push({ name: w.name, highest_working_set_mb: mb, raw: taken });
    console.log(w.name.padEnd(44), Object.entries(mb).map(([b, v]) => `${b} ${v.toFixed(0)} MB`).join('  '));
  }
  const short = (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toPrecision(5)) : v);
  writeFileSync(join(here, 'results/memory.json'), `${JSON.stringify({ schema: 'openvision.performance.memory', schema_version: 1, taken: new Date().toISOString(), processor: cpus()[0].model.trim(), method: { runs: 40, rounds }, workloads: found }, short, 1)}\n`);
}
