// Better settings for a real inspection, found by a search and judged on
// pictures nobody had looked at: the classical surface inspection of the
// showcase on VisA's candles (CC BY 4.0).
//
//   node examples/optimization/candle.mjs methods|tradeoff|judge
//
// `methods` compares the searches, `tradeoff` varies accuracy, time and memory
// together, and `judge` evaluates what was chosen once on the locked pictures.
// Needs the pictures of the showcase (its scripts/visa.mjs) and `ov` with OpenCV.
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { cache, computer, here as training, json, ov, part, repo, round, save, say, shuffled, tryOv, visaDataset, visaParts } from '../model-training/lib.mjs';

const here = resolve(training, '../optimization');
const work = join(cache, 'definitions');
const results = (name, value) => say('wrote', save(join(here, 'results', `${name}.json`), round({ ...value, computer: computer() })));
const known = (name) => json(join(here, 'results', `${name}.json`));

// Which pictures. The showcase chose this inspection's settings with its
// `tuning` pictures and reported it on its `evaluation` pictures. None of them
// is among the locked ones here: no result of this inspection, with any
// settings, was ever made of those.
const { held, tuning, good, defective } = visaParts('candle');
const seen = new Set([...held, ...tuning].map((s) => s.metadata.visa_id));
const fresh = (list) => shuffled(list.filter((s) => !seen.has(s.metadata.visa_id)), 11);
const [g, d] = [fresh(good), fresh(defective)];
const of = (name, list) => list.map((sample) => ({ category: 'candle', sample, part: name }));
const parts = [...of('development', [...tuning, ...d.slice(0, 15), ...g.slice(0, 65)]), ...of('test', [...d.slice(15, 40), ...g.slice(65, 165)])];

process.env.KEEP ??= '1';
const dataset = (() => {
  const folder = join(cache, 'optimize-candle');
  if (existsSync(join(folder, 'dataset.ovset.json'))) return folder;
  visaDataset('optimize-candle', parts, { freeze: false });
  const { schema } = ov('data', 'info', folder).header;
  const say_ = [
    { id: 'manual_review', name: 'Manual review', role: 'label', acceptance: 'review' },
    { id: 'unknown', name: 'Unknown', role: 'label', acceptance: 'undecided' },
  ];
  ov('data', 'edit', folder, JSON.stringify({ edit: 'set_schema', schema: { ...schema, classes: [...schema.classes, ...say_.filter((c) => !schema.classes.some((k) => k.id === c.id))] } }));
  ov('data', 'freeze', folder, '-m', 'development and test', '--allow-errors', '--by', 'demonstration');
  return folder;
})();

// The inspection of the showcase, given the picture instead of its path.
const inspection = json(join(repo, 'examples/real-world-showcase/surface-inspection/inspect_surface.ovflow.json'));
delete inspection.inputs.image_path;
delete inspection.nodes.load;
inspection.inputs.image = { type: 'core.image' };
inspection.nodes.small.inputs.image = { input: 'image' };
// The height follows the width, so that one number is the resolution.
inspection.inputs.width = { type: 'core.int', default: 750 };
inspection.nodes.small.inputs.width = { input: 'width' };
inspection.nodes.small.inputs.height = { expression: 'round(@width * 2 / 3)' };
inspection.outputs = { outcome: inspection.outputs.outcome, score: inspection.outputs.score };
// What the showcase found for candles with 20 pictures by trying 24 combinations.
for (const [input, value] of Object.entries({ tolerance: 30, edge_margin: 6, reject_area: 100, review_area: 60 })) inspection.inputs[input].default = value;
const workflow = save(join(work, 'candle_surface.ovflow.json'), inspection);

