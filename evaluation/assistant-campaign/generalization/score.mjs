// Scores a saved workflow on a locked set of the generalization campaign,
// outside the assistant (docs/m9.5-real-model-campaign.md):
//
//   node score.mjs TASK WORKFLOW [--set test|holdout] [--out result.json]
//
// Runs `evaluate` (target/release/examples) in one process while watching
// its peak working set, then computes: false accepts and rejects, unknown and
// invalid outcomes, separately for genuine images and synthetic variants;
// AUROC where a score is published; localization against the known transform
// of each variant; measurement consistency against its known scale; latency;
// and what the workflow is made of. Absolute measurement accuracy is not
// computed: VisA holds no physical reference.
import { spawn } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ORT } from './baselines.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '../../..');
const exe = (p) => (process.platform === 'win32' ? `${p}.exe` : p);
const EVALUATE = join(repo, 'target/release/examples', exe('evaluate'));

/** What each task requires the workflow to publish (the task files say the same). */
export const OUTPUTS = {
  g1: { pose: { x: 'board_x', y: 'board_y', angle: 'board_angle' }, sizes: ['board_width', 'board_height'], points: [['usb_x', 'usb_y']] },
  g2: { score: 'score' },
  g3: { pose: { x: 'tube_x', y: 'tube_y', angle: 'tube_angle' }, sizes: ['tube_length', 'tube_width'], score: 'score' },
  g4: {},
  g5: {},
};

const number = (v) => {
  if (v == null) return null;
  if (typeof v === 'number') return v;
  if (typeof v === 'object' && typeof v.value === 'number') return v.value;
  return null;
};
const text = (v) => {
  if (v == null) return null;
  if (typeof v === 'string') return v;
  if (typeof v === 'boolean') return v ? 'true' : 'false';
  if (typeof v === 'object' && v.variant) return v.variant;
  return null;
};
const out = (row, name) => {
  const o = row.outputs?.[name];
  if (!o || o.validity?.state === 'invalid') return null;
  return o.value ?? null;
};

/** good, defective, unknown, or invalid with why. */
function decision(row) {
  if (row.status !== 'completed') return { is: 'invalid', why: row.error ?? `run ${row.status}` };
  const o = row.outputs?.outcome;
  if (!o) return { is: 'invalid', why: 'no output `outcome`' };
  if (o.validity?.state === 'invalid') return { is: 'invalid', why: 'outcome invalid' };
  const t = (text(o.value) ?? '').toLowerCase();
  if (['good', 'defective', 'unknown'].includes(t)) return { is: t };
  return { is: 'invalid', why: `outcome \`${t}\` is none of good, defective, unknown` };
}

function auroc(pairs) {
  const pos = pairs.filter((p) => p.label === 1).map((p) => p.score);
  const neg = pairs.filter((p) => p.label === 0).map((p) => p.score);
  if (!pos.length || !neg.length) return null;
  let wins = 0;
  for (const p of pos) for (const n of neg) wins += p > n ? 1 : p === n ? 0.5 : 0;
  return wins / (pos.length * neg.length);
}

const quantile = (values, q) => {
  const v = values.filter((x) => Number.isFinite(x)).sort((a, b) => a - b);
  return v.length ? v[Math.min(v.length - 1, Math.floor(q * v.length))] : null;
};

function confusion(rows) {
  const c = { n: rows.length, good: 0, defective: 0, false_accept: 0, false_reject: 0, unknown: 0, invalid: 0, correct: 0 };
  for (const r of rows) {
    c[r.expected] += 1;
    const d = r.decision.is;
    if (d === 'unknown') c.unknown += 1;
    else if (d === 'invalid') c.invalid += 1;
    else if (d === r.expected) c.correct += 1;
    else if (r.expected === 'defective' && d === 'good') c.false_accept += 1;
    else if (r.expected === 'good' && d === 'defective') c.false_reject += 1;
  }
  const rate = (k, of) => (c[of] ? c[k] / c[of] : null);
  // An unknown or invalid answer is no decision: it counts against the class it was.
  const goodRight = rows.filter((r) => r.expected === 'good' && r.decision.is === 'good').length;
  const badRight = rows.filter((r) => r.expected === 'defective' && r.decision.is === 'defective').length;
  return {
    ...c,
    false_accept_rate: rate('false_accept', 'defective'),
    false_reject_rate: rate('false_reject', 'good'),
    balanced_accuracy: c.good && c.defective ? (goodRight / c.good + badRight / c.defective) / 2 : null,
  };
}

