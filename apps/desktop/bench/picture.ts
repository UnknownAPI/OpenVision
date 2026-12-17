// A picture at work for `viewer.mjs`: a real picture of the examples, a run
// that found two holes in it, and as much of what the backend computes for a
// rectangle as moving and drawing one needs (`crates/ov-std/src/overlays.rs`).
// The numbers of the run are made up; the application has its own.
import url from '../../../examples/calibration/part_good.png?url';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Literal } from '$lib/bindings/Literal';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Preview } from '$lib/backend/preview';
import { fixtures, type FakeBackend } from '../src/test/fake-backend';

export type Box = { center: { x: number; y: number; frame?: string }; width: number; height: number; angle?: number };

export function drawn({ center, width, height, angle }: Box): Overlay {
  const [c, s] = [Math.cos(angle ?? 0), Math.sin(angle ?? 0)];
  const at = (x: number, y: number): [number, number] => [center.x + c * x - s * y, center.y + s * x + c * y];
  const [w, h] = [width / 2, height / 2];
  const handle = (id: string, name: string, role: string, [x, y]: [number, number]) => ({ id, name, role, x, y });
  const handles = [handle('center', 'Centre', 'move', [center.x, center.y]), handle('corner', 'Size', 'resize', at(w, h))];
  if (angle !== undefined) handles.push(handle('rotate', 'Angle and width', 'rotate', at(w, 0)));
  return { frame: 'image', shapes: [{ kind: 'polyline', closed: true, points: [at(-w, -h), at(w, -h), at(w, h), at(-w, h)] }], handles } as Overlay;
}

export function moved(box: Box, handle: string, x: number, y: number): Box {
  const [dx, dy] = [x - box.center.x, y - box.center.y];
  const [c, s] = [Math.cos(box.angle ?? 0), Math.sin(box.angle ?? 0)];
  if (handle === 'center') return { ...box, center: { ...box.center, x, y } };
  if (handle === 'corner') return { ...box, width: 2 * Math.abs(c * dx + s * dy), height: 2 * Math.abs(c * dy - s * dx) };
  return { ...box, angle: Math.atan2(dy, dx), width: 2 * Math.hypot(dx, dy) };
}

export async function picture(backend: FakeBackend): Promise<void> {
  const image = await createImageBitmap(await (await fetch(url)).blob());
  const { width, height } = image;
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext('2d')!;
  context.drawImage(image, 0, 0);
  const { data } = context.getImageData(0, 0, width, height);
  const all = (): Preview => ({ width, height, sourceWidth: width, sourceHeight: height, pixels: data });
  backend.fetchPreview = async () => all();
  backend.fetchRegion = async (_handle, { x, y, width: w, height: h, level }) => {
    const step = 2 ** level;
    const [ow, oh] = [Math.ceil(Math.min(w, width - x) / step), Math.ceil(Math.min(h, height - y) / step)];
    const out = new Uint8Array(ow * oh * 4);
    for (let r = 0; r < oh; r++) for (let k = 0; k < ow; k++) { const from = ((y + r * step) * width + x + k * step) * 4; out.set(data.subarray(from, from + 4), (r * ow + k) * 4); }
    return { x, y, width: ow, height: oh, level, channels: 4, data: out } as never;
  };

  const doc = fixtures.spatialDocument();
  const part: Box = { center: { x: 330, y: 238 }, width: 200, height: 90 };
  doc.workflow.nodes.box!.inputs!.value = { const: part } as never;
  backend.doc = doc;
  const steps: (typeof doc)[] = [];
  const undone: (typeof doc)[] = [];
  backend.onEdit = (next, command) => {
    const c = command as EditCommand;
    steps.push(structuredClone(backend.doc));
    undone.length = 0;
    if (c.op === 'set_binding') (next.workflow.nodes[c.node] as { inputs: Record<string, unknown> }).inputs[c.port] = c.binding;
  };
  backend.undo = async () => { const was = steps.pop(); if (was) { undone.push(backend.doc); backend.doc = { ...was, revision: backend.doc.revision + 1 }; } return backend.doc; };
  backend.redo = async () => { const was = undone.pop(); if (was) { steps.push(backend.doc); backend.doc = { ...was, revision: backend.doc.revision + 1 }; } return backend.doc; };
  backend.literalOverlays = async (_type, literal) => [drawn(literal as never)];
  backend.moveHandle = async (_type, literal, handle, x, y) => moved(literal as never, handle, x, y) as unknown as Literal;

  const run = fixtures.spatialRun();
  const ring = (x: number, y: number, radius: number): Overlay => ({ frame: 'image', shapes: [{ kind: 'circle', x, y, radius }, { kind: 'point', x, y }], handles: [] }) as never;
  for (const [node, outputs] of Object.entries(run.node_outputs)) {
    for (const output of outputs!) {
      if (output.image) output.image = { ...output.image, width, height, format: 'gray8' };
      output.overlays = node === 'ring' ? [ring(219, 232, 31), ring(437, 199, 19)] : [];
    }
  }
  backend.nextRun = run;
}