const TRIALS = 60;
const at = (input) => ({ is: 'input', input });
const PARAMETERS = [
  { id: 'background', at: at('background_size'), values: { are: 'integer', minimum: 11, maximum: 81, step: 2 } },
  { id: 'tolerance', at: at('tolerance'), values: { are: 'integer', minimum: 6, maximum: 50 } },
  { id: 'smallest', at: at('min_defect_area'), values: { are: 'integer', minimum: 2, maximum: 100, logarithmic: true } },
  { id: 'margin', at: at('edge_margin'), values: { are: 'integer', minimum: 2, maximum: 20 } },
  { id: 'review', at: at('review_area'), values: { are: 'integer', minimum: 5, maximum: 500, logarithmic: true } },
  { id: 'reject', at: at('reject_area'), values: { are: 'integer', minimum: 5, maximum: 1000, logarithmic: true } },
];
// A grid tries whole numbers one by one, which are far too many here: somebody
// has to pick a few of each first. 64 combinations.
const GRID = PARAMETERS.map((p) => ({ ...p, values: { are: 'choice', values: { background: [31, 61], tolerance: [15, 30], smallest: [4, 12], margin: [6, 12], review: [20, 60], reject: [100, 300] }[p.id] } }));
const evaluation = (name, more = {}) => ({
  name,
  version: 'v0001',
  query: { condition: { is: 'partition', partition: 'development' } },
  predictions: {
    from: 'workflow',
    path: workflow,
    read: { score: { output: 'score' } },
    outputs: [
      { output: 'outcome', becomes: { as: 'annotations', classes: { good: 'good', bad: 'defective', manual_review: 'manual_review', unknown: 'unknown' } } },
    ],
  },
  options: { abstentions: ['unknown', 'manual_review'], confidence: { resamples: 500, seed: 7 } },
  ...more,
});
const base = {
  parameters: PARAMETERS,
  rules: ['review <= reject'],
};
/** Writes a search down and runs it; one that was made before is read. */
function search(definition) {
  const before = ov('optimize', 'list', dataset).optimizations.find((o) => o.name === definition.name);
  if (!before && !definition.evaluation) throw new Error(`first: the search ${definition.name}`);
  const id = before?.id ?? ov('optimize', 'create', dataset, `@${save(join(work, 'search.json'), definition)}`).record.id;
  const started = performance.now();
  if (before?.status !== 'ended') {
    const { status, answer, said } = tryOv('optimize', 'run', dataset, id);
    if (status > 1) throw new Error(`${JSON.stringify(answer)?.slice(0, 2000)}\n${said.slice(-2000)}`);
  }
  const seconds = (performance.now() - started) / 1000;
  const trials = ov('optimize', 'trials', dataset, id, '--limit', '1000');
  say(definition.name, id, `${trials.length ?? trials.trials?.length} trials, ${seconds.toFixed(0)} s`);
  return { id, seconds: before ? null : seconds, trials: trials.trials ?? trials };
}

const LIMIT = 0.5; // of the good parts may be rejected or looked at again
const ACCURACY = [{ metric: 'labels.balanced_accuracy' }];
const REQUIRED = [{ gate: { metric: 'acceptance.false_rejection', maximum: LIMIT } }];
const ASKED = ['acceptance.false_acceptance', 'acceptance.false_rejection', 'acceptance.undecided', 'acceptance.review', 'labels.balanced_accuracy', 'score.auroc', 'time.median', 'time.p95', 'memory.max'];
const numbers = (level, ids = ASKED) =>
  Object.fromEntries(level.metrics.filter((m) => ids.includes(m.id)).map((m) => [m.id, m.value.value ?? null]).concat(level.metrics.filter((m) => ids.includes(m.id) && m.interval).map((m) => [`${m.id} 95 %`, [m.interval.lower, m.interval.upper]])));
const detail = (id, trial) => ov('optimize', 'trials', dataset, id, trial).summary.levels;
const usable = (t) => t.status === 'completed' && t.requirements.every((r) => r.verdict === 'pass');
const value = (t, metric) => t.objectives.find((o) => o.metric === metric)?.value;

