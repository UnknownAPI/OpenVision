// A trained classifier that is worth nothing under another lamp, and what
// helps: the candles of VisA (CC BY 4.0) and the first network of
// examples/model-training, whose right answers fell from 96 % to a guess when
// the pictures were made darker or brighter.
//
//   node examples/optimization/light.mjs      after classification.mjs candle
//                                             and optimization/candle.mjs
//
// Compared: the model as it is, two ways to bring every picture to the light of
// the training pictures first, the classical inspection, both together, and a
// model trained with varied light. Settings are chosen with the validation
// pictures; the 100 held-out ones are the showcase's, whose results were seen
// in earlier work: evidence of development, no independent test. A changed
// picture is no other lamp: nothing here says what a real one would do.
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { cache, computer, evaluated, exported, here as training, json, ov, part, plain, ran, repo, results as _, round, save, say, train, tryOv, visa, visaParts } from '../model-training/lib.mjs';

process.env.KEEP ??= '1';
void _;
const here = resolve(training, '../optimization');
const dataset = join(cache, 'classification-candle');
const model = join(dataset, 'experiments/models/m0001/try.ovwf.json');
if (!existsSync(model)) throw new Error('first: node examples/model-training/classification.mjs candle');

const SQUEEZENET = json(join(training, 'results/classification-candle.json')).models.find((m) => m.name.includes('SqueezeNet')).id;

const node = (type, inputs) => ({ type, type_version: 1, inputs });
const from = (n, port) => ({ connection: { node: n, port } });
const is = (expression) => ({ expression });
const constant = (value) => ({ const: value });

/** The inspection, with everything that can be chosen as an input. */
function build(source, reference) {
  const w = json(source);
  w.name = 'Candles: the light made the same, then judged';
  delete w.inputs.image_path;
  delete w.nodes.load;
  w.nodes.model.inputs.path = constant(join(source, '..', w.nodes.model.inputs.path.const).replaceAll('\\', '/'));
  Object.assign(w.inputs, {
    image: { type: 'core.image' },
    light: { type: 'core.string', default: 'as it is', description: '`as it is`, `mean and spread`, or `background and part`.' },
    by: { type: 'core.string', default: 'model', description: 'Who calls a candle defective: `model`, `rules`, `either` or `both`.' },
    threshold: { type: 'core.float', default: 0.5, description: 'From which probability the model says defective.' },
    reference: { type: { type: 'core.list', args: ['core.float'] }, default: reference, description: 'Gray levels of the training pictures: mean, spread, background, part.' },
  });
  Object.assign(w.nodes, {
    gray: node('std.image.to_grayscale', { image: { input: 'image' } }),
    spread: node('opencv.core.mean_std_dev', { image: from('gray', 'image') }),
    part: node('opencv.imgproc.otsu_threshold', { image: from('gray', 'image') }),
    ground: node('opencv.core.bitwise_not', { image: from('part', 'image') }),
    light_part: node('opencv.core.channel_statistics', { image: from('gray', 'image'), mask: is('$part.image') }),
    light_ground: node('opencv.core.channel_statistics', { image: from('gray', 'image'), mask: is('$ground.image') }),
    // What has to be multiplied and added for the levels of the training pictures.
    scale: node('std.value.identity', { value: is('if @light == "mean and spread" then @reference[1] / max($spread.std_dev, 1.0) else if @light == "background and part" then (@reference[3] - @reference[2]) / max($light_part.means[0] - $light_ground.means[0], 1.0) else 1.0') }),
    offset: node('std.value.identity', { value: is('if @light == "mean and spread" then @reference[0] - $scale.result * $spread.mean else if @light == "background and part" then @reference[2] - $scale.result * $light_ground.means[0] else 0.0') }),
    lit: node('opencv.core.scale_offset', { image: { input: 'image' }, scale: from('scale', 'result'), offset: from('offset', 'result') }),
    probability: node('std.value.identity', { value: is('if $decode.label == "defective" then $decode.score else 1.0 - $decode.score') }),
  });
  w.nodes.preprocess.inputs.image = from('lit', 'image');
  // The classical inspection with the settings found by candle.mjs.
  const rules = json(join(repo, 'examples/real-world-showcase/surface-inspection/inspect_surface.ovflow.json'));
  const found = json(join(here, 'results/candle-judged.json')).chosen.settings;
  const values = { ...Object.fromEntries(Object.entries(rules.inputs).map(([k, v]) => [k, v.default])), background_size: found.background, edge_margin: found.margin, min_defect_area: found.smallest, tolerance: found.tolerance, review_area: found.review, reject_area: found.reject };
  for (const id of ['small', 'gray', 'otsu', 'filled', 'labels', 'parts', 'part_mask', 'care', 'surface', 'defect_area', 'outcome']) {
    const n = JSON.parse(JSON.stringify(rules.nodes[id]).replace(/\$(\w+)\./g, '$rules_$1.').replace(/@(\w+)/g, (_, name) => `${values[name]}`));
    for (const b of Object.values(n.inputs)) {
      if (b.connection) b.connection.node = b.connection.node === 'load' ? 'lit' : `rules_${b.connection.node}`;
      if (b.input) {
        b.const = values[b.input];
        delete b.input;
      }
    }
    w.nodes[`rules_${id}`] = n;
  }
  w.nodes.decision = node('std.value.identity', {
    value: is('if (if @by == "model" then $probability.result >= @threshold else if @by == "rules" then $rules_outcome.result != "good" else if @by == "either" then $probability.result >= @threshold or $rules_outcome.result != "good" else $probability.result >= @threshold and $rules_outcome.result != "good") then "defective" else "good"'),
  });
  const output = (type, n, port) => ({ type, source: { node: n, port } });
  w.outputs = { outcome: output('core.string', 'decision', 'result'), score: output('core.float', 'probability', 'result'), mean: output('core.float', 'spread', 'mean'), std: output('core.float', 'spread', 'std_dev'), ground: output({ type: 'core.list', args: ['core.float'] }, 'light_ground', 'means'), part: output({ type: 'core.list', args: ['core.float'] }, 'light_part', 'means') };
  return w;
}

