// Demonstration F: a reader of printed codes. PP-OCRv5 reads the type of
// the showcase's boards, HC-SR04, as HC-SRO4 now and then. It is trained
// further with drawn codes in which O and 0 stand in every place; no
// picture of a board and no fixed text is among them. Judged on
//   - the markings of boards, cut out of VisA's pictures (the text is what
//     is printed on this product, not an annotation of VisA),
//   - drawn codes it never saw,
//   - the lines of `fixtures/pretrained/make_text_lines.ps1`: what it could
//     read before must not be lost.
// The text is compared as it was read; nothing is corrected.
//
//   node text.mjs
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, copyFileSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { cache, evaluated, exported, here, json, keep, ov, part, repo, results, save, saved, say, start, studied, train, visa, visaParts } from './lib.mjs';

const python = join(repo, 'training/torch/.venv', process.platform === 'win32' ? 'Scripts/python.exe' : 'bin/python');
const pictures = join(cache, 'text-pictures');
const texts = new Map(); // file → text
const parts = { train: [], validation: [], drawn: [], test: [], lines: [] };
const dataset = join(cache, 'text');
const kept = join(cache, 'definitions', 'text-parts.json');
if (keep && existsSync(kept)) Object.assign(parts, json(kept));
else {
  rmSync(pictures, { recursive: true, force: true });
  for (const [name, count, seed] of [['train', 2400, 1], ['validation', 200, 2], ['drawn', 200, 3]]) {
    execFileSync(python, [join(here, 'draw_text.py'), join(pictures, name), String(count), String(seed)]);
    for (const { file, text } of json(join(pictures, name, 'truth.json'))) {
      texts.set(`${name}/${file}`, text);
      parts[name].push(`${name}/${file}`);
    }
  }
  mkdirSync(join(pictures, 'boards'));
  const boards = visaParts('pcb1').held.map((s) => ({ image: join(visa, 'pcb1', s.path), to: join(pictures, 'boards', `${s.metadata.visa_id.replaceAll('/', '_')}.png`) }));
  const found = await saved(boards, join(here, 'crop_marking.ovflow.json'), 'marking');
  boards.filter((_, i) => found[i]).forEach(({ to }) => {
    const file = `boards/${to.split(/[\\/]/).pop()}`;
    texts.set(file, 'HC-SR04');
    parts.test.push(file);
  });
  const lines = join(repo, 'fixtures/pretrained/cache/text-lines');
  if (existsSync(lines)) {
    mkdirSync(join(pictures, 'lines'));
    const truth = json(join(lines, 'truth.json'));
    for (const [file, text] of (Array.isArray(truth) ? truth : (truth.lines ?? Object.entries(truth))).map((t) => (Array.isArray(t) ? t : [t.file, t.text]))) {
      copyFileSync(join(lines, file), join(pictures, 'lines', file));
      texts.set(`lines/${file}`, text);
      parts.lines.push(`lines/${file}`);
    }
  }
  say('boards found', parts.test.length, 'of', boards.length, '; lines', parts.lines.length);

  rmSync(dataset, { recursive: true, force: true });
  ov('data', 'create', dataset, '--name', 'Printed codes');
  ov('data', 'import', dataset, pictures, '--format', 'openvision.format.images');
  const ids = new Map();
  for (let offset = 0; ; offset += 500) {
    const { rows } = ov('data', 'query', dataset, '--limit', '500', '--offset', offset);
    for (const row of rows) ids.set(row.image ?? row.path ?? row.name, row.id);
    if (rows.length < 500) break;
  }
  const id = (file) => ids.get(file.split('/').pop().replace('.png', ''));
  const roles = { train: 'training', validation: 'validation', drawn: 'test', test: 'test', lines: 'test' };
  if ([...texts.keys()].some((f) => !id(f))) throw new Error(`samples are not found by name: ${JSON.stringify([...ids.entries()].slice(0, 3))}`);
  const edits = save(join(cache, 'definitions', 'text-edits.json'), {
    edit: 'batch',
    summary: 'what is written there',
    edits: [
      { edit: 'set_schema', schema: { version: 1, classes: [{ id: 'code', name: 'Code', role: 'object' }] } },
      ...Object.entries(roles).map(([name, role]) => ({ edit: 'define_partition', partition: { id: name, name, role } })),
      ...[...texts].map(([file, text]) => ({ edit: 'annotate', sample: id(file), annotations: [{ class: 'code', text: { text } }] })),
      ...Object.entries(parts).map(([name, files]) => ({ edit: 'set_partition', samples: files.map(id), partition: name })),
      ...['test', 'drawn', 'lines'].map((partition) => ({ edit: 'lock_partition', partition, locked: true, reason: 'for the last test' })),
    ],
  });
  ov('data', 'edit', dataset, `@${edits}`);
  ov('data', 'freeze', dataset, '-m', 'drawn codes and markings', '--allow-errors');
  save(kept, parts);
}

