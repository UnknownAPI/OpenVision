import { describe, expect, it } from 'vitest';
import { arrange } from './arrange';

const node = (id: string, x: number, y: number, width = 100, height = 50) => ({ id, position: { x, y }, measured: { width, height } });

describe('arranging selected nodes', () => {
  it('aligns left and top edges, and centres', () => {
    const nodes = [node('a', 10, 0), node('b', 40, 30, 200), node('c', 25, 90)];
    expect(arrange(nodes, 'left')).toEqual({ b: { x: 10, y: 30 }, c: { x: 10, y: 90 } });
    expect(arrange(nodes, 'top')).toEqual({ b: { x: 40, y: 0 }, c: { x: 25, y: 0 } });
    // Centres 60, 140, 75 → 91.67: each node's own width is kept.
    expect(arrange(nodes, 'center-x')).toEqual({ a: { x: 42, y: 0 }, b: { x: -8, y: 30 }, c: { x: 42, y: 90 } });
  });

  it('distributes with equal gaps between neighbours, keeping the outermost', () => {
    const nodes = [node('a', 0, 0), node('c', 500, 0), node('b', 120, 0, 60)];
    // Span 0..600, occupied 260: two gaps of 170.
    expect(arrange(nodes, 'distribute-x')).toEqual({ b: { x: 270, y: 0 } });
    expect(arrange(nodes, 'distribute-y')).toEqual({});
    expect(arrange(nodes.slice(0, 2), 'distribute-x')).toEqual({});
  });

  it('moves nothing for a single node or nodes already in place', () => {
    expect(arrange([node('a', 3, 4)], 'left')).toEqual({});
    expect(arrange([node('a', 3, 4), node('b', 3, 90)], 'left')).toEqual({});
  });
});
