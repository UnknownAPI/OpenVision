// What the training demonstrations share: where things are, running `ov`,
// datasets made of VisA, and reading studies. Every number in the results
// comes from `ov … --json`; nothing here computes a quality of a model.
import { execFileSync, spawnSync } from 'node:child_process';
import { cpus, totalmem, release, platform } from 'node:os';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const here = dirname(fileURLToPath(import.meta.url));
export const repo = resolve(here, '../..');
export const cache = resolve(process.env.OV_TRAINING_CACHE ?? join(here, 'cache'));
export const visa = join(process.env.OV_SHOWCASE_CACHE ?? join(repo, 'examples/real-world-showcase/cache'), 'visa/extracted');
const exe = process.platform === 'win32' ? 'ov.exe' : 'ov';
/** With OpenCV and ONNX Runtime: `cargo build --release -p ov-cli --features opencv,onnx`. */
export const OV = process.env.OV ?? join(repo, 'target/native/release', exe);
mkdirSync(cache, { recursive: true });

/** `KEEP=1`: go on with the datasets, experiments and models that are there
 * instead of beginning again. */
export const keep = process.env.KEEP === '1';

export function tryOv(...args) {
  const done = spawnSync(OV, [...args.map(String), '--json'], { encoding: 'utf8', maxBuffer: 1 << 29 });
  if (done.error) throw done.error;
  let answer = null;
  try {
    answer = JSON.parse(done.stdout);
  } catch {
    // It says why on stderr.
  }
  return { status: done.status, answer, said: done.stderr };
}
/** The answer, also when it is no (exit 1). */
export function ov(...args) {
  const { status, answer, said } = tryOv(...args);
  if (status !== 0 && status !== 1) throw new Error(`ov ${args.join(' ').slice(0, 400)}\n${JSON.stringify(answer?.error ?? answer)?.slice(0, 2000)}\n${said.slice(-2000)}`);
  return answer;
}
/** The Python of the training worker, for what is drawn or converted here. */
export const python = join(repo, 'training/torch/.venv', process.platform === 'win32' ? 'Scripts/python.exe' : 'bin/python');
export const json = (file) => JSON.parse(readFileSync(file, 'utf8'));
export function save(file, value) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, `${JSON.stringify(value, null, 2)}\n`);
  return file;
}
export const say = (...words) => console.log(new Date().toISOString().slice(11, 19), ...words);

