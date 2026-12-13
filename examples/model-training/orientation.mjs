// In VisA's pcb1 nearly all defective boards lie upside down, and most good
// ones do not: a model could tell the two apart without seeing a defect.
// The hybrid turns every board the right way up, but light and shadows turn
// with it. This asks whether the score follows the orientation all the same:
// good boards that lay either way are compared, and the defective ones only
// with the good ones that lay upside down, too.
//
//   node orientation.mjs       after `node hybrid.mjs`
import { join, resolve } from 'node:path';
import { cache, here, json, ov, ran, results, save, visa, visaParts } from './lib.mjs';

const { held } = visaParts('pcb1');
const align = json(join(here, 'align_board.ovflow.json'));
align.inputs.pattern_path.default = resolve(here, align.inputs.pattern_path.default).replaceAll('\\', '/');
align.outputs = { pose: { type: { type: 'core.optional', args: ['std.transform2d'] }, source: { node: 'locate', port: 'pose' } } };
for (const id of ['board', 'pose']) delete align.nodes[id];
const poses = await ran(held.map((s) => ({ image: join(visa, 'pcb1', s.path) })), save(join(cache, 'definitions', 'orientation.ovflow.json'), align));
const turned = new Map();
held.forEach((s, i) => {
  const fields = poses[i]?.pose.value.value?.fields;
  const angle = fields?.find((f) => f.name === 'angle').value;
  if (!angle) return;
  if (angle.unit !== 'deg') throw new Error(`an angle in ${angle.unit}`);
  turned.set(s.metadata.visa_id.replaceAll('/', '_'), Math.cos((angle.value * Math.PI) / 180) < 0);
});
if (!turned.size) throw new Error(`no angle in ${JSON.stringify(poses.find(Boolean)).slice(0, 500)}`);

/** The share of pairs in the right order; half a point for equal ones. */
const auroc = (low, high) => (low.length && high.length ? low.flatMap((a) => high.map((b) => (b > a) + (b === a) / 2)).reduce((x, y) => x + y, 0) / (low.length * high.length) : null);
const dataset = join(cache, 'aligned-pcb1');
const names = new Map(ov('data', 'query', dataset, '--limit', '500').rows.map((r) => [r.id, r.name]));
const methods = {};
for (const model of ov('train', 'models', dataset).answer) {
  const { results: all } = ov('eval', 'results', dataset, model.evidence.at(-1).study, '--limit', '500');
  const scores = (expected, way) => all.filter((r) => r.expected[0] === expected && (way === undefined || turned.get(names.get(r.sample)) === way)).map((r) => r.score);
  const [upright, down, bad] = [scores('good', false), scores('good', true), scores('defective', true)];
  methods[model.from.architecture.split('.').at(-1)] = {
    all: auroc(scores('good'), scores('defective')),
    good_boards: { upright: upright.length, upside_down: down.length },
    good_upside_down_higher_than_good_upright: auroc(upright, down),
    defective_boards_upside_down: bad.length,
    defective_higher_than_good_among_upside_down: auroc(down, bad),
  };
}
results('orientation-pcb1', { question: 'does the score follow the orientation instead of the defect? 0.5: not at all', methods });
