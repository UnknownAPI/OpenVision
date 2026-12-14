// Is it the defect, or which way the board lies? In VisA's pcb1 (CC BY 4.0)
// nearly all defective boards lie upside down and most good ones do not, so a
// model can look right without having seen a defect. Here every held-out board
// is judged twice, as taken and turned by 180°: turning a board changes no
// defect, so whatever changes with it is the orientation.
//
//   node examples/optimization/boards.mjs     after classification.mjs pcb1,
//                                             anomaly.mjs pcb1, hybrid.mjs and orientation.mjs
//
// The held-out boards are the showcase's, whose results were seen before:
// evidence of development. Nothing is chosen here.
import { join, resolve } from 'node:path';
import { cache, computer, here as training, json, ov, round, save, say, underConditions, visa, visaParts, ran } from '../model-training/lib.mjs';

const here = resolve(training, '../optimization');
const { held } = visaParts('pcb1');

// How a board lies, as the pattern search of the hybrid sees it.
const poses = await ran(held.map((s) => ({ image: join(visa, 'pcb1', s.path) })), join(cache, 'definitions', 'orientation.ovflow.json'));
const down = new Map();
held.forEach((s, i) => {
  const angle = poses[i]?.pose.value.value?.fields?.find((f) => f.name === 'angle').value;
  if (angle) down.set(s.metadata.visa_id.replaceAll('/', '_'), Math.cos((angle.value * Math.PI) / 180) < 0);
});
say('boards found', down.size, 'of', held.length, '· upside down', [...down.values()].filter(Boolean).length);

const levels = [
  { name: 'as taken', recipe: { seed: 11, steps: [] } },
  { name: 'turned 180°', recipe: { seed: 11, steps: [{ transformation: 'openvision.rotate', parameters: { angle: 180 } }] } },
];
const share = (n, of) => ({ of, count: n, share: of ? n / of : null });
const KEEP = ['labels.balanced_accuracy', 'acceptance.false_acceptance', 'acceptance.false_rejection', 'execution.invalid', 'score.auroc'];

function judged(dataset, study) {
  const { evaluation, conditions } = underConditions(dataset, study, levels);
  const names = new Map(ov('data', 'query', dataset, '--limit', '500').rows.map((r) => [r.id, r.name]));
  const all = levels.map((_, level) => new Map(ov('eval', 'results', dataset, evaluation, '--level', level, '--limit', '500').results.map((r) => [names.get(r.sample), r])));
  const said = (r) => (r.state !== 'valid' ? 'no answer' : (r.predicted_acceptance ?? 'no answer'));
  const cells = {};
  for (const expected of ['good', 'defective'])
    for (const lay of [false, true]) {
      const boards = [...all[0]].filter(([name, r]) => r.expected[0] === expected && down.get(name) === lay).map(([name]) => name);
      const key = `${expected}, lay ${lay ? 'upside down' : 'upright'}`;
      const rejected = (level) => share(boards.filter((b) => said(all[level].get(b)) === 'reject').length, boards.length);
      const scores = boards.map((b) => [all[0].get(b).score, all[1].get(b).score]).filter(([a, b]) => Number.isFinite(a) && Number.isFinite(b));
      cells[key] = {
        rejected_as_taken: rejected(0), rejected_when_turned: rejected(1),
        another_answer_when_turned: share(boards.filter((b) => said(all[0].get(b)) !== said(all[1].get(b))).length, boards.length),
        score_higher_when_turned: scores.length ? share(scores.filter(([a, b]) => b > a).length, scores.length) : null,
      };
    }
  return { study: evaluation, conditions: Object.fromEntries(Object.entries(conditions).map(([k, v]) => [k, Object.fromEntries(KEEP.filter((m) => m in v).map((m) => [m, v[m]]))])), cells };
}

const classifier = join(cache, 'classification-pcb1');
const raw = join(cache, 'anomaly-pcb1');
const latest = (dataset, name) => ov('eval', 'list', dataset).studies.filter((s) => s.definition.name === name && s.status === 'completed').map((s) => s.id).sort().at(-1);
const methods = {
  'classifier, board as it lies': judged(classifier, 'e0001'),
  'what is normal (PaDiM), board as it lies': judged(raw, 'e0002'),
  'what is normal (PatchCore), board as it lies': judged(raw, 'e0001'),
  'board found and turned upright, then PaDiM': judged(raw, latest(raw, 'hybrid, padim')),
};
const aligned = json(join(training, 'results/comparison-pcb1.json')).trained_on_aligned_boards;
const orientation = json(join(training, 'results/orientation-pcb1.json')).methods;
const known = json(resolve(training, '../dataset-validation/results/pcb.json'));
save(join(here, 'results', 'boards-turned.json'), round({
  question: 'what changes when only the orientation changes',
  data: { pictures: 'VisA pcb1 (CC BY 4.0)', good: 50, defective: 50, seen_before: true, found: down.size },
  methods,
  among_boards_lying_upside_down: orientation,
  defect_regions: Object.fromEntries(Object.entries(aligned).map(([k, v]) => [k, Object.fromEntries(Object.entries(v.test_where_found).filter(([m]) => m.startsWith('pixels.')))])),
  orientation_only: known.studies?.orientation_only ?? Object.fromEntries(Object.entries(known).filter(([k]) => k.includes('orientation'))),
  computer: computer(),
}));
for (const [name, m] of Object.entries(methods)) console.log(name, JSON.stringify(m.cells), JSON.stringify(m.conditions));