/** The same order on every computer. */
export function shuffled(list, seed) {
  let s = seed >>> 0;
  const next = () => ((s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32);
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(next() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** Samples of a VisA category in the parts of the showcase: `evaluation` is
 * its held-out profile, the same pictures its results are of; nothing else
 * in here is in it. */
export function visaParts(category) {
  const folder = join(visa, category);
  if (!existsSync(folder)) throw new Error(`no ${folder}: run examples/real-world-showcase/scripts/visa.mjs all`);
  const of = (profile) => json(join(folder, `${profile}.ovdata.json`)).samples;
  const held = of('evaluation');
  const known = new Map([...of('references'), ...of('tuning'), ...of('extended'), ...held].map((s) => [s.metadata.visa_id, s]));
  const heldIds = new Set(held.map((s) => s.metadata.visa_id));
  // The other normal pictures are in no profile.
  const rows = readFileSync(join(folder, 'image_anno.csv'), 'utf8').trim().split(/\r?\n/).slice(1);
  for (const row of rows) {
    const path = row.split(',')[0].replace(`${category}/`, '');
    const id = `${category}/${path.includes('Normal') ? 'normal' : 'anomaly'}/${path.split('/').pop().split('.')[0]}`;
    if (!known.has(id)) known.set(id, { path, expected: id.includes('/normal/') ? 'good' : 'defective', metadata: { visa_id: id } });
  }
  const rest = [...known.values()].filter((s) => !heldIds.has(s.metadata.visa_id));
  return {
    held,
    references: of('references'),
    tuning: of('tuning'),
    good: shuffled(rest.filter((s) => s.expected === 'good'), 7),
    defective: shuffled(rest.filter((s) => s.expected === 'defective'), 7),
  };
}

/** A new dataset of samples `{ category, sample, part }`; the images stay
 * where they are, below `from`. `masks` brings VisA's defect masks along. */
export function visaDataset(name, parts, { masks = false, classes = [], regions = false, lock = ['test'], freeze = true, from = visa } = {}) {
  const dataset = join(cache, name);
  if (keep && existsSync(join(dataset, 'dataset.ovset.json'))) return dataset;
  rmSync(dataset, { recursive: true, force: true });
  ov('data', 'create', dataset, '--name', name, '--by', 'demonstration');
  for (const part of [...new Set(parts.map((p) => p.part))]) {
    const samples = parts.filter((p) => p.part === part).map(({ category, sample }) => {
      const { ground_truth_mask: mask, ...metadata } = sample.metadata;
      const name = sample.metadata.visa_id.replaceAll('/', '_');
      return {
        id: name,
        name,
        path: `${category}/${sample.path}`,
        expected: sample.expected,
        metadata: { ...metadata, category, ...(masks && mask ? { ground_truth_mask: `${category}/${mask}` } : {}) },
      };
    });
    // An import reads nothing outside its folder, so the manifest is put
    // beside the pictures for as long as it takes.
    const manifest = `training-${name}-${part}.ovdata.json`;
    save(join(from, manifest), { format: 'openvision.dataset', format_version: 1, name: `${name} ${part}`, next_id: samples.length + 1, samples });
    try {
      const { record } = ov('data', 'import', dataset, from, '--format', 'openvision.format.ovdata', '--set', `file=${manifest}`, '--partition', part, '--link', '--by', 'VisA (CC BY 4.0)');
      if (record?.problem_count) throw new Error(JSON.stringify(record.problems.slice(0, 3)));
    } finally {
      rmSync(join(from, manifest), { force: true });
    }
  }
  for (const part of lock) ov('data', 'edit', dataset, JSON.stringify({ edit: 'lock_partition', partition: part, locked: true, reason: 'held out for the last test' }));
  if (classes.length || regions) {
    const { schema } = ov('data', 'info', dataset).header;
    // `regions`: VisA marks areas, it does not count defects.
    const known = schema.classes.map((c) => (regions && c.role === 'object' ? { ...c, role: 'region' } : c));
    ov('data', 'edit', dataset, JSON.stringify({ edit: 'set_schema', schema: { ...schema, classes: [...known, ...classes] } }));
  }
  if (freeze) ov('data', 'freeze', dataset, '-m', 'as published', '--allow-errors', '--by', 'demonstration');
  return dataset;
}

/** Writes an experiment down, trains it, and says how long it took. */
export function train(dataset, task, architecture, set = {}, more = []) {
  const before = keep && ov('train', 'list', dataset).answer.find((e) => e.name === set.name && e.architecture === architecture && ['completed', 'exported'].includes(e.status));
  if (before) {
    const { experiment, state } = ov('train', 'show', dataset, before.id);
    return { id: before.id, seconds: before.seconds, state, definition: experiment.definition };
  }
  const definition = ov('train', 'outline', dataset, task, '--architecture', architecture, ...Object.entries(set).flatMap(([k, v]) => ['--set', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]), ...more);
  const file = save(join(cache, 'definitions', `${Date.now()}.json`), definition);
  const started = performance.now();
  const { answer, status } = tryOv('train', 'run', dataset, `@${file}`);
  const seconds = (performance.now() - started) / 1000;
  const state = answer?.state;
  if (state?.status !== 'completed') throw new Error(`the training of ${architecture} ended ${status}: ${JSON.stringify(answer?.error ?? state).slice(0, 3000)}`);
  say(architecture, answer.experiment.id, `${seconds.toFixed(0)} s`, JSON.stringify(state.metrics));
  return { id: answer.experiment.id, seconds, state, definition: answer.experiment.definition };
}

export function exported(dataset, experiment) {
  const before = keep && ov('train', 'models', dataset).answer.find((m) => m.from.experiment === experiment && !m.variant);
  if (before) return before;
  const started = performance.now();
  const model = ov('train', 'export', dataset, experiment);
  if (!['compatible', 'evaluated', 'approved'].includes(model.stage)) throw new Error(`not compatible: ${JSON.stringify(model.verification).slice(0, 2000)}`);
  return { ...model, seconds: (performance.now() - started) / 1000 };
}

export const part = (id) => JSON.stringify({ is: 'partition', partition: id });
/** A study of a model on a part of the newest version; the numbers as `{ metric: value | null }`. */
export function evaluated(dataset, model, where = part('test')) {
  const last = ov('train', 'evaluate', dataset, model, '--where', where, '--version', ov('data', 'info', dataset).versions.at(-1).id);
  const metrics = numbers(dataset, last.study);
  say('  evaluated', model, last.study, JSON.stringify(round(Object.fromEntries(Object.entries(metrics).filter(([k]) => /auroc|balanced|false_|mean_iou|precision$|exact|objects/.test(k))))));
  return { study: last.study, samples: last.samples, trained_with: last.trained_with, chosen_with: last.chosen_with, metrics };
}
export function numbers(dataset, evaluation) {
  const { summary } = ov('eval', 'show', dataset, evaluation);
  return Object.fromEntries(summary.levels[0].metrics.map((m) => [m.id, m.value.value ?? null]));
}

/** Where a number was measured. */
export const computer = () => ({
  processor: cpus()[0].model.trim(),
  threads: cpus().length,
  memory_gb: Math.round(totalmem() / 2 ** 30),
  system: `${platform()} ${release()}`,
  device: 'cpu',
});
export const round = (value, digits = 4) =>
  // A small difference is not none.
  JSON.parse(JSON.stringify(value, (_, v) => (typeof v === 'number' && !Number.isInteger(v) ? Number(Math.abs(v) < 0.001 ? v.toPrecision(2) : v.toFixed(digits)) : v)));
export const results = (name, value) => {
  say('wrote', save(join(here, 'results', `${name}.json`), round({ ...value, computer: computer() })));
};

const pretrained = join(repo, 'fixtures/pretrained/cache');
/** Known weights as a start: fetched by `fixtures/pretrained/fetch.mjs`,
 * which says where from, how large and under which licence. */
export function start(id) {
  const file = id === 'en_PP-OCRv5_mobile_rec' ? join(pretrained, 'resources/ppocr/5.0.0/ppocr_rec.ovmodel.json') : join(pretrained, id, 'data', id, `${id}.onnx`);
  if (!existsSync(file)) throw new Error(`no ${file}: run fixtures/pretrained/fetch.mjs ${id}`);
  return { 'initialization.id': id, 'initialization.file': file.replaceAll('\\', '/') };
}

const step = (name, more) => ({ transformation: `openvision.${name}`, ...more });
/** What the part may look like on another day: turned a little, moved,
 * another lamp. One more picture of each. */
export const variations = (angle = 12) => ({
  'data.augmentation': {
    copies: 1,
    recipe: {
      seed: 3,
      steps: [
        step('rotate', { ranges: { angle: [-angle, angle] } }),
        step('translate', { ranges: { x: [-40, 40], y: [-40, 40] } }),
        step('zoom', { ranges: { factor: [0.9, 1.1] } }),
        step('brightness', { ranges: { offset: [-0.15, 0.15] } }),
        step('contrast', { ranges: { factor: [0.75, 1.3] } }),
        step('noise', { ranges: { deviation: [0, 0.03] }, probability: 0.5 }),
        step('blur', { ranges: { sigma: [0.1, 2.5] }, probability: 0.5 }),
      ],
    },
  },
});

/** The conditions a model is tried under, each by itself. */
export const conditions = () => {
  const at = (name, transformation, parameters) => ({ name, recipe: { seed: 11, steps: [step(transformation, { parameters })] } });
  return [
    { name: 'as taken', recipe: { seed: 11, steps: [] } },
    at('turned 10°', 'rotate', { angle: 10 }),
    at('turned 180°', 'rotate', { angle: 180 }),
    at('moved 60 px', 'translate', { x: 60, y: 40 }),
    at('smaller, 0.8', 'zoom', { factor: 0.8 }),
    at('noise 0.05', 'noise', { deviation: 0.05 }),
    at('blurred 3 px', 'blur', { sigma: 3 }),
    at('darker', 'brightness', { offset: -0.2 }),
    at('brighter', 'brightness', { offset: 0.2 }),
    at('contrast 0.6', 'contrast', { factor: 0.6 }),
    at('covered 5 %', 'occlude', { share: 0.05, x: 0.5, y: 0.5 }),
  ];
};
/** What a study asked, to be asked again a little differently. Its paths
 * begin at the dataset. */
function asked(dataset, evaluation) {
  const { definition } = ov('eval', 'show', dataset, evaluation).record;
  const path = join(dataset, definition.predictions.path).replaceAll('\\', '/');
  return { ...definition, predictions: { ...definition.predictions, path } };
}

/** The study of a model again, under conditions. Changed pictures are no
 * further samples: every condition has its own numbers. */
export function underConditions(dataset, evaluation, levels = conditions()) {
  const definition = asked(dataset, evaluation);
  const file = save(join(cache, 'definitions', `${Date.now()}-levels.json`), { ...definition, name: `${definition.name}, under conditions`, levels });
  const { record: { id }, summary } = ov('eval', 'run', dataset, `@${file}`);
  return { evaluation: id, conditions: Object.fromEntries(summary.levels.map((l) => [l.name, Object.fromEntries(l.metrics.map((m) => [m.id, m.value.value ?? null]))])) };
}

/** Runs a workflow for every item, a few at a time; its outputs, or null
 * where it failed. */
export async function ran(items, workflow, more = () => [], at = 6) {
  const { spawn } = await import('node:child_process');
  const left = [...items.entries()];
  const made = [];
  const one = ([i, item]) =>
    new Promise((done) => {
      const run = spawn(OV, ['run', workflow, '-i', `image_path=${item.image}`, ...more(item), '--diagnostics', 'off', '--trace', 'minimal', '--json'], { stdio: ['ignore', 'pipe', 'ignore'] });
      const said = [];
      run.stdout.on('data', (d) => said.push(d));
      run.on('close', (code) => done((made[i] = code === 0 ? JSON.parse(Buffer.concat(said)).outputs : null)));
    });
  await Promise.all(Array.from({ length: at }, async () => {
    for (let next = left.shift(); next; next = left.shift()) await one(next);
  }));
  return made;
}
/** Keeps an image of every item as the file `to`; which ones there are. */
export async function saved(items, workflow, output) {
  for (const { to } of items) rmSync(to, { force: true });
  const made = await ran(items, workflow, ({ to }) => ['--save', `${output}=${to}`]);
  return items.map(({ to }, i) => made[i] !== null && existsSync(to));
}
/** A value of `ov run --json` without its types. */
export const plain = (v) =>
  v === null || typeof v !== 'object' ? v
  : Array.isArray(v) ? v.map(plain)
  : 'items' in v ? v.items.map(plain)
  : 'fields' in v ? Object.fromEntries(v.fields.map((f) => [f.name, plain(f.value)]))
  : 'value' in v ? plain(v.value)
  : v;

/** A study of a workflow that is no model of the dataset, under the same
 * rules as `like`, the study of a model, or with others for objects. */
/** The areas a model marked, measured by the classical contour tool of a
 * workflow whose node `decode` has a mask, beside the area people drew.
 * The drawn area is counted by another program than the one that measured.
 * `items`: { name, image, mask, args }. */
export async function measuredAreas(items, workflow, file, more = () => []) {
  const w = structuredClone(workflow);
  w.nodes.contours = { type: 'opencv.imgproc.find_contours', type_version: 1, inputs: { mask: { connection: { node: 'decode', port: 'mask' } } } };
  w.outputs = { contours: { type: { type: 'core.list', args: ['std.contour'] }, source: { node: 'contours', port: 'contours' }, description: 'In the frame of the mask.' } };
  const answers = await ran(items, save(file, w), more);
  const count = 'import sys, json, numpy; from PIL import Image; print(json.dumps([int((numpy.asarray(Image.open(p)) > 0).sum()) for p in json.load(sys.stdin)]))';
  const drawn = JSON.parse(execFileSync(python, ['-c', count], { input: JSON.stringify(items.map((i) => i.mask)), encoding: 'utf8' }));
  return items.map((item, i) => {
    const contours = answers[i] && plain(answers[i].contours).filter((c) => !c.hole);
    return { picture: item.name, drawn_px2: drawn[i], found_px2: contours && contours.reduce((a, c) => a + c.area, 0), outlines: contours?.length ?? null };
  });
}

export function studied(dataset, like, workflow, name, objects = {}, change = (d) => d) {
  const definition = change(asked(dataset, like));
  definition.options = { ...definition.options, objects: { ...definition.options?.objects, ...objects } };
  const file = save(join(cache, 'definitions', `${Date.now()}-other.json`), { ...definition, name, predictions: { ...definition.predictions, path: workflow.replaceAll('\\', '/') } });
  const { record: { id } } = ov('eval', 'run', dataset, `@${file}`);
  const metrics = numbers(dataset, id);
  say('  studied', name, JSON.stringify(round(metrics)).slice(0, 400));
  return { study: id, metrics };
}
