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
// Once with the two kinds of defects apart, once as one kind: 89 examples
// are few, and what a defect is and what kind it is are two questions.
const usual = { ...start('fcn-resnet50-12'), 'parameters.learning_rate': 0.001, 'parameters.encoder_rate': 0.1, 'parameters.batch_size': 4, 'picture.width': 512, 'picture.height': 384 };
const more = variations(180);
more['data.augmentation'].copies = 3;
const tries = {
  two_kinds: { ...usual, ...variations(20), name: 'Each defect by itself', 'parameters.epochs': 24 },
  one_kind: { ...usual, ...more, name: 'Each defect by itself, one kind', 'parameters.epochs': 36, 'data.classes': { melt: 'damage' } },
};
const f1 = (m) => (2 * m['objects.precision'] * m['objects.recall']) / (m['objects.precision'] + m['objects.recall']) || 0;
// Few examples make a model that is seldom sure. From which score on
// something counts, and which model, is chosen with the validation pictures,
// never with the test ones. A kind that was mistaken is no miss here.
const any = { any_class: true };
const models = {};
for (const [kind, set] of Object.entries(tries)) {
  const trained = train(dataset, 'instance_segmentation', 'openvision.torch.instances', set);
  const model = exported(dataset, trained.id);
  const asModel = join(dataset, model.workflow);
  const limited = (limit) => {
    const workflow = json(asModel);
    workflow.name = `${workflow.name}, from ${limit}`;
    for (const node of Object.values(workflow.nodes)) if ('score_threshold' in node.inputs) Object.assign(node.inputs, { score_threshold: { const: limit }, drop_empty: { const: true } });
    return save(join(dirname(asModel), `from-${limit}.ovflow.json`), workflow);
  };
  const look = evaluated(dataset, model.id, part('validation'));
  const limits = Object.fromEntries([0.1, 0.15, 0.2, 0.3, 0.4, 0.5].map((limit) => [limit, f1(studied(dataset, look.study, limited(limit), `${kind} from ${limit}`, any).metrics)]));
  const [limit, reached] = Object.entries(limits).sort(([, a], [, b]) => b - a)[0];
  const test = evaluated(dataset, model.id);
  models[kind] = {
    training_seconds: trained.seconds,
    epochs: trained.definition.parameters.epochs,
    best: trained.state.checkpoints.find((c) => c.best),
    bytes: model.bytes,
    largest_difference: model.verification.outputs,
    limit: { chosen: Number(limit), f1_of_the_validation_pictures: limits },
    reached,
    test_as_exported: test.metrics,
    test_any_kind: studied(dataset, test.study, limited(Number(limit)), `${kind} from ${limit}, the test`, any).metrics,
  };
}
const chosen = Object.entries(models).sort(([, a], [, b]) => b.reached - a.reached)[0][0];
results(`instances-${category}`, { category, truth: 'masks of VisA; instances are connected areas', instances: found, picture: [512, 384], chosen_with_validation: chosen, models });
