#!/usr/bin/env node
// Verifies OpenVision on published pretrained models (M6.5) against
// independent references, on the files fetch.mjs acquired:
//
//   node fixtures/pretrained/verify.mjs [classification] [detection] [segmentation] [ocr]
//
// Needs `ov` built with ONNX Runtime (`cargo build --release -p ov-cli
// --features onnx`, then `. native/onnxruntime/env.sh`) and, for the
// independent inference, tools/tract-reference (built on first use). Each
// model becomes a model resource through `ov resource create` (the Model
// Manager's operation); each pipeline is a workflow in ./workflows run with
// `ov run` and `ov resource export`. The references are written here, from
// the definitions, without OpenVision code: preprocessing in JavaScript,
// inference with tract (an ONNX implementation independent of ONNX Runtime).
// Results go to cache/work/report.json and are printed; the exit code is 1
// when a check fails.

import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync, copyFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { maxAbsDiff, readNpy, topK, writeNpy } from './npy.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const cache = resolve(process.env.OV_PRETRAINED_CACHE ?? join(here, 'cache'));
const work = join(cache, 'work');
const exe = process.platform === 'win32' ? '.exe' : '';
const ov = process.env.OV ?? join(root, 'target', 'release', `ov${exe}`);
const tractDir = join(root, 'tools', 'tract-reference');
const tract = join(tractDir, 'target', 'release', `tract-reference${exe}`);
const wanted = process.argv.slice(2);
const report = { runtime: null, checks: [] };
let failures = 0;

function run(cmd, args, options = {}) {
  return execFileSync(cmd, args, { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'pipe'], ...options });
}

function check(task, name, ok, detail) {
  report.checks.push({ task, name, ok, ...detail });
  if (!ok) failures++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${task}: ${name} ${JSON.stringify(detail)}`);
}

function ensureTract() {
  if (!existsSync(tract)) run('cargo', ['build', '--release', '--manifest-path', join(tractDir, 'Cargo.toml')], { stdio: 'inherit' });
}

/** Creates a model resource with the Model Manager's operation (`ov resource create`). */
function modelResource(source, to, options) {
  mkdirSync(dirname(to), { recursive: true });
  const out = run(ov, ['resource', 'create', source, '--to', to, '--overwrite', '--json', '--options', JSON.stringify(options)]);
  return JSON.parse(out);
}

/** Runs a workflow and returns its outputs (`ov run --json`). */
function runWorkflow(workflow, inputs) {
  const args = ['run', workflow, '--json'];
  for (const [k, v] of Object.entries(inputs)) args.push('-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`);
  let out;
  try {
    out = run(ov, args);
  } catch (e) {
    out = e.stdout;
  }
  const result = JSON.parse(out);
  return result;
}

