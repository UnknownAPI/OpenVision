// Demonstration A: good and defective parts told apart by a classifier that
// learned it from 40 defective and 240 good pictures of a VisA category.
// Once from random weights, once more with varied pictures, once from a
// network that knows everyday pictures; each judged on the showcase's
// held-out pictures as taken and under changed conditions.
//
//   node classification.mjs [candle|macaroni1|pcb1 …]
import { conditions, evaluated, exported, ov, results, start, train, underConditions, variations, visaDataset, visaParts } from './lib.mjs';

const EPOCHS = 14;
const architecture = 'openvision.torch.classifier';
for (const category of process.argv.length > 2 ? process.argv.slice(2) : ['candle', 'macaroni1', 'pcb1']) {
  const { good, defective, held } = visaParts(category);
  const as = (part, list) => list.map((sample) => ({ category, sample, part }));
  const dataset = visaDataset(`classification-${category}`, [
    ...as('train', [...defective.slice(0, 40), ...good.slice(0, 240)]),
    ...as('validation', [...defective.slice(40), ...good.slice(240, 300)]),
    ...as('test', held),
  ]);
  const usual = { 'parameters.epochs': EPOCHS, 'picture.width': 320, 'picture.height': 320, select: 'balanced_accuracy' };
  const known = { ...usual, ...start('squeezenet1.0-12'), 'parameters.learning_rate': 0.0005 };
  const models = [];
  for (const [name, set] of [
    ['random weights', { ...usual, name: 'From nothing' }],
    ['random weights, varied pictures', { ...usual, ...variations(180), 'parameters.epochs': 2 * EPOCHS, name: 'From nothing, varied pictures' }],
    ['from SqueezeNet', { ...known, name: 'From SqueezeNet' }],
  ]) {
    const trained = train(dataset, 'classification', architecture, set);
    const model = exported(dataset, trained.id);
    const test = evaluated(dataset, model.id);
    models.push({
      name,
      id: model.id,
      experiment: trained.id,
      training_seconds: trained.seconds,
      epochs: trained.definition.parameters.epochs,
      best: trained.state.checkpoints.find((c) => c.best),
      first_loss: trained.state.checkpoints[0].values.loss,
      export_seconds: model.seconds,
      bytes: model.bytes,
      largest_difference: model.verification.outputs.scores.largest,
      test: test.metrics,
      conditions: underConditions(dataset, test.study, conditions()).conditions,
    });
  }
  // The first one with whole numbers: calibrated with training pictures only.
  // One of an earlier run is made again: a version is never overwritten.
  for (const old of ov('train', 'models', dataset).answer.filter((m) => m.version.endsWith('-int8'))) ov('train', 'do', dataset, JSON.stringify({ op: 'delete_model', model: old.id }));
  const small = ov('train', 'variant', dataset, models[0].id, 'int8');
  models.push({ name: 'the first one as INT8', bytes: small.bytes, comparison: small.comparison, calibration: small.calibration, test: evaluated(dataset, small.id).metrics });
  results(`classification-${category}`, { category, data: { training: { good: 240, defective: 40 }, validation: { good: 60, defective: 10 }, test: { good: 50, defective: 50 } }, picture: [320, 320], models });
}
