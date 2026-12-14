import { describe, expect, it } from 'vitest';
import type { Edge, Node } from '@xyflow/svelte';
import { selectNodes, showEdges, showNodes } from '$lib/graph/flow';
import type { FlowNode } from '$lib/graph/projection';
import { share } from '$lib/share';

const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

describe('what did not change stays the same object', () => {
  const before = { revision: 1, nodes: { a: { inputs: { x: 1 } }, b: { inputs: { x: 2 } } }, problems: [{ id: 'p1', text: 'one' }, { id: 'p2', text: 'two' }] };

  it('returns the value before when nothing changed', () => {
    expect(share(before, copy(before))).toBe(before);
  });

  it('replaces the way to a change and nothing beside it', () => {
    const next = copy(before);
    next.nodes.b.inputs.x = 3;
    const shared = share(before, next);
    expect(shared).toEqual(next);
    expect(shared.nodes.a).toBe(before.nodes.a);
    expect(shared.nodes.b).not.toBe(before.nodes.b);
    expect(shared.problems).toBe(before.problems);
    expect(before.nodes.b.inputs.x).toBe(2);
  });

  it('follows things with an identifier when one comes before them', () => {
    const next = copy(before);
    next.problems.unshift({ id: 'p0', text: 'zero' });
    const shared = share(before, next);
    expect(shared).toEqual(next);
    expect(shared.problems[1]).toBe(before.problems[0]);
    expect(shared.problems[2]).toBe(before.problems[1]);
  });

  it('sees what was removed, added, reordered or is of another kind', () => {
    const cases: [unknown, unknown][] = [
      [{ a: 1, b: 2 }, { a: 1 }],
      [{ a: 1 }, { a: 1, b: undefined }],
      [{ a: 1, b: 2 }, { b: 2, a: 1 }],
      [[1, 2, 3], [1, 2]],
      [[1], { 0: 1 }],
      [{ 0: 1 }, [1]],
      [null, {}],
      [{ a: 0 }, { a: null }],
    ];
    for (const [old, next] of cases) {
      const shared = share(old, next);
      expect(shared).toStrictEqual(next);
      expect(shared).not.toBe(old);
      if (next !== null && typeof next === 'object') expect(Object.keys(shared as object)).toEqual(Object.keys(next));
    }
  });

  it('keeps a key that looks like the prototype a key', () => {
    const next = JSON.parse('{"__proto__": {"a": 1}, "b": 2}') as object;
    const shared = share(JSON.parse('{"__proto__": {"a": 1}, "b": 3}'), next);
    expect(Object.keys(shared)).toEqual(['__proto__', 'b']);
    expect(Object.getPrototypeOf(shared)).toBe(Object.prototype);
  });
});

describe('what the canvas is given', () => {
  const node = (id: string, x: number): FlowNode => ({ id, type: 'ov', position: { x, y: 0 }, data: { nodeId: id } as FlowNode['data'] });
  const projected = [node('a', 0), node('b', 100)];

  it('keeps every node, its measures and the list while nothing changed', () => {
    const shown = showNodes([], projected).map((n): Node => ({ ...n, measured: { width: 10, height: 10 } }));
    expect(showNodes(shown, projected)).toBe(shown);
    const moved = showNodes(shown, [projected[0]!, { ...projected[1]!, position: { x: 120, y: 0 } }]);
    expect(moved[0]).toBe(shown[0]);
    expect(moved[1]).toMatchObject({ position: { x: 120, y: 0 }, measured: { width: 10 } });
  });

  it('leaves a node in the hand where it is, and puts it where the document says afterwards', () => {
    const shown = showNodes([], projected);
    const dragging = [shown[0]!, { ...shown[1]!, dragging: true, position: { x: 300, y: 7 } }];
    const other = [{ ...projected[0]!, data: { nodeId: 'a', title: 'changed' } as unknown as FlowNode['data'] }, projected[1]!];
    const during = showNodes(dragging, other);
    expect(during[0]!.data).toMatchObject({ title: 'changed' });
    expect(during[1]).toBe(dragging[1]);
    const dropped = [during[0]!, { ...during[1]!, dragging: false }];
    expect(showNodes(dropped, other)[1]!.position).toEqual({ x: 100, y: 0 });
  });

  it('removes what is gone and selects exactly what is asked', () => {
    const shown = selectNodes(showNodes([], projected), new Set(['b']));
    expect(shown.map((n) => n.selected)).toEqual([false, true]);
    expect(selectNodes(shown, new Set(['b']))).toBe(shown);
    expect(showNodes(shown, [projected[1]!])).toEqual([shown[1]]);
  });

  it('keeps an edge, selected or not, until it leads elsewhere', () => {
    const edge = { id: 'b:x', source: 'a', sourceHandle: 'o', target: 'b', targetHandle: 'x', class: undefined };
    const shown: Edge[] = showEdges([], [edge]).map((e) => ({ ...e, selected: true }));
    expect(showEdges(shown, [edge])).toBe(shown);
    expect(showEdges(shown, [{ ...edge, sourceHandle: 'p' }])[0]!.selected).toBeUndefined();
  });
});
