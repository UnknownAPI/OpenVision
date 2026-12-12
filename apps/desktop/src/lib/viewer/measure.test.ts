import { describe, expect, it } from 'vitest';
import type { Backend } from '$lib/backend/api';
import type { MeasureShape } from '$lib/bindings/MeasureShape';
import type { Measurement } from '$lib/bindings/Measurement';
import {
  MeasureHistory,
  formatValue,
  headline,
  measurable,
  measureDistance,
  measureHandles,
  moveMeasureHandle,
  shapeFromDrag,
} from './measure';
import { MeasureTool } from './measure-tool.svelte';

const identity = (x: number, y: number): [number, number] => [x, y];

describe('measurement shapes', () => {
  it('builds each shape from a drag', () => {
    expect(shapeFromDrag('segment', [1, 2], [4, 6])).toEqual({ shape: 'segment', from: [1, 2], to: [4, 6] });
    expect(shapeFromDrag('circle', [10, 10], [13, 14])).toEqual({ shape: 'circle', center: [10, 10], radius: 5 });
    // A rectangle dragged up and to the left is normalised.
    expect(shapeFromDrag('rectangle', [8, 9], [2, 3])).toEqual({ shape: 'rectangle', x: 2, y: 3, width: 6, height: 6 });
  });

  it('moves a handle or the whole shape', () => {
    const segment = shapeFromDrag('segment', [0, 0], [10, 0]);
    const ids = measureHandles(segment).map((h) => h.id);
    expect(ids).toContain('move');
    expect(moveMeasureHandle(segment, 'p1', [10, 5], [10, 0])).toEqual({ shape: 'segment', from: [0, 0], to: [10, 5] });
    expect(moveMeasureHandle(segment, 'move', [3, 4], [0, 0])).toEqual({ shape: 'segment', from: [3, 4], to: [13, 4] });
    const circle = shapeFromDrag('circle', [0, 0], [5, 0]);
    expect(moveMeasureHandle(circle, 'radius', [0, 8], [5, 0])).toEqual({ shape: 'circle', center: [0, 0], radius: 8 });
  });

  it('measures the screen distance to an outline and refuses degenerate shapes', () => {
    const rect: MeasureShape = { shape: 'rectangle', x: 0, y: 0, width: 10, height: 10 };
    expect(measureDistance(rect, identity, 5, -3)).toBeCloseTo(3);
    expect(measureDistance(rect, identity, 5, 5)).toBeCloseTo(5);
    expect(measurable({ shape: 'segment', from: [1, 1], to: [1, 1] })).toBe(false);
    expect(measurable({ shape: 'polygon', points: [[0, 0], [1, 0]] })).toBe(false);
    expect(measurable(rect)).toBe(true);
  });

  it('formats values with pixels beside the physical value', () => {
    expect(formatValue({ name: 'length', pixels: 56.7, physical: 12.345, unit: 'mm' })).toBe('length 12.35 mm (56.70 px)');
    expect(formatValue({ name: 'area', pixels: 400, physical: null, unit: null })).toBe('area 400.0 px²');
    expect(formatValue({ name: 'angle', pixels: 45, physical: 45, unit: '°' })).toBe('angle 45.00°');
    expect(formatValue({ name: 'angle', pixels: 45, physical: 60, unit: '°' })).toBe('angle 60.00° (45.00° in the image)');
    const values = [
      { name: 'radius', pixels: 2, physical: null, unit: null },
      { name: 'diameter', pixels: 4, physical: null, unit: null },
    ];
    expect(headline({ shape: 'circle', center: [0, 0], radius: 2 }, values)?.name).toBe('diameter');
  });
});

describe('measurement history', () => {
  it('undoes and redoes additions, changes and removals', () => {
    const history = new MeasureHistory();
    const a = history.add({ shape: 'segment', from: [0, 0], to: [1, 0] });
    history.update(a.id, { label: 'gap' });
    expect(history.items[0]?.label).toBe('gap');
    history.remove(a.id);
    expect(history.items).toEqual([]);
    history.undo();
    expect(history.items[0]?.label).toBe('gap');
    history.undo();
    expect(history.items[0]?.label).toBe('');
    history.redo();
    expect(history.items[0]?.label).toBe('gap');
    expect(history.canRedo).toBe(true);
    history.add({ shape: 'circle', center: [0, 0], radius: 1 });
    // A new change drops what could be redone.
    expect(history.canRedo).toBe(false);
  });
});

