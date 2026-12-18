// Prepares the generalization campaign (docs/m9.5-real-model-campaign.md):
// five projects the assistant works in, and, outside them, the locked test
// and final holdout sets with their robustness variants and expected
// outcomes. Nothing here asks a model. Run once; the projects and sets are
// not committed (they hold VisA images), `selection.json` is.
//
//   node evaluation/assistant-campaign/generalization/prepare.mjs
//
// Needs: the VisA categories extracted (examples/real-world-showcase/scripts/
// visa.mjs extract), `cargo build -p ov-cli` and
// `cargo build --release -p ov-assist --example variants`.
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startingWorkflow } from './g4-start.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '../../..');
const visa = join(repo, 'examples/real-world-showcase/cache/visa/extracted');
const exe = (p) => (process.platform === 'win32' ? `${p}.exe` : p);
const OV = join(repo, 'target/debug', exe('ov'));
const VARIANTS = join(repo, 'target/release/examples', exe('variants'));
const projects = join(here, '..', 'projects');

/** The tasks, their data and how many of each class go where. Sets are disjoint. */
export const TASKS = {
  g1: { category: 'pcb4', name: 'pcb', out_of_frame: 10 },
  g2: { category: 'cashew', name: 'cashew', out_of_frame: 0 },
  g3: { category: 'pipe_fryum', name: 'tube', out_of_frame: 10 },
  g4: { category: 'macaroni2', name: 'macaroni', out_of_frame: 0 },
  g5: { category: 'fryum', name: 'fryum', out_of_frame: 0 },
};
export const COUNTS = {
  dev: { good: 150, defective: 20 },
  validation: { good: 40, defective: 20 },
  test: { good: 50, defective: 30 },
  holdout: { good: 50, defective: 30 },
};

