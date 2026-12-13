// What the demonstrations share: `ov`, and the VisA images the showcase
// fetched (`examples/real-world-showcase`, CC BY 4.0). Nothing of the
// dataset is committed; `work/` is ignored by Git.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const here = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const root = resolve(here, '../..');
export const work = join(here, 'work');
mkdirSync(work, { recursive: true });
const exe = process.platform === 'win32' ? 'ov.exe' : 'ov';
export const OV = process.env.OV ?? join(root, 'target/release', exe);
export const visa = join(here, '../real-world-showcase/cache/visa/extracted');

/** One operation of `ov data do`; throws what it says when it is refused. */
export function ask(dataset, request, { version, agent = false, by = 'demonstration' } = {}) {
  const file = join(work, `request-${process.pid}.json`);
  writeFileSync(file, JSON.stringify(request));
  const args = ['data', 'do', dataset, `@${file}`, '--by', by, '--json', ...(version ? ['--version', version] : []), ...(agent ? ['--agent'] : [])];
  return ov(args);
}
export function ov(args) {
  if (!existsSync(OV)) throw new Error(`${OV} is missing: build it (README.md), or name it with OV`);
  const run = spawnSync(OV, args, { encoding: 'utf8', maxBuffer: 1 << 30 });
  let answer;
  try {
    answer = JSON.parse(run.stdout);
  } catch {
    throw new Error(`ov ${args.slice(0, 3).join(' ')}: exit ${run.status}\n${run.stderr}`);
  }
  // 1 is an answer ("the criteria are not met"), 2 is not.
  if (run.status !== 0 && run.status !== 1) throw new Error(`ov ${args.slice(0, 3).join(' ')}: ${JSON.stringify(answer.error ?? answer)}`);
  return answer;
}
export const edit = (dataset, e, options) => ask(dataset, { op: 'edit', edit: e }, options);
export const readJson = (file) => JSON.parse(readFileSync(file, 'utf8'));
/** JSON a person can read: what fits on a line is on one. */
function lines(value, indent = '') {
  const short = JSON.stringify(value);
  if (typeof value !== 'object' || value === null || short.length + indent.length <= 150) return short;
  const inner = `${indent}  `;
  const of = Array.isArray(value) ? value.map((v) => lines(v, inner)) : Object.entries(value).filter(([, v]) => v !== undefined).map(([k, v]) => `${JSON.stringify(k)}: ${lines(v, inner)}`);
  const [open, close] = Array.isArray(value) ? '[]' : '{}';
  return `${open}\n${inner}${of.join(`,\n${inner}`)}\n${indent}${close}`;
}
export function record(name, value) {
  writeFileSync(join(here, 'results', `${name}.json`), `${lines(value)}\n`);
}
/** A metric's value with its interval, or why there is none. */
export function metric(study, id, level = 0) {
  const m = study.summary.levels[level].metrics.find((x) => x.id === id);
  if (!m) return undefined;
  const round = (v) => (v === undefined ? undefined : Number(v.toPrecision(6)));
  return {
    value: m.value.value === undefined ? `undefined: ${m.value.undefined}` : round(m.value.value),
    ...(m.counts ? { of: m.counts } : {}),
    ...(m.interval?.lower !== undefined ? { interval: [round(m.interval.lower), round(m.interval.upper)], confidence: m.interval.confidence } : {}),
  };
}
