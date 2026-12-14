// What the prototypes show is what OpenVision computed: this runs the example
// workflow on its pictures and keeps the published results and the times.
// Usage: OV_CLI=<path of ov> node prototypes/record.mjs   (from apps/desktop)
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';

const OV = process.env.OV_CLI ?? '../../target/debug/ov';
const example = '../../examples/industrial-inspection';
const pictures = ['nominal', 'moved', 'scratched', 'missing_screw', 'small_hole', 'wide_slot', 'broken_bead', 'contaminated', 'unreadable_code', 'bad_check_digit', 'empty'];

/** A value without the words that say its type; numbers to 1/1000. */
function plain(v) {
  if (typeof v === 'number') return Math.round(v * 1000) / 1000;
  if (v === null || typeof v !== 'object') return v;
  if (v.kind === 'optional') return plain(v.value);
  if (v.kind === 'struct') return Object.fromEntries(v.fields.filter((f) => f.name !== 'frame' && f.name !== 'mask' && f.name !== 'contour').map((f) => [f.name, plain(f.value)]));
  if (v.kind === 'list') return v.items.map(plain);
  if (v.kind === 'enum') return v.variant;
  if (v.kind === 'quantity') return plain(v.value);
  return v;
}
const KEPT = ['bead_ok', 'bead_samples', 'bottom_edge', 'check_digit_ok', 'clean', 'codes', 'defects', 'found', 'height_ok', 'hole', 'hole_diameter', 'hole_ok', 'matches', 'outcome', 'plate_angle', 'plate_height', 'scratch_free', 'screws', 'screws_absent', 'screws_ok', 'serial', 'slot_ok', 'slot_samples', 'slot_statistics', 'surface_statistics', 'top_edge'];

const runs = {};
for (const picture of pictures) {
  const done = spawnSync(OV, ['run', `${example}/industrial_inspection.ovflow.json`, '--input', `image_path=${picture}.pgm`, '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  const report = JSON.parse(done.stdout);
  if (report.status !== 'completed') throw new Error(`${picture}: ${done.stderr}`);
  runs[picture] = {
    outputs: Object.fromEntries(KEPT.map((k) => [k, plain(report.outputs[k]?.value ?? null)])),
    nodes: Object.fromEntries(report.nodes.map((n) => [n.node, { status: n.status, ms: Math.round(n.duration_ns / 1e4) / 100 }])),
    ms: Math.round(report.total_duration_ns / 1e4) / 100,
  };
}
writeFileSync(new URL('./shared/recorded.json', import.meta.url), `${JSON.stringify(runs)}\n`);
console.log(Object.entries(runs).map(([k, r]) => `${k}: ${r.outputs.outcome}, ${r.ms} ms`).join('\n'));