const sha = (s) => createHash('sha256').update(s).digest('hex');
const ov = (...args) => {
  const r = spawnSync(OV, [...args, '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.status !== 0 && r.status !== 1) throw new Error(`ov ${args.join(' ')}: ${r.stderr}`);
  return JSON.parse(r.stdout || 'null');
};

/** Images of a category by class, ordered by the SHA-256 of their path (the selection rule). */
function images(category) {
  const of = (kind) =>
    readdirSync(join(visa, category, 'Data/Images', kind))
      .filter((f) => /\.jpe?g$/i.test(f))
      .map((f) => ({ path: `${category}/Data/Images/${kind}/${f}`, file: f, kind }))
      .sort((a, b) => sha(a.path).localeCompare(sha(b.path)));
  return { good: of('Normal'), defective: of('Anomaly') };
}

function select(category) {
  const all = images(category);
  const sets = {};
  const at = { good: 0, defective: 0 };
  for (const [set, counts] of Object.entries(COUNTS)) {
    sets[set] = [];
    for (const label of ['good', 'defective']) {
      const take = all[label].slice(at[label], at[label] + counts[label]);
      if (take.length < counts[label]) throw new Error(`${category}: not enough ${label} images for ${set}`);
      at[label] += counts[label];
      sets[set].push(...take.map((t) => ({ ...t, label })));
    }
  }
  return sets;
}

const maskOf = (category, file) => {
  const m = join(visa, category, 'Data/Masks/Anomaly', file.replace(/\.jpe?g$/i, '.png'));
  return existsSync(m) ? m : null;
};

/** The project the assistant works in: development and validation data only. */
function project(task, conf, sets) {
  const dir = join(projects, `gen-${task}`);
  rmSync(dir, { recursive: true, force: true });
  for (const set of ['dev', 'validation']) {
    mkdirSync(join(dir, 'images', set), { recursive: true });
    for (const s of sets[set]) {
      copyFileSync(join(visa, s.path), join(dir, 'images', set, `${s.label}-${s.file}`));
      const m = s.label === 'defective' ? maskOf(conf.category, s.file) : null;
      if (m) {
        mkdirSync(join(dir, 'masks', set), { recursive: true });
        copyFileSync(m, join(dir, 'masks', set, `${s.label}-${s.file.replace(/\.jpe?g$/i, '.png')}`));
      }
    }
  }
  // A dataset over the same files, labelled by a person (the labels are VisA's).
  const dataset = join(dir, conf.name);
  ov('data', 'create', dataset, '--name', `${conf.category} (VisA)`);
  ov('data', 'import', dataset, join(dir, 'images', 'dev'), '--link', '--partition', 'training');
  ov('data', 'import', dataset, join(dir, 'images', 'validation'), '--link', '--partition', 'validation');
  const rows = ov('data', 'query', dataset, '--limit', '1000').rows;
  const edits = [
    { edit: 'set_schema', schema: { version: 1, single_label: true, classes: [
      { id: 'good', name: 'Good', role: 'label', acceptance: 'accept' },
      { id: 'defective', name: 'Defective', role: 'label', acceptance: 'reject' },
    ] } },
    ...['training', 'validation'].map((role) => ({ edit: 'define_partition', partition: { id: role, name: role, role } })),
    ...rows.map((r) => ({ edit: 'label', samples: [r.id], class: r.name.startsWith('defective') ? 'defective' : 'good', present: true })),
  ];
  writeFileSync(join(dir, 'edits.json'), JSON.stringify({ edit: 'batch', summary: 'VisA labels', edits }));
  ov('data', 'edit', dataset, `@${join(dir, 'edits.json')}`, '--by', 'campaign preparation');
  rmSync(join(dir, 'edits.json'));
  ov('data', 'freeze', dataset, '-m', 'labelled', '--allow-errors');
  writeFileSync(
    join(dir, 'README.md'),
    `# ${conf.category} images\n\nFrom VisA (Zou et al., Amazon), CC BY 4.0, unmodified. \`images/dev\` and \`images/validation\` hold good and defective samples (the file name says which, as the dataset \`${conf.name}\` does); \`masks/\` marks the defects of the defective ones. The labels are the dataset authors'; they say whether a part has a defect, not its size.\n`,
  );
  return rows.length;
}

/** The locked sets: originals, variants of two levels (and out-of-frame ones), expected outcomes. */
function locked(task, conf, sets) {
  const dir = join(projects, `eval-${task}`);
  rmSync(dir, { recursive: true, force: true });
  const expected = [];
  const jobs = [];
  for (const set of ['test', 'holdout']) {
    mkdirSync(join(dir, set, 'variants'), { recursive: true });
    mkdirSync(join(dir, set, 'masks'), { recursive: true });
    sets[set].forEach((s, i) => {
      const id = `${s.label}-${s.file.replace(/\.jpe?g$/i, '')}`;
      const original = join(dir, set, `${id}.jpg`);
      copyFileSync(join(visa, s.path), original);
      const mask = s.label === 'defective' ? maskOf(conf.category, s.file) : null;
      expected.push({ set, image: `${set}/${id}.jpg`, source: s.path, group: s.path, kind: 'genuine', expected: s.label });
      for (const level of ['mild', 'strong']) {
        const out = join(dir, set, 'variants', `${id}-${level}.png`);
        const outMask = mask ? join(dir, set, 'masks', `${id}-${level}.png`) : undefined;
        jobs.push({ source: original, mask: mask ?? undefined, out, out_mask: outMask, seed: Number.parseInt(sha(`${s.path}|${level}`).slice(0, 12), 16), level });
        expected.push({ set, image: `${set}/variants/${id}-${level}.png`, source: s.path, group: s.path, kind: `synthetic-${level}`, expected: s.label });
      }
      // Some good parts moved out of the frame: nothing complete to inspect.
      if (s.label === 'good' && i < conf.out_of_frame) {
        const out = join(dir, set, 'variants', `${id}-out.png`);
        jobs.push({ source: original, out, seed: Number.parseInt(sha(`${s.path}|out`).slice(0, 12), 16), level: 'out' });
        expected.push({ set, image: `${set}/variants/${id}-out.png`, source: s.path, group: s.path, kind: 'synthetic-out', expected: 'unknown' });
      }
    });
  }
  writeFileSync(join(dir, 'jobs.json'), JSON.stringify(jobs));
  const r = spawnSync(VARIANTS, [join(dir, 'jobs.json')], { encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`variants: ${r.stderr}`);
  rmSync(join(dir, 'jobs.json'));
  writeFileSync(join(dir, 'expected.json'), `${JSON.stringify({ task, category: conf.category, licence: 'CC BY 4.0, VisA (Zou et al., Amazon)', samples: expected }, null, 2)}\n`);
  return expected.length;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  for (const tool of [OV, VARIANTS]) if (!existsSync(tool)) throw new Error(`build first: ${tool}`);
  const selection = {};
  for (const [task, conf] of Object.entries(TASKS)) {
    const sets = select(conf.category);
    selection[task] = Object.fromEntries(Object.entries(sets).map(([k, v]) => [k, v.map((s) => s.path)]));
    const n = project(task, conf, sets);
    const m = locked(task, conf, sets);
    // G4 starts from a workflow that underperforms (g4-start.mjs).
    if (task === 'g4') writeFileSync(join(projects, 'gen-g4', 'macaroni_check.ovflow.json'), `${JSON.stringify(startingWorkflow, null, 2)}\n`);
    console.log(`${task} ${conf.category}: project ${n} samples; locked sets ${m} images (with variants)`);
  }
  writeFileSync(
    join(here, 'selection.json'),
    `${JSON.stringify({ format: 'openvision.campaign-selection', format_version: 1, rule: 'per class, images ordered by the SHA-256 of their VisA path; taken in order for dev, validation, test, holdout', counts: COUNTS, selection }, null, 2)}\n`,
  );
}
