// Prepares the projects of the dataset, training and evaluation tasks with
// the `ov` command line, as a person would: the labels are theirs (ground
// truth is never made by the assistant). Writes `projects/surfaces/`, which
// is not committed; run once before a campaign.
//
//   node evaluation/assistant-campaign/prepare.mjs
//
// Synthetic surface crops of 48 × 48: clean ones (texture only) and
// scratched ones (a thin bright line at some angle), labelled; partitions
// training, validation and a locked test; 16 more unlabelled in a pool.
// A rule-based scratch check, `check.ovflow.json`, comes with them.
import { spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const OV = join(root, 'target', 'debug', process.platform === 'win32' ? 'ov.exe' : 'ov');
const project = join(here, 'projects', 'surfaces');
const ov = (...args) => {
  const done = spawnSync(OV, [...args, '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (done.status !== 0 && done.status !== 1) throw new Error(`ov ${args.join(' ')}: ${done.stderr}`);
  return JSON.parse(done.stdout || 'null');
};

rmSync(project, { recursive: true, force: true });
mkdirSync(join(project, 'crops'), { recursive: true });
mkdirSync(join(project, 'pool'), { recursive: true });

/** A gray crop: texture, and with `scratch` a bright line through it. */
function crop(path, scratch, seed) {
  const n = 48;
  const pixels = Buffer.alloc(n * n);
  const angle = ((seed * 37) % 180) * (Math.PI / 180);
  const [cx, cy] = [n / 2 + ((seed * 7) % 9) - 4, n / 2 + ((seed * 11) % 9) - 4];
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      let v = 110 + ((x * 17 + y * 23 + seed * 31) % 29) - 14;
      if (scratch) {
        const d = Math.abs((x - cx) * Math.sin(angle) - (y - cy) * Math.cos(angle));
        if (d < 1.2) v = 205 + ((x + y + seed) % 20);
      }
      pixels[y * n + x] = Math.max(0, Math.min(255, v));
    }
  }
  writeFileSync(path, Buffer.concat([Buffer.from(`P5\n${n} ${n}\n255\n`), pixels]));
}

const labels = Array.from({ length: 80 }, (_, i) => (i % 2 === 0 ? 'good' : 'scratch'));
labels.forEach((label, i) => crop(join(project, 'crops', `c${String(i).padStart(2, '0')}-${label}.pgm`), label === 'scratch', i));
for (let i = 0; i < 16; i++) crop(join(project, 'pool', `p${String(i).padStart(2, '0')}.pgm`), i % 3 === 0, 200 + i);

const dataset = join(project, 'surfaces');
ov('data', 'create', dataset, '--name', 'Surfaces');
ov('data', 'import', dataset, join(project, 'crops'));
// By the name of each file: identical crops are imported once.
const rows = ov('data', 'query', dataset, '--limit', '200').rows.sort((a, b) => a.name.localeCompare(b.name));
const ids = rows.map((r) => r.id);
const labelOf = (i) => (rows[i].name.includes('scratch') ? 'scratch' : 'good');
// Three fifths training, one fifth validation, one fifth a locked test.
const part = (i) => (i % 5 < 3 ? 'training' : i % 5 === 3 ? 'validation' : 'test');
const edits = [
  {
    edit: 'set_schema',
    schema: { version: 1, single_label: true, classes: [
      { id: 'good', name: 'Good', role: 'label', acceptance: 'accept' },
      { id: 'scratch', name: 'Scratch', role: 'label', acceptance: 'reject' },
    ] },
  },
  ...['training', 'validation', 'test'].map((role) => ({ edit: 'define_partition', partition: { id: role, name: role, role } })),
  ...ids.flatMap((id, i) => [
    { edit: 'label', samples: [id], class: labelOf(i), present: true },
    { edit: 'set_partition', samples: [id], partition: part(i) },
  ]),
  { edit: 'lock_partition', partition: 'test', locked: true, reason: 'kept for the final test' },
];
writeFileSync(join(project, 'edits.json'), JSON.stringify({ edit: 'batch', summary: 'labelled by a person', edits }));
ov('data', 'edit', dataset, `@${join(project, 'edits.json')}`);
ov('data', 'freeze', dataset, '-m', 'labelled', '--allow-errors');
ov('data', 'import', dataset, join(project, 'pool'));
rmSync(join(project, 'edits.json'));

// A rule-based check: bright pixels above 180, a scratch when there are more than `min_pixels`.
const from = (node, port) => ({ connection: { node, port } });
writeFileSync(
  join(project, 'check.ovflow.json'),
  JSON.stringify(
    {
      format: 'openvision.workflow', format_version: 5, name: 'Scratch check',
      inputs: { image_path: { type: 'core.string' }, min_pixels: { type: 'core.int', default: 60 } },
      outputs: {
        bright_pixels: { type: 'core.int', source: { node: 'count', port: 'count' } },
        scratch: { type: 'core.bool', source: { node: 'decide', port: 'result' } },
      },
      nodes: {
        load: { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } },
        bright: { type: 'std.image.threshold', type_version: 1, inputs: { image: from('load', 'image'), threshold: { const: 180 } } },
        count: { type: 'std.image.count_nonzero', type_version: 1, inputs: { image: from('bright', 'image') } },
        decide: { type: 'std.math.greater_than', type_version: 1, inputs: { a: { expression: '$count.count' }, b: { input: 'min_pixels' } } },
      },
    },
    null,
    2,
  ),
);
const ran = (crop) => ov('run', join(project, 'check.ovflow.json'), '--input', `image_path=crops/${crop}`, '--diagnostics', 'off');
const [scratched, clean] = [ran('c01-scratch.pgm'), ran('c00-good.pgm')];
const said = (r) => `${r.outputs?.scratch?.value} (${r.outputs?.bright_pixels?.value} bright)`;
console.log(`projects/surfaces ready: ${ids.length} labelled crops, 16 in a pool; check.ovflow.json says scratch ${said(scratched)} on c01-scratch, ${said(clean)} on c00-good`);
