// Inference benchmarks for docs/benchmark-results.md (M6.5-M, criterion 97).
//
// Runs the ONNX example workflows with `ov bench` (release build, ONNX
// Runtime CPU) on gray images of 640 × 480, 1920 × 1200 and 4096 × 3000
// generated into a temporary folder (nothing is written to the
// repository), and prints Markdown tables:
//
// - cold: the first run of a new process (model load and session
//   preparation included), one run, no warm-up;
// - warm: median and p95 of measured runs after warm-up runs, per stage
//   (preprocessing nodes, the inference node, decoding and measurement);
// - peak working set of the `ov` process, sampled every 50 ms by
//   PowerShell (Windows only; a short peak between samples can be missed);
// - the same workflow at diagnostic levels off and full.
//
// The models are the constructed ONNX fixtures (not trained networks):
// the figures measure the platform's own costs around ONNX Runtime, not
// the latency of a production network.
//
//   . native/onnxruntime/env.sh
//   cargo build --release -p ov-cli --features onnx
//   node examples/onnx-inference/benchmark.mjs

import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const ov = join(root, 'target', 'release', process.platform === 'win32' ? 'ov.exe' : 'ov');
const work = mkdtempSync(join(tmpdir(), 'ov-inference-bench-'));

// Bright 230 squares of a fifth of the height on a background of 20, a
// mix of both classes for every model.
function image(w, h) {
  const px = new Uint8Array(w * h).fill(20);
  const side = Math.floor(h / 5);
  for (const [cx, cy] of [[0.3, 0.4], [0.7, 0.6]]) {
    const x0 = Math.floor(w * cx - side / 2), y0 = Math.floor(h * cy - side / 2);
    for (let j = y0; j < y0 + side; j++) px.fill(230, j * w + x0, j * w + x0 + side);
  }
  const path = join(work, `bench_${w}x${h}.pgm`);
  writeFileSync(path, Buffer.concat([Buffer.from(`P5\n${w} ${h}\n255\n`), Buffer.from(px)]));
  return path;
}

