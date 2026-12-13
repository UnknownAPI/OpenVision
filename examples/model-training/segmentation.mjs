// Demonstration C: where the defect is. A segmentation network learns from
// VisA's masks, drawn by people, and is judged on masks it never saw. Then
// the areas it finds are measured by the classical contour tools.
//
//   node segmentation.mjs [candle …]
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { evaluated, exported, json, ov, plain, python, ran, results, save, start, train, variations, visa, visaDataset, visaParts } from './lib.mjs';

for (const category of process.argv.length > 2 ? process.argv.slice(2) : ['pcb1', 'candle']) {
  const { good, defective, held } = visaParts(category);
  const as = (part, list) => list.map((sample) => ({ category, sample, part }));
  const dataset = visaDataset(`segmentation-${category}`, [
    ...as('train', [...defective.slice(0, 40), ...good.slice(0, 40)]),
    ...as('validation', [...defective.slice(40), ...good.slice(40, 50)]),
    ...as('test', held),
  ], { masks: true, regions: true });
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
  const worst = ov('eval', 'results', dataset, test.study, '--filter', 'missed', '--limit', '5');

  // The model's own workflow, with its mask given to a classical node.
  const folder = join(dataset, model.workflow, '..');
  const workflow = json(join(dataset, model.workflow));
  workflow.name = 'Defects, found by a model and measured by their outlines';
  workflow.nodes.contours = { type: 'opencv.imgproc.find_contours', type_version: 1, inputs: { mask: { connection: { node: 'decode', port: 'mask' } } } };
  workflow.outputs = { contours: { type: { type: 'core.list', args: ['std.contour'] }, source: { node: 'contours', port: 'contours' }, description: 'In pixels of the picture.' } };
  const broken = held.filter((s) => s.expected === 'defective');
  const answers = await ran(broken.map((s) => ({ image: join(visa, category, s.path) })), save(join(folder, 'measure.ovflow.json'), workflow));
  // Counted by another program than the one that measured.
  const count = 'import sys, json, numpy; from PIL import Image; print(json.dumps([int((numpy.asarray(Image.open(p)) > 0).sum()) for p in json.load(sys.stdin)]))';
  const drawn = JSON.parse(execFileSync(python, ['-c', count], { input: JSON.stringify(broken.map((s) => join(visa, category, s.metadata.ground_truth_mask))), encoding: 'utf8' }));
  const measured = broken.map((s, i) => {
    const contours = answers[i] && plain(answers[i].contours).filter((c) => !c.hole);
    return { picture: s.metadata.visa_id, drawn_px2: drawn[i], found_px2: contours && contours.reduce((a, c) => a + c.area, 0), outlines: contours?.length ?? null };
  });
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
    missed: worst,
    measured,
  });
}
