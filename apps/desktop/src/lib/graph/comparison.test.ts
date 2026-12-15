// Two versions of a graph over each other (E23): what only the compared
// version has is drawn where it was, from the session's own answer.
import { describe, expect, it } from 'vitest';
import { fixtures } from '../../test/fake-backend';
import { GHOST, addedEdges, bend, comparedGraph, ghostPort, ghostsOf, removedWires } from './comparison';

describe('a graph compared with another version', () => {
  const found = fixtures.documentChanges();

  it('takes the graph that is shown from the answer of the session', () => {
    expect(comparedGraph(found, null)?.changed_nodes).toEqual(['compare', 'threshold']);
    expect(comparedGraph(found, 'other')).toBeNull();
    expect(comparedGraph(null, null)).toBeNull();
  });

  it('draws a removed node where it stood, with the ports its connections used', () => {
    const [ghost] = ghostsOf(comparedGraph(found, null));
    expect(ghost).toMatchObject({ id: 'invert', title: 'Invert', x: 560, y: 0, inputs: ['image'], outputs: ['image'] });
    expect(ghost!.height).toBe(GHOST.head + 2 * GHOST.row + 6);
    expect(ghostPort(ghost!, 'image', 'in')).toEqual({ x: 560, y: GHOST.head + GHOST.row / 2 });
    expect(ghostPort(ghost!, 'image', 'out')).toEqual({ x: 560 + GHOST.width, y: GHOST.head + GHOST.row * 1.5 });
    expect(ghostPort(ghost!, 'other', 'in')).toBeNull();
  });

  it('draws each removed connection from port to port, to a removed node too', () => {
    const compared = comparedGraph(found, null);
    const ghosts = ghostsOf(compared);
    const located: string[] = [];
    const wires = removedWires(compared, ghosts, (node, port, side) => {
      located.push(`${node}.${port}.${side}`);
      return node === 'gray' ? { x: 504, y: 30 } : node === 'threshold' ? { x: 840, y: 50 } : null;
    });
    // The ends at the removed node come from its own drawing, not from the canvas.
    expect(located).toEqual(['gray.image.out', 'threshold.image.in']);
    expect(wires.map((w) => w.id)).toEqual(['invert:image', 'threshold:image']);
    expect(wires[0]).toMatchObject({ from: { x: 504, y: 30 }, to: { x: 560, y: GHOST.head + GHOST.row / 2 } });
    expect(wires[1]).toMatchObject({ from: { x: 560 + GHOST.width }, to: { x: 840, y: 50 } });
    // A connection whose end is nowhere is not drawn.
    expect(removedWires(compared, [], () => null)).toEqual([]);
    expect(bend({ x: 0, y: 0 }, { x: 200, y: 10 })).toBe('M 0 0 C 100 0, 100 10, 200 10');
  });

  it('marks the connections the open version has and the other has not', () => {
    const compared = { ...comparedGraph(found, null)!, added_connections: [{ from_node: 'gray', from_port: 'image', to_node: 'threshold', to_port: 'image' }] };
    expect([...addedEdges(compared)]).toEqual(['threshold:image']);
    expect(addedEdges(null).size).toBe(0);
  });
});
