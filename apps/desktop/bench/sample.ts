// A sample at work for `annotate.mjs`: a real picture of the examples, and as
// much of what the dataset service does with rectangles, polygons and painted
// areas as drawing and changing them needs. It stores nothing; the service has
// its own rules (`crates/ov-data/src/edit.rs`).
import url from '../../../examples/calibration/part_good.png?url';
import type { Annotation } from '$lib/bindings/data/Annotation';
import type { DrawnAnnotation } from '$lib/bindings/data/DrawnAnnotation';
import type { Drawing } from '$lib/bindings/data/Drawing';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { Literal } from '$lib/bindings/Literal';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Preview } from '$lib/backend/preview';
import type { FakeBackend } from '../src/test/fake-backend';
import { drawn, moved, type Box } from './picture';

type Point = [number, number];
type Stroke = { path: Point[]; radius: number; erase: boolean };
type Placed = { id: string; cls: string; type: string; value: unknown; strokes?: Stroke[] };
type Edit = { edit: string; class: string; type: string; points: Point[]; path: Point[]; radius: number; annotations: string[]; change: { set: string; handle: string; to: Point; matrix: number[]; path: Point[]; radius: number; erase: boolean } };

const COLORS: Record<string, string> = { dirt: '#e69f00', print: '#56b4e9' };
const polygon = (points: Point[]): Overlay =>
  ({
    frame: 'image',
    shapes: [{ kind: 'polyline', closed: true, points }],
    handles: [
      ...points.map(([x, y], i) => ({ id: `v${i}`, name: `Vertex ${i}`, role: 'vertex', x, y })),
      ...points.map(([x, y], i) => {
        const [a, b] = points[(i + 1) % points.length]!;
        return { id: `e${i}`, name: `New vertex after ${i}`, role: 'insert', x: (x + a) / 2, y: (y + b) / 2 };
      }),
    ],
  }) as Overlay;
const overlayOf = (type: string, value: unknown): Overlay => (type === 'std.polygon' ? polygon(value as Point[]) : drawn(value as Box));

function changed(type: string, value: unknown, handle: string, [x, y]: Point): unknown {
  if (type !== 'std.polygon') return moved(value as Box, handle, x, y);
  const points = [...(value as Point[])];
  const at = Number(handle.slice(1));
  points.splice(handle.startsWith('v') ? at : at + 1, handle.startsWith('v') ? 1 : 0, [x, y]);
  return points;
}