/** A backend answering only what the tool asks: calibrated with 0.5 mm per pixel for handle 2. */
function stubBackend(calls: unknown[][], mappings: unknown[] = []): Backend {
  return {
    imageCalibration: async (handle: number) => ({
      status: handle === 2 ? 'calibrated' : 'uncalibrated',
      frame: 'image',
      calibration: null,
      problem: handle === 2 ? null : { code: 'uncalibrated', message: 'no calibration' },
      mapping: 'translation',
      physical: { distance: true, angle: true, circle: true, rectangle: true, area: true, perimeter: true },
      units: [{ id: 'mm', symbol: 'mm', metres: 1e-3 }],
      mappings,
    }),
    measureImage: async (handle: number, shape: MeasureShape, unit: string | null, through: unknown = null): Promise<Measurement> => {
      calls.push([handle, shape, unit, through]);
      if (shape.shape !== 'segment') throw { kind: 'invalid', message: 'only segments here', diagnostics: [] };
      const length = Math.hypot(shape.to[0] - shape.from[0], shape.to[1] - shape.from[1]);
      return {
        values: [{ name: 'length', pixels: length, physical: handle === 2 ? length * 0.5 : null, unit: handle === 2 ? 'mm' : null }],
        limitation: handle === 2 ? null : 'pixels only',
        calibration: null,
      };
    },
  } as unknown as Backend;
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe('the measure tool', () => {
  it('creates by dragging, moves a handle, undoes, and measures through the backend', async () => {
    const calls: unknown[][] = [];
    const tool = new MeasureTool(() => stubBackend(calls));
    tool.show('load.image', 1);
    tool.press(identity, [0, 0], 0, 0);
    tool.move([30, 40]);
    tool.release();
    await settle();
    expect(tool.items).toHaveLength(1);
    expect(tool.selected).toBe(tool.items[0]!.id);
    const id = tool.items[0]!.id;
    const first = tool.results.get(id);
    expect(first && 'values' in first ? first.values[0]?.pixels : null).toBe(50);
    expect(first && 'values' in first ? first.limitation : null).toBe('pixels only');

    // Grab the end point (its handle) and drag it: the length follows.
    tool.press(identity, [30, 40], 30, 40);
    tool.move([60, 80]);
    expect(tool.shapeOf(tool.items[0]!)).toEqual({ shape: 'segment', from: [0, 0], to: [60, 80] });
    tool.release();
    await settle();
    const moved = tool.results.get(id);
    expect(moved && 'values' in moved ? moved.values[0]?.pixels : null).toBe(100);

    tool.undo();
    await settle();
    expect(tool.items[0]!.shape).toEqual({ shape: 'segment', from: [0, 0], to: [30, 40] });
    tool.redo();
    tool.remove();
    expect(tool.items).toEqual([]);
    expect(tool.canUndo).toBe(true);
  });

  it('measures physically where calibrated, in the unit asked for, and reports backend failures', async () => {
    const calls: unknown[][] = [];
    const tool = new MeasureTool(() => stubBackend(calls));
    tool.show('scaled.image', 2);
    tool.press(identity, [0, 0], 0, 0);
    tool.move([0, 10]);
    tool.release();
    await settle();
    const id = tool.items[0]!.id;
    const result = tool.results.get(id);
    expect(result && 'values' in result ? result.values[0] : null).toMatchObject({ physical: 5, unit: 'mm' });
    expect(tool.calibration?.status).toBe('calibrated');
    tool.setUnit('mm');
    await settle();
    expect(calls.at(-1)?.[2]).toBe('mm');

    tool.kind = 'circle';
    tool.press(identity, [100, 100], 100, 100);
    tool.move([110, 100]);
    tool.release();
    await settle();
    const circle = tool.items.at(-1)!;
    expect(tool.results.get(circle.id)).toEqual({ error: 'only segments here' });
  });

  it('draws a polygon point by point and keeps measurements per image', async () => {
    const tool = new MeasureTool(() => stubBackend([]));
    tool.kind = 'polygon';
    tool.show('a.image', 1);
    for (const p of [[0, 0], [10, 0], [10, 10]] as [number, number][]) tool.press(identity, p, p[0] + 500, p[1] + 500);
    expect(tool.drawing?.shape).toEqual({ shape: 'polygon', points: [[0, 0], [10, 0], [10, 10]] });
    tool.finish();
    expect(tool.items).toHaveLength(1);
    // Another image has its own measurements; coming back shows them again.
    tool.show('b.image', 3);
    expect(tool.items).toEqual([]);
    tool.show('a.image', 4);
    expect(tool.items).toHaveLength(1);
  });

  it('ends an angle at its third point and a path when asked', () => {
    const tool = new MeasureTool(() => stubBackend([]));
    tool.show('a.image', 1);
    tool.kind = 'angle';
    for (const p of [[10, 0], [0, 0], [0, 10]] as [number, number][]) tool.press(identity, p, p[0] + 500, p[1] + 500);
    expect(tool.items[0]?.shape).toEqual({ shape: 'angle', from: [10, 0], vertex: [0, 0], to: [0, 10] });
    expect(moveMeasureHandle(tool.items[0]!.shape, 'p1', [5, 5], [0, 0])).toEqual({ shape: 'angle', from: [10, 0], vertex: [5, 5], to: [0, 10] });
    tool.kind = 'polyline';
    for (const p of [[300, 0], [310, 0], [310, 10]] as [number, number][]) tool.press(identity, p, p[0] + 500, p[1] + 500);
    expect(tool.items).toHaveLength(1);
    tool.finish();
    expect(tool.items[1]?.shape).toEqual({ shape: 'polyline', points: [[300, 0], [310, 0], [310, 10]] });
  });

  it('measures through the only calibration of the run that fits an image without a scale', async () => {
    const mapping = (node: string, problem: unknown = null) => ({ node, port: 'mapping', calibration: node + '@1', model: 'projective', to: 'plane', unit: 'mm', problem });
    const draw = async (handle: number, mappings: unknown[]) => {
      const calls: unknown[][] = [];
      const tool = new MeasureTool(() => stubBackend(calls, mappings));
      tool.show('load.image', handle);
      await settle();
      tool.press(identity, [0, 0], 0, 0);
      tool.move([30, 40]);
      tool.release();
      await settle();
      return { tool, calls };
    };
    const bad = mapping('other', { code: 'incompatible-calibration', message: 'for another image size' });
    const one = await draw(1, [bad, mapping('bench')]);
    expect(one.calls.at(-1)?.[3]).toEqual({ node: 'bench', port: 'mapping' });
    // Back to the image's own scale when the person says so: measured again.
    one.tool.setThrough(null);
    await settle();
    expect(one.calls.at(-1)?.[3]).toBeNull();
    // With two, or with a scale of its own, nothing is chosen for the person.
    expect((await draw(1, [mapping('a'), mapping('b')])).calls.at(-1)?.[3]).toBeNull();
    expect((await draw(2, [mapping('bench')])).calls.at(-1)?.[3]).toBeNull();
  });
});
