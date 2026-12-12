// The files of the part-height step of `calibration.mjs`: a lens calibrated
// from ten pictures, and a project with the picture of a board on the table
// whose estimator takes that lens. Everything by `ov`, nothing on screen.
// Run directly, it also plays the step through the command line alone.

import { spawnSync } from 'node:child_process';
import { join, resolve } from 'node:path';

export function run(ov, args) {
  const r = spawnSync(ov, args, { encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`ov ${args.join(' ')}: ${r.stderr || r.stdout}`);
  return JSON.parse(r.stdout);
}

/** Writes them to `folder`, which must not exist; gives the project's path. */
export function prepare(ov, folder) {
  const file = (name) => join(folder, name);
  const cal = (...args) => run(ov, ['calibration', ...args, '--json']);
  cal('simulate', '--scene', 'thick', '--to', folder);
  const views = Array.from({ length: 10 }, (_, i) => file(`view_${String(i + 1).padStart(2, '0')}.png`));
  cal('detect', file('lens.ovobservations.json'), ...views, '--target', file('board.ovtarget.json'));
  cal('fit', file('lens.ovobservations.json'), '--method', 'calib.camera.estimate', '--set', 'id=lens', '--to', file('lens.ovcalib.json'));
  const project = file('table.ovobservations.json');
  cal('detect', project, file('table.png'), '--target', file('board.ovtarget.json'));
  cal('edit', project, JSON.stringify({
    type: 'set_estimator',
    method: { node: 'calib.planar.estimate', inputs: {}, files: { camera: 'lens.ovcalib.json' } },
  }));
  return project;
}

/** The hole of 10 mm on top of the part, measured through `calibration` by
 * the workflow of demonstration H. */
export function diameter(ov, root, folder, calibration, height = 0) {
  const r = run(ov, [
    'run', join(root, 'examples/calibration/thick_part.ovflow.json'), '--json',
    '--input', `calibration_path=${join(folder, calibration)}`,
    '--input', `image_path=${join(folder, 'thick_part.png')}`,
    '--input', `height=${height}`,
  ]);
  return r;
}

if (process.argv[1] && resolve(process.argv[1]).endsWith('thick-part.mjs')) {
  const [ov, root, folder] = process.argv.slice(2).map((p) => resolve(p));
  const project = prepare(ov, folder);
  run(ov, ['calibration', 'fit', project, '--to', join(folder, 'flat.ovcalib.json'), '--json']);
  run(ov, ['calibration', 'at-height', join(folder, 'flat.ovcalib.json'), '--height', '8 mm', '--uncertainty', '0.05 mm', '--to', join(folder, 'top.ovcalib.json'), '--json']);
  for (const f of ['flat.ovcalib.json', 'top.ovcalib.json']) console.log(f, JSON.stringify(diameter(ov, root, folder, f).outputs?.diameter));
}
