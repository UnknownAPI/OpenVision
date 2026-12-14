// Do two builds compute the same? Runs every workload with both and compares
// the whole report: published outputs and their validity in full, every output
// of every node by the first 120 characters of its text (of an image: size,
// format, frame), diagnostics, errors. Times, threads and how a result was come
// by are left out; nothing else is, and no tolerance is applied.
//
//   node equal.mjs path/to/ov path/to/other/ov [--only text] [--with=--flag,value]
//
// Exit code: 0 all equal, 1 a difference, 2 could not be compared.
import { spawnSync } from 'node:child_process';
import { workloads } from './workloads.mjs';

const argv = process.argv.slice(2);
const [before, after] = argv.filter((a) => !a.startsWith('--')).slice(0, 2);
const value = (name) => argv.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3);
if (!before || !after) {
  console.error('usage: node equal.mjs BEFORE AFTER [--only=text] [--with=--flag,value]');
  process.exit(2);
}
const more = value('with')?.split(',') ?? [];
const only = value('only');

const inputs = (w) => Object.entries(w.inputs).flatMap(([k, v]) => ['-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]);
const run = (ov, w, extra) => {
  const { stdout, stderr } = spawnSync(ov, ['run', w.workflow, ...inputs(w), '--json', '--trace', 'debug', ...extra], { encoding: 'utf8', maxBuffer: 1 << 30 });
  try {
    return JSON.parse(stdout);
  } catch {
    throw new Error(`${ov} gave no report for ${w.name}: ${stderr.slice(0, 400)}`);
  }
};

const passing = new Set(['thread', 'copies', 'cache', 'skipped', 'partial', 'nested_omitted']);
const lasting = (v) => {
  if (Array.isArray(v)) return v.map(lasting);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([k]) => !k.endsWith('_ns') && !passing.has(k)).map(([k, x]) => [k, lasting(x)]));
  return v;
};
const difference = (a, b, path = '') => {
  if (a === b) return null;
  if (a && b && typeof a === 'object' && typeof b === 'object') {
    for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const found = difference(a[key], b[key], `${path}/${key}`);
      if (found) return found;
    }
    return null;
  }
  return `${path}: ${JSON.stringify(a)?.slice(0, 200)} / ${JSON.stringify(b)?.slice(0, 200)}`;
};

let different = 0;
for (const w of workloads()) {
  if (only && !w.name.includes(only)) continue;
  const found = difference(lasting(run(before, w, [])), lasting(run(after, w, more)));
  console.log(`${found ? 'DIFFERENT' : 'equal    '} ${w.name}${found ? `\n    ${found}` : ''}`);
  different += found ? 1 : 0;
}
process.exit(different ? 1 : 0);
