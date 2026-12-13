// Demonstration B: a detector of the components of a board, which the
// general detector of the showcase does not know.
//
// Nobody has drawn boxes of VisA's components, so none are claimed: a
// classical workflow says where they are on good boards, as proposals with a
// score, and the detector learns from them as *weak labels*. What it is
// worth is judged with something else: VisA's people marked what is missing.
//
//   node components.mjs [proposals|all]
import { join } from 'node:path';
import { cache, evaluated, exported, here, ov, part, results, say, start, train, variations, visaDataset, visaParts } from './lib.mjs';
void evaluated; void cache; void part;

const category = 'pcb1';
const { good, defective, held } = visaParts(category);
const as = (p, list) => list.map((sample) => ({ category, sample, part: p }));
const classes = ['transducer', 'crystal', 'pin'];
const dataset = visaDataset('components-pcb1', [...as('train', good.slice(0, 160)), ...as('validation', good.slice(160, 190)), ...as('test', [...defective, ...held])], { masks: true, freeze: false, classes: classes.map((id) => ({ id, name: id, role: 'object' })) });
const rules = classes.flatMap((id) => ['--rule', JSON.stringify({ output: id, becomes: { as: 'annotations', class: id } })]);
const proposed = ov('data', 'propose', dataset, join(here, 'propose_components.ovflow.json'), ...rules, '--where', JSON.stringify({ is: 'partition', partition: 'train' }), '--by', 'classical workflow');
say('proposed', proposed.applied.annotations.length);
ov('data', 'freeze', dataset, '-m', 'proposed by a classical workflow', '--allow-errors', '--by', 'demonstration');
const trained = train(dataset, 'detection', 'openvision.torch.detector', {
  ...variations(8),
  name: 'Components',
  'data.trust.weak': { minimum_score: 0.3, weight: 1 },
  'data.validation': null,
  'data.classes': { defect: null },
  'parameters.epochs': 24,
  'parameters.width': 24,
  'parameters.batch_size': 6,
  'picture.width': 512,
  'picture.height': 384,
});
const model = exported(dataset, trained.id);
say(JSON.stringify(model).slice(0, 2500));
