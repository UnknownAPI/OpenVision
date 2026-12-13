// How long the steps of a training take on this computer, and what they
// need: measured with short trainings on the pictures of the other
// demonstrations, nothing else running. There is no CUDA device here, so
// every number is of the processor.
//
//   node benchmark.mjs        after `node classification.mjs`, `segmentation.mjs`, `components.mjs`, `anomaly.mjs` and `hybrid.mjs`
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { cache, json, ov, OV, python, repo, results, save, say, start } from './lib.mjs';

const median = (list) => [...list].sort((a, b) => a - b)[list.length >> 1] ?? null;
const timed = (...args) => {
  const started = performance.now();
  const answer = ov(...args);
  return [(performance.now() - started) / 1000, answer];
};
const size = (path) => (statSync(path).isDirectory() ? readdirSync(path).reduce((sum, name) => sum + size(join(path, name)), 0) : statSync(path).size);

/** A warm workflow: the median of 30 runs after 5, and the model alone. */
function inference(workflow, image, more = []) {
  const { status, stdout, stderr } = spawnSync(OV, ['bench', workflow, '-i', `image_path=${image}`, ...more, '--iterations', '30', '--warmup', '5', '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(`ov bench: ${stderr}`);
  return JSON.parse(stdout);
}

const ways = {
  classifier: ['classification-candle', 'classification', { 'parameters.epochs': 3, 'picture.width': 320, 'picture.height': 256 }],
  segmenter: ['segmentation-pcb1', 'semantic_segmentation', { 'parameters.epochs': 2, 'picture.width': 512, 'picture.height': 384 }],
  detector: ['components-pcb1', 'detection', { 'parameters.epochs': 2, 'data.trust.weak': { minimum_score: 0.3, weight: 1 }, 'data.validation': null, 'data.classes': { defect: null }, 'picture.width': 512, 'picture.height': 384 }],
  patchcore: ['anomaly-pcb1', 'anomaly', { ...start('squeezenet1.0-12'), 'picture.width': 384, 'picture.height': 288 }],
};
const only = process.argv[2];
const environment = [1, 2, 3].map(() => timed('train', 'environment', 'openvision.torch')[0]);
say('environment', median(environment));
const found = {};
for (const [name, [set, task, options]] of Object.entries(ways).filter(([n]) => !only || n === only)) {
  const dataset = join(cache, set);
  const definition = ov('train', 'outline', dataset, task, '--architecture', `openvision.torch.${name}`, ...Object.entries({ name: 'Benchmark', ...options }).flatMap(([k, v]) => ['--set', `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`]));
  const [whole, { experiment, state }] = timed('train', 'run', dataset, `@${save(join(cache, 'definitions', `benchmark-${name}.json`), definition)}`);
  const folder = join(dataset, 'experiments', experiment.id);
  const events = readFileSync(join(folder, 'events.jsonl'), 'utf8').trim().split('\n').map((l) => JSON.parse(l));
  const of = (part) => events.filter((e) => e.type === 'metrics' && e.part === part);
  const parameters = events.find((e) => e.type === 'effective').parameters;
  const learned = of('training').map((e) => e.values.seconds).filter(Boolean);
  const pictures = state.data.training;
  const written = events.flatMap((e, i) => (e.type === 'checkpoint' ? [e.seconds - events[i - 1].seconds] : []));
  const [exporting, model] = timed('train', 'export', dataset, experiment.id);
  const variants = {};
  for (const precision of ['fp16', 'int8']) {
    const started = performance.now();
    const done = spawnSync(OV, ['train', 'variant', dataset, model.id, precision, '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
    const made = JSON.parse(done.stdout);
    variants[precision] = done.status === 0 ? { seconds: (performance.now() - started) / 1000, bytes: made.bytes } : { refused: made.error?.code ?? made.verification?.problem ?? made.stage };
  }
  const image = json(join(dataset, model.workflow)).inputs.image_path.default || null;
  const picture = image ?? join(cache, '../../real-world-showcase/cache/visa/extracted', set.split('-')[1], 'Data/Images/Normal/0000.JPG');
  // Once in a process of its own: start, load, run.
  const first = timed('run', join(dataset, model.workflow), '-i', `image_path=${picture}`, '--trace', 'minimal')[0];
  const warm = inference(join(dataset, model.workflow), picture);
  found[name] = {
    dataset: set,
    picture: [definition.picture.width, definition.picture.height],
    batch: parameters.batch_size ?? null,
    precision: events.find((e) => e.type === 'effective').precision,
    pictures: { training: state.data.training, validation: state.data.validation },
    whole_training_s: whole,
    start_and_preparation_s: events.find((e) => e.type === 'effective').seconds,
    epoch_s: median(learned),
    step_s: learned.length ? median(learned) / Math.ceil(pictures / parameters.batch_size) : null,
    validation_s: median(of('validation').map((e) => e.values.seconds).filter(Boolean)),
    checkpoint_s: median(written),
    checkpoint_bytes: median(events.filter((e) => e.type === 'checkpoint').map((e) => e.bytes)),
    export_and_proof_s: exporting,
    model_bytes: model.bytes,
    variants,
    first_inspection_s: first,
    warm_inspection_ms: warm.total.median_ns / 1e6,
    warm_model_ms: warm.nodes.find((n) => n.node_type === 'ai.infer').stats.median_ns / 1e6,
    peak_memory_mb: Math.max(...events.filter((e) => e.type === 'resources').map((e) => e.peak_memory_mb)),
    experiment_bytes: size(folder),
  };
  say(name, JSON.stringify(found[name]).slice(0, 900));
  for (const made of ov('train', 'models', dataset).answer.filter((m) => m.from.experiment === experiment.id).reverse()) ov('train', 'do', dataset, JSON.stringify({ op: 'delete_model', model: made.id }));
  ov('train', 'do', dataset, JSON.stringify({ op: 'delete_experiment', experiment: experiment.id }));
}

// Whole inspections of the same board, from its file to the decision: what
// demonstration H compares. The memory is the most one process of `ov` had.
const showcase = join(repo, 'examples/real-world-showcase');
const trained = (set, architecture, file) => {
  const model = ov('train', 'models', join(cache, set)).answer.find((m) => m.from.architecture === `openvision.torch.${architecture}`);
  return join(cache, set, file ? join(model.workflow, '..', file) : model.workflow);
};
const peak = `
import subprocess, sys
p = subprocess.Popen(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
code = p.wait()
if sys.platform == 'win32':
    import ctypes
    from ctypes import wintypes as w
    class Counters(ctypes.Structure):
        _fields_ = [('cb', w.DWORD), ('faults', w.DWORD)] + [(n, ctypes.c_size_t) for n in ('peak', 'now', 'a', 'b', 'c', 'd', 'e', 'f')]
    c = Counters(cb=ctypes.sizeof(Counters))
    ask = ctypes.windll.psapi.GetProcessMemoryInfo
    ask.argtypes = [w.HANDLE, ctypes.POINTER(Counters), w.DWORD]
    assert ask(int(p._handle), ctypes.byref(c), c.cb)
    print(c.peak)
else:
    import resource
    print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss * (1 if sys.platform == 'darwin' else 1024))
sys.exit(code)
`;
const inspections = {};
if (!only) {
  const board = join(showcase, 'cache/visa/extracted/pcb1/Data/Images/Normal/0000.JPG');
  const statistics = ['mean', 'std'].flatMap((of) => ['-i', `${of}_path=${join(showcase, `cache/statistics/pcb1/${of}.ovtensor.json`)}`]);
  for (const [name, [workflow, ...more]] of Object.entries({
    classical: [join(showcase, 'pcb-inspection/inspect_pcb.ovflow.json')],
    model_with_fixed_statistics: [join(showcase, 'anomaly-inspection/inspect_anomalies.ovflow.json'), ...statistics],
    hybrid_with_fixed_statistics: [join(showcase, 'hybrid-inspection/inspect_hybrid.ovflow.json')],
    patchcore_as_taken: [trained('anomaly-pcb1', 'patchcore')],
    hybrid_trained: [trained('aligned-pcb1', 'padim', 'whole.ovflow.json')],
  })) {
    const warm = inference(workflow, board, more);
    const { status, stdout, stderr } = spawnSync(python, ['-c', peak, OV, 'run', workflow, '-i', `image_path=${board}`, ...more, '--trace', 'minimal'], { encoding: 'utf8' });
    if (status !== 0) throw new Error(`${name}: ${stderr}`);
    inspections[name] = { warm_ms: warm.total.median_ns / 1e6, first_s: timed('run', workflow, '-i', `image_path=${board}`, ...more, '--trace', 'minimal')[0], peak_memory_mb: Number(stdout) / 2 ** 20 };
    say(name, JSON.stringify(inspections[name]));
  }
}
if (!only) results('benchmark', { inspections, framework: ov('train', 'environment', 'openvision.torch').environment, environment_s: median(environment), steps: found });
