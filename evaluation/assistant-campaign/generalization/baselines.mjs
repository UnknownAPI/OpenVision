// Independent baselines for the generalization campaign, built without the
// assistant and under the same rules it has: fitted on development images,
// a threshold chosen on validation, never on the locked sets.
//
//   node baselines.mjs TASK          writes projects/baselines/<task>/anomaly.ovflow.json
//
// The learned baseline is the showcase's anomaly inspection (frozen
// SqueezeNet features, per-cell Gaussian statistics of good parts;
// examples/real-world-showcase/anomaly-inspection), with `outcome` made
// good or defective. Needs the release `ov` built with ONNX Runtime and the
// showcase's feature model in a cache.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '../../..');
const exe = (p) => (process.platform === 'win32' ? `${p}.exe` : p);
const OV = join(repo, 'target/release', exe('ov'));
export const ORT = 'C:/Users/birli/Documents/rust/OpenVision/native/onnxruntime/dist/windows-x64/onnxruntime-win-x64-1.32.0/lib/onnxruntime.dll';
const env = { ...process.env, ORT_DYLIB_PATH: process.env.ORT_DYLIB_PATH ?? ORT };
const showcase = join(repo, 'examples/real-world-showcase');
const MODEL = [join(showcase, 'cache/models/squeezenet_features/1.0.0/squeezenet_features.ovmodel.json'), resolve(repo, '../OpenVision/examples/real-world-showcase/cache/models/squeezenet_features/1.0.0/squeezenet_features.ovmodel.json')].find(existsSync);

const ov = (args) => {
  const r = spawnSync(OV, args, { encoding: 'utf8', env, maxBuffer: 1 << 28 });
  if (r.status !== 0 && r.status !== 1) throw new Error(`ov ${args.slice(0, 3).join(' ')}: ${r.stderr.slice(-600)}`);
  return r.stdout;
};
const run = (workflow, inputs) => {
  const args = ['run', workflow, '--json', '--diagnostics', 'off', '--trace', 'minimal'];
  for (const [k, v] of Object.entries(inputs)) args.push('-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`);
  return JSON.parse(ov(args)).outputs;
};

export function anomalyBaseline(task) {
  if (!MODEL) throw new Error('the showcase feature model is not in a cache (examples/real-world-showcase/scripts/prepare-models.mjs)');
  const project = join(here, '..', 'projects', `gen-${task}`);
  const out = join(here, '..', 'projects', 'baselines', task);
  mkdirSync(out, { recursive: true });
  const sha = ov(['resource', 'inspect', MODEL, '--json']).match(/sha256:[0-9a-f]{64}/)[0];
  const files = (set) => readdirSync(join(project, 'images', set)).map((f) => ({ path: join(project, 'images', set, f).replace(/\\/g, '/'), good: f.startsWith('good') }));
  const references = files('dev').filter((f) => f.good).slice(0, 100).map((f) => f.path);
  const train = join(showcase, 'anomaly-inspection/train_reference_statistics.ovflow.json');
  for (const output of ['mean', 'std']) {
    const to = join(out, `${output}.ovtensor.json`);
    if (!existsSync(to)) ov(['resource', 'export', train, '--output', output, '--to', to, '-i', `reference_paths=${JSON.stringify(references)}`, '-i', `model_sha256=${sha}`, '-i', `model_path=${MODEL}`, '--json']);
  }
  // The inspection, made to answer good or defective, with its paths fixed.
  const w = JSON.parse(readFileSync(join(showcase, 'anomaly-inspection/inspect_anomalies.ovflow.json'), 'utf8'));
  const set = (k, v) => (w.inputs[k].default = v);
  set('model_path', MODEL);
  set('model_sha256', sha);
  set('mean_path', join(out, 'mean.ovtensor.json').replace(/\\/g, '/'));
  set('std_path', join(out, 'std.ovtensor.json').replace(/\\/g, '/'));
  w.nodes.outcome.inputs.value = { expression: 'if $decode.anomalous then "defective" else "good"' };
  w.outputs.outcome.description = 'good or defective.';
  // The threshold that balances the two errors best on validation.
  const scoring = join(out, 'scoring.ovflow.json');
  set('image_threshold', 1e9);
  writeFileSync(scoring, JSON.stringify(w));
  const scored = files('validation').map((f) => ({ ...f, score: run(scoring, { image_path: f.path }).score?.value }));
  const values = [...new Set(scored.map((s) => s.score))].sort((a, b) => a - b);
  let best = { ba: -1 };
  for (let i = 0; i < values.length; i++) {
    const t = i + 1 < values.length ? (values[i] + values[i + 1]) / 2 : values[i] + 1;
    const goodOk = scored.filter((s) => s.good && s.score < t).length / scored.filter((s) => s.good).length;
    const badOk = scored.filter((s) => !s.good && s.score >= t).length / scored.filter((s) => !s.good).length;
    const ba = (goodOk + badOk) / 2;
    if (ba > best.ba) best = { ba, threshold: t, goodOk, badOk };
  }
  set('image_threshold', best.threshold);
  w.description = `Baseline (not the assistant's): the showcase anomaly inspection fitted on ${references.length} good development images; threshold ${best.threshold.toFixed(3)} chosen on validation (balanced accuracy ${best.ba.toFixed(3)} there).`;
  const path = join(out, 'anomaly.ovflow.json');
  writeFileSync(path, `${JSON.stringify(w, null, 2)}\n`);
  return { path, validation: best };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const task = process.argv[2];
  console.log(JSON.stringify(anomalyBaseline(task), null, 2));
}
