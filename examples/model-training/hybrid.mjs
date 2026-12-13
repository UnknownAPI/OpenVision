// The whole inspection of VisA's pcb1, four ways, on the same 100 held-out
// pictures: classical rules, the showcase's model with fixed statistics, a
// model trained here on the pictures as they are, and the hybrid: a
// classical workflow finds the board and puts it the right way up, and a
// model trained on such boards judges it.
//
// The method of the hybrid is chosen with the validation pictures only. A
// board that is not found is no measurement: the run is invalid and is
// counted as such, never as good.
//
//   node hybrid.mjs            after `node anomaly.mjs pcb1`
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { cache, evaluated, exported, here, json, keep, measuredAreas, ov, ran, repo, results, save, say, start, studied, train, visa, visaDataset, visaParts } from './lib.mjs';

const category = 'pcb1';
const { references, tuning, held } = visaParts(category);
const picture = (s) => join(visa, category, s.path);
const align = json(join(here, 'align_board.ovflow.json'));
align.inputs.pattern_path.default = resolve(here, align.inputs.pattern_path.default).replaceAll('\\', '/');

// 1. Every board in its own frame, and VisA's masks with it.
const folder = join(cache, 'aligned-pictures');
for (const sub of ['images', 'masks']) mkdirSync(join(folder, category, sub), { recursive: true });
const withMask = structuredClone(align);
withMask.inputs.mask_path = { type: 'core.string' };
withMask.nodes.load_mask = { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'mask_path' } } };
const board = Object.entries(align.nodes).find(([, n]) => n.call === 'align_board' || n.operation?.call === 'align_board' || JSON.stringify(n).includes('"align_board"'))[0];
withMask.nodes.mask = structuredClone(align.nodes[board]);
withMask.nodes.mask.inputs.image = { connection: { node: 'load_mask', port: 'image' } };
withMask.outputs.mask = { type: 'core.image', source: { node: 'mask', port: 'aligned' } };
const plainly = save(join(cache, 'definitions', 'align.ovflow.json'), align);
const masked = save(join(cache, 'definitions', 'align-mask.ovflow.json'), withMask);
const all = [...references.map((s) => ['train', s]), ...tuning.map((s) => ['validation', s]), ...held.map((s) => ['test', s])];
const name = (s) => `${s.metadata.visa_id.replaceAll('/', '_')}.png`;
const listed = join(cache, 'definitions', 'aligned.json');
let found;
try {
  if (!keep) throw new Error('begin again');
  found = json(listed);
} catch {
  const items = all.map(([, s]) => ({ image: picture(s), mask: s.metadata.ground_truth_mask && join(visa, category, s.metadata.ground_truth_mask), to: join(folder, category, 'images', name(s)), maskTo: join(folder, category, 'masks', name(s)) }));
  const made = [];
  for (const marked of [false, true]) {
    const some = items.map((item, i) => ({ ...item, i })).filter((item) => Boolean(item.mask) === marked);
    const answers = await ran(some, marked ? masked : plainly, (item) => ['--save', `board=${item.to}`, ...(marked ? ['-i', `mask_path=${item.mask}`, '--save', `mask=${item.maskTo}`] : [])]);
    some.forEach((item, at) => (made[item.i] = answers[at] !== null));
  }
  found = made;
  save(listed, found);
}
const lost = held.filter((_, i) => !found[references.length + tuning.length + i]);
say('boards not found', all.filter((_, i) => !found[i]).map(([p, s]) => `${p} ${s.metadata.visa_id}`).join(', '));