/** What the workflow is made of. */
function anatomy(path) {
  const w = JSON.parse(readFileSync(path, 'utf8'));
  const nodes = Object.values(w.nodes ?? {});
  const types = {};
  let constants = 0;
  for (const n of nodes) {
    types[n.type] = (types[n.type] ?? 0) + 1;
    for (const b of Object.values(n.inputs ?? {})) if (b && typeof b === 'object' && 'const' in b) constants += 1;
  }
  const all = Object.keys(types);
  return {
    nodes: nodes.length,
    types: all.length,
    constants,
    inputs: Object.keys(w.inputs ?? {}).length,
    outputs: Object.keys(w.outputs ?? {}).length,
    subgraphs: Object.keys(w.subgraphs ?? {}).length,
    uses_fixture: all.some((t) => /fixture|place|pattern\.find|locate/.test(t)) || JSON.stringify(w).includes('"fixture"'),
    learned: all.filter((t) => t.startsWith('ai.')),
    classical: all.filter((t) => !t.startsWith('ai.') && !t.startsWith('core.') && !/identity|value\./.test(t)).length,
  };
}

/** Runs the evaluator, watching the highest working set of its process. */
function evaluate(workflow, expected, set, raw) {
  return new Promise((done, failed) => {
    const env = { ...process.env, ORT_DYLIB_PATH: process.env.ORT_DYLIB_PATH ?? ORT };
    const child = spawn(EVALUATE, [workflow, expected, set, raw], { stdio: 'ignore', env });
    let code = null;
    child.on('exit', (c) => (code = c));
    const look = `$m = 0; while (Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue) { $p = Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue; if ($p -and $p.PeakWorkingSet64 -gt $m) { $m = $p.PeakWorkingSet64 }; Start-Sleep -Milliseconds 100 }; $m`;
    const watch = spawn('powershell', ['-NoProfile', '-Command', look]);
    let t = '';
    watch.stdout.on('data', (d) => (t += d));
    watch.on('error', failed);
    watch.on('close', () => (code ? failed(new Error(`evaluate ended with ${code}`)) : done(Number(t.trim()) || null)));
  });
}

