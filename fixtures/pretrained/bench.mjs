#!/usr/bin/env node
// Benchmarks of the pretrained models (docs/benchmark-results.md, "Pretrained
// models"): each verified workflow of verify.mjs on one photograph, f32 and
// quantized forms on the CPU, and the models WebGPU runs whole on the GPU
// (ADR 0060) when a device is available.
//
//   . native/onnxruntime/env.sh
//   node fixtures/pretrained/bench.mjs [--iterations 30] [--warmup 3]
//
// Needs the models and resources verify.mjs creates (run it first) and the
// release `ov` built with `--features onnx` (or OV). Prints a Markdown
// table and writes cache/work/bench.json.
//
// - Cold run: a new process (`ov run`), one run: process start, model
//   load and session preparation included; wall time measured here.
// - Warm: `ov bench` median and p95 after the warm-up runs, diagnostics
//   off; inference is the ai.infer node(s), preprocessing the nodes before
//   the first of them, decoding the nodes after.
// - Quantized models are measured, not assumed faster.

import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const exe = process.platform === 'win32' ? '.exe' : '';
const ov = process.env.OV ?? join(root, 'target', 'release', `ov${exe}`);
const cache = resolve(process.env.OV_PRETRAINED_CACHE ?? join(here, 'cache'));
const args = process.argv.slice(2);
const opt = (name, fallback) => (args.includes(name) ? Number(args[args.indexOf(name) + 1]) : fallback);
const iterations = opt('--iterations', 30);
const warmup = opt('--warmup', 3);

const photo = (f) => join(cache, 'images-cc0', f);
const res = (...p) => join(cache, 'resources', ...p);
const wf = (name) => join(here, 'workflows', `${name}.ovflow.json`);
const cat = { image: photo('black_cat_sofa.jpg'), width: 1600, height: 1200 };
const textLine = () => {
  const truth = JSON.parse(readFileSync(join(cache, 'text-lines', 'truth.json'), 'utf8').replace(/^﻿/, ''));
  return join(cache, 'text-lines', truth[0].file);
};

const cases = [
  ['classification', 'SqueezeNet 1.0 f32', 'cpu', wf('classify_squeezenet'), { image_path: cat.image, crop: 1200, model_path: res('squeezenet', '1.0.0', 'squeezenet.ovmodel.json') }],
  ['classification', 'SqueezeNet 1.0 int8', 'cpu', wf('classify_squeezenet'), { image_path: cat.image, crop: 1200, model_path: res('squeezenet-int8', '1.0.0', 'squeezenet_int8.ovmodel.json') }],
  ['classification', 'SqueezeNet 1.0 f32', 'webgpu:0', wf('classify_squeezenet'), { image_path: cat.image, crop: 1200, model_path: res('squeezenet', '1.0.0', 'squeezenet.ovmodel.json') }],
  ['detection', 'SSD-MobileNetV1 f32', 'cpu', wf('detect_ssd'), { image_path: cat.image, model_path: res('ssd_mobilenet-f32', '1.0.0', 'ssd_mobilenet.ovmodel.json'), min_score: 0.5 }],
  ['detection', 'SSD-MobileNetV1 int8', 'cpu', wf('detect_ssd'), { image_path: cat.image, model_path: res('ssd_mobilenet-int8', '1.0.0', 'ssd_mobilenet.ovmodel.json'), min_score: 0.5 }],
  ['semantic segmentation', 'FCN ResNet-50 f32', 'cpu', wf('segment_fcn'), { image_path: cat.image, width: 480, height: 360, class: 8, model_path: res('fcn-f32', '1.0.0', 'fcn.ovmodel.json') }],
  ['semantic segmentation', 'FCN ResNet-50 QDQ', 'cpu', wf('segment_fcn'), { image_path: cat.image, width: 480, height: 360, class: 8, model_path: res('fcn-qdq', '1.0.0', 'fcn.ovmodel.json') }],
  ['instance segmentation', 'Mask R-CNN R-50-FPN f32', 'cpu', wf('segment_maskrcnn'), { image_path: cat.image, model_path: res('maskrcnn', '1.0.0', 'maskrcnn.ovmodel.json'), score_threshold: 0.7 }],
  ['text recognition', 'PP-OCRv5 mobile rec', 'cpu', wf('read_ppocr'), () => ({ image_path: textLine(), model_path: res('ppocr', '5.0.0', 'ppocr_rec.ovmodel.json') })],
  ['anomaly (feature statistics)', 'SqueezeNet features + diagonal Gaussian score', 'cpu', wf('padim_inspect'), {
    image_path: cat.image,
    model_path: res('squeezenet-features', '1.0.0', 'squeezenet_features.ovmodel.json'),
    mean_path: join(cache, 'work', 'anomaly', 'reference', 'mean.ovtensor.json'),
    std_path: join(cache, 'work', 'anomaly', 'reference', 'std.ovtensor.json'),
    epsilon: 1,
    x: 1376,
    top: 42,
    pixel_threshold: 3.22,
    image_threshold: 3.22,
  }],
];

