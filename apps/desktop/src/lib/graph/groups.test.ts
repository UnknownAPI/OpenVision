import { describe, expect, it } from 'vitest';
import { GROUP_LABEL_HEIGHT, GROUP_PADDING, freshGroupId, groupFrames } from './groups';

describe('groupFrames', () => {
  it('frames the members that are on the canvas, with room for the label', () => {
    const frames = groupFrames({ pre: { label: 'Preprocessing', nodes: ['a', 'b', 'gone'] } }, [
      { id: 'a', position: { x: 0, y: 0 }, measured: { width: 100, height: 50 } },
      { id: 'b', position: { x: 200, y: 100 }, measured: { width: 100, height: 60 } },
      { id: 'c', position: { x: 900, y: 900 } },
    ]);
    expect(frames).toEqual([
      {
        id: 'pre',
        label: 'Preprocessing',
        members: ['a', 'b'],
        x: -GROUP_PADDING,
        y: -GROUP_PADDING - GROUP_LABEL_HEIGHT,
        width: 300 + 2 * GROUP_PADDING,
        height: 160 + 2 * GROUP_PADDING + GROUP_LABEL_HEIGHT,
      },
    ]);
  });

  it('draws no frame for a group none of whose nodes are shown', () => {
    expect(groupFrames({ g1: { label: '', nodes: ['x'] } }, [])).toEqual([]);
  });

  it('finds an unused id', () => {
    expect(freshGroupId({})).toBe('g1');
    expect(freshGroupId({ g1: { label: '', nodes: [] }, g2: { label: '', nodes: [] } })).toBe('g3');
  });
});