const at = (name, transformation, parameters) => ({ name, recipe: { seed: 11, steps: [{ transformation: `openvision.${transformation}`, parameters }] } });
const TAKEN = { name: 'as taken', recipe: { seed: 11, steps: [] } };
const CHOOSE = [TAKEN, at('darker', 'brightness', { offset: -0.2 }), at('brighter', 'brightness', { offset: 0.2 }), at('contrast 0.6', 'contrast', { factor: 0.6 }), at('gamma 1.5', 'gamma', { power: 1.5 })];
// Other strengths than those the settings were chosen with.
const JUDGE = [TAKEN, at('darker by 0.1', 'brightness', { offset: -0.1 }), at('darker by 0.2', 'brightness', { offset: -0.2 }), at('darker by 0.3', 'brightness', { offset: -0.3 }), at('brighter by 0.1', 'brightness', { offset: 0.1 }), at('brighter by 0.2', 'brightness', { offset: 0.2 }), at('brighter by 0.3', 'brightness', { offset: 0.3 }), at('contrast 0.5', 'contrast', { factor: 0.5 }), at('contrast 1.4', 'contrast', { factor: 1.4 }), at('gamma 0.6', 'gamma', { power: 0.6 }), at('gamma 2', 'gamma', { power: 2 })];

const evaluation = (path, setup = {}) => ({
  name: 'candles under other light', version: ov('data', 'info', dataset).versions.at(-1).id,
  query: { condition: { is: 'partition', partition: 'validation' } },
  predictions: { from: 'workflow', path, setup: { inputs: setup }, read: { score: { output: 'score' } }, outputs: [{ output: 'outcome', becomes: { as: 'annotations' } }] },
  options: { confidence: { resamples: 500, seed: 7 } },
});
const KEEP = ['labels.balanced_accuracy', 'acceptance.false_acceptance', 'acceptance.false_rejection', 'score.auroc', 'time.median'];
function underLight(path, setup, under = JUDGE) {
  const definition = { ...evaluation(path, Object.fromEntries(Object.entries(setup).map(([k, value]) => [k, { from: 'value', value }]))), query: { condition: JSON.parse(part('test')) }, levels: under };
  const { record, summary } = ov('eval', 'run', dataset, `@${save(join(cache, 'definitions', 'light-study.json'), definition)}`);
  const levels = Object.fromEntries(summary.levels.map((l) => [l.name, Object.fromEntries(l.metrics.filter((m) => KEEP.includes(m.id)).map((m) => [m.id, m.value.value ?? null]))]));
  const worst = Object.entries(levels).sort(([, a], [, b]) => a['labels.balanced_accuracy'] - b['labels.balanced_accuracy'])[0];
  return { study: record.id, worst: { condition: worst[0], ...worst[1] }, levels };
}