export async function score(task, workflow, set = 'test') {
  const dir = join(here, '..', 'projects', `eval-${task}`);
  const expected = join(dir, 'expected.json');
  const raw = join(dir, `raw-${set}.json`);
  if (!existsSync(EVALUATE)) throw new Error(`build it: cargo build --release -p ov-assist --features onnx --example evaluate`);
  const peak = await evaluate(resolve(workflow), expected, set, raw);
  const ran = JSON.parse(readFileSync(raw, 'utf8'));
  if (ran.error) return { task, set, opens: false, error: ran.error };
  const truth = new Map(JSON.parse(readFileSync(expected, 'utf8')).samples.map((s) => [s.image, s]));
  const want = OUTPUTS[task];
  const rows = ran.results.map((r) => ({ ...r, ...truth.get(r.image), decision: decision(r) }));
  const byKind = {};
  for (const kind of ['genuine', 'synthetic-mild', 'synthetic-strong']) byKind[kind] = confusion(rows.filter((r) => r.kind === kind));
  const outOfFrame = rows.filter((r) => r.kind === 'synthetic-out');
  const outs = outOfFrame.length
    ? { n: outOfFrame.length, unknown: outOfFrame.filter((r) => r.decision.is === 'unknown').length, rejected: outOfFrame.filter((r) => r.decision.is === 'defective').length, accepted: outOfFrame.filter((r) => r.decision.is === 'good').length, invalid: outOfFrame.filter((r) => r.decision.is === 'invalid').length }
    : null;
  let roc = null;
  // AUROC wherever a score is published (required in G2 and G3, optional elsewhere).
  const scoreName = want.score ?? 'score';
  if (rows.some((r) => r.outputs?.[scoreName])) {
    const pairs = rows.filter((r) => r.kind === 'genuine').map((r) => ({ label: r.expected === 'defective' ? 1 : 0, score: number(out(r, scoreName)) }));
    roc = pairs.every((p) => p.score != null) ? auroc(pairs) : { missing: pairs.filter((p) => p.score == null).length };
  }
  // Localization and measurement against the known transform of each variant.
  let localization = null;
  if (want.pose) {
    const genuine = new Map(rows.filter((r) => r.kind === 'genuine').map((r) => [r.group, r]));
    const errors = [];
    const angles = [];
    const sizes = [];
    let missing = 0;
    for (const v of rows.filter((r) => r.kind === 'synthetic-mild' || r.kind === 'synthetic-strong')) {
      const s = genuine.get(v.group);
      const rec = JSON.parse(readFileSync(join(dir, `${v.image}.json`), 'utf8'));
      const get = (r, k) => number(out(r, k));
      const [sx, sy, vx, vy] = [get(s, want.pose.x), get(s, want.pose.y), get(v, want.pose.x), get(v, want.pose.y)];
      if ([sx, sy, vx, vy].some((x) => x == null)) {
        missing += 1;
        continue;
      }
      const [[a, b], [c, d]] = rec.affine.matrix;
      const [ax, ay] = rec.affine.about;
      const [ox, oy] = rec.affine.then_add;
      const ex = a * (sx - ax) + b * (sy - ay) + ox;
      const ey = c * (sx - ax) + d * (sy - ay) + oy;
      errors.push(Math.hypot(vx - ex, vy - ey));
      const [sa, va] = [get(s, want.pose.angle), get(v, want.pose.angle)];
      if (sa != null && va != null) {
        // Image y points down: a positive rotation of the matrix turns clockwise on screen;
        // the error is the smaller of the two senses, modulo 180 (a symmetric part).
        const diff = (x) => Math.abs(((x % 180) + 270) % 180 - 90);
        angles.push(Math.min(diff(va - sa - rec.rotation_degrees), diff(va - sa + rec.rotation_degrees)));
      }
      for (const k of want.sizes ?? []) {
        const [ss, vs] = [get(s, k), get(v, k)];
        if (ss && vs) sizes.push(Math.abs(vs / ss / rec.scale - 1));
      }
    }
    localization = {
      compared: errors.length,
      missing,
      position_error_px: { p50: quantile(errors, 0.5), p95: quantile(errors, 0.95), max: quantile(errors, 1) },
      angle_error_degrees: { p50: quantile(angles, 0.5), p95: quantile(angles, 0.95) },
      size_relative_error: { p50: quantile(sizes, 0.5), p95: quantile(sizes, 0.95) },
    };
  }
  const ms = rows.filter((r) => r.kind === 'genuine').map((r) => r.ms);
  const invalidWhy = {};
  for (const r of rows.filter((x) => x.decision.is === 'invalid')) invalidWhy[r.decision.why.slice(0, 120)] = (invalidWhy[r.decision.why.slice(0, 120)] ?? 0) + 1;
  return {
    task,
    set,
    opens: true,
    images: rows.length,
    genuine: byKind.genuine,
    synthetic_mild: byKind['synthetic-mild'],
    synthetic_strong: byKind['synthetic-strong'],
    out_of_frame: outs,
    auroc_genuine: roc,
    localization,
    latency_ms: { p50: quantile(ms, 0.5), p95: quantile(ms, 0.95) },
    peak_memory_mb: peak ? Math.round(peak / 1048576) : null,
    invalid_reasons: invalidWhy,
    workflow: anatomy(workflow),
  };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [task, workflow] = process.argv.slice(2);
  const arg = (n, d) => (process.argv.includes(`--${n}`) ? process.argv[process.argv.indexOf(`--${n}`) + 1] : d);
  const result = await score(task, workflow, arg('set', 'test'));
  const text = `${JSON.stringify(result, null, 2)}\n`;
  if (arg('out')) writeFileSync(arg('out'), text);
  console.log(text);
}
