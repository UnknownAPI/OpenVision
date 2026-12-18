// The underperforming starting point of task G4: one global threshold for
// dark pixels over the whole image, and a fixed count. It runs, and it is
// what a first attempt often looks like: the green background, shadows
// and the pieces' own dark notches count as much as a defect does.
import { writeFileSync } from 'node:fs';
const from = (node, port) => ({ connection: { node, port } });
export const startingWorkflow = {
  format: 'openvision.workflow', format_version: 5, name: 'Macaroni check',
  description: 'Rejects an image when it has many dark pixels.',
  inputs: { image_path: { type: 'core.string' } },
  outputs: {
    outcome: { type: 'core.string', description: 'good, defective or unknown.', source: { node: 'outcome', port: 'result' } },
    dark_pixels: { type: 'core.int', source: { node: 'count', port: 'count' } },
  },
  nodes: {
    load: { type: 'std.image.load', type_version: 1, inputs: { path: { input: 'image_path' } } },
    gray: { type: 'std.image.to_grayscale', type_version: 1, inputs: { image: from('load', 'image') } },
    dark: { type: 'std.image.threshold', type_version: 1, inputs: { image: from('gray', 'image'), threshold: { const: 35 }, mode: { const: 'binary_inverse' } } },
    count: { type: 'std.image.count_nonzero', type_version: 1, inputs: { image: from('dark', 'image') } },
    outcome: { type: 'std.value.identity', type_version: 1, inputs: { value: { expression: 'if $count.count > 10000 then "defective" else "good"' } } },
  },
};
if (process.argv[2]) writeFileSync(process.argv[2], `${JSON.stringify(startingWorkflow, null, 2)}\n`);