/** A copy of the workflow with every ai.infer node on `device` (exact). */
function onDevice(workflow, device) {
  if (device === 'cpu') return workflow;
  const w = JSON.parse(readFileSync(workflow, 'utf8'));
  const visit = (g) => {
    for (const node of Object.values(g.nodes ?? {})) {
      if (node.type === 'ai.infer') {
        node.inputs.device = { const: device };
        node.inputs.policy = { const: 'exact' };
      }
    }
    for (const sub of Object.values(g.subgraphs ?? {})) visit(sub);
  };
  visit(w);
  const copy = join(dirname(workflow), `.${basename(workflow, '.ovflow.json')}.${device.replace(':', '_')}.bench.ovflow.json`);
  writeFileSync(copy, JSON.stringify(w, null, 2));
  return copy;
}

const inputArgs = (inputs) => Object.entries(inputs).flatMap(([k, v]) => ['-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]);
const ms = (ns) => ns / 1e6;
const f = (v) => (v === null || v === undefined ? '—' : v < 10 ? v.toFixed(2) : v.toFixed(1));

const devices = JSON.parse(execFileSync(ov, ['backends', '--json'], { encoding: 'utf8' })).backends.find((b) => b.id === 'openvision.onnx')?.devices ?? [];
const rows = [];
for (const [task, model, device, workflow, given] of cases) {
  const inputs = typeof given === 'function' ? given() : given;
  if (device !== 'cpu' && !devices.some((d) => d.id === device && d.available)) {
    rows.push({ task, model, device, skipped: `${device} not available` });
    continue;
  }
  const flow = onDevice(workflow, device);
  const t0 = process.hrtime.bigint();
  const cold = spawnSync(ov, ['run', flow, '--json', '--diagnostics', 'off', ...inputArgs(inputs)], { encoding: 'utf8', maxBuffer: 1 << 28 });
  const coldMs = Number(process.hrtime.bigint() - t0) / 1e6;
  const ran = JSON.parse(cold.stdout);
  if (ran.status !== 'completed') {
    rows.push({ task, model, device, skipped: `run ${ran.status}: ${JSON.stringify(ran.nodes?.find((n) => n.status !== 'ok')?.error ?? '').slice(0, 160)}` });
    continue;
  }
  const bench = JSON.parse(execFileSync(ov, ['bench', flow, '--json', '--diagnostics', 'off', '--iterations', String(iterations), '--warmup', String(warmup), ...inputArgs(inputs)], { encoding: 'utf8', maxBuffer: 1 << 28 }));
  const order = bench.nodes.map((n) => n.node_type);
  const firstInfer = order.indexOf('ai.infer');
  const lastInfer = order.lastIndexOf('ai.infer');
  const sum = (from, to) => bench.nodes.slice(from, to).reduce((a, n) => a + n.stats.median_ns, 0);
  const infer = bench.nodes.filter((n) => n.node_type === 'ai.infer');
  rows.push({
    task,
    model,
    device,
    cold_ms: coldMs,
    warm_median_ms: ms(bench.total.median_ns),
    warm_p95_ms: ms(bench.total.p95_ns),
    preprocessing_ms: firstInfer > 0 ? ms(sum(0, firstInfer)) : null,
    inference_median_ms: ms(infer.reduce((a, n) => a + n.stats.median_ns, 0)),
    inference_p95_ms: ms(infer.reduce((a, n) => a + n.stats.p95_ns, 0)),
    decoding_ms: lastInfer >= 0 ? ms(sum(lastInfer + 1, bench.nodes.length)) : null,
    infer_nodes: infer.length,
    infer_runs_per_iteration: infer.map((n) => n.stats.samples / iterations),
  });
  console.error(`${model} on ${device}: ${f(ms(bench.total.median_ns))} ms`);
}

console.log(`| Task | Model | Device | Cold run (ms) | Warm median (ms) | Warm p95 (ms) | Preprocessing (ms) | Inference median / p95 (ms) | Decoding and measurement (ms) |`);
console.log('| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |');
for (const r of rows) {
  if (r.skipped) console.log(`| ${r.task} | ${r.model} | ${r.device} | ${r.skipped} | | | | | |`);
  else console.log(`| ${r.task} | ${r.model} | ${r.device} | ${f(r.cold_ms)} | ${f(r.warm_median_ms)} | ${f(r.warm_p95_ms)} | ${f(r.preprocessing_ms)} | ${f(r.inference_median_ms)} / ${f(r.inference_p95_ms)} | ${f(r.decoding_ms)} |`);
}
writeFileSync(join(cache, 'work', 'bench.json'), JSON.stringify({ iterations, warmup, ov, rows }, null, 2));