// 2. The models learn from boards that all lie alike.
const dataset = visaDataset(
  'aligned-pcb1',
  all.filter((_, i) => found[i]).map(([part, s]) => ({ category, part, sample: { ...s, path: `images/${name(s)}`, metadata: { ...s.metadata, ground_truth_mask: s.metadata.ground_truth_mask && `masks/${name(s)}` } } })),
  { masks: true, from: folder },
);
const raw = join(cache, 'anomaly-pcb1');
const like = ov('train', 'models', raw).answer[0].evidence[0].study;
const methods = {};
for (const [way, set] of Object.entries({
  patchcore: start('squeezenet1.0-12'),
  padim: start('squeezenet1.0-12'),
  stfpm: { ...start('squeezenet1.0-12'), 'parameters.epochs': 30 },
})) {
  const trained = train(dataset, 'anomaly', `openvision.torch.${way}`, { ...set, name: way, 'picture.width': 480, 'picture.height': 320 });
  const model = exported(dataset, trained.id);
  methods[way] = { model, seconds: trained.seconds, validation: trained.state.checkpoints.find((c) => c.best).values.auroc, test: evaluated(dataset, model.id) };
}
const [way, best] = Object.entries(methods).sort(([, a], [, b]) => b.validation - a.validation)[0];
say('chosen with the validation pictures:', way);

// 3. The same model in the whole inspection, from the picture as it was
// taken: what is not found is invalid there.
const whole = json(join(dataset, best.model.workflow));
for (const node of Object.values(whole.nodes)) for (const [port, from] of Object.entries(node.inputs ?? {})) if (from.connection?.node === 'load' && from.connection.port === 'image') node.inputs[port] = { connection: { node: board, port: 'aligned' } };
for (const [id, node] of Object.entries(align.nodes)) {
  if (id !== 'load' && whole.nodes[id]) throw new Error(`two nodes are called ${id}`);
  whole.nodes[id] ??= node;
}
whole.subgraphs = { ...whole.subgraphs, ...align.subgraphs };
whole.inputs.pattern_path = align.inputs.pattern_path;
whole.name = 'Board found and turned, then judged by the trained model';
const workflow = save(join(dataset, best.model.workflow, '..', 'whole.ovflow.json'), whole);
// Its map is one of the board, not of the picture: what the pixels are worth
// is measured on the aligned boards above.
const application = studied(raw, like, workflow, `hybrid, ${way}`, {}, (d) => {
  delete d.predictions.read.pixel_score;
  for (const o of d.predictions.outputs) delete o.becomes.pixels;
  return d;
});

// 4. What stands out, measured: the outlines of the region on the board,
// beside the area VisA's people drew, both in the frame of the board.
const areas = held
  .filter((s) => s.expected === 'defective' && !lost.includes(s))
  .map((s) => ({ name: s.metadata.visa_id, image: picture(s), mask: join(folder, category, 'masks', name(s)) }));
const measured = await measuredAreas(areas, whole, join(dataset, best.model.workflow, '..', 'measure.ovflow.json'));

const report = (file) => json(join(repo, 'examples/real-world-showcase/reports/results', file));
const classical = report('pcb-pcb1-evaluation.json').tried;
results('comparison-pcb1', {
  pictures: 'the 50 good and 50 defective held-out pictures of the showcase',
  classical: { outcomes: (Array.isArray(classical) ? classical[0] : classical).outcomes, training: 'none: limits set by hand with 20 tuning pictures' },
  model_with_fixed_statistics: (({ image_auroc, at_threshold, outcomes, pixel, invalid }) => ({ image_auroc, at_threshold, outcomes, pixel, invalid }))(report('anomaly-pcb1-evaluation.json')),
  hybrid_with_fixed_statistics: (({ image_auroc, at_threshold, outcomes, pixel, invalid, not_localized }) => ({ image_auroc, at_threshold, outcomes, pixel, invalid, not_localized: not_localized.length }))(report('hybrid-pcb1-evaluation.json')),
  trained_on_pictures_as_taken: json(join(here, 'results', 'anomaly-pcb1.json')).methods,
  trained_on_aligned_boards: Object.fromEntries(Object.entries(methods).map(([id, m]) => [id, { training_seconds: m.seconds, validation_auroc: m.validation, bytes: m.model.bytes, test_where_found: m.test.metrics }])),
  hybrid: { method: way, chosen_by: 'AUROC of the validation pictures', boards_not_found: lost.map((s) => ({ picture: s.metadata.visa_id, expected: s.expected })), whole_inspection: application.metrics, measured },
  labels_needed: { classical: 'none', anomaly_models: '100 good pictures, 20 labelled ones for the limit' },
});
