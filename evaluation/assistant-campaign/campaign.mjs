// A real-model verification campaign (docs/m9.5-real-model-campaign.md):
// every task with every provider file, through `ov-assist`, each run
// recorded, the spending added up and the campaign stopped before its cap.
//
//   node evaluation/assistant-campaign/campaign.mjs --providers providers/a.json,providers/b.json \
//        [--tasks 1-,3-] [--cap 20] [--out results/<name>]
//
// Each provider file names the model (`model`), chosen at campaign time from
// what the provider lists; nothing here names one. Keys come from the
// environment variable a provider file names and are never printed. A run's
// own limit (`limits.usd` of the task) bounds it; the campaign's `--cap`
// bounds the sum: no run starts when what is spent plus that run's limit
// would pass it.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { homedir } from 'node:os';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const providers = (arg('providers', '') || '').split(',').filter(Boolean).map((p) => resolve(here, p));
const wanted = (arg('tasks', '') || '').split(',').filter(Boolean);
const cap = Number(arg('cap', '0'));
// A lower limit per run than the task's own (smaller models), in US dollars.
const runLimit = arg('usd', null);
const repeat = Number(arg('repeat', '1'));
const stamp = new Date().toISOString().replace(/[:.]/g, '').slice(0, 15);
const out = resolve(here, arg('out', `results/${stamp}`));
const exe = arg('runner', join(root, 'target', 'release', process.platform === 'win32' ? 'ov-assist.exe' : 'ov-assist'));

if (providers.length === 0 || !(cap > 0)) {
  console.error('usage: campaign.mjs --providers providers/a.json[,…] --cap USD [--tasks prefix,…] [--out folder]');
  process.exit(2);
}
if (!existsSync(exe)) {
  console.error(`build it first: cargo build --release -p ov-assist (${exe})`);
  process.exit(2);
}
const tasks = readdirSync(join(here, 'tasks'))
  .filter((f) => f.endsWith('.json') && !f.startsWith('.') && (wanted.length === 0 || wanted.some((w) => f.startsWith(w))))
  .sort();
mkdirSync(out, { recursive: true });

let spent = 0;
const runs = [];
for (const provider of providers) {
  for (const task of tasks) {
    const spec = JSON.parse(readFileSync(join(here, 'tasks', task), 'utf8'));
    if (runLimit) spec.limits = { ...spec.limits, usd: Number(runLimit) };
    const limit = spec.limits?.usd ?? 1;
    for (let round = 1; round <= repeat; round++) {
    if (spent + limit > cap) {
      console.log(`stopped before ${task} with ${basename(provider)}: ${spent.toFixed(2)} spent, the run may cost up to ${limit}, the cap is ${cap}`);
      runs.push({ task, provider: basename(provider), skipped: 'cap' });
      continue;
    }
    if (spent + limit > cap) {
      console.log(`stopped before ${task} round ${round}: ${spent.toFixed(2)} spent, up to ${limit} more, cap ${cap}`);
      runs.push({ task, provider: basename(provider), round, skipped: 'cap' });
      continue;
    }
    const suffix = repeat > 1 ? `--r${round}` : '';
    const record = join(out, `${task.replace('.json', '')}--${basename(provider, '.json')}${suffix}.json`);
    // The task as run (with the limit applied) beside the others, so that its project resolves alike.
    const taskFile = join(here, 'tasks', `.run-${process.pid}-${task}`);
    writeFileSync(taskFile, JSON.stringify(spec));
    const began = Date.now();
    const done = spawnSync(exe, ['run', taskFile, '--provider', provider, '--out', record], { encoding: 'utf8', maxBuffer: 1 << 28 });
    rmSync(taskFile, { force: true });
    // Records are committed: the home folder (the user's name) is said as ~.
    if (existsSync(record)) {
      const home = homedir();
      const spellings = [home, home.replace(/\\/g, '/'), JSON.stringify(home).slice(1, -1)];
      let text = readFileSync(record, 'utf8');
      for (const h of spellings) text = text.split(h).join('~');
      writeFileSync(record, text);
    }
    let r = null;
    try {
      r = JSON.parse(done.stdout);
    } catch {
      r = { ok: false, error: { code: 'unreadable', message: done.stderr.slice(-500) } };
    }
    const cost = r.spent?.usage?.cost ?? 0;
    spent += cost;
    const line = {
      task: task.replace('.json', ''),
      round,
      record: basename(record),
      provider: basename(provider, '.json'),
      model: r.model?.id ?? null,
      exit: done.status,
      error: r.error ?? null,
      checks: (r.checks ?? []).map((c) => [c.check, c.passed]),
      passed: done.status === 0,
      cost_usd: cost,
      cost_source: r.spent?.usage?.cost_source ?? null,
      input_tokens: r.spent?.usage?.input_tokens ?? null,
      cached_input_tokens: r.spent?.usage?.cached_input_tokens ?? null,
      output_tokens: r.spent?.usage?.output_tokens ?? null,
      requests: r.spent?.requests ?? null,
      tool_calls: r.spent?.tool_calls ?? null,
      seconds: (Date.now() - began) / 1000,
      first_text_seconds: (r.turns ?? []).map((t) => t.first_text_seconds),
    };
    runs.push(line);
    // The account has no credits left: every further request is refused.
    if (JSON.stringify(r).includes('"billing"') || JSON.stringify(r).includes('HTTP 402')) {
      console.log('stopped: the provider account has no credits left (HTTP 402)');
      writeFileSync(join(out, 'summary.json'), `${JSON.stringify({ format: 'openvision.assist-campaign', format_version: 1, cap_usd: cap, spent_usd: spent, stopped: 'billing', runs }, null, 2)}\n`);
      process.exit(3);
    }
    console.log(`${line.passed ? 'pass' : 'FAIL'} ${line.task} ${line.provider} ${line.model ?? ''}: $${cost.toFixed(3)}, ${line.requests ?? '?'} requests, ${line.tool_calls ?? '?'} calls, ${line.seconds.toFixed(0)} s (campaign ${spent.toFixed(2)} of ${cap})`);
    writeFileSync(join(out, 'summary.json'), `${JSON.stringify({ format: 'openvision.assist-campaign', format_version: 1, cap_usd: cap, spent_usd: spent, runs }, null, 2)}\n`);
    }
  }
}
writeFileSync(join(out, 'summary.json'), `${JSON.stringify({ format: 'openvision.assist-campaign', format_version: 1, cap_usd: cap, spent_usd: spent, runs }, null, 2)}\n`);
console.log(`\n${runs.filter((r) => r.passed).length} of ${runs.length} passed; USD ${spent.toFixed(2)} spent of the cap ${cap}. Records: ${out}`);