export async function annotated(backend: FakeBackend): Promise<void> {
  const image = await createImageBitmap(await (await fetch(url)).blob());
  const { width, height } = image;
  const surface = new OffscreenCanvas(width, height);
  const context = surface.getContext('2d')!;
  context.drawImage(image, 0, 0);
  const pixels = context.getImageData(0, 0, width, height).data;

  let placed: Placed[] = [{ id: 'a000007', cls: 'dirt', type: 'std.rectangle', value: { center: { x: 219, y: 232 }, width: 76, height: 76 } }];
  const steps: Placed[][] = [];
  const undone: Placed[][] = [];
  let next = 100;
  let handles = 1000;
  const areas = new Map<number, Uint8ClampedArray>();

  /** The areas of the sample in their colours, transparent elsewhere. */
  function painted(): number | null {
    const masks = placed.filter((p) => p.strokes);
    if (masks.length === 0) return null;
    const all = new OffscreenCanvas(width, height).getContext('2d')!;
    for (const mask of masks) {
      const one = new OffscreenCanvas(width, height);
      const c = one.getContext('2d')!;
      c.strokeStyle = COLORS[mask.cls] ?? '#fff';
      c.lineCap = c.lineJoin = 'round';
      for (const { path, radius, erase } of mask.strokes!) {
        c.globalCompositeOperation = erase ? 'destination-out' : 'source-over';
        c.lineWidth = 2 * radius;
        c.beginPath();
        path.forEach(([x, y], i) => (i === 0 ? c.moveTo(x, y) : c.lineTo(x, y)));
        if (path.length === 1) c.lineTo(...path[0]!);
        c.stroke();
      }
      all.drawImage(one, 0, 0);
    }
    const handle = ++handles;
    areas.set(handle, all.getImageData(0, 0, width, height).data);
    return handle;
  }
  const info = (handle: number, channels: number): ImageInfo => ({ handle, width, height, channels, pixel_format: 'gray8', frame: 'image', origin_x: 0, origin_y: 0 }) as unknown as ImageInfo;

  const { data } = backend;
  data.answers.overview!.header.schema.classes = data.answers.overview!.header.schema.classes.filter((c) => c.id !== 'serial');
  const base = data.answers.sample!;
  const like = base.annotations!.find((a) => a.geometry)!;
  const sample = () => ({
    ...base,
    name: 'part_good',
    annotations: placed.map((p) => ({ ...like, id: p.id, class: p.cls, geometry: { type: p.type, value: p.value }, source: 'human', state: 'in_progress' })) as unknown as Annotation[],
  });
  const ask = data.ask.bind(data);
  data.ask = (async (path: string, version: string | null, request: { op: string; edit?: Edit }, by: string) => {
    if (request.op === 'sample') return structuredClone(sample());
    if (request.op === 'undo' || request.op === 'redo') {
      const [from, to] = request.op === 'undo' ? [steps, undone] : [undone, steps];
      const was = from.pop();
      if (was) [placed] = [was, to.push(placed)];
    } else if (request.op === 'edit') {
      const e = request.edit!;
      steps.push(placed);
      undone.length = 0;
      const id = `a${String(++next).padStart(6, '0')}`;
      if (e.edit === 'draw') {
        const value = e.type === 'std.polygon' ? e.points : await backend.createGeometry(e.type, 'image', e.points);
        placed = [...placed, { id, cls: e.class, type: e.type, value }];
      } else if (e.edit === 'draw_mask') placed = [...placed, { id, cls: e.class, type: 'std.mask', value: null, strokes: [{ path: e.path, radius: e.radius, erase: false }] }];
      else if (e.edit === 'remove_annotations') placed = placed.filter((p) => !e.annotations.includes(p.id));
      else if (e.edit === 'change') {
        const c = e.change;
        placed = placed.map((p) => {
          if (!e.annotations.includes(p.id)) return p;
          if (c.set === 'paint') return { ...p, strokes: [...p.strokes!, { path: c.path, radius: c.radius, erase: c.erase }] };
          if (c.set === 'handle') return { ...p, value: changed(p.type, p.value, c.handle, c.to) };
          if (c.set === 'remove_vertex') return { ...p, value: (p.value as Point[]).filter((_, i) => i !== Number(c.handle.slice(1))) };
          if (c.set !== 'transform' || p.strokes) return p;
          const [dx, dy] = [c.matrix[2]!, c.matrix[5]!];
          if (p.type === 'std.polygon') return { ...p, value: (p.value as Point[]).map(([x, y]) => [x + dx, y + dy]) };
          const { center, ...rest } = p.value as Box;
          return { ...p, value: { ...rest, center: { ...center, x: center.x + dx, y: center.y + dy } } };
        });
      }
    }
    const made = await ask(path, version, request as never, by);
    return request.op === 'edit' ? { ...made, annotations: placed.slice(-1).map((p) => p.id) } : made;
  }) as typeof data.ask;

  data.show = async (_path, _version, _of, _hidden, _pane) => {
    const annotations = placed.map((p) => ({
      id: p.id,
      class: p.cls,
      color: COLORS[p.cls] ?? '#fff',
      area: p.strokes !== undefined,
      predicted: false,
      ...(p.strokes ? {} : { overlay: overlayOf(p.type, p.value) }),
    })) as DrawnAnnotation[];
    const mask = painted();
    return { image: info(1, 1), areas: mask === null ? null : info(mask, 4), drawing: { annotations, width, height } as Drawing };
  };
  data.fetchPreview = async (handle): Promise<Preview> => ({ width, height, sourceWidth: width, sourceHeight: height, pixels: areas.get(handle) ?? pixels });
  backend.literalOverlays = async (type, literal) => [overlayOf(type as string, literal)];
  backend.moveHandle = async (type, literal, handle, x, y) => changed(type as string, literal, handle, [x, y]) as Literal;
}