function bench(workflow, inputs, { warmup, iterations, diagnostics = 'full' }) {
  const args = ['bench', join(root, workflow), '--warmup', String(warmup), '--iterations', String(iterations), '--diagnostics', diagnostics, '--json'];
  for (const [k, v] of Object.entries(inputs)) args.push('-i', `${k}=${v}`);
  let peak = null;
  let stdout;
  if (process.platform === 'win32') {
    const quoted = args.map((a) => `'${a.replace(/'/g, "''")}'`).join(',');
    const ps = `$out = [System.IO.Path]::GetTempFileName(); $p = Start-Process -FilePath '${ov}' -ArgumentList ${quoted} -PassThru -NoNewWindow -RedirectStandardOutput $out; $peak = 0; while (-not $p.HasExited) { try { $p.Refresh(); if ($p.PeakWorkingSet64 -gt $peak) { $peak = $p.PeakWorkingSet64 } } catch {}; Start-Sleep -Milliseconds 50 }; Write-Output "PEAK $peak"; Get-Content -Raw $out; Remove-Item $out`;
    const r = spawnSync('pwsh', ['-NoProfile', '-Command', ps], { encoding: 'utf8', maxBuffer: 1 << 26 });
    const m = /^PEAK (\d+)/m.exec(r.stdout);
    peak = m ? Number(m[1]) : null;
    stdout = r.stdout.slice(r.stdout.indexOf('{'));
  } else {
    stdout = spawnSync(ov, args, { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout;
  }
  let report;
  try {
    report = JSON.parse(stdout);
  } catch {
    throw new Error(`${workflow} ${JSON.stringify(inputs)}: no report: ${stdout.slice(0, 400)}`);
  }
  if (!report.nodes) throw new Error(`${workflow}: ${stdout.slice(0, 400)}`);
  return { report, peak };
}

const ms = (ns) => (ns / 1e6).toFixed(2);
const mib = (b) => (b === null || b === 0 ? 'n/a' : (b / 1048576).toFixed(0));

/** Stages of a workflow: which nodes are preprocessing, inference, decoding. */
function stages(report, inference = 'ai.infer') {
  const sum = (pick) => report.nodes.filter(pick).reduce((a, n) => a + n.stats.median_ns, 0);
  const at = report.nodes.findIndex((n) => n.node_type === inference);
  return {
    pre: sum((n, i) => i < at && n.node_type !== 'ai.model.load'),
    load: sum((n) => n.node_type === 'ai.model.load'),
    infer: report.nodes[at].stats.median_ns,
    inferP95: report.nodes[at].stats.p95_ns,
    post: sum((n, i) => i > at),
  };
}

const sizes = [[640, 480, 50], [1920, 1200, 20], [4096, 3000, 8]];
const workloads = [
  ['classification', 'examples/onnx-inference/classify_brightness.ovflow.json', 'model input = source size'],
  ['segmentation', 'examples/onnx-inference/segment_parts.ovflow.json', 'model input = source size; labels and blobs of the mask'],
  ['detection', 'examples/onnx-inference/detect_parts.ovflow.json', 'letterboxed to the 64 × 64 model input', { score_threshold: 0.15 }],
];

console.log('| Workload | Source image | Cold run | Warm run (median) | Warm p95 | Preprocessing | Model load | Inference (median / p95) | Decoding and measurement | Engine overhead | Peak working set (MiB) |');
console.log('| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |');
for (const [w, h, iterations] of sizes) {
  const path = image(w, h);
  for (const [name, workflow, , extra = {}] of workloads) {
    const cold = bench(workflow, { image_path: path, ...extra }, { warmup: 0, iterations: 1 });
    const warm = bench(workflow, { image_path: path, ...extra }, { warmup: 3, iterations });
    const s = stages(warm.report);
    const t = warm.report.total;
    console.log(`| ${name} | ${w}×${h} | ${ms(cold.report.total.median_ns)} ms | ${ms(t.median_ns)} ms | ${ms(t.p95_ns)} ms | ${ms(s.pre)} ms | ${ms(s.load)} ms | ${ms(s.infer)} / ${ms(s.inferP95)} ms | ${ms(s.post)} ms | ${ms(warm.report.overhead.median_ns)} ms | ${mib(warm.peak)} |`);
  }
}

// The hybrid demonstration and the anomaly inspection on their own images.
console.log('');
console.log('| Workload | Image | Cold run | Warm run (median) | Warm p95 | Inference (median) | Peak working set (MiB) |');
console.log('| --- | --- | ---: | ---: | ---: | ---: | ---: |');
for (const [name, workflow, input] of [
  ['hybrid A: detect, then measure 4 plates', 'examples/hybrid-ai/ai_localized_measurement.ovflow.json', join(root, 'examples/hybrid-ai/nominal.pgm')],
  ['anomaly inspection', 'examples/onnx-inference/inspect_anomalies.ovflow.json', join(root, 'examples/onnx-inference/defect.pgm')],
]) {
  const cold = bench(workflow, { image_path: input }, { warmup: 0, iterations: 1 });
  const warm = bench(workflow, { image_path: input }, { warmup: 5, iterations: 100 });
  const infer = warm.report.nodes.find((n) => n.node_type === 'ai.infer').stats.median_ns;
  console.log(`| ${name} | ${input.split(/[\\/]/).pop()} | ${ms(cold.report.total.median_ns)} ms | ${ms(warm.report.total.median_ns)} ms | ${ms(warm.report.total.p95_ns)} ms | ${ms(infer)} ms | ${mib(warm.peak)} |`);
}

// Diagnostic levels: same results (tested), cost of the diagnostics.
console.log('');
console.log('| Workload | Diagnostics | Warm run (median) | Warm p95 |');
console.log('| --- | --- | ---: | ---: |');
const big = image(1920, 1200);
for (const [name, workflow, input] of [
  ['hybrid A', 'examples/hybrid-ai/ai_localized_measurement.ovflow.json', join(root, 'examples/hybrid-ai/nominal.pgm')],
  ['segmentation 1920×1200', 'examples/onnx-inference/segment_parts.ovflow.json', big],
]) {
  for (const level of ['off', 'full']) {
    const r = bench(workflow, { image_path: input }, { warmup: 3, iterations: 30, diagnostics: level }).report;
    console.log(`| ${name} | ${level} | ${ms(r.total.median_ns)} ms | ${ms(r.total.p95_ns)} ms |`);
  }
}

try {
  rmSync(work, { recursive: true, force: true });
} catch {
  // Nothing to keep.
}
