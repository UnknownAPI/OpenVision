// What is computed again after a change, and that the answer is the one a fresh
// run gives: the board inspection with a network, and a calibrated measurement
// whose calibration file is replaced.
//
//   node incremental.mjs path/to/reuse_steps
//
// Build it with: cargo build --release -p ov-cli --features opencv,onnx --example reuse_steps
import { spawnSync } from 'node:child_process';
import { copyFileSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join, resolve } from 'node:path';
import { cache, here, repo, workloads } from './workloads.mjs';

const exe = process.argv[2];
const work = join(cache, 'incremental');
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const showcase = join(repo, 'examples/real-world-showcase');
const board = workloads().find((w) => w.name === 'PCB, hybrid with fixed statistics');

// The inspection with files of its own, so that they can be replaced.
const folder = join(showcase, 'hybrid-inspection');
const hybrid = JSON.parse(readFileSync(join(folder, 'inspect_hybrid.ovflow.json'), 'utf8'));
const paths = Object.fromEntries(Object.entries(hybrid.inputs).filter(([id, i]) => id.endsWith('_path') && i.default).map(([id, i]) => [id, resolve(folder, i.default)]));
const model = join(work, 'model');
cpSync(join(paths.model_path, '..'), model, { recursive: true });
paths.model_path = join(model, 'squeezenet_features.ovmodel.json');
const statistics = join(work, 'statistics');
cpSync(join(paths.mean_path, '..'), statistics, { recursive: true });
paths.mean_path = join(statistics, 'mean.ovtensor.json');
paths.std_path = join(statistics, 'std.ovtensor.json');
const other = join(showcase, 'cache/statistics/pcb1');
// The same model with another description: another file, the same answers.
const record = JSON.parse(readFileSync(paths.model_path, 'utf8'));
writeFileSync(join(work, 'described.ovmodel.json'), JSON.stringify({ ...record, description: `${record.description ?? ''} Described again.` }, null, 2));

const calibration = join(work, 'calibration');
cpSync(join(repo, 'examples/calibration'), calibration, { recursive: true });
const originally = join(work, 'bench.ovcalib.json');
copyFileSync(join(calibration, 'bench.ovcalib.json'), originally);

// A file made this moment may still be written: its results are not kept until
// it has been quiet for two seconds.
Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 2500);

const cases = {
  'board inspection with a network': {
    workflow: join(folder, 'inspect_hybrid.ovflow.json'),
    inputs: { ...board.inputs, ...paths },
    steps: [
      { name: 'first run' },
      { name: 'nothing changed' },
      { name: 'threshold of the anomaly map 0.84 → 0.9', inputs: { pixel_threshold: 0.9 } },
      { name: 'smallest region 400 → 600 px²', inputs: { min_region_area: 600 } },
      { name: 'the learned statistics replaced', copy: ['mean.npy', 'mean.ovtensor.json', 'std.npy', 'std.ovtensor.json'].map((f) => [join(other, f), join(statistics, f)]) },
      { name: 'the model file replaced', copy: [[join(work, 'described.ovmodel.json'), paths.model_path]] },
    ],
  },
  'calibrated measurement': {
    workflow: join(calibration, 'part_inspection.ovflow.json'),
    inputs: {},
    steps: [
      { name: 'first run' },
      { name: 'nothing changed' },
      { name: 'the calibration replaced by one of another bench', copy: [[join(calibration, 'table.ovcalib.json'), join(calibration, 'bench.ovcalib.json')]] },
      { name: 'the first calibration again', copy: [[originally, join(calibration, 'bench.ovcalib.json')]] },
    ],
  },
};
const answers = {};
for (const [name, definition] of Object.entries(cases)) {
  const file = join(work, 'steps.json');
  writeFileSync(file, JSON.stringify(definition));
  const { status, stdout, stderr } = spawnSync(exe, [file], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(stderr);
  answers[name] = stdout.trim().split('\n').map((line) => {
    const { nodes, ...step } = JSON.parse(line);
    const by = (outcome) => Object.entries(nodes).filter(([, why]) => why?.outcome === outcome);
    return { ...step, reused: by('reused').map(([id]) => id), computed: Object.fromEntries(Object.entries(nodes).filter(([, why]) => why?.outcome !== 'reused').map(([id, why]) => [id, why?.ports ? `${why.outcome}: ${why.ports.join(', ')}` : why?.reason ? `${why.outcome}: ${why.reason}` : (why?.outcome ?? 'not asked')])) };
  });
  console.log(name);
  for (const s of answers[name]) console.log(' ', s.name.padEnd(42), `${s.ms.toFixed(1)} ms, afresh ${s.fresh_ms.toFixed(1)} ms`, 'differing', JSON.stringify(s.differing), JSON.stringify(s.computed), s.failed ?? '', JSON.stringify(s.outputs).slice(0, 200));
}
const numbers = (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(v.toPrecision(6)) : v);
// Paths of this computer are nobody's business.
const text = JSON.stringify({ processor: cpus()[0].model.trim(), answers }, numbers, 2).replaceAll(JSON.stringify(work).slice(1, -1), '…');
writeFileSync(join(here, 'results/incremental.json'), `${text}\n`);
