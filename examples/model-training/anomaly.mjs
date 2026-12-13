// Demonstration E: four ways to learn what is normal from 100 good parts
// (the references of the showcase), judged on its held-out pictures and
// VisA's masks. Two of them only look and remember: they have no epochs,
// and no loss is reported for them.
//
//   node anomaly.mjs [pcb1|candle|macaroni1|capsules …]
import { join } from 'node:path';
import { evaluated, exported, json, repo, results, start, train, visaDataset, visaParts } from './lib.mjs';

const SIDE = 320;
const ways = {
  patchcore: { ...start('squeezenet1.0-12') },
  padim: { ...start('squeezenet1.0-12') },
  stfpm: { ...start('squeezenet1.0-12'), 'parameters.epochs': 30 },
  autoencoder: { 'parameters.epochs': 40 },
};
for (const category of process.argv.length > 2 ? process.argv.slice(2) : ['pcb1', 'candle', 'macaroni1', 'capsules']) {
  const { references, tuning, held } = visaParts(category);
  const as = (part, list) => list.map((sample) => ({ category, sample, part }));
  const dataset = visaDataset(`anomaly-${category}`, [...as('train', references), ...as('validation', tuning), ...as('test', held)], { masks: true });
  const methods = {};
  for (const [way, set] of Object.entries(ways)) {
    const trained = train(dataset, 'anomaly', `openvision.torch.${way}`, { ...set, name: way, 'picture.width': SIDE, 'picture.height': SIDE });
    const model = exported(dataset, trained.id);
    const { metrics } = evaluated(dataset, model.id);
    methods[way] = {
      learns: trained.state.checkpoints.length > 1,
      seconds: trained.seconds,
      epochs: trained.definition.parameters.epochs ?? null,
      bytes: model.bytes,
      peak_memory_mb: trained.state.resources?.peak_memory_mb ?? null,
      thresholds: model.thresholds ?? null,
      test: metrics,
    };
  }
  // What the showcase had with fixed statistics of the same references.
  const { image_auroc, at_threshold, pixel } = json(join(repo, `examples/real-world-showcase/reports/results/anomaly-${category}-evaluation.json`));
  const known = { image_auroc, at_threshold, pixel };
  results(`anomaly-${category}`, { category, data: { normal: references.length, validation: tuning.length, test: held.length }, picture: [SIDE, SIDE], methods, before: known });
}