// How little is enough: steps of one or a few gray levels, which no eye sees.
//   node examples/optimization/light.mjs little
if (process.argv[2] === 'little') {
  const file = join(here, 'results', 'candle-light.json');
  const steps = [-0.04, -0.02, -0.01, -0.004, 0.004, 0.01, 0.02, 0.04].map((offset) => at(`${offset > 0 ? '+' : ''}${Math.round(offset * 255)} gray levels`, 'brightness', { offset }));
  const little = underLight(join(cache, 'definitions', 'candle_light.ovflow.json'), {}, [TAKEN, ...steps]);
  // The network that began with SqueezeNet, made by classification.mjs too.
  const { levels_of_the_training_pictures: l, methods } = json(file);
  const pretrained = save(join(cache, 'definitions', 'candle_light_pretrained.ovflow.json'), build(join(dataset, `experiments/models/${SQUEEZENET}/try.ovwf.json`), [l.mean, l.spread, l.background, l.part]));
  const began = { 'the network that began with SqueezeNet': underLight(pretrained, {}), 'the same, background and part made the same': underLight(pretrained, { light: 'background and part' }) };
  const alsoLittle = underLight(pretrained, {}, [TAKEN, ...steps]);
  save(file, { ...json(file), methods: { ...methods, ...round(began) }, little_changes_and_the_model_as_it_is: round(little.levels), little_changes_and_the_one_from_squeezenet: round(alsoLittle.levels) });
  for (const [what, levels] of [['as it is', little.levels], ['SqueezeNet', alsoLittle.levels], ...Object.entries(began).map(([k, v]) => [k, v.levels])])
    for (const [name, m] of Object.entries(levels)) console.log(what.padEnd(45), name.padEnd(18), KEEP.map((k) => m[k]).join(' '));
  process.exit(0);
}

// The light of the training pictures, from 40 good ones.
const { good } = visaParts('candle');
const measuring = build(model, [0, 1, 0, 1]);
measuring.inputs.image_path = { type: 'core.string' };
measuring.nodes.load = node('std.image.load', { path: { input: 'image_path' } });
for (const n of Object.values(measuring.nodes)) for (const [port, b] of Object.entries(n.inputs)) if (b.input === 'image') n.inputs[port] = from('load', 'image');
delete measuring.inputs.image;
measuring.outputs = Object.fromEntries(['mean', 'std', 'ground', 'part'].map((k) => [k, measuring.outputs[k]]));
const seen = (await ran(good.slice(0, 40).map((s) => ({ image: join(visa, 'candle', s.path) })), save(join(cache, 'definitions', 'light-levels.ovflow.json'), measuring))).filter(Boolean).map((o) => [o.mean, o.std, o.ground, o.part].map((v) => [plain(v.value ?? v)].flat(3)[0]));
if (seen.length !== 40 || !seen.flat().every(Number.isFinite)) throw new Error(`levels: ${JSON.stringify(seen.slice(0, 3))}`);
const reference = [0, 1, 2, 3].map((i) => Number((seen.reduce((a, v) => a + v[i], 0) / seen.length).toFixed(2)));
say('levels of the training pictures', reference.join(' '));
const workflow = save(join(cache, 'definitions', 'candle_light.ovflow.json'), build(model, reference));

