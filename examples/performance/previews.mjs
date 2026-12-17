// How long a preview takes after a setting was moved.
//
//   node previews.mjs path/to/preview_bench
//
// Build it with: cargo build --release -p ov-cli --features opencv,onnx --example preview_bench
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { join } from 'node:path';
import { here, cache, repo, workloads } from './workloads.mjs';

const exe = process.argv[2];
if (!exe || !existsSync(exe)) throw new Error('name the built preview_bench');
mkdirSync(cache, { recursive: true });
const all = workloads();
const of = (name) => all.find((w) => w.name === name);
const set = (node, port, value) => ({ changes: [{ op: 'set_binding', node, port, binding: { const: value } }] });
const give = (input, value) => ({ inputs: { [input]: value } });
const twelve = (f) => Array.from({ length: 12 }, (_, i) => f(i));
const cases = [];
const add = (name, workflow, inputs, node, steps, levels = ['exact']) => {
  for (const level of levels) cases.push({ name, workflow, inputs, node, level, steps });
};

const link = (node, port = 'image') => ({ connection: { node, port } });
const filters = join(cache, 'filters.ovflow.json');
writeFileSync(filters, JSON.stringify({
  format: 'openvision.workflow', format_version: 5, name: 'Filters',
  inputs: { image_path: { type: 'core.string' } }, outputs: {},
  nodes: {
    load: { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } },
    smooth: { type: 'opencv.imgproc.gaussian_blur', type_version: 1, inputs: { image: link('load'), kernel_size: { const: 5 } } },
    mask: { type: 'std.image.threshold', type_version: 1, inputs: { image: link('smooth'), threshold: { const: 128 } } },
    closed: { type: 'opencv.imgproc.morphology', type_version: 1, inputs: { image: link('mask'), operation: { const: 'close' }, kernel_size: { const: 5 } } },
  },
}));
for (const size of ['1920x1200', '4096x3000']) {
  const inputs = { image_path: join(cache, `plates-${size}-10x6.pgm`) };
  const both = ['exact', 'approximate'];
  add(`Filter, ${size}`, filters, inputs, 'smooth', twelve((i) => set('smooth', 'kernel_size', 7 + 2 * i)), both);
  add(`Threshold, ${size}`, filters, inputs, 'mask', twelve((i) => set('mask', 'threshold', 60 + 5 * i)), both);
  add(`Morphology, ${size}`, filters, inputs, 'closed', twelve((i) => set('closed', 'kernel_size', 7 + 2 * i)), both);
}
const example = (...p) => join(repo, 'examples', ...p);
const part = (size) => ({ image_path: join(cache, `part-${size}.pgm`) });
for (const size of ['1920x1200', '4096x3000']) {
  add(`Pattern search, ${size}`, example('industrial-localization/edge_localization.ovflow.json'), part(size), 'find',
    twelve((i) => give('min_score', 0.5 + i / 50)));
}
add('Caliper search', example('precision-measurement/precision_measurement.ovflow.json'), {}, 'slot',
  twelve((i) => set('slot', 'min_width', 3 + i / 10)));
add('Detection confidence, small model', example('onnx-inference/detect_parts.ovflow.json'), {}, 'detect',
  twelve((i) => give('score_threshold', 0.4 + i / 40)));
add('Segmentation class, small model', example('onnx-inference/segment_parts.ovflow.json'), {}, 'components',
  twelve((i) => give('expected', 3 + i)), ['full']);
const pcb = of('PCB, hybrid with fixed statistics');
if (pcb) {
  add('Anomaly threshold after a network', pcb.workflow, pcb.inputs, pcb.previewed ?? 'inspect',
    twelve((i) => give('pixel_threshold', 0.8 + i / 100)), ['full']);
}

const file = join(cache, 'previews.json');
writeFileSync(file, JSON.stringify(cases, null, 1));
const done = spawnSync(exe, [file], { encoding: 'utf8', maxBuffer: 1 << 26 });
if (done.status !== 0) throw new Error(done.stderr);
const median = (v) => [...v].sort((a, b) => a - b)[v.length >> 1];
const rows = done.stdout.trim().split('\n').map((line) => JSON.parse(line));
console.log('| Setting moved | Level | First (ms) | Next: median (ms) | Next: slowest (ms) | Steps that ran |');
console.log('| --- | --- | ---: | ---: | ---: | ---: |');
for (const r of rows) {
  const next = r.ms.slice(1);
  console.log(`| ${r.name} | ${r.level} | ${r.ms[0]?.toFixed(1)} | ${median(next)?.toFixed(1)} | ${Math.max(...next).toFixed(1)} | ${r.ran.at(-1)} of ${r.ran.at(-1) + r.reused.at(-1)} |${r.problem ? ` ${r.problem}` : ''}`);
}
// What a process of its own holds at most while it goes through the steps of one
// case, as Windows counts it: the program, its libraries, the pictures, the
// models and what is kept for the next step.
const peak = (one) =>
  new Promise((done, failed) => {
    const only = join(cache, 'preview-one.json');
    writeFileSync(only, JSON.stringify([one]));
    const child = spawn(exe, [only, 'stay'], { stdio: ['pipe', 'pipe', 'ignore'] });
    child.on('error', failed);
    child.stdout.once('data', () => {
      const { stdout } = spawnSync('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${child.pid}).PeakWorkingSet64`], { encoding: 'utf8' });
      child.stdin.end();
      Number(stdout) > 0 ? done(Number(stdout) / 1e6) : failed(new Error('it could not be read'));
    });
  });
if (process.platform === 'win32') {
  console.log('\n| Setting moved | Level | Highest working set: one step (MB) | twelve steps (MB) |\n| --- | --- | ---: | ---: |');
  for (const [i, one] of cases.entries()) {
    rows[i].peak_mb = { one_step: await peak({ ...one, steps: one.steps.slice(0, 1) }), all_steps: await peak(one) };
    console.log(`| ${one.name} | ${one.level} | ${rows[i].peak_mb.one_step.toFixed(0)} | ${rows[i].peak_mb.all_steps.toFixed(0)} |`);
  }
}
const to = join(here, 'results', 'previews.json');
writeFileSync(to, JSON.stringify({ processor: cpus()[0].model, threads: cpus().length, date: new Date().toISOString(), cases: rows }, null, 1));
console.log(`written to ${to}`);
