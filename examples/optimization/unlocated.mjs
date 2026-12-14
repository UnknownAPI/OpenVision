// A board the inspection could not find: from the recorded run to the cause, to
// a change tried apart, to its effect on 120 other boards, to taking it over.
// The hybrid inspection of the showcase on VisA's pcb1 (CC BY 4.0). Only its
// reference and tuning boards are used, none of the held-out ones.
//
//   node examples/optimization/unlocated.mjs
//
// The showcase's workflow is read and never written: the change is taken over
// into a copy.
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { computer, here as training, json, ov, plain, ran, repo, round, save, say, tryOv, visa, visaParts } from '../model-training/lib.mjs';

const here = resolve(training, '../optimization');
const work = join(here, 'cache', 'unlocated');
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const slashes = (path) => path.replaceAll('\\', '/');

const folder = join(repo, 'examples/real-world-showcase/hybrid-inspection');
const inspection = json(join(folder, 'inspect_hybrid.ovflow.json'));
for (const [id, input] of Object.entries(inspection.inputs)) if (id.endsWith('_path') && input.default) input.default = slashes(resolve(folder, input.default));
const workflow = save(join(work, 'inspect.ovflow.json'), inspection);
const { references, tuning } = visaParts('pcb1');
const boards = [...references, ...tuning];
const picture = (s) => slashes(join(visa, 'pcb1', s.path));
const judge = async (file) => (await ran(boards.map((s) => ({ image: picture(s) })), file)).map((o) => (o ? { outcome: plain(o.outcome), found: plain(o.localized) } : { outcome: 'invalid', found: false }));
const counted = (all) => {
  const of = (expected) => all.filter((_, i) => boards[i].expected === expected).reduce((n, { outcome }) => ({ ...n, [outcome]: (n[outcome] ?? 0) + 1 }), {});
  return { found: all.filter((b) => b.found).length, of: all.length, good: of('good'), defective: of('defective') };
};

// 1. What happens to all of them, and the first good one that is not found.
const before = await judge(workflow);
const failed = boards.findIndex((s, i) => s.expected === 'good' && !before[i].found);
const sample = boards[failed];
say('not found:', sample.metadata.visa_id, JSON.stringify(counted(before)));

// 2. The evidence, from a recording: nothing runs again.
const recording = join(work, 'recording');
const run = ov('record', 'run', workflow, recording, '-i', `image_path=${picture(sample)}`, '--images');
const { events, total } = ov('record', 'events', recording, '--node', 'find');
const path = events[0].path;
const moment = ov('record', 'at', recording, path);
const seen = moment.values.find;
const evidence = {
  events_recorded: run.events,
  outcome: run.outputs.outcome.value.literal,
  nested_operation: path,
  inside: moment.around.map((e) => e.path),
  matches: seen.count.literal,
  why: seen.outcome.literal ?? seen.outcome.summary,
};
if (total !== 1 || evidence.matches !== 0) throw new Error(JSON.stringify(evidence));
say('the recording:', JSON.stringify(evidence));

// 3. Changes tried in an experiment. The workflow stays as it is.
const text = readFileSync(workflow, 'utf8');
const inside = (port, value) => ({ op: 'within', subgraph: 'locate_board', command: { op: 'set_binding', node: 'find', port, binding: { const: value } } });
const experiment = join(work, 'search.ovexp.json');
ov('experiment', 'create', workflow, experiment, '--name', 'a search that sees more of the board');
ov('experiment', 'change', experiment, '-i', `image_path=${picture(sample)}`);
const tried = [];
const runIt = (what, ...more) => {
  const { run } = ov('experiment', 'run', experiment, ...more);
  const value = (id) => run.outputs[id]?.value?.literal ?? null;
  tried.push({ what, run: run.number, status: run.status, outcome: value('outcome'), score: value('score'), found: value('localized'), milliseconds: run.duration_ns / 1e6 });
  say(JSON.stringify(tried.at(-1)));
};
const change = (...commands) => ov('experiment', 'change', experiment, '--changes', JSON.stringify(commands));
runIt('the workflow as it is', '--base');
change(inside('min_coverage', 0.1), { op: 'set_workflow_input', id: 'min_score', input: { ...inspection.inputs.min_score, default: 0.2 } }, inside('max_features', 1024));
runIt('lower limits and 1024 instead of 256 edge points');
change(inside('max_features', 256));
runIt('lower limits only');
const compared = ov('experiment', 'compare', experiment, 1, tried.at(-1).run);
if (readFileSync(workflow, 'utf8') !== text) throw new Error('the experiment changed the workflow');

// 4. One picture proves nothing: the change on all 120 boards, in a copy.
const promotion = ov('experiment', 'promotion', experiment);
const changed = async (features) => {
  const copy = json(workflow);
  Object.assign(copy.subgraphs.locate_board.nodes.find.inputs, { min_coverage: { const: 0.1 }, max_features: { const: features } });
  copy.inputs.min_score.default = 0.2;
  return judge(save(join(work, 'changed.ovflow.json'), copy));
};
const [more, after] = [await changed(1024), await changed(256)];
say('before', JSON.stringify(counted(before)), '\nwith 1024 points', JSON.stringify(counted(more)), '\nlower limits only', JSON.stringify(counted(after)));

// 5. Taken over on purpose, and refused if the file is not the one looked at.
const wanted = promotion.patch.operations.length;
const changes = Array.from({ length: wanted }, (_, i) => ['--change', i]).flat();
const wrong = tryOv('experiment', 'promote', experiment, ...changes, '--expect-hash', 'fnv1a64:0000000000000000');
ov('experiment', 'promote', experiment, ...changes, '--expect-hash', promotion.content_hash);
const promoted = await judge(workflow);

save(join(here, 'results', 'unlocated.json'), round({
  data: { pictures: 'VisA pcb1 (CC BY 4.0): 100 reference and 20 tuning boards of the showcase', sample: sample.metadata.visa_id, expected: sample.expected },
  evidence, tried,
  differences: compared.differing.length,
  all_boards: { before: counted(before), with_1024_points_too: counted(more), after: counted(after), answers_that_changed: boards.map((s, i) => ({ board: s.metadata.visa_id, expected: s.expected, before: before[i].outcome, after: after[i].outcome })).filter((b) => b.before !== b.after) },
  promotion: { changes: wanted, unchanged_before: true, refused_for_another_file: wrong.answer?.error?.code ?? null, the_same_as_the_copy: JSON.stringify(promoted) === JSON.stringify(after) },
  computer: computer(),
}));
say('wrote unlocated.json');
