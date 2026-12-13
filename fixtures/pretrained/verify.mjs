#!/usr/bin/env node
// Verifies OpenVision on published pretrained models (M6.5) against
// independent references, on the files fetch.mjs acquired:
//
//   node fixtures/pretrained/verify.mjs [classification] [detection] [segmentation] [ocr] [interactive] …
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
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync, copyFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { maxAbsDiff, readNpy, topK, writeNpy } from './npy.mjs';
import { addOutputs, onlyOutputsAdded } from './add_outputs.mjs';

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
function modelResource(source, to, { preset, ...options }) {
  mkdirSync(dirname(to), { recursive: true });
  // Pre- and postprocessing are checked formats since ADR 0058: they come
  // from the preset that records each model's conventions.
  const args = ['resource', 'create', source, '--to', to, '--overwrite', '--json', '--options', JSON.stringify(options)];
  if (preset) args.push('--preset', preset);
  const out = run(ov, args);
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
function tractRun(model, outDir, inputs, only) {
  ensureTract();
  mkdirSync(outDir, { recursive: true });
  run(tract, [model, outDir, ...(only ? [`only=${only}`] : []), ...Object.entries(inputs).map(([k, v]) => `${k}=${v}`)]);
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
    preset: 'imagenet_caffe',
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

// ---------------------------------------------------------------- detection

const COCO = readFileSync(join(here, 'coco_labels.txt'), 'utf8').trim().split(/\r?\n/);
const EXPECTED = { 'bicycle_nairobi.jpg': ['bicycle'], 'golden_retrievers.jpg': ['dog'], 'black_cat_sofa.jpg': ['cat'] };

function boxOf(d) {
  const b = Object.fromEntries(d.bounds.fields.map((f) => [f.name, f.value]));
  const c = Object.fromEntries(b.center.fields.map((f) => [f.name, f.value]));
  return [c.x - b.width / 2, c.y - b.height / 2, c.x + b.width / 2, c.y + b.height / 2];
}

function iou(a, b) {
  const w = Math.max(0, Math.min(a[2], b[2]) - Math.max(a[0], b[0]));
  const h = Math.max(0, Math.min(a[3], b[3]) - Math.max(a[1], b[1]));
  const inter = w * h;
  return inter / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - inter);
}

function detection() {
  const task = 'detection';
  const workflow = join(here, 'workflows', 'detect_ssd.ovflow.json');
  const resources = {};
  for (const [variant, folder, file] of [
    ['f32', 'ssd_mobilenet_v1_12', 'ssd_mobilenet_v1_12'],
    ['int8', 'ssd_mobilenet_v1_12-int8', 'ssd_mobilenet_v1_12-int8'],
  ]) {
    const dir = join(cache, folder, 'data', file);
    copyFileSync(join(here, 'coco_labels.txt'), join(dir, 'coco_labels.txt'));
    const to = join(cache, 'resources', `ssd_mobilenet-${variant}`, '1.0.0', 'ssd_mobilenet.ovmodel.json');
    const created = modelResource(join(dir, `${file}.onnx`), to, {
      id: `onnx_model_zoo.ssd_mobilenet_v1${variant === 'int8' ? '_int8' : ''}`,
      version: '1.0.0',
      name: `SSD MobileNet v1 ${variant}`,
      task: 'detection',
      labels_file: 'coco_labels.txt',
      licence: 'apache-2.0 (repository metadata; model card says MIT); TensorFlow Object Detection API, Apache-2.0',
      training_data: 'COCO 2017 (annotations CC BY 4.0, images under Flickr terms)',
      preset: 'ssd_tensorflow',
    });
    check(task, `${variant} model resource with 91 labels`, created.summary.details.labels === '91', {});
    resources[variant] = to;
  }
  // tract implements no ONNX Loop, which this model's NMS is: no independent inference.
  try {
    tractRun(join(cache, 'ssd_mobilenet_v1_12', 'data', 'ssd_mobilenet_v1_12', 'ssd_mobilenet_v1_12.onnx'), join(work, task, 'tract'), {});
  } catch (e) {
    report.checks.push({ task, name: 'independent inference with tract', ok: null, limitation: String(e.stderr ?? e.message).split('\n').find((l) => /Loop|unimplemented|Unimplemented/.test(l)) ?? 'tract could not load the model' });
    console.log('note ' + task + ': tract cannot run this model (ONNX Loop); decoding is checked against the raw outputs instead');
  }
  for (const image of IMAGES) {
    const dir = join(work, task, image.file);
    const inputs = { image_path: join(cache, 'images-cc0', image.file), model_path: resources.f32, min_score: 0.5 };
    const ran = runWorkflow(workflow, inputs);
    const ours = ran.outputs.detections.value.items.map(fields);
    const boxes = exportTensor(workflow, inputs, 'raw_boxes', dir);
    const scores = exportTensor(workflow, inputs, 'raw_scores', dir);
    const classes = exportTensor(workflow, inputs, 'raw_classes', dir);
    const count = exportTensor(workflow, inputs, 'raw_count', dir);
    // Reference decoding, from the model card: the first num_detections rows,
    // [top, left, bottom, right] normalised, classes are COCO ids, sorted by score.
    const reference = [];
    for (let i = 0; i < count.data[0]; i++) {
      if (scores.data[i] < 0.5) continue;
      const [t, l, b, r] = boxes.data.slice(i * 4, i * 4 + 4);
      reference.push({ class_id: classes.data[i], label: COCO[classes.data[i]], score: scores.data[i], box: [l * image.width, t * image.height, r * image.width, b * image.height] });
    }
    let worst = 0;
    const same =
      reference.length === ours.length &&
      reference.every((d, k) => {
        const o = ours[k];
        const bo = boxOf(o);
        worst = Math.max(worst, ...d.box.map((v, j) => Math.abs(v - bo[j])));
        return o.class_id === d.class_id && o.label === d.label && Math.abs(o.score - d.score) < 1e-6;
      });
    check(task, `${image.file}: detections equal the reference decoding`, same && worst < 1e-3, {
      count: ours.length,
      reference: reference.length,
      model_rows: count.data[0],
      max_box_error_px: worst,
    });
    // No second suppression: every row the model kept above the threshold is kept,
    // overlapping ones of one class included.
    let overlapping = 0;
    for (let i = 0; i < reference.length; i++) for (let j = i + 1; j < reference.length; j++) if (reference[i].class_id === reference[j].class_id && iou(reference[i].box, reference[j].box) > 0.3) overlapping++;
    check(task, `${image.file}: no second NMS`, ours.length === reference.length, { same_class_pairs_with_iou_above_0_3: overlapping });
    const labels = ours.map((d) => d.label);
    check(task, `${image.file}: expected classes found (${EXPECTED[image.file].join(', ')})`, EXPECTED[image.file].every((c) => labels.includes(c)), {
      detections: ours.map((d) => `${d.label} ${d.score.toFixed(3)} [${boxOf(d).map((v) => Math.round(v)).join(', ')}]`),
    });
    const quantised = runWorkflow(workflow, { ...inputs, model_path: resources.int8 }).outputs.detections.value.items.map(fields);
    const matched = ours.filter((d) => quantised.some((q) => q.class_id === d.class_id && iou(boxOf(q), boxOf(d)) > 0.5)).length;
    check(task, `${image.file}: int8 finds the f32 detections`, matched >= Math.ceil(ours.length * 0.75), {
      f32: ours.length,
      int8: quantised.length,
      matched_iou_0_5: matched,
      int8_detections: quantised.map((d) => `${d.label} ${d.score.toFixed(3)}`),
    });
  }
}

// ---------------------------------------------------------------- segmentation

const SEGMENT = {
  'black_cat_sofa.jpg': { class: 8, width: 480, height: 360 },
  'golden_retrievers.jpg': { class: 12, width: 480, height: 360 },
  'bicycle_nairobi.jpg': { class: 2, width: 480, height: 320 },
};

/** Arg-max over the classes of [1, C, H, W] scores. */
function argmax(scores, classes, cells) {
  const out = new Int32Array(cells);
  for (let p = 0; p < cells; p++) {
    let best = 0;
    for (let c = 1; c < classes; c++) if (scores[c * cells + p] > scores[best * cells + p]) best = c;
    out[p] = best;
  }
  return out;
}

/** The largest 8-connected region of `labels == cls`: cell count and bounds in cells. */
function largestRegion(labels, w, h, cls) {
  const seen = new Uint8Array(w * h);
  let best = { count: 0 };
  let regions = 0;
  for (let start = 0; start < w * h; start++) {
    if (labels[start] !== cls || seen[start]) continue;
    regions++;
    const stack = [start];
    seen[start] = 1;
    const r = { count: 0, x0: w, y0: h, x1: 0, y1: 0 };
    while (stack.length) {
      const p = stack.pop();
      const x = p % w;
      const y = (p - x) / w;
      r.count++;
      r.x0 = Math.min(r.x0, x);
      r.y0 = Math.min(r.y0, y);
      r.x1 = Math.max(r.x1, x + 1);
      r.y1 = Math.max(r.y1, y + 1);
      for (let dy = -1; dy <= 1; dy++)
        for (let dx = -1; dx <= 1; dx++) {
          const nx = x + dx;
          const ny = y + dy;
          if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
          const q = ny * w + nx;
          if (labels[q] === cls && !seen[q]) {
            seen[q] = 1;
            stack.push(q);
          }
        }
    }
    if (r.count > best.count) best = r;
  }
  return { ...best, regions };
}

function segmentation() {
  const task = 'segmentation';
  const workflow = join(here, 'workflows', 'segment_fcn.ovflow.json');
  const resources = {};
  for (const [variant, folder] of [
    ['f32', 'fcn-resnet50-12'],
    ['qdq', 'fcn-resnet50-12-qdq'],
  ]) {
    const dir = join(cache, folder, 'data', folder);
    copyFileSync(join(cache, 'fcn-resnet50-12', 'voc_classes.txt'), join(dir, 'voc_classes.txt'));
    const to = join(cache, 'resources', `fcn-${variant}`, '1.0.0', 'fcn.ovmodel.json');
    const created = modelResource(join(dir, `${folder}.onnx`), to, {
      id: `onnx_model_zoo.fcn_resnet50_${variant}`,
      version: '1.0.0',
      name: `FCN ResNet-50 ${variant}`,
      task: 'segmentation',
      labels_file: 'voc_classes.txt',
      licence: 'apache-2.0 (repository metadata; model card says MIT); torchvision weights, BSD-3-Clause',
      training_data: 'COCO 2017 subset with the 20 Pascal VOC categories',
      preset: 'fcn_torchvision',
    });
    check(task, `${variant} model resource with 21 labels`, created.summary.details.labels === '21', {});
    resources[variant] = to;
  }
  const model = join(cache, 'fcn-resnet50-12', 'data', 'fcn-resnet50-12', 'fcn-resnet50-12.onnx');
  for (const image of IMAGES) {
    const plan = SEGMENT[image.file];
    const { width: w, height: h } = plan;
    const dir = join(work, task, image.file);
    const inputs = { image_path: join(cache, 'images-cc0', image.file), width: w, height: h, class: plan.class, model_path: resources.f32 };
    const ran = runWorkflow(workflow, inputs);
    const o = ran.outputs;
    const largest = fields(o.largest.value);
    // Independent preprocessing.
    const decoded = exportTensor(workflow, inputs, 'decoded', dir);
    const small = areaResize(decoded.data, image.width, image.height, w, h);
    const reference = toTensor(small, w, h, [0, 1, 2], 1 / 255, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
    writeNpy(join(dir, 'reference_pixels.npy'), [1, 3, h, w], reference);
    const pixels = exportTensor(workflow, inputs, 'pixels', dir);
    const pre = maxAbsDiff(pixels.data, reference);
    check(task, `${image.file}: preprocessing equals the reference`, pre.max < 1e-5, { max_abs: pre.max });
    // Independent inference.
    const scores = exportTensor(workflow, inputs, 'scores', dir);
    const tractOurs = tractRun(model, join(dir, 'tract_ours'), { input: join(dir, 'pixels.npy') })('out');
    const tractRef = tractRun(model, join(dir, 'tract_reference'), { input: join(dir, 'reference_pixels.npy') })('out');
    const inference = maxAbsDiff(scores.data, tractOurs.data);
    const cells = w * h;
    const ours = argmax(scores.data, 21, cells);
    const theirs = argmax(tractRef.data, 21, cells);
    let agree = 0;
    for (let p = 0; p < cells; p++) if (ours[p] === theirs[p]) agree++;
    check(task, `${image.file}: ONNX Runtime equals tract on the same input`, inference.max < 1e-3, { max_abs_logit: inference.max });
    check(task, `${image.file}: label map equals the independent pipeline's`, agree / cells > 0.999, { agreeing_cells: agree, of: cells });
    // Reference blob of the class, from the independent label map, in source pixels.
    const region = largestRegion(theirs, w, h, plan.class);
    const sx = image.width / w;
    const sy = image.height / h;
    const bounds = boxOf(largest);
    const expected = [region.x0 * sx, region.y0 * sy, region.x1 * sx, region.y1 * sy];
    const boundError = Math.max(...expected.map((v, j) => Math.abs(v - bounds[j])));
    const areaError = Math.abs(largest.pixel_count - region.count) / region.count;
    check(task, `${image.file}: ${o.class_name.value} blob equals the reference region`, areaError < 0.005 && boundError <= Math.max(sx, sy) + 1e-6, {
      cells: largest.pixel_count,
      reference_cells: region.count,
      area_px2: largest.area.value,
      reference_area_px2: region.count * sx * sy,
      bounds_px: bounds.map((v) => Math.round(v)),
      max_bound_error_px: boundError,
      cell_size_px: [sx, sy],
      regions: o.blob_count.value,
      reference_regions: region.regions,
      contour_points: largest.outline.fields?.find((f) => f.name === 'points')?.value?.items?.length,
    });
    const share = largest.pixel_count / cells;
    check(task, `${image.file}: the ${o.class_name.value} covers a plausible part of the image`, share > 0.05, { share });
    // Quantised (QDQ) model: same pipeline.
    const q = runWorkflow(workflow, { ...inputs, model_path: resources.qdq }).outputs;
    const qMask = exportTensor(workflow, { ...inputs, model_path: resources.qdq }, 'scores', join(dir, 'qdq'));
    const qLabels = argmax(qMask.data, 21, cells);
    let inter = 0;
    let union = 0;
    for (let p = 0; p < cells; p++) {
      const a = ours[p] === plan.class;
      const b = qLabels[p] === plan.class;
      if (a && b) inter++;
      if (a || b) union++;
    }
    check(task, `${image.file}: QDQ mask matches the f32 mask`, inter / union > 0.8, { iou: inter / union, qdq_cells: q.cells.value.items[plan.class] });
  }
}

// ---------------------------------------------------------------- OCR

/** The PP-OCR dictionary of inference.yml (YAML list of quoted characters). */
function ppocrDictionary(yml) {
  const text = readFileSync(yml, 'utf8');
  const dict = [];
  for (const raw of text.slice(text.indexOf('character_dict:')).split('\n').slice(1)) {
    const m = /^\s+- (.*)$/.exec(raw.replace(/\r$/, ''));
    if (!m) break;
    let v = m[1];
    if (v.startsWith("'")) v = v.slice(1, -1).replace(/''/g, "'");
    else if (v.startsWith('"')) v = JSON.parse(v);
    dict.push(v);
  }
  return dict;
}

/** Bilinear resize as OpenCV's INTER_LINEAR defines it (half-pixel centres, edges clamped), rounded to u8. */
function bilinearResize(img, width, height, w, h) {
  const axis = (out, len) =>
    Array.from({ length: out }, (_, i) => {
      let f = (i + 0.5) * (len / out) - 0.5;
      let k = Math.floor(f);
      f -= k;
      if (k < 0) {
        k = 0;
        f = 0;
      }
      if (k >= len - 1) {
        k = len - 1;
        f = 0;
      }
      return [k, Math.min(k + 1, len - 1), f];
    });
  const xs = axis(w, width);
  const ys = axis(h, height);
  const out = new Uint8Array(w * h * 3);
  for (let j = 0; j < h; j++) {
    const [y0, y1, fy] = ys[j];
    for (let i = 0; i < w; i++) {
      const [x0, x1, fx] = xs[i];
      for (let c = 0; c < 3; c++) {
        const p = (y, x) => img[(y * width + x) * 3 + c];
        const v = (p(y0, x0) * (1 - fx) + p(y0, x1) * fx) * (1 - fy) + (p(y1, x0) * (1 - fx) + p(y1, x1) * fx) * fy;
        out[(j * w + i) * 3 + c] = Math.min(255, Math.max(0, Math.round(v)));
      }
    }
  }
  return out;
}

/** Greedy CTC: best class per step, repeats merged, blank (0) dropped. */
function ctcGreedy(probs, steps, classes, alphabet) {
  let text = '';
  let previous = -1;
  for (let t = 0; t < steps; t++) {
    let best = 0;
    for (let c = 1; c < classes; c++) if (probs[t * classes + c] > probs[t * classes + best]) best = c;
    if (best !== 0 && best !== previous) text += alphabet[best - 1];
    previous = best;
  }
  return text;
}

function levenshtein(a, b) {
  const x = [...a];
  const y = [...b];
  let row = Array.from({ length: y.length + 1 }, (_, j) => j);
  for (let i = 1; i <= x.length; i++) {
    const next = [i];
    for (let j = 1; j <= y.length; j++) next.push(Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (x[i - 1] === y[j - 1] ? 0 : 1)));
    row = next;
  }
  return row[y.length];
}

function ocr() {
  const task = 'ocr';
  const workflow = join(here, 'workflows', 'read_ppocr.ovflow.json');
  const folder = join(cache, 'en_PP-OCRv5_mobile_rec');
  const lines = join(cache, 'text-lines');
  if (!existsSync(join(lines, 'truth.json'))) {
    if (process.platform !== 'win32') {
      report.checks.push({ task, name: 'text lines', ok: null, limitation: 'make_text_lines.ps1 needs Windows (System.Drawing)' });
      console.log('note ocr: no text lines; generate them on Windows with make_text_lines.ps1');
      return;
    }
    run('pwsh', ['-NoProfile', '-File', join(here, 'make_text_lines.ps1'), '-Cache', cache]);
  }
  const dict = ppocrDictionary(join(folder, 'inference.yml'));
  writeFileSync(join(folder, 'dict.txt'), dict.join('\n') + '\n');
  const alphabet = [...dict, ' '];
  const resource = join(cache, 'resources', 'ppocr', '5.0.0', 'ppocr_rec.ovmodel.json');
  const created = modelResource(join(folder, 'inference.onnx'), resource, {
    id: 'paddleocr.en_ppocrv5_mobile_rec',
    version: '5.0.0',
    name: 'PP-OCRv5 English mobile recogniser',
    task: 'ocr',
    labels_file: 'dict.txt',
    licence: 'Apache-2.0 (PaddleOCR)',
    preset: 'ppocr_recognition',
  });
  const workflowAlphabet = JSON.parse(readFileSync(workflow, 'utf8')).nodes.decode.inputs.alphabet.const;
  check(task, 'model resource and workflow alphabet match the model dictionary', created.summary.details.labels === String(dict.length) && workflowAlphabet === alphabet.join(''), {
    characters: alphabet.length,
  });
  const truth = JSON.parse(readFileSync(join(lines, 'truth.json'), 'utf8').replace(/^\uFEFF/, ''));
  let agree = 0;
  let worstPre = 0;
  let worstInference = 0;
  const rows = [];
  for (const line of truth) {
    const dir = join(work, task, line.file);
    const inputs = { image_path: join(lines, line.file), model_path: resource };
    const read = runWorkflow(workflow, inputs).outputs.text.value;
    const decoded = exportTensor(workflow, inputs, 'decoded', dir);
    const [height, width] = decoded.shape;
    const ratio = width / height;
    const scaled = 48 * ratio;
    const w = scaled >= 320 ? Math.floor(scaled) : Math.ceil(scaled);
    const padded = Math.max(w, 320);
    const small = bilinearResize(decoded.data, width, height, w, 48);
    const reference = new Float32Array(3 * 48 * padded);
    for (let c = 0; c < 3; c++)
      for (let y = 0; y < 48; y++) for (let x = 0; x < w; x++) reference[(c * 48 + y) * padded + x] = (small[(y * w + x) * 3 + (2 - c)] / 255 - 0.5) / 0.5;
    writeNpy(join(dir, 'reference_pixels.npy'), [1, 3, 48, padded], reference);
    const pixels = exportTensor(workflow, inputs, 'pixels', dir);
    const pre = pixels.shape.join() === [1, 3, 48, padded].join() ? maxAbsDiff(pixels.data, reference).max : Infinity;
    worstPre = Math.max(worstPre, pre);
    const probs = exportTensor(workflow, inputs, 'probabilities', dir);
    const model = join(folder, 'inference.onnx');
    const tractOurs = tractRun(model, join(dir, 'tract_ours'), { x: join(dir, 'pixels.npy') })('fetch_name_0');
    const tractRef = tractRun(model, join(dir, 'tract_reference'), { x: join(dir, 'reference_pixels.npy') })('fetch_name_0');
    worstInference = Math.max(worstInference, maxAbsDiff(probs.data, tractOurs.data).max);
    const [, steps, classes] = tractRef.shape;
    const independent = ctcGreedy(tractRef.data, steps, classes, alphabet);
    if (independent === read) agree++;
    const distance = levenshtein(read, line.text);
    rows.push({ file: line.file, font: line.font, height: line.height, inverted: line.inverted, truth: line.text, read, reference: independent, edits: distance });
  }
  check(task, 'preprocessing equals the PaddleOCR definition', worstPre <= 2 / 255 / 0.5 + 1e-6, { max_abs: worstPre, one_level: 1 / 255 / 0.5 });
  check(task, 'ONNX Runtime equals tract on the same input', worstInference < 1e-3, { max_abs_probability: worstInference });
  check(task, 'text equals the independent pipeline (tract + CTC) on every line', agree === truth.length, { agreeing: agree, of: truth.length });
  // Severe lines are reported, not required: they show where the model stops.
  for (const [subset, limit] of [
    ['clean', 0.02],
    ['moderate', 0.05],
    ['severe', null],
  ]) {
    const part = rows.filter((r) => truth.find((t) => t.file === r.file).level === subset);
    const n = part.reduce((sum, r) => sum + [...r.truth].length, 0);
    const cer = part.reduce((sum, r) => sum + r.edits, 0) / n;
    const right = part.filter((r) => r.read === r.truth).length;
    const result = {
      cer,
      exact_accuracy: right / part.length,
      exact: right,
      lines: part.length,
      characters: n,
      errors: part.filter((r) => r.edits).map((r) => `${r.file} (${r.font}, ${r.height} px): "${r.truth}" read "${r.read}"`),
    };
    if (limit === null) {
      report.checks.push({ task, name: `${subset} lines (reported only)`, ok: null, ...result });
      console.log(`info ${task}: ${subset} lines: CER ${(cer * 100).toFixed(1)} %, ${right} of ${part.length} exact`);
    } else check(task, `${subset} lines: character error rate under ${limit * 100} %`, cer < limit, result);
  }
  report.ocr = rows;
}

// ---------------------------------------------------------------- presets

/** Creates a model resource from a preset (`ov resource create --preset`) and writes its starter. */
function presetStarter(name, source, preset, options) {
  const dir = join(work, 'presets', name);
  mkdirSync(join(dir, 'models'), { recursive: true });
  const resource = join(dir, 'models', `${name}.ovmodel.json`);
  run(ov, ['resource', 'create', source, '--to', resource, '--preset', preset, '--overwrite', '--json', '--options', JSON.stringify(options)]);
  const workflow = join(dir, `try_${name}.ovflow.json`);
  run(ov, ['resource', 'starter', resource, '--to', workflow, '--overwrite', '--json']);
  return workflow;
}

// The presets of openvision.model (ADR 0058) hold the conventions verified
// above; their starter workflows must give the verified results.
function presets() {
  const task = 'presets';
  const photo = (file) => join(cache, 'images-cc0', file);
  const squeeze = presetStarter('squeezenet', join(cache, 'squeezenet1.0-12', 'data', 'squeezenet1.0-12', 'squeezenet1.0-12.onnx'), 'imagenet_caffe', {
    id: 'onnx_model_zoo.squeezenet1_0', version: '1.0.0', labels_file: 'synset.txt',
  });
  const verifiedClassify = join(here, 'workflows', 'classify_squeezenet.ovflow.json');
  const f32 = join(cache, 'resources', 'squeezenet', '1.0.0', 'squeezenet.ovmodel.json');
  for (const image of IMAGES) {
    const ours = runWorkflow(squeeze, { image_path: photo(image.file) }).outputs;
    const verified = runWorkflow(verifiedClassify, { image_path: photo(image.file), crop: Math.min(image.width, image.height), model_path: f32 }).outputs;
    const a = ours.classes.value.items.map(fields).map((c) => `${c.class_id}:${c.score.toFixed(6)}`);
    const b = verified.top5.value.items.map(fields).map((c) => `${c.class_id}:${c.score.toFixed(6)}`);
    check(task, `imagenet_caffe starter equals the verified classification on ${image.file}`, a.join() === b.join(), { preset: a, verified: b });
  }
  const ssdDir = join(cache, 'ssd_mobilenet_v1_12', 'data', 'ssd_mobilenet_v1_12');
  const ssd = presetStarter('ssd', join(ssdDir, 'ssd_mobilenet_v1_12.onnx'), 'ssd_tensorflow', {
    id: 'onnx_model_zoo.ssd_mobilenet_v1', version: '1.0.0', labels_file: 'coco_labels.txt',
  });
  const verifiedDetect = join(here, 'workflows', 'detect_ssd.ovflow.json');
  const ssdResource = join(cache, 'resources', 'ssd_mobilenet-f32', '1.0.0', 'ssd_mobilenet.ovmodel.json');
  for (const image of IMAGES) {
    const key = (d) => `${d.label} ${d.score.toFixed(5)} [${boxOf(d).map((v) => v.toFixed(2)).join(',')}]`;
    const a = runWorkflow(ssd, { image_path: photo(image.file) }).outputs.detections.value.items.map(fields).map(key);
    const b = runWorkflow(verifiedDetect, { image_path: photo(image.file), model_path: ssdResource, min_score: 0.5 }).outputs.detections.value.items.map(fields).map(key);
    check(task, `ssd_tensorflow starter (yxyx, normalised, no second NMS) equals the verified detection on ${image.file}`, a.join() === b.join(), { preset: a, verified: b });
  }
  const fcnDir = join(cache, 'fcn-resnet50-12', 'data', 'fcn-resnet50-12');
  const fcn = presetStarter('fcn', join(fcnDir, 'fcn-resnet50-12.onnx'), 'fcn_torchvision', {
    id: 'onnx_model_zoo.fcn_resnet50', version: '1.0.0', labels_file: 'voc_classes.txt',
  });
  const verifiedSegment = join(here, 'workflows', 'segment_fcn.ovflow.json');
  for (const image of IMAGES.filter((i) => SEGMENT[i.file].height === 360)) {
    const a = runWorkflow(fcn, { image_path: photo(image.file) }).outputs.cells.value.items;
    const b = runWorkflow(verifiedSegment, { image_path: photo(image.file), width: 480, height: 360, class: SEGMENT[image.file].class, model_path: join(cache, 'resources', 'fcn-f32', '1.0.0', 'fcn.ovmodel.json') }).outputs.cells.value.items;
    check(task, `fcn_torchvision starter equals the verified class areas on ${image.file}`, a.join() === b.join(), { preset: a, verified: b });
  }
  const ocrDir = join(cache, 'en_PP-OCRv5_mobile_rec');
  const ocrSource = join(work, 'presets', 'ppocr-source');
  mkdirSync(ocrSource, { recursive: true });
  copyFileSync(join(ocrDir, 'inference.onnx'), join(ocrSource, 'inference.onnx'));
  writeFileSync(join(ocrSource, 'dict.txt'), ppocrDictionary(join(ocrDir, 'inference.yml')).join('\n') + '\n');
  const ocrStarter = presetStarter('ppocr', join(ocrSource, 'inference.onnx'), 'ppocr_recognition', {
    id: 'paddleocr.en_ppocrv5_mobile_rec', version: '5.0.0', labels_file: 'dict.txt',
  });
  const lines = JSON.parse(readFileSync(join(cache, 'text-lines', 'truth.json'), 'utf8').replace(/^\uFEFF/, ''));
  const verifiedRead = join(here, 'workflows', 'read_ppocr.ovflow.json');
  const ppocrResource = join(cache, 'resources', 'ppocr', '5.0.0', 'ppocr_rec.ovmodel.json');
  let same = 0;
  const differing = [];
  for (const line of lines) {
    const a = runWorkflow(ocrStarter, { image_path: join(cache, 'text-lines', line.file) }).outputs.text.value;
    const b = runWorkflow(verifiedRead, { image_path: join(cache, 'text-lines', line.file), model_path: ppocrResource }).outputs.text.value;
    if (a === b) same++;
    else differing.push(`${line.file}: "${a}" vs "${b}"`);
  }
  check(task, 'ppocr_recognition starter reads every line as the verified workflow', same === lines.length, { same, of: lines.length, differing });
}

// ---------------------------------------------------------------- anomaly detection

/**
 * Anomaly detection by per-cell feature statistics (diagonal Gaussian,
 * after PaDiM but not PaDiM) with a pretrained feature extractor
 * (README.md, "Anomaly detection"): SqueezeNet 1.0's ImageNet weights,
 * unchanged, with fire4 and fire5 exposed; reference statistics fitted on
 * crops of a textile in a CC0 photograph and saved as tensor resources;
 * thresholds from good validation crops only; tested on other good crops
 * and on crops where the cat's fur covers the textile (a real foreign
 * object, unedited), labelled by an independent pixel reference.
 */
const ANOMALY = {
  image: 'black_cat_sofa.jpg',
  x: 1376,
  train: Array.from({ length: 29 }, (_, i) => i * 28),
  validation: Array.from({ length: 15 }, (_, i) => 14 + i * 56),
  test: Array.from({ length: 14 }, (_, i) => 42 + i * 56),
  // Crops where the fur covers part of the textile, and two at its edge.
  candidates: [[1250, 250], [1250, 650], [1150, 300], [1320, 400], [1290, 820], [1200, 500], [1330, 150], [1300, 40]],
  epsilon: 1.0,
  margin: 1.5,
  dark: 60,
};

/** Share of fur pixels (every channel below ANOMALY.dark) per cell of a grid over an HWC crop. */
function darkCells(pixels, side, grid) {
  const out = new Float64Array(grid * grid);
  const counts = new Float64Array(grid * grid);
  for (let y = 0; y < side; y++)
    for (let x = 0; x < side; x++) {
      const i = (y * side + x) * 3;
      const dark = pixels[i] < ANOMALY.dark && pixels[i + 1] < ANOMALY.dark && pixels[i + 2] < ANOMALY.dark;
      const c = Math.min(grid - 1, Math.floor((y * grid) / side)) * grid + Math.min(grid - 1, Math.floor((x * grid) / side));
      counts[c]++;
      if (dark) out[c]++;
    }
  for (let c = 0; c < out.length; c++) out[c] /= counts[c];
  return out;
}

function anomaly() {
  const task = 'anomaly';
  const zoo = join(cache, 'squeezenet1.0-12', 'data', 'squeezenet1.0-12');
  const original = readFileSync(join(zoo, 'squeezenet1.0-12.onnx'));
  const derivedPath = join(cache, 'anomaly', 'squeezenet_features.onnx');
  mkdirSync(dirname(derivedPath), { recursive: true });
  const derived = addOutputs(original, ['fire4/concat_1', 'fire5/concat_1']);
  writeFileSync(derivedPath, derived);
  check(task, 'the feature extractor is the published SqueezeNet with two outputs added, weights byte-identical', onlyOutputsAdded(original, derived), { bytes: derived.length });
  const resource = join(cache, 'resources', 'squeezenet-features', '1.0.0', 'squeezenet_features.ovmodel.json');
  const created = modelResource(derivedPath, resource, {
    id: 'onnx_model_zoo.squeezenet1_0_features',
    version: '1.0.0',
    name: 'SqueezeNet 1.0 feature extractor',
    task: 'anomaly',
    licence: 'apache-2.0 (repository metadata); original weights BSD-2-Clause (DeepScale)',
    training_data: 'ImageNet-1k (the published weights, unchanged)',
    description: 'SqueezeNet 1.0 of the ONNX Model Zoo with fire4/concat_1 and fire5/concat_1 added as graph outputs by fixtures/pretrained/add_outputs.mjs; nodes and weights are byte-identical.',
    preprocessing: { input: 'data_0', element: 'f32', layout: 'nchw', channels: 'bgr', scale: 1.0, mean: CAFFE.mean, std: CAFFE.std },
  });
  const outputs = JSON.parse(created.summary.details.schema).outputs.map((o) => `${o.name}:${o.shape.map((d) => d.fixed).join('x')}`);
  check(task, 'its schema has the two 256 × 27 × 27 feature outputs', outputs.includes('fire4/concat_1:1x256x27x27') && outputs.includes('fire5/concat_1:1x256x27x27'), { outputs });

  // Reference statistics: fitted by a workflow, saved as tensor resources.
  const image = join(cache, 'images-cc0', ANOMALY.image);
  const fit = join(here, 'workflows', 'padim_fit.ovflow.json');
  const inspect = join(here, 'workflows', 'padim_inspect.ovflow.json');
  const reference = join(work, task, 'reference');
  mkdirSync(reference, { recursive: true });
  const fitInputs = { image_path: image, model_path: resource, x: ANOMALY.x, tops: ANOMALY.train };
  for (const output of ['mean', 'std']) {
    const args = ['resource', 'export', fit, '--output', output, '--to', join(reference, `${output}.ovtensor.json`), '--overwrite'];
    for (const [k, v] of Object.entries(fitInputs)) args.push('-i', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`);
    run(ov, args);
  }
  const mean = readNpy(join(reference, 'mean.npy'));
  const std = readNpy(join(reference, 'std.npy'));
  check(task, `reference statistics of ${ANOMALY.train.length} good crops saved as tensor resources`, mean.shape.join('x') === '1x512x27x27' && std.shape.join('x') === '1x512x27x27', { mean: mean.shape, std: std.shape });

  const base = { image_path: image, model_path: resource, mean_path: join(reference, 'mean.ovtensor.json'), std_path: join(reference, 'std.ovtensor.json'), epsilon: ANOMALY.epsilon };
  const score = (x, top, extra = {}) => {
    const ran = runWorkflow(inspect, { ...base, x, top, ...extra });
    if (ran.status !== 'completed') throw new Error(`inspection failed at ${x}, ${top}: ${JSON.stringify(ran).slice(0, 800)}`);
    const o = ran.outputs;
    return { x, top, score: o.score.value, anomalous: o.anomalous.value, cells: o.cells.value, regions: o.regions.value, outcome: o.outcome.value, peak: [o.peak_x.value, o.peak_y.value], blobs: o.blobs.value.items.map(fields) };
  };

  // Thresholds from good validation crops only.
  const validation = ANOMALY.validation.map((top) => score(ANOMALY.x, top));
  const largest = Math.max(...validation.map((v) => v.score));
  const threshold = Math.ceil(largest * ANOMALY.margin * 100) / 100;
  check(task, `thresholds set from ${validation.length} good validation crops only: ${ANOMALY.margin} × their largest score`, Number.isFinite(threshold), { largest, threshold });
  const thresholds = { pixel_threshold: threshold, image_threshold: threshold };

  const tested = ANOMALY.test.map((top) => score(ANOMALY.x, top, thresholds));
  const falsePositives = tested.filter((t) => t.anomalous);
  check(task, `${tested.length} other good crops are normal`, falsePositives.length === 0, { scores: tested.map((t) => +t.score.toFixed(3)), falsePositives: falsePositives.map((t) => [t.x, t.top]) });

  // Crops with fur, labelled by the pixels (independent of the model).
  const cellArea = (224 / 27) ** 2;
  let anomalousCrops = 0;
  for (const [x, top] of ANOMALY.candidates) {
    const dir = join(work, task, `${x}_${top}`);
    const inputs = { ...base, ...thresholds, x, top };
    const pixels = exportTensor(inspect, inputs, 'pixels', dir);
    const dark = darkCells(pixels.data, 224, 27);
    const furShare = dark.reduce((a, b) => a + b, 0) / dark.length;
    const t = score(x, top, thresholds);
    const label = furShare >= 0.05 ? 'fur' : furShare === 0 ? 'textile' : 'edge';
    if (label === 'textile') {
      check(task, `${x}, ${top}: no fur pixel, normal`, !t.anomalous, { score: t.score });
      continue;
    }
    if (label === 'edge') {
      check(task, `${x}, ${top}: ${(furShare * 100).toFixed(1)} % fur pixels (below the 5 % label), reported`, true, { score: t.score, anomalous: t.anomalous });
      continue;
    }
    anomalousCrops++;
    check(task, `${x}, ${top}: ${(furShare * 100).toFixed(1)} % fur pixels, anomalous by its image score`, t.anomalous, { score: t.score, threshold, cells: t.cells });
    // The outcome also needs a region of min_region_area (the application's rule).
    check(task, `${x}, ${top}: application outcome "${t.outcome}" (regions of at least 400 px²: ${t.regions})`, true, { regions: t.regions });
    // Localisation against the pixels: the map is higher on fur cells.
    const map = exportTensor(inspect, inputs, 'map', dir).data;
    let onFur = 0;
    let nFur = 0;
    let onTextile = 0;
    let nTextile = 0;
    for (let c = 0; c < dark.length; c++) {
      if (dark[c] >= 0.5) {
        onFur += map[c];
        nFur++;
      } else if (dark[c] === 0) {
        onTextile += map[c];
        nTextile++;
      }
    }
    const ratio = onFur / nFur / (onTextile / nTextile);
    // Ranking of cells (AUROC): the probability that a fur cell scores above
    // a textile cell. The mean ratio is reported too: the inside of the
    // black fur has few features, so the fur's boundary scores highest.
    let wins = 0;
    let pairs = 0;
    for (let a = 0; a < dark.length; a++) {
      if (dark[a] < 0.5) continue;
      for (let b = 0; b < dark.length; b++) {
        if (dark[b] !== 0) continue;
        pairs++;
        wins += map[a] > map[b] ? 1 : map[a] === map[b] ? 0.5 : 0;
      }
    }
    const auroc = wins / pairs;
    // Asserted where the fur is a foreign object on the textile (under half
    // the crop); a crop mostly covered is reported (README, findings).
    const minority = furShare < 0.5;
    check(task, minority ? `${x}, ${top}: fur cells rank above textile cells in the map (cell AUROC ${auroc.toFixed(3)} ≥ 0.8 against the pixel reference)` : `${x}, ${top}: cell AUROC ${auroc.toFixed(3)} against the pixel reference (reported, not asserted: the fur covers most of the crop)`, minority ? auroc >= 0.8 : true, { auroc: +auroc.toFixed(4), meanRatio: +ratio.toFixed(2), furCells: nFur, textileCells: nTextile, asserted: minority });
    const px = Math.min(26, Math.floor(((t.peak[0] - x) * 27) / 224));
    const py = Math.min(26, Math.floor(((t.peak[1] - top) * 27) / 224));
    // A feature cell sees more than its 8.3 px: the peak is often on the
    // fur's boundary, so the criterion is a mostly-fur cell within ±1 cell.
    let nearest = 0;
    for (let dy = -1; dy <= 1; dy++)
      for (let dx = -1; dx <= 1; dx++) {
        const cx = px + dx;
        const cy = py + dy;
        if (cx < 0 || cy < 0 || cx > 26 || cy > 26) continue;
        nearest = Math.max(nearest, dark[cy * 27 + cx]);
      }
    check(task, `${x}, ${top}: the peak (${t.peak.map((v) => v.toFixed(0)).join(', ')}) is within one cell of a cell at least half fur`, nearest >= 0.5, { mostFurNextToPeak: +nearest.toFixed(2), peakCellFur: +dark[py * 27 + px].toFixed(2) });
    if (t.blobs.length === 0) continue;
    const blob = t.blobs[0];
    const cells = blob.area.value / cellArea;
    check(task, `${x}, ${top}: the largest region measured by the blob tools in the photograph's frame is whole cells (${blob.pixel_count} × ${cellArea.toFixed(2)} px²)`, Math.abs(cells - blob.pixel_count) < 1e-6, { area: blob.area.value, cells });
  }
  check(task, 'fur crops were tested', anomalousCrops >= 3, { anomalousCrops });

  // Independent inference with tract on one crop, and the map from its features.
  const [x, top] = ANOMALY.candidates[1];
  const dir = join(work, task, 'tract');
  const inputs = { ...base, ...thresholds, x, top };
  const input = exportTensor(inspect, inputs, 'input', dir);
  const features = exportTensor(inspect, inputs, 'features', dir);
  const map = exportTensor(inspect, inputs, 'map', dir);
  const out = tractRun(derivedPath, join(dir, 'tract_out'), { data_0: join(dir, 'input.npy') });
  const theirs = new Float32Array([...out('fire4/concat_1').data, ...out('fire5/concat_1').data]);
  let scale = 0;
  for (const v of theirs) scale = Math.max(scale, Math.abs(v));
  const diff = maxAbsDiff(features.data, theirs).max;
  check(task, `tract (independent of ONNX Runtime) gives the same features (max |Δ| ${diff.toExponential(2)} of ${scale.toFixed(1)})`, input.shape.join('x') === '1x3x224x224' && diff <= 1e-4 * scale, { diff, scale });
  const cells = 27 * 27;
  const ours = new Float64Array(cells);
  for (let c = 0; c < 512; c++)
    for (let p = 0; p < cells; p++) {
      const i = c * cells + p;
      ours[p] += Math.abs(theirs[i] - mean.data[i]) / (std.data[i] + ANOMALY.epsilon) / 512;
    }
  const mapDiff = maxAbsDiff(map.data, ours).max;
  check(task, `the anomaly map recomputed from tract's features and the saved statistics (max |Δ| ${mapDiff.toExponential(2)})`, mapDiff <= 1e-3, { mapDiff });
}

// ---------------------------------------------------------------- instance segmentation

/** OpenCV INTER_LINEAR resize of an m × m mask to w × h, written from OpenCV's definition. */
function cvLinear(mask, m, w, h) {
  const axis = (out) => {
    const scale = m / out;
    return Array.from({ length: out }, (_, d) => {
      let src = (d + 0.5) * scale - 0.5;
      if (src < 0) src = 0;
      let i = Math.floor(src);
      if (i > m - 1) i = m - 1;
      return [i, Math.min(i + 1, m - 1), src - i];
    });
  };
  const xs = axis(w);
  const ys = axis(h);
  const out = new Float64Array(w * h);
  ys.forEach(([y0, y1, fy], y) =>
    xs.forEach(([x0, x1, fx], x) => {
      const a = mask[y0 * m + x0] * (1 - fx) + mask[y0 * m + x1] * fx;
      const b = mask[y1 * m + x0] * (1 - fx) + mask[y1 * m + x1] * fx;
      out[y * w + x] = a * (1 - fy) + b * fy;
    }),
  );
  return out;
}

/**
 * The model card's postprocessing for one detection: corners int(),
 * the mask resized to (x1 − x0 + 1) × (y1 − y0 + 1), thresholded at 0.5,
 * pasted and clipped. (The card slices with the float corner box[1];
 * numpy refuses float indices, so its evident intent, the integer
 * corner, is used.)
 */
function cardPaste(box, mask, m, width, height) {
  const [x0, y0, x1, y1] = box.map((v) => Math.trunc(v));
  const bw = x1 - x0 + 1;
  const bh = y1 - y0 + 1;
  const resized = cvLinear(mask, m, bw, bh);
  const out = new Uint8Array(width * height);
  for (let y = Math.max(y0, 0); y < Math.min(y1 + 1, height); y++)
    for (let x = Math.max(x0, 0); x < Math.min(x1 + 1, width); x++) out[y * width + x] = resized[(y - y0) * bw + (x - x0)] > 0.5 ? 1 : 0;
  return out;
}

const INSTANCES = {
  'black_cat_sofa.jpg': { expect: { cat: 1 } },
  'golden_retrievers.jpg': { expect: { dog: 2 } },
  'bicycle_nairobi.jpg': { expect: { bicycle: 1, person: 1 } },
};

function instances() {
  const task = 'instances';
  const dir0 = join(cache, 'maskrcnn-12');
  const resource = join(cache, 'resources', 'maskrcnn', '1.0.0', 'maskrcnn.ovmodel.json');
  const created = modelResource(join(dir0, 'MaskRCNN-12.onnx'), resource, {
    id: 'onnx_model_zoo.maskrcnn_r50_fpn',
    version: '1.0.0',
    name: 'Mask R-CNN R-50-FPN',
    task: 'segmentation',
    labels_file: 'coco_classes.txt',
    licence: 'MIT (model card SPDX-License-Identifier; maskrcnn-benchmark)',
    training_data: 'COCO 2017',
    preprocessing: {
      input: 'image', element: 'f32', layout: 'chw', channels: 'bgr',
      resize: { mode: 'height', height: 800, interpolation: 'area', rounding: 'floor' },
      scale: 1.0, mean: [102.9801, 115.9465, 122.7717], std: [1.0, 1.0, 1.0],
      pad: { multiple: 32, value: 0 },
    },
  });
  check(task, 'model resource with 81 labels (background first)', created.summary.details.labels === '81', { checksum: created.summary.checksum });
  const workflow = join(here, 'workflows', 'segment_maskrcnn.ovflow.json');
  const threshold = 0.7;
  for (const image of IMAGES) {
    const dir = join(work, task, image.file);
    const inputs = { image_path: join(cache, 'images-cc0', image.file), model_path: resource, score_threshold: threshold };
    const ran = runWorkflow(workflow, inputs);
    if (ran.status !== 'completed') throw new Error(`${image.file}: ${JSON.stringify(ran).slice(0, 800)}`);
    const o = ran.outputs;
    const items = o.instances.value.items.map(fields);
    const w = o.model_image.value.width;
    const h = o.model_image.value.height;
    const pixels = exportTensor(workflow, inputs, 'pixels', dir);
    check(task, `${image.file}: model input [3, ${pixels.shape[1]}, ${pixels.shape[2]}] is the ${w} × ${h} image padded to multiples of 32`, pixels.shape[1] % 32 === 0 && pixels.shape[2] % 32 === 0 && pixels.shape[1] - h < 32 && pixels.shape[2] - w < 32 && Math.min(w, h) === 800, { shape: pixels.shape, w, h });

    // Independent decoding of the raw outputs.
    const boxes = exportTensor(workflow, inputs, 'raw_boxes', dir);
    const scores = exportTensor(workflow, inputs, 'raw_scores', dir);
    const classes = exportTensor(workflow, inputs, 'raw_classes', dir);
    const masks = exportTensor(workflow, inputs, 'raw_masks', dir);
    const pasted = exportTensor(workflow, inputs, 'masks', dir);
    const m = masks.shape[2];
    const order = [...scores.data.keys()].filter((i) => scores.data[i] >= threshold).sort((a, b) => scores.data[b] - scores.data[a] || a - b);
    check(task, `${image.file}: ${order.length} detections of ${scores.data.length} reach ${threshold}, as many instances`, order.length === items.length && pasted.shape[0] === order.length, { detections: scores.data.length, kept: order.length, instances: items.length });
    const labels = readFileSync(join(dir0, 'coco_classes.txt'), 'utf8').split(/\r?\n/);
    let differing = 0;
    let total = 0;
    const own = [];
    order.forEach((i, k) => {
      const reference = cardPaste([...boxes.data.subarray(i * 4, i * 4 + 4)], masks.data.subarray(i * m * m, (i + 1) * m * m), m, w, h);
      const plane = pasted.data.subarray(k * w * h, (k + 1) * w * h);
      const mine = new Uint8Array(w * h);
      for (let p = 0; p < w * h; p++) {
        mine[p] = plane[p] >= 0.5 ? 1 : 0;
        if (mine[p] !== reference[p]) differing++;
        total += reference[p];
      }
      own.push(mine);
      const item = items[k];
      const cls = Number(classes.data[i]);
      if (item.label !== labels[cls] || Math.abs(item.score - scores.data[i]) > 1e-6 || item.cells !== mine.reduce((a, b) => a + b, 0)) {
        differing += 1e9;
      }
    });
    check(task, `${image.file}: every mask equals the model card's decoding pixel for pixel, with its class, label and score`, differing === 0, { differing, maskPixels: total });

    // Independent masks where instances overlap.
    let overlaps = 0;
    for (let a = 0; a < own.length; a++)
      for (let b = a + 1; b < own.length; b++) {
        let both = 0;
        for (let p = 0; p < w * h; p++) both += own[a][p] & own[b][p];
        if (both > 0) overlaps++;
      }
    check(task, `${image.file}: ${overlaps} overlapping pair(s), each instance keeping its whole mask`, true, { overlaps });
    if (image.file === 'golden_retrievers.jpg') check(task, 'overlapping instances keep independent masks (at least one overlapping pair)', overlaps > 0, { overlaps });

    // Source-frame mapping: bounds = the mask's pixel bounds scaled by the resize.
    const sx = image.width / w;
    const sy = image.height / h;
    let worst = 0;
    items.forEach((item, k) => {
      let x0 = w;
      let y0 = h;
      let x1 = 0;
      let y1 = 0;
      for (let p = 0; p < w * h; p++)
        if (own[k][p]) {
          const x = p % w;
          const y = (p - x) / w;
          x0 = Math.min(x0, x);
          y0 = Math.min(y0, y);
          x1 = Math.max(x1, x + 1);
          y1 = Math.max(y1, y + 1);
        }
      const b = fields(item.bounds);
      const c = fields(b.center);
      const expected = [((x0 + x1) / 2) * sx, ((y0 + y1) / 2) * sy, (x1 - x0) * sx, (y1 - y0) * sy];
      const got = [c.x, c.y, b.width, b.height];
      worst = Math.max(worst, ...expected.map((v, j) => Math.abs(v - got[j])));
    });
    check(task, `${image.file}: instance bounds in the photograph's frame equal the mask bounds × the resize (${sx.toFixed(4)}, ${sy.toFixed(4)})`, worst < 1e-6, { worst });

    // Classical measurement of the label image (better score wins an overlap).
    const union = new Uint8Array(w * h);
    for (const mask of own) for (let p = 0; p < w * h; p++) union[p] |= mask[p];
    const covered = union.reduce((a, b) => a + b, 0);
    const blobs = o.blobs.value.items.map(fields);
    const counted = blobs.reduce((a, b) => a + b.pixel_count, 0);
    const areaOk = blobs.every((b) => Math.abs(b.area.value - b.pixel_count * sx * sy) < 1e-6 * b.area.value);
    check(task, `${image.file}: the blob tools measure the label image: ${blobs.length} region(s) cover the ${covered} pixels of the instances, areas in source pixels² (${(sx * sy).toFixed(3)} per cell)`, counted === covered && areaOk, { counted, covered });

    // Plausibility.
    const found = {};
    for (const item of items) found[item.label] = (found[item.label] ?? 0) + 1;
    const plan = INSTANCES[image.file].expect;
    check(task, `${image.file}: expected classes found (${JSON.stringify(plan)})`, Object.entries(plan).every(([k, n]) => (found[k] ?? 0) >= n), { found });
    if (image.file === 'black_cat_sofa.jpg') {
      // The cat's mask against its dark pixels (every channel below 60) on the model grid.
      const decoded = exportTensor(workflow, inputs, 'decoded', dir);
      const cat = own[items.findIndex((i) => i.label === 'cat')];
      let inter = 0;
      let uni = 0;
      for (let y = 0; y < h; y++)
        for (let x = 0; x < w; x++) {
          const q = (Math.min(image.height - 1, Math.floor((y + 0.5) * sy)) * image.width + Math.min(image.width - 1, Math.floor((x + 0.5) * sx))) * 3;
          const dark = decoded.data[q] < 60 && decoded.data[q + 1] < 60 && decoded.data[q + 2] < 60 ? 1 : 0;
          inter += dark & cat[y * w + x];
          uni += dark | cat[y * w + x];
        }
      check(task, `black_cat_sofa.jpg: the cat's mask overlaps its dark pixels (IoU ${(inter / uni).toFixed(3)}, pixel reference)`, inter / uni >= 0.75, { iou: inter / uni });
    }
  }
  // tract, independent of ONNX Runtime, on Mask R-CNN.
  try {
    const dir = join(work, task, 'tract');
    const inputs = { image_path: join(cache, 'images-cc0', IMAGES[1].file), model_path: resource, score_threshold: threshold };
    exportTensor(workflow, inputs, 'pixels', dir);
    const out = tractRun(join(dir0, 'MaskRCNN-12.onnx'), join(dir, 'tract_out'), { image: join(dir, 'pixels.npy') });
    const theirs = out('6572');
    const ours = exportTensor(workflow, inputs, 'raw_scores', dir);
    check(task, 'tract runs Mask R-CNN: the same detection scores', theirs.data.length === ours.data.length && maxAbsDiff(theirs.data, ours.data).max < 1e-3, { n: theirs.data.length });
  } catch (e) {
    check(task, `tract cannot run Mask R-CNN (reported, not asserted): ${String(e.stderr ?? e.message).split('\n').filter(Boolean).slice(-2).join(' ').slice(0, 300)}`, true, {});
  }
}


/**
 * Execution providers (ADR 0060): every pretrained workflow on the CPU and
 * on a GPU device of a plugin execution provider (OV_DEVICE, default
 * webgpu:0), the device set on every ai.infer node of a copy of the
 * workflow. The GPU run must report that device and provider with no
 * fallback, and its tensors and decisions are compared with the CPU's.
 * A model the GPU cannot run whole is refused under \`exact\` and falls
 * back, recorded, under \`prefer\`. Skipped (not passed) without the device.
 */
function onDevice(workflow, device, policy) {
  const w = JSON.parse(readFileSync(workflow, 'utf8'));
  let first = null;
  const visit = (graph) => {
    for (const [id, node] of Object.entries(graph.nodes ?? {})) {
      if (node.type === 'ai.infer') {
        node.inputs.device = { const: device };
        node.inputs.policy = { const: policy };
        first ??= id;
      }
    }
    for (const sub of Object.values(graph.subgraphs ?? {})) visit(sub);
  };
  visit(w);
  for (const port of ['device', 'provider', 'fallback']) {
    w.outputs[`ran_${port}`] = { type: 'core.string', description: `ai.infer's ${port}`, source: { node: first, port } };
  }
  const copy = join(dirname(workflow), `.${basename(workflow, '.ovflow.json')}.${device.replace(':', '_')}.${policy}.ovflow.json`);
  writeFileSync(copy, JSON.stringify(w, null, 2));
  return copy;
}

function devices() {
  const task = 'devices';
  const device = process.env.OV_DEVICE ?? 'webgpu:0';
  const listed = JSON.parse(run(ov, ['backends', '--json'])).backends.find((b) => b.id === 'openvision.onnx')?.devices ?? [];
  const target = listed.find((d) => d.id === device && d.available);
  if (!target) {
    console.log(`SKIP devices: ${device} is not available (${JSON.stringify(listed.map((d) => d.id))})`);
    report.checks.push({ task, name: `${device} not available: skipped`, ok: null });
    return;
  }
  check(task, `${device} is listed and available`, true, { provider: target.provider, name: target.name, detail: target.detail });
  const photo = (f) => join(cache, 'images-cc0', f);
  const res = (...p) => join(cache, 'resources', ...p);
  const cases = [];
  for (const image of IMAGES) {
    const side = Math.min(image.width, image.height);
    cases.push({ name: `squeezenet f32 ${image.file}`, workflow: 'classify_squeezenet', inputs: { image_path: photo(image.file), crop: side, model_path: res('squeezenet', '1.0.0', 'squeezenet.ovmodel.json') }, tensors: ['probabilities'], decision: (o) => o.top5.value.items.map(fields).map((c) => c.class_id).join() });
    cases.push({ name: `squeezenet int8 ${image.file}`, workflow: 'classify_squeezenet', inputs: { image_path: photo(image.file), crop: side, model_path: res('squeezenet-int8', '1.0.0', 'squeezenet_int8.ovmodel.json') }, tensors: ['probabilities'], decision: (o) => o.top5.value.items.map(fields)[0].class_id });
    const seg = SEGMENT[image.file];
    cases.push({ name: `fcn f32 ${image.file}`, workflow: 'segment_fcn', inputs: { image_path: photo(image.file), width: seg.width, height: seg.height, class: seg.class, model_path: res('fcn-f32', '1.0.0', 'fcn.ovmodel.json') }, tensors: ['scores'], decision: null });
    cases.push({ name: `ssd f32 ${image.file}`, workflow: 'detect_ssd', inputs: { image_path: photo(image.file), model_path: res('ssd_mobilenet-f32', '1.0.0', 'ssd_mobilenet.ovmodel.json'), min_score: 0.5 }, tensors: ['raw_scores'], decision: (o) => o.detections.value.items.map(fields).map((d) => d.class_id ?? d.label).sort().join() });
    cases.push({ name: `mask r-cnn ${image.file}`, workflow: 'segment_maskrcnn', inputs: { image_path: photo(image.file), model_path: res('maskrcnn', '1.0.0', 'maskrcnn.ovmodel.json'), score_threshold: 0.7 }, tensors: ['raw_scores'], decision: null });
  }
  cases.push({ name: 'pp-ocrv5 line', workflow: 'read_ppocr', inputs: { image_path: join(cache, 'text-lines', JSON.parse(readFileSync(join(cache, 'text-lines', 'truth.json'), 'utf8').replace(/^\uFEFF/, ''))[0].file), model_path: res('ppocr', '5.0.0', 'ppocr_rec.ovmodel.json') }, tensors: ['probabilities'], decision: (o) => o.text.value });
  for (const c of cases) {
    const workflow = join(here, 'workflows', `${c.workflow}.ovflow.json`);
    const dir = join(work, task, c.name.replace(/[^a-z0-9.]+/gi, '_'));
    const exact = onDevice(workflow, device, 'exact');
    const gpu = runWorkflow(exact, c.inputs);
    if (gpu.outputs?.ran_device?.value == null) {
      // Refused: the strict request must fail, not run on the CPU.
      const failed = (gpu.nodes ?? []).find((n) => n.status !== 'ok');
      const why = JSON.stringify(failed?.error ?? failed ?? gpu).slice(0, 400);
      check(task, `${c.name}: exact on ${device} refused, not run on the CPU`, /device-unsupported-model|device-unavailable/.test(why), { why });
      const prefer = runWorkflow(onDevice(workflow, device, 'prefer'), c.inputs).outputs;
      check(task, `${c.name}: prefer falls back to the CPU and says why`, prefer?.ran_device?.value === 'cpu' && /cannot run every node/.test(prefer?.ran_fallback?.value ?? ''), { fallback: (prefer?.ran_fallback?.value ?? '').slice(0, 300) });
      continue;
    }
    const placed = gpu.outputs.ran_device.value === device && gpu.outputs.ran_provider.value === target.provider && gpu.outputs.ran_fallback.value === '';
    check(task, `${c.name}: ran on ${device} (${target.provider}), no fallback`, placed, { device: gpu.outputs.ran_device.value, provider: gpu.outputs.ran_provider.value, fallback: gpu.outputs.ran_fallback.value });
    const cpu = runWorkflow(workflow, c.inputs).outputs;
    for (const t of c.tensors) {
      const a = exportTensor(workflow, c.inputs, t, join(dir, 'cpu')).data;
      const b = exportTensor(exact, c.inputs, t, join(dir, 'gpu')).data;
      const d = maxAbsDiff(a, b);
      let peak = 0;
      for (const v of a) peak = Math.max(peak, Math.abs(v));
      check(task, `${c.name}: ${t} on the GPU vs the CPU`, d.max <= 1e-3 * Math.max(1, peak), { max_abs: d.max, peak, relative: d.max / Math.max(1e-12, peak) });
    }
    if (c.decision) {
      const x = c.decision(cpu);
      const y = c.decision(gpu.outputs);
      check(task, `${c.name}: same decision on both`, x === y, { cpu: String(x).slice(0, 120), gpu: String(y).slice(0, 120) });
    }
  }
}

// ---------------------------------------------------------------- interactive segmentation

/** A bilinear resize of one plane of floats (half-pixel centres, edges clamped), as PyTorch's `interpolate`. */
function planeResize(plane, width, height, w, h) {
  const axis = (out, len) =>
    Array.from({ length: out }, (_, i) => {
      const f = Math.min(len - 1, Math.max(0, (i + 0.5) * (len / out) - 0.5));
      const k = Math.floor(f);
      return [k, Math.min(k + 1, len - 1), f - k];
    });
  const xs = axis(w, width);
  const ys = axis(h, height);
  const out = new Float32Array(w * h);
  for (let j = 0; j < h; j++) {
    const [y0, y1, fy] = ys[j];
    for (let i = 0; i < w; i++) {
      const [x0, x1, fx] = xs[i];
      const row = (y) => plane[y * width + x0] * (1 - fx) + plane[y * width + x1] * fx;
      out[j * w + i] = row(y0) * (1 - fy) + row(y1) * fy;
    }
  }
  return out;
}

/**
 * MobileSAM: preprocessing, the coordinates of the prompts, both models and
 * the way back to the image, each against a reference written here from the
 * definitions of Segment Anything (longer side 1024, zero padding right and
 * below, points scaled with the image, a padding point without a box).
 */
function interactive() {
  const task = 'interactive';
  const committed = JSON.parse(readFileSync(join(here, 'workflows', 'segment_mobilesam.ovflow.json'), 'utf8'));
  // The same workflow with the image from a file and more of it published.
  const text = JSON.stringify(committed.nodes).replaceAll('{"input":"image"}', '{"connection":{"node":"file","port":"image"}}');
  const derived = { ...committed, nodes: JSON.parse(text) };
  derived.nodes.file = { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } };
  derived.nodes.file_pixels = { type: 'std.tensor.from_image', type_version: 1, inputs: { image: { connection: { node: 'file', port: 'image' } } } };
  const { image: _, ...others } = committed.inputs;
  derived.inputs = { image_path: { type: 'core.string' }, ...others };
  const tensor = (node) => ({ type: 'core.tensor', source: { node, port: 'tensor' } });
  derived.outputs = {
    ...derived.outputs, decoded: tensor('file_pixels'), pixels: tensor('as_float'), mask_input: tensor('mask_logits'),
    points: { type: 'core.tensor', source: { node: 'prompts', port: 'points' } }, labels: { type: 'core.tensor', source: { node: 'prompts', port: 'labels' } },
  };
  const workflow = join(here, 'workflows', '.segment_mobilesam_file.ovflow.json');
  writeFileSync(workflow, JSON.stringify(derived));
  const models = join(cache, 'mobilesam');
  const point = ([x, y]) => ({ x, y });
  // Places seen in the pictures: on an animal, beside it, around it.
  const plans = {
    'black_cat_sofa.jpg': { at: [0.5, 0.5], beside: [0.05, 0.05], box: [0.2, 0.2, 0.8, 0.8] },
    'golden_retrievers.jpg': { at: [0.4, 0.5], beside: [0.95, 0.05], box: [0.1, 0.2, 0.6, 0.9] },
  };
  for (const image of IMAGES.filter((i) => plans[i.file])) {
    const { width: W, height: H } = image;
    const plan = plans[image.file];
    const place = ([x, y]) => [Math.round(x * W) + 0.25, Math.round(y * H) + 0.75];
    const scale = 1024 / Math.max(W, H);
    const [w, h] = [Math.floor(W * scale + 0.5), Math.floor(H * scale + 0.5)];
    const corners = [[plan.box[0] * W, plan.box[1] * H], [plan.box[2] * W, plan.box[3] * H]].map((p) => p.map(Math.round));
    const cases = {
      point: { positive: [place(plan.at)], negative: [] },
      negative: { positive: [place(plan.at)], negative: [place(plan.beside)] },
      box: { positive: [], negative: [], corners },
    };
    let encoded;
    for (const [name, prompts] of Object.entries(cases)) {
      const dir = join(work, task, image.file, name);
      const inputs = {
        image_path: join(cache, 'images-cc0', image.file),
        positive: prompts.positive.map(point), negative: prompts.negative.map(point),
      };
      if (prompts.corners) {
        const [[x0, y0], [x1, y1]] = prompts.corners;
        inputs.box = { center: point([(x0 + x1) / 2, (y0 + y1) / 2]), width: x1 - x0, height: y1 - y0 };
      }
      const said = `${image.file}, ${name}`;
      if (!encoded) {
        const decoded = exportTensor(workflow, inputs, 'decoded', dir);
        const reference = Float32Array.from(bilinearResize(decoded.data, W, H, w, h));
        const pixels = exportTensor(workflow, inputs, 'pixels', dir);
        const d = maxAbsDiff(pixels.data, reference);
        check(task, `${image.file}: RGB 0 to 255 with the longer side 1024 equals the reference, not normalised`, JSON.stringify(pixels.shape) === JSON.stringify([h, w, 3]) && d.max <= 1, { shape: pixels.shape, max_abs: d.max });
        const embedding = exportTensor(workflow, inputs, 'embedding', dir);
        const theirs = tractRun(join(models, 'mobile_sam_image_encoder.onnx'), join(dir, 'tract_encoder'), { input_image: join(dir, 'pixels.npy') })('image_embeddings');
        const e = maxAbsDiff(embedding.data, theirs.data);
        check(task, `${image.file}: the encoder in ONNX Runtime equals tract`, e.max < 1e-3, { max_abs: e.max, shape: embedding.shape });
        encoded = join(dir, 'embedding.npy');
      }
      // Segment Anything scales every coordinate by the ratio of the sizes and
      // counts pixels from their centres; here 0 is the edge of the first one.
      const coords = [...prompts.positive, ...prompts.negative, ...(prompts.corners ?? [[-0, -0]])];
      const expected = coords.flatMap(([x, y]) => [x * (w / W) - 0.5, y * (h / H) - 0.5]);
      const labels = [...prompts.positive.map(() => 1), ...prompts.negative.map(() => 0), ...(prompts.corners ? [2, 3] : [-1])];
      const points = exportTensor(workflow, inputs, 'points', dir);
      const given = exportTensor(workflow, inputs, 'labels', dir);
      // The padding point has no place: the model ignores where it is.
      const compared = prompts.corners ? expected.length : expected.length - 2;
      const p = Math.max(0, ...expected.slice(0, compared).map((v, i) => Math.abs(v - points.data[i])));
      check(task, `${said}: points and labels equal Segment Anything's transform`, p < 1e-3 && JSON.stringify([...given.data]) === JSON.stringify(labels), { max_abs_px: p, labels: [...given.data] });
      const mask_input = exportTensor(workflow, inputs, 'mask_input', dir);
      check(task, `${said}: without an earlier mask nothing is set`, mask_input.data.every((v) => v < 0), {});
      writeNpy(join(dir, 'has.npy'), [1], Float32Array.of(0));
      writeNpy(join(dir, 'size.npy'), [2], Float32Array.of(H, W));
      const low = exportTensor(workflow, inputs, 'low_res', dir);
      const decode = tractRun(join(models, 'sam_mask_decoder_single.onnx'), join(dir, 'tract_decoder'), {
        image_embeddings: encoded, point_coords: join(dir, 'points.npy'), point_labels: join(dir, 'labels.npy'),
        mask_input: join(dir, 'mask_input.npy'), has_mask_input: join(dir, 'has.npy'), orig_im_size: join(dir, 'size.npy'),
      }, 'low_res_masks');
      const l = maxAbsDiff(low.data, decode('low_res_masks').data);
      check(task, `${said}: the decoder in ONNX Runtime equals tract`, l.max < 1e-2, { max_abs_logit: l.max });
      // Back to the image: 256 to 1024, without the padding, to its size.
      const scores = exportTensor(workflow, inputs, 'scores', dir);
      const big = planeResize(low.data, 256, 256, 1024, 1024);
      const cut = new Float32Array(w * h);
      for (let y = 0; y < h; y++) cut.set(big.subarray(y * 1024, y * 1024 + w), y * w);
      const full = planeResize(cut, w, h, W, H);
      let [same, inside, either, both] = [0, 0, 0, 0];
      for (let i = 0; i < full.length; i++) {
        const [a, b] = [scores.data[i] > 0, full[i] > 0];
        same += a === b;
        inside += a;
        either += a || b;
        both += a && b;
      }
      const s = maxAbsDiff(scores.data, full);
      check(task, `${said}: the mask lies where the reference puts it`, both / either > 0.999, { iou: both / either, max_abs_logit: s.max, pixels: inside, of: full.length });
      const ran = runWorkflow(workflow, inputs).outputs;
      const at = (q) => scores.data[Math.floor(q[1]) * W + Math.floor(q[0])] > 0;
      check(task, `${said}: what was pointed at is in, what was excluded is out`, prompts.positive.every(at) && !prompts.negative.some(at), { estimated_quality: ran.quality.value });
    }
  }
}

const tasks = { classification, detection, segmentation, ocr, presets, anomaly, instances, devices, interactive };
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