/** Settings for the worst light, for the light there was, and for the mean. */
const searches = {};
for (const [name, over] of Object.entries({ 'as taken': { is: 'first' }, 'mean of the conditions': { is: 'mean' }, 'worst condition': { is: 'worst' } })) {
  const title = `light, ${name}`;
  const before = ov('optimize', 'list', dataset).optimizations.find((o) => o.name === title);
  const id = before?.id ?? ov('optimize', 'create', dataset, `@${save(join(cache, 'definitions', 'light-search.json'), {
    name: title,
    evaluation: { ...evaluation(workflow), levels: CHOOSE },
    parameters: [
      { id: 'light', at: { is: 'input', input: 'light' }, values: { are: 'choice', values: ['as it is', 'mean and spread', 'background and part'] } },
      { id: 'by', at: { is: 'input', input: 'by' }, values: { are: 'choice', values: ['model', 'rules', 'either', 'both'] } },
      { id: 'threshold', at: { is: 'input', input: 'threshold' }, values: { are: 'number', minimum: 0.05, maximum: 0.95 } },
    ],
    objectives: [{ metric: 'labels.balanced_accuracy', over }],
    search: { strategy: 'openvision.search.bayesian', seed: 1 },
    budget: { trials: 40 },
  })}`).record.id;
  if (before?.status !== 'ended') {
    const { status, answer, said } = tryOv('optimize', 'run', dataset, id);
    if (status > 1) throw new Error(`${JSON.stringify(answer)?.slice(0, 2000)}\n${said.slice(-2000)}`);
  }
  const { trials } = ov('optimize', 'trials', dataset, id, '--limit', '100');
  const best = trials.filter((t) => t.status === 'completed').sort((a, b) => b.objectives[0].value - a.objectives[0].value || a.number - b.number)[0];
  searches[name] = { optimization: id, trial: best.number, settings: best.settings, with_validation_pictures: best.objectives[0].value, as_it_was: trials[0].objectives[0].value, alike: trials.filter((t) => t.objectives?.[0]?.value === best.objectives[0].value).length };
  say(title, JSON.stringify(searches[name]));
}

// Every remedy by itself, then the settings the searches chose.
const methods = {
  'the model as it is': underLight(workflow, {}),
  'mean and spread made the same': underLight(workflow, { light: 'mean and spread' }),
  'background and part made the same': underLight(workflow, { light: 'background and part' }),
  'classical rules': underLight(workflow, { by: 'rules' }),
  'classical rules, background and part made the same': underLight(workflow, { by: 'rules', light: 'background and part' }),
  'either says defective, background and part made the same': underLight(workflow, { by: 'either', light: 'background and part' }),
};
for (const [name, s] of Object.entries(searches)) methods[`chosen for: ${name}`] = underLight(workflow, s.settings);

// The same network and time, trained with varied light and nothing else varied.
const step = (name, ranges) => ({ transformation: `openvision.${name}`, ranges });
const learned = train(dataset, 'classification', 'openvision.torch.classifier', {
  'parameters.epochs': 14, 'picture.width': 320, 'picture.height': 320, select: 'balanced_accuracy', name: 'From nothing, varied light',
  'data.augmentation': { copies: 1, recipe: { seed: 3, steps: [step('brightness', { offset: [-0.25, 0.25] }), step('contrast', { factor: [0.6, 1.4] })] } },
});
const other = exported(dataset, learned.id);
const lit = save(join(cache, 'definitions', 'candle_light_trained.ovflow.json'), build(join(dataset, `experiments/models/${other.id}/try.ovwf.json`), reference));
methods['trained with varied light'] = { training_seconds: learned.seconds, ...underLight(lit, {}) };
methods['trained with varied light, background and part made the same'] = underLight(lit, { light: 'background and part' });
void evaluated; void readFileSync;

save(join(here, 'results', 'candle-light.json'), round({
  question: 'the share of both classes recognised under changed light',
  data: { pictures: 'VisA candle (CC BY 4.0)', chosen_with: { good: 60, defective: 10 }, judged_with: { good: 50, defective: 50, seen_before: true } },
  levels_of_the_training_pictures: { mean: reference[0], spread: reference[1], background: reference[2], part: reference[3] },
  searches, methods, computer: computer(),
}));
say('wrote candle-light.json');
for (const [name, m] of Object.entries(methods)) console.log(name.padEnd(64), m.levels['as taken']['labels.balanced_accuracy'].toFixed(2), m.worst['labels.balanced_accuracy'].toFixed(2), m.worst.condition);