/** Saves a published tensor output as `<dir>/<name>.npy` (`ov resource export`). */
function exportTensor(workflow, inputs, output, dir) {
  mkdirSync(dir, { recursive: true });
  const args = ['resource', 'export', workflow, '--output', output, '--to', join(dir, `${output}.ovtensor.json`), '--overwrite'];
  for (const [k, v] of Object.entries(inputs)) args.push('-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`);
  run(ov, args);
  return readNpy(join(dir, `${output}.npy`));
}

function fields(item) {
  return Object.fromEntries(item.fields.map((f) => [f.name, f.value]));
}

/** Runs a model with tract; returns its outputs by name. */
function tractRun(model, outDir, inputs) {
  ensureTract();
  mkdirSync(outDir, { recursive: true });
  run(tract, [model, outDir, ...Object.entries(inputs).map(([k, v]) => `${k}=${v}`)]);
  return (name) => readNpy(join(outDir, `${name.replace(/[/:]/g, '_')}.npy`));
}

// ---------------------------------------------------------------- reference preprocessing

/** The centred crop of an HWC u8 image, offsets floor((W - w) / 2). */
function centreCrop(img, width, height, w, h) {
  const left = Math.floor((width - w) / 2);
  const top = Math.floor((height - h) / 2);
  const out = new Uint8Array(w * h * 3);
  for (let y = 0; y < h; y++) {
    const from = ((top + y) * width + left) * 3;
    out.set(img.subarray(from, from + w * 3), y * w * 3);
  }
  return out;
}

/** Weights of an area (coverage) resize along one axis, shrinking only. */
function areaWeights(out, len) {
  const scale = len / out;
  const weights = [];
  for (let i = 0; i < out; i++) {
    const p0 = i * scale;
    const p1 = Math.min((i + 1) * scale, len);
    const w = [];
    for (let k = Math.floor(p0); k < p1; k++) {
      const covered = Math.min(k + 1, p1) - Math.max(k, p0);
      if (covered > 0) w.push([k, covered]);
    }
    const total = w.reduce((s, [, v]) => s + v, 0);
    weights.push(w.map(([k, v]) => [k, v / total]));
  }
  return weights;
}

/** An area resize of an HWC u8 image, rounded to u8 as an 8-bit image is. */
function areaResize(img, width, height, w, h) {
  const xs = areaWeights(w, width);
  const ys = areaWeights(h, height);
  const out = new Uint8Array(w * h * 3);
  for (let j = 0; j < h; j++) {
    for (let i = 0; i < w; i++) {
      const acc = [0, 0, 0];
      for (const [y, vy] of ys[j]) {
        for (const [x, vx] of xs[i]) {
          const at = (y * width + x) * 3;
          for (let c = 0; c < 3; c++) acc[c] += img[at + c] * vx * vy;
        }
      }
      for (let c = 0; c < 3; c++) out[(j * w + i) * 3 + c] = Math.min(255, Math.max(0, Math.round(acc[c])));
    }
  }
  return out;
}

/** HWC u8 RGB to NCHW f32 with a channel order, scale, mean and std. */
function toTensor(img, w, h, order, scale, mean, std) {
  const out = new Float32Array(3 * w * h);
  for (let c = 0; c < 3; c++) {
    const src = order[c];
    for (let p = 0; p < w * h; p++) out[c * w * h + p] = (img[p * 3 + src] * scale - mean[c]) / std[c];
  }
  return out;
}

// ---------------------------------------------------------------- classification

const IMAGES = [
  { file: 'golden_retrievers.jpg', width: 4048, height: 3036, plausible: ['golden retriever'] },
  { file: 'black_cat_sofa.jpg', width: 1600, height: 1200, plausible: ['cat', 'schipperke'] },
  { file: 'bicycle_nairobi.jpg', width: 6000, height: 4000, plausible: ['bicycle', 'mountain bike', 'tricycle'] },
];
const CAFFE = { channels: [2, 1, 0], scale: 1, mean: [104, 117, 123], std: [1, 1, 1] };

function classification() {
  const task = 'classification';
  const workflow = join(here, 'workflows', 'classify_squeezenet.ovflow.json');
  const zoo = join(cache, 'squeezenet1.0-12', 'data', 'squeezenet1.0-12');
  copyFileSync(join(cache, 'squeezenet1.0-12', 'synset.txt'), join(zoo, 'synset.txt'));
  const int8 = join(cache, 'squeezenet1.0-12-int8', 'data', 'squeezenet1.0-12-int8');
  copyFileSync(join(cache, 'squeezenet1.0-12', 'synset.txt'), join(int8, 'synset.txt'));
  const options = {
    version: '1.0.0',
    task: 'classification',
    labels_file: 'synset.txt',
    licence: 'apache-2.0 (repository metadata); original weights BSD-2-Clause (DeepScale)',
    training_data: 'ImageNet-1k',
    preprocessing: { layout: 'NCHW', channels: 'BGR', range: '0-255', mean: CAFFE.mean, std: CAFFE.std, size: [224, 224], resize: 'centred square crop, area' },
    postprocessing: { output: 'softmaxout_1', activation: 'none (the model ends with Softmax)' },
  };
  const f32 = join(cache, 'resources', 'squeezenet', '1.0.0', 'squeezenet.ovmodel.json');
  const q8 = join(cache, 'resources', 'squeezenet-int8', '1.0.0', 'squeezenet_int8.ovmodel.json');
  const created = modelResource(join(zoo, 'squeezenet1.0-12.onnx'), f32, { ...options, id: 'onnx_model_zoo.squeezenet1_0', name: 'SqueezeNet 1.0' });
  modelResource(join(int8, 'squeezenet1.0-12-int8.onnx'), q8, { ...options, id: 'onnx_model_zoo.squeezenet1_0_int8', name: 'SqueezeNet 1.0 int8' });
  check(task, 'model resource with 1000 labels', created.summary.details.labels === '1000', { checksum: created.summary.checksum });
  for (const image of IMAGES) {
    const side = Math.min(image.width, image.height);
    const inputs = { image_path: join(cache, 'images-cc0', image.file), crop: side, model_path: f32 };
    const dir = join(work, task, image.file);
    const ran = runWorkflow(workflow, inputs);
    const top5 = ran.outputs.top5.value.items.map(fields);
    const labels = top5.map((c) => c.label.split(' ').slice(1).join(' '));
    // Independent preprocessing from the decoded pixels.
    const decoded = exportTensor(workflow, inputs, 'decoded', dir);
    check(task, `${image.file}: decoded size`, decoded.shape.join('x') === `${image.height}x${image.width}x3`, { shape: decoded.shape });
    const crop = centreCrop(decoded.data, image.width, image.height, side, side);
    const small = areaResize(crop, side, side, 224, 224);
    const reference = toTensor(small, 224, 224, CAFFE.channels, CAFFE.scale, CAFFE.mean, CAFFE.std);
    writeNpy(join(dir, 'reference_pixels.npy'), [1, 3, 224, 224], reference);
    const pixels = exportTensor(workflow, inputs, 'pixels', dir);
    const pre = maxAbsDiff(pixels.data, reference);
    let differing = 0;
    for (let i = 0; i < reference.length; i++) if (pixels.data[i] !== reference[i]) differing++;
    check(task, `${image.file}: preprocessing equals the reference`, pre.max <= 1, { max_abs: pre.max, differing_elements: differing, of: reference.length });
    // Independent inference on the reference input and on OpenVision's input.
    const probs = exportTensor(workflow, inputs, 'probabilities', dir);
    const onReference = tractRun(join(zoo, 'squeezenet1.0-12.onnx'), join(dir, 'tract_reference'), { data_0: join(dir, 'reference_pixels.npy') })('softmaxout_1');
    const onOurs = tractRun(join(zoo, 'squeezenet1.0-12.onnx'), join(dir, 'tract_ours'), { data_0: join(dir, 'pixels.npy') })('softmaxout_1');
    const inference = maxAbsDiff(probs.data, onOurs.data);
    check(task, `${image.file}: ONNX Runtime equals tract on the same input`, inference.max < 1e-4, { max_abs: inference.max });
    const ours = topK(probs.data, 5);
    const theirs = topK(onReference.data, 5);
    const whole = maxAbsDiff(probs.data, onReference.data);
    check(task, `${image.file}: top-5 equal the independent pipeline's`, ours.join() === theirs.join() && ours.join() === top5.map((c) => c.class_id).join(), {
      openvision: top5.map((c) => c.class_id),
      reference: theirs,
      max_abs_probability: whole.max,
    });
    const plausible = image.plausible.some((p) => labels[0].includes(p));
    check(task, `${image.file}: top-1 is plausible (${image.plausible.join(' / ')})`, plausible, { top5: labels.map((l, i) => `${l.split(',')[0]} ${top5[i].score.toFixed(3)}`) });
    // Quantised model: same pipeline, another model resource.
    const quantised = runWorkflow(workflow, { ...inputs, model_path: q8 });
    const q5 = quantised.outputs.top5.value.items.map(fields);
    check(task, `${image.file}: int8 top-1 equals f32 top-1`, q5[0].class_id === top5[0].class_id, {
      f32: `${top5[0].class_id} ${top5[0].score.toFixed(3)}`,
      int8: `${q5[0].class_id} ${q5[0].score.toFixed(3)}`,
      top5_overlap: q5.filter((c) => top5.some((t) => t.class_id === c.class_id)).length,
    });
  }
}

const tasks = { classification };
try {
  report.runtime = run(ov, ['backends']).trim();
} catch (e) {
  report.runtime = String(e.stderr ?? e.message);
}
mkdirSync(work, { recursive: true });
for (const [name, task] of Object.entries(tasks)) {
  if (wanted.length && !wanted.includes(name)) continue;
  try {
    task();
  } catch (e) {
    check(name, 'ran', false, { error: String(e.stderr ?? e.message).slice(0, 2000) });
  }
}
writeFileSync(join(work, 'report.json'), JSON.stringify(report, null, 2));
console.log(`${report.checks.length - failures} of ${report.checks.length} checks passed; report: ${join(work, 'report.json')}`);
process.exit(failures ? 1 : 0);
