// Demonstration C: where the defect is. A segmentation network learns from
// VisA's masks, drawn by people, and is judged on masks it never saw.
//
//   node segmentation.mjs [candle …]
import { evaluated, exported, ov, results, start, train, variations, visaDataset, visaParts } from './lib.mjs';

for (const category of process.argv.length > 2 ? process.argv.slice(2) : ['pcb1', 'candle']) {
  const { good, defective, held } = visaParts(category);
  const as = (part, list) => list.map((sample) => ({ category, sample, part }));
  const dataset = visaDataset(`segmentation-${category}`, [
    ...as('train', [...defective.slice(0, 40), ...good.slice(0, 40)]),
    ...as('validation', [...defective.slice(40), ...good.slice(40, 50)]),
    ...as('test', held),
  ], { masks: true });
  // What is wrong with the masks is said before anything is trained.
  const found = ov('data', 'check', dataset);
  const trained = train(dataset, 'semantic_segmentation', 'openvision.torch.segmenter', {
    ...start('fcn-resnet50-12'),
    ...variations(20),
    name: 'Defects',
    'parameters.epochs': 16,
    'parameters.learning_rate': 0.001,
    'parameters.encoder_rate': 0.1,
    'parameters.batch_size': 4,
    'parameters.balance': 0.6,
    'picture.width': 448,
    'picture.height': 352,
  });
  const model = exported(dataset, trained.id);
  const test = evaluated(dataset, model.id);
  const worst = ov('eval', 'results', dataset, test.study, 'missed');
  results(`segmentation-${category}`, {
    category,
    data: { training: { good: 40, defective: 40 }, validation: { good: 10, defective: 10 }, test: { good: 50, defective: 50 } },
    picture: [448, 352],
    check: { problems: found.findings?.length ?? found.answer?.length ?? null },
    training_seconds: trained.seconds,
    best: trained.state.checkpoints.find((c) => c.best),
    bytes: model.bytes,
    largest_difference: model.verification.outputs,
    test: test.metrics,
    missed: worst.total ?? worst.answer?.length ?? worst.rows?.length ?? null,
  });
}