const usual = { 'parameters.batch_size': 32, 'picture.width': 320 };
const known = train(dataset, 'text', 'openvision.torch.reader', { ...usual, ...start('en_PP-OCRv5_mobile_rec'), name: 'PP-OCRv5, trained further', 'parameters.epochs': 8, 'parameters.learning_rate': 0.0003 });
const fine = exported(dataset, known.id);
const own = train(dataset, 'text', 'openvision.torch.reader', { ...usual, name: 'From nothing', 'parameters.epochs': 25 });
const scratch = exported(dataset, own.id);

// The same workflow with the model as it was published.
const tried = json(join(dataset, fine.workflow));
tried.name = 'PP-OCRv5 as published';
const original = json(join(repo, 'fixtures/pretrained/cache/resources/ppocr/5.0.0/ppocr_rec.ovmodel.json'));
const at = join(repo, 'fixtures/pretrained/cache/resources/ppocr/5.0.0/ppocr_rec.ovmodel.json').replaceAll('\\', '/');
tried.nodes.model.inputs = { path: { const: at }, version: { const: original.version } };
for (const node of Object.values(tried.nodes)) {
  if (node.type === 'ai.tensor_map.get') node.inputs.name = { const: original.postprocessing.outputs.scores };
  if (node.type === 'ai.ocr.ctc_decode') for (const [key, value] of Object.entries(original.postprocessing.parameters)) node.inputs[key] = { const: value };
}
const published = save(join(dirname(join(dataset, fine.workflow)), 'published.ovflow.json'), tried);

const studies = {};
for (const name of ['test', 'drawn', 'lines'].filter((p) => parts[p].length)) {
  const trained = evaluated(dataset, fine.id, part(name));
  const scores = { published: studied(dataset, trained.study, published, `published, ${name}`), trained, scratch: evaluated(dataset, scratch.id, part(name)) };
  studies[name] = Object.fromEntries(Object.entries(scores).map(([who, s]) => [who, { ...s.metrics, read: read(s.study) }]));
}
/** What was read how often, when it was not what is there. */
function read(study) {
  const { rows, answer } = ov('eval', 'results', dataset, study);
  const wrong = {};
  for (const row of rows ?? answer ?? []) for (const text of [row.predicted ?? row.text ?? ''].flat()) wrong[JSON.stringify(text)] = (wrong[JSON.stringify(text)] ?? 0) + 1;
  return Object.keys(wrong).length > 12 ? undefined : wrong;
}
results('text', { data: Object.fromEntries(Object.entries(parts).map(([k, v]) => [k, v.length])), training: { further: { seconds: known.seconds, best: known.state.checkpoints.find((c) => c.best) }, scratch: { seconds: own.seconds, best: own.state.checkpoints.find((c) => c.best) } }, bytes: { further: fine.bytes, scratch: scratch.bytes }, studies });