const MODES = {
  /** The searches against each other: the same question, budget and seeds. */
  methods() {
    const methods = [];
    for (const strategy of ['random', 'grid', 'local', 'evolution', 'bayesian']) {
      const runs = [];
      // A grid is the same with every seed.
      for (const seed of strategy === 'grid' ? [1] : [1, 2, 3, 4, 5]) {
        const { id, trials } = search({ name: `${strategy} ${seed}`, ...base, ...(strategy === 'grid' ? { parameters: GRID } : {}), evaluation: evaluation('trial'), objectives: ACCURACY, requirements: REQUIRED, search: { strategy: `openvision.search.${strategy}`, seed }, budget: { trials: TRIALS } });
        let best = null;
        const course = trials.map((t) => (best = usable(t) && (best === null || value(t, 'labels.balanced_accuracy') > best) ? value(t, 'labels.balanced_accuracy') : best));
        runs.push({ seed, optimization: id, usable: trials.filter(usable).length, best_after: Object.fromEntries([10, 20, 40, TRIALS].map((n) => [n, course[n - 1]])) });
      }
      methods.push({ strategy, runs });
    }
    const first = search({ name: 'random 1' });
    results('candle-methods', {
      question: 'the share of both classes recognised, with at most half of the good parts rejected or looked at again',
      data: data(), parameters: PARAMETERS, grid: GRID.map(({ id, values }) => [id, values.values]), trials: TRIALS,
      baseline: numbers(detail(first.id, 1)[0]), methods,
    });
  },
  /** Accuracy, decisions, time and memory at once. Nothing else may run. */
  tradeoff() {
    const { id, trials } = search({
      name: 'accuracy, coverage, time and memory', ...base,
      parameters: [...PARAMETERS, { id: 'width', at: at('width'), values: { are: 'integer', minimum: 300, maximum: 1500, step: 75 } }],
      evaluation: evaluation('trial'),
      objectives: ['acceptance.false_acceptance', 'acceptance.false_rejection', 'acceptance.undecided', 'time.median', 'memory.max'].map((metric) => (metric === 'acceptance.undecided' ? { metric, aim: 'lowest' } : { metric })),
      requirements: [{ gate: { metric: 'acceptance.false_acceptance', maximum: 0.6 } }, { gate: { metric: 'acceptance.false_rejection', maximum: 0.6 } }],
      search: { strategy: 'openvision.search.evolution', seed: 1, parameters: { population: 24 } },
      budget: { trials: 200 },
    });
    const analysis = ov('optimize', 'analyze', dataset, id);
    const front = analysis.front.map((f) => ({ trial: f.trial, settings: f.settings, ...Object.fromEntries(f.objectives.map((o) => [o.metric, o.value])) }));
    // What somebody might want. No prices were made up: each is an order of
    // what matters, with a limit said in words.
    const least = (key, ok = () => true) => [...front].filter(ok).sort((a, b) => key(a) - key(b) || a['acceptance.false_rejection'] - b['acceptance.false_rejection'])[0] ?? null;
    const [passed, rejected, open, ms] = ['acceptance.false_acceptance', 'acceptance.false_rejection', 'acceptance.undecided', 'time.median'];
    const priorities = {
      'the fewest errors, and nothing else asked': least((f) => f[passed] + f[rejected]),
      'no defective part may pass, at most one part in five is looked at by a person; then as few good ones rejected as possible': least((f) => f[rejected], (f) => f[passed] === 0 && f[open] <= 0.2),
      'at most one good part in ten rejected, at most half looked at by a person; then as few defective ones passed as possible': least((f) => f[passed], (f) => f[rejected] <= 0.1 && f[open] <= 0.5),
      'nobody looks again (at most one part in twenty), both errors count the same': least((f) => f[passed] + f[rejected], (f) => f[open] <= 0.05),
      'the fastest with both errors at most 0.4 and at most three parts in ten looked at again': least((f) => f[ms], (f) => f[passed] <= 0.4 && f[rejected] <= 0.4 && f[open] <= 0.3),
    };
    results('candle-tradeoff', { data: data(), optimization: id, trials: trials.length, usable: trials.filter(usable).length, baseline: trials[0].objectives, findings: analysis.findings, associations: analysis.associations, priorities, front });
  },
  /** Chosen once, for a stated reason, and judged once on the locked pictures. */
  judge() {
    const methods = known('candle-methods').methods.flatMap((m) => m.runs.map((r) => ({ ...r, strategy: m.strategy })));
    const run = methods.sort((a, b) => b.best_after[TRIALS] - a.best_after[TRIALS])[0];
    const { trials } = search({ name: `${run.strategy} ${run.seed}` });
    const best = trials.filter(usable).sort((a, b) => value(b, 'labels.balanced_accuracy') - value(a, 'labels.balanced_accuracy') || a.number - b.number)[0];
    const reason = `the most of both classes recognised on the development pictures with at most ${LIMIT * 100} % of the good ones rejected`;
    const patch = join(work, 'candle.patch.json');
    const before = readFileSync(workflow, 'utf8');
    ov('optimize', 'select', dataset, run.optimization, best.number, reason, '--patch', patch);
    const judged = (trial) => {
      const answer = ov('optimize', 'evaluate', dataset, run.optimization, trial, '--where', part('test'));
      return numbers(answer.summary.levels[0]);
    };
    const [there_are, found] = [judged(1), judged(best.number)];
    if (readFileSync(workflow, 'utf8') !== before) throw new Error('the workflow was changed');
    results('candle-judged', {
      data: data(), chosen: { ...run, trial: best.number, reason, settings: best.settings, settings_before: trials[0].settings }, patch: json(patch).commands ?? json(patch),
      development: { settings_there_were: numbers(detail(run.optimization, 1)[0]), chosen: numbers(detail(run.optimization, best.number)[0]) },
      locked: { settings_there_were: there_are, chosen: found },
    });
  },
};
const data = () => ({ pictures: 'VisA candle (CC BY 4.0)', development: { good: 75, defective: 25 }, locked: { good: 100, defective: 25 } });
if (!MODES[process.argv[2]]) throw new Error(`which? ${Object.keys(MODES).join(', ')}`);
MODES[process.argv[2]]();
