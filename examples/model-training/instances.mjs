// Demonstration D: every defect by itself, with its own area. Trained with
// VisA's masks; one connected area counts as one instance. Defects of a
// board hardly ever overlap, so that overlapping things stay apart is shown
// with drawn parts in `crates/ov-cli/tests/training.rs`, not here.
//
//   node instances.mjs [pcb1]
import { execFileSync } from 'node:child_process';
import { existsSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { cache, evaluated, exported, here, json, keep, ov, part, python, results, save, start, studied, train, variations, visa, visaParts } from './lib.mjs';

const category = process.argv[2] ?? 'pcb1';
const { good, defective, held } = visaParts(category);
const dataset = join(cache, `instances-${category}`);
const told = join(cache, 'definitions', `instances-${category}.json`);
let found;
if (keep && existsSync(told)) found = JSON.parse((await import('node:fs')).readFileSync(told));
else {
  const of = (list) => list.map((s) => `${category}/${s.path}`);
  const parts = save(join(cache, 'definitions', 'instances-parts.json'), {
    train: of([...defective.slice(0, 42), ...good.slice(0, 20)]),
    validation: of([...defective.slice(42), ...good.slice(20, 25)]),
    test: of(held),
  });
  // An import reads nothing outside its folder, so the files are put beside
  // the pictures for as long as it takes.
  found = JSON.parse(execFileSync(python, [join(here, 'instances.py'), visa, category, parts, visa], { encoding: 'utf8' }));
  rmSync(dataset, { recursive: true, force: true });
  ov('data', 'create', dataset, '--name', `Defects of ${category}`);
  for (const part of ['train', 'validation', 'test']) {
    const file = `training-instances_${part}.json`;
    const { record } = ov('data', 'import', dataset, visa, '--format', 'openvision.format.coco', '--set', `file=${file}`, '--partition', part, '--link', '--by', 'VisA (CC BY 4.0)');
    rmSync(join(visa, file));
    if (record?.problem_count) throw new Error(JSON.stringify(record.problems.slice(0, 3)));
  }
  ov('data', 'edit', dataset, JSON.stringify({ edit: 'lock_partition', partition: 'test', locked: true, reason: 'held out for the last test' }));
  ov('data', 'freeze', dataset, '-m', 'VisA masks, one instance per connected area', '--allow-errors');
  save(told, found);
}
const trained = train(dataset, 'instance_segmentation', 'openvision.torch.instances', {
  ...start('fcn-resnet50-12'),
  ...variations(20),
  name: 'Each defect by itself',
  'parameters.epochs': 24,
  'parameters.learning_rate': 0.001,
  'parameters.encoder_rate': 0.1,
  'parameters.batch_size': 4,
  'picture.width': 512,
  'picture.height': 384,
});
const model = exported(dataset, trained.id);
// Few examples make a model that is seldom sure. From which score on
// something counts is chosen with the validation pictures, never with the
// test ones.
const usual = evaluated(dataset, model.id);
const asModel = join(dataset, model.workflow);
const limited = (limit) => {
  const workflow = json(asModel);
  workflow.name = `${workflow.name}, from ${limit}`;
  for (const node of Object.values(workflow.nodes)) if ('score_threshold' in node.inputs) node.inputs.score_threshold = { const: limit };
  return save(join(dirname(asModel), `from-${limit}.ovflow.json`), workflow);
};
const look = evaluated(dataset, model.id, part('validation'));
const f1 = (m) => (2 * m['objects.precision'] * m['objects.recall']) / (m['objects.precision'] + m['objects.recall']) || 0;
const limits = Object.fromEntries([0.1, 0.15, 0.2, 0.3, 0.4, 0.5].map((limit) => [limit, f1(studied(dataset, look.study, limited(limit), `from ${limit}`).metrics)]));
const [limit] = Object.entries(limits).sort(([, a], [, b]) => b - a)[0];
const { study, metrics } = studied(dataset, usual.study, limited(Number(limit)), `from ${limit}, the test`);
const sample = ov('eval', 'results', dataset, study, '--limit', '3');
results(`instances-${category}`, { category, truth: 'masks of VisA; instances are connected areas', ...found, picture: [512, 384], training_seconds: trained.seconds, best: trained.state.checkpoints.find((c) => c.best), bytes: model.bytes, largest_difference: model.verification.outputs, test_from_0_5: usual.metrics, limit: { chosen: Number(limit), f1_of_the_validation_pictures: limits }, test: metrics, examples: sample.rows ?? sample.answer });
