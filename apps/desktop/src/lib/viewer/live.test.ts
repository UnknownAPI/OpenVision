import { describe, expect, it } from 'vitest';
import type { Handle } from '$lib/bindings/Handle';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Shape } from '$lib/bindings/Shape';
import { anchors, caught, cursorOf, dimensions, outlineAt, WHOLE } from './live';

const overlay = (shapes: Shape[], handles: Handle[] = []): Overlay => ({ frame: 'image', shapes, handles }) as unknown as Overlay;
const closed = (points: [number, number][]): Shape => ({ kind: 'polyline', points, closed: true });
const twice = (x: number, y: number): [number, number] => [2 * x, 2 * y];

describe('the sizes said while a shape changes', () => {
  it('says width, height and, only when it is turned, the angle of a rectangle', () => {
    expect(dimensions([overlay([closed([[0, 0], [30, 0], [30, 20.25], [0, 20.25]])])])).toBe('30 × 20.3 px');
    expect(dimensions([overlay([closed([[0, 0], [3, 4], [-1, 7], [-4, 3]])])])).toBe('5 × 5 px · 53.1°');
  });

  it('says diameters, lengths and the area of what is no rectangle', () => {
    expect(dimensions([overlay([{ kind: 'circle', x: 1, y: 1, radius: 4 }, { kind: 'circle', x: 1, y: 1, radius: 6 }])])).toBe('⌀ 8 px · ⌀ 12 px');
    expect(dimensions([overlay([{ kind: 'polyline', points: [[0, 0], [0, -5]], closed: false }])])).toBe('5 px · -90°');
    expect(dimensions([overlay([{ kind: 'polyline', points: [[0, 0], [3, 0], [3, 4]], closed: false }])])).toBe('7 px');
    expect(dimensions([overlay([closed([[0, 0], [4, 0], [0, 4]])])])).toBe('3 corners · 8 px²');
    // Four corners, but no rectangle.
    expect(dimensions([overlay([closed([[0, 0], [4, 0], [6, 4], [2, 4]])])])).toBe('4 corners · 16 px²');
  });

  it('says nothing of a point', () => expect(dimensions([overlay([{ kind: 'point', x: 1, y: 2 }])])).toBeNull());
});

describe('what can be caught and taken', () => {
  const box = overlay([closed([[10, 10], [30, 10], [30, 20], [10, 20]])], [
    { id: 'center', name: 'Centre', x: 20, y: 15, role: 'move' },
    { id: 'corner', name: 'Corner', x: 30, y: 20, role: 'resize' },
  ]);

  it('catches the nearest corner within reach on the screen, and nothing further away', () => {
    const points = anchors([box, overlay([{ kind: 'circle', x: 40, y: 40, radius: 3 }, { kind: 'label', x: 0, y: 0, text: 'a' }])]);
    expect(points).toHaveLength(5);
    expect(caught(points, twice, 63, 37)).toEqual([30, 20]);
    expect(caught(points, twice, 80, 78)).toEqual([40, 40]);
    expect(caught(points, twice, 100, 10)).toBeNull();
  });

  it('takes the whole shape by its outline, not by what is inside', () => {
    expect(outlineAt([box], twice, 2, 40, 22, [20, 11])?.id).toBe('center');
    expect(outlineAt([box], twice, 2, 40, 30, [20, 15])).toBeNull();
    expect(outlineAt([{ ...box, handles: [] }], twice, 2, 40, 22, [20, 11])).toBeNull();
    // A polygon has no handle for all of it: the place of the hand stands for it.
    const vertex: Handle = { id: 'v0', name: 'Vertex 0', x: 10, y: 10, role: 'vertex' };
    expect(outlineAt([{ ...box, handles: [vertex] }], twice, 2, 40, 22, [20, 11])).toMatchObject({ id: WHOLE, x: 20, y: 11, role: 'move' });
  });

  it('shows which way a handle goes', () => {
    const resize: Handle = { id: 'r', name: 'r', x: 0, y: 0, role: 'resize' };
    expect(cursorOf(resize, [10, 0], [0, 0])).toBe('ew-resize');
    expect(cursorOf(resize, [10, 10], [0, 0])).toBe('nwse-resize');
    expect(cursorOf(resize, [-10, 10], [0, 0])).toBe('nesw-resize');
    expect(cursorOf(resize, [0, -10], [0, 0])).toBe('ns-resize');
    expect(cursorOf({ ...resize, role: 'insert' }, [0, 0], null)).toBe('copy');
  });
});
