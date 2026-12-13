// Demonstration G: which 40 pictures are worth a label? A classifier starts
// with 28 labelled pictures; then twice 20 of a pool of 276 are chosen,
// labelled and learned from, by four strategies with the same budget, the
// same training and the same five starts:
//   random       whichever comes
//   uncertainty  where the model's two classes are closest (margin)
//   diversity    the farthest from what is labelled and from each other
//   combined     the uncertain ones, spread over groups of alike pictures
//
// All candles look alike, so the usual rule that nearly equal pictures are
// not chosen twice is off for every strategy: it would empty the pool.
//
// The reviewer is SIMULATED: VisA's own label is given for every chosen
// picture. This shows that the cycle works and what the choice is worth to
// the model. It says nothing of the time a person needs.
//
//   node active.mjs [category] [starts]
import { cpSync, existsSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { cache, evaluated, exported, keep, ov, results, save, say, train, visaDataset, visaParts } from './lib.mjs';

const [category = 'candle', starts = '5'] = process.argv.slice(2);
const BUDGET = 20;
const ROUNDS = 2;
const { good, defective, held } = visaParts(category);
const truth = new Map([...good, ...defective].map((s) => [s.metadata.visa_id.replaceAll('/', '_'), s.expected]));
const as = (part, list) => list.map((sample) => ({ category, sample, part }));
const unknown = (list) => list.map((s) => ({ ...s, expected: undefined, metadata: { visa_id: s.metadata.visa_id } }));
const settings = (seed, name) => ({ name, seed, 'parameters.epochs': 30, 'parameters.batch_size': 8, 'picture.width': 224, 'picture.height': 224, select: 'balanced_accuracy' });

const strategies = {
  random: [],
  uncertainty: ['--selector', 'openvision.margin'],
  diversity: ['--spread', 'farthest'],
  combined: ['--selector', 'openvision.margin', '--spread', 'groups'],
};
/** The pictures of a selection, labelled by the simulated reviewer. */
function reviewed(dataset, selection) {
  ov('train', 'do', dataset, JSON.stringify({ op: 'propose', selection: selection.id }));
  const chosen = selection.chosen.map((c) => ({ ...c, ...ov('data', 'show', dataset, c.sample) }));
  const wrong = [];
  const edits = chosen.map((c) => {
    const said = truth.get(c.name);
    if (!said) throw new Error(`no truth of ${c.name}`);
    if (c.annotations?.find((a) => a.state === 'proposed')?.class !== said) wrong.push(c.sample);
    return { edit: 'label', samples: [c.sample], class: said, present: true, said };
  });
  const batch = { edit: 'batch', summary: 'simulated review', edits: [...(wrong.length ? [{ edit: 'review_proposals', samples: wrong, state: 'rejected' }] : []), ...edits.map(({ said: _, ...e }) => e), { edit: 'set_state', samples: chosen.map((c) => c.sample), state: 'accepted' }, { edit: 'set_partition', samples: chosen.map((c) => c.sample), partition: 'train' }] };
  ov('data', 'edit', dataset, `@${save(join(cache, 'definitions', 'review.json'), batch)}`, '--by', 'simulated reviewer (labels of VisA)');
  const left = ov('train', 'queue', dataset, selection.id).open;
  if (left) throw new Error(`${left} samples are not done`);
  ov('data', 'freeze', dataset, '-m', `after ${selection.id}`, '--allow-errors', '--by', 'demonstration');
  return { proposals_right: chosen.length - wrong.length, defective: edits.filter((e) => e.said === 'defective').length, samples: chosen.map((c) => c.name) };
}
const worth = (metrics) => Object.fromEntries(['labels.balanced_accuracy', 'acceptance.defect_recall', 'acceptance.false_acceptance', 'acceptance.false_rejection'].map((k) => [k.split('.')[1], metrics[k]]));

const runs = [];
for (let seed = 1; seed <= Number(starts); seed++) {
  // Another start: other pictures are labelled first.
  const at = (list, n, size) => Array.from({ length: n }, (_, i) => list[((seed - 1) * n + i) % size]);
  const first = [...at(good, 24, 264), ...at(defective, 4, 40)];
  const pool = [...good.slice(0, 264), ...defective.slice(0, 40)].filter((s) => !first.includes(s));
  const begin = visaDataset(`active-${category}-${seed}`, [...as('train', first), ...as('validation', [...good.slice(264, 294), ...defective.slice(40)]), ...as('development', unknown(pool)), ...as('test', held)]);
  const one = (dataset, name) => {
    const trained = train(dataset, 'classification', 'openvision.torch.classifier', settings(seed, name));
    const model = exported(dataset, trained.id);
    const { metrics, trained_with, study } = evaluated(dataset, model.id);
    if (trained_with) throw new Error('it was trained with test samples');
    return { model: model.id, experiment: trained.id, version: trained.definition.data.version, pictures: trained.state.data?.training, study, ...worth(metrics) };
  };
  const initial = one(begin, 'start');
  for (const [strategy, options] of Object.entries(strategies)) {
    const dataset = join(cache, `active-${category}-${seed}-${strategy}`);
    if (!keep || !existsSync(dataset)) {
      rmSync(dataset, { recursive: true, force: true });
      cpSync(begin, dataset, { recursive: true });
    }
    const steps = [{ labels: first.length, ...initial }];
    for (let round = 1; round <= ROUNDS; round++) {
      const { selection } = ov('train', 'select', dataset, BUDGET, '--model', steps.at(-1).model, ...options, '--seed', seed, '--options', '{"repeats":true}', '--where', '{"is":"partition","partition":"development"}');
      if (selection.chosen.length !== BUDGET) throw new Error(`${selection.chosen.length} chosen: ${selection.notes}`);
      const review = reviewed(dataset, selection);
      steps.push({ labels: steps.at(-1).labels + BUDGET, selection: selection.id, alike_left_out: selection.population.alike + selection.population.alike_annotated, ...review, ...one(dataset, `round ${round}`) });
    }
    say(seed, strategy, steps.map((s) => `${s.labels}: ${s.balanced_accuracy} (${s.defective ?? ''})`).join('  '));
    runs.push({ seed, strategy, steps });
  }
}
const mean = (list) => list.reduce((a, b) => a + b, 0) / list.length;
const spread = (list) => Math.sqrt(mean(list.map((v) => (v - mean(list)) ** 2)) * (list.length / (list.length - 1)));
const summary = Object.fromEntries(
  Object.keys(strategies).map((strategy) => [
    strategy,
    Array.from({ length: ROUNDS + 1 }, (_, i) => {
      const steps = runs.filter((r) => r.strategy === strategy).map((r) => r.steps[i]);
      const of = (key) => ({ mean: mean(steps.map((s) => s[key])), deviation: spread(steps.map((s) => s[key])) });
      return { labels: steps[0].labels, balanced_accuracy: of('balanced_accuracy'), defect_recall: of('defect_recall'), false_acceptance: of('false_acceptance'), false_rejection: of('false_rejection'), ...(i ? { defective_chosen: mean(steps.map((s) => s.defective)), proposals_right: mean(steps.map((s) => s.proposals_right)) } : {}) };
    }),
  ]),
);
results(`active-${category}`, { category, reviewer: 'simulated: the labels of VisA', budget: BUDGET, rounds: ROUNDS, starts: Number(starts), pool: { good: 240, defective: 36 }, validation: { good: 30, defective: defective.length - 40 }, test: { good: 50, defective: 50 }, training: settings(1, ''), summary, runs });
