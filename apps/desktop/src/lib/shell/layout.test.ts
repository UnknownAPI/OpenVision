import { describe, expect, it } from 'vitest';
import { arrange, EDGE, GAP, INSPECTOR, SIDE, type Box, type Wishes } from './layout';

const wish: Wishes = { side: true, inspector: true, viewer: true, lower: false, split: false, tabs: false, sideWidth: 264, inspectorWidth: 280, viewerShare: 0.4, splitShare: 0.5, lowerHeight: 250, latest: 'inspector' };
const right = (box: Box) => box.x + box.w;

describe('where the sheets lie', () => {
  it('gives a wider window to the graph and the picture, not to the panels', () => {
    const [small, large] = [arrange(1440, 900, wish), arrange(2560, 900, wish)];
    expect([small.side.w, small.inspector.w]).toEqual([264, 280]);
    expect([large.side.w, large.inspector.w]).toEqual([264, 280]);
    expect(large.graph.w).toBeGreaterThan(small.graph.w);
  });

  it('keeps one gap between all of them, at every size', () => {
    for (const [w, h] of [[1440, 900], [960, 600], [1281, 777], [3840, 2160]] as const)
      for (const lower of [false, true])
        for (const ratio of [1, 1.25, 1.5, 2]) {
          const at = arrange(w, h, { ...wish, lower }, ratio);
          expect(at.graph.x).toBeCloseTo(right(at.side) + GAP);
          expect(at.inspector.x).toBeCloseTo(right(at.stacked ? at.graph : at.viewer) + GAP);
          if (!at.stacked) expect(at.viewer.x).toBeCloseTo(right(at.graph) + GAP);
          else expect(at.viewer.y).toBeCloseTo(at.graph.y + at.graph.h + GAP);
          if (lower) expect(at.lower.y).toBeCloseTo(at.viewer.y + at.viewer.h + GAP);
          expect(right(at.inspector)).toBe(w - EDGE);
          // Edges on device pixels, or their lines are grey.
          for (const size of [at.side.w, at.inspector.w, at.lower.h]) expect((size * ratio) % 1).toBeCloseTo(0);
        }
  });

  it('makes the panels smaller before it leaves one out', () => {
    const at = arrange(960, 600, { ...wish, sideWidth: 480, inspectorWidth: 600 });
    expect(at.shown).toMatchObject({ side: true, inspector: true });
    expect(at.side.w).toBeGreaterThanOrEqual(SIDE.min);
    expect(at.inspector.w).toBeGreaterThanOrEqual(INSPECTOR.min);
    expect(at.graph.w).toBeGreaterThanOrEqual(359);
  });

  it('leaves out the panel that was not asked for last when there is room for one', () => {
    expect(arrange(700, 600, wish).shown).toMatchObject({ side: false, inspector: true });
    expect(arrange(700, 600, { ...wish, latest: 'side' }).shown).toMatchObject({ side: true, inspector: false });
  });

  it('puts the picture below the graph when there is no room beside it', () => {
    expect(arrange(1440, 900, wish).stacked).toBe(false);
    expect(arrange(960, 600, wish).stacked).toBe(true);
  });

  it('gives the graph the most room also when three lie on top of each other', () => {
    const at = arrange(960, 600, { ...wish, lower: true });
    expect(at.stacked).toBe(true);
    expect(at.graph.h).toBeGreaterThan(200);
    expect(at.graph.h).toBeGreaterThan(Math.max(at.viewer.h, at.lower.h));
  });

  it('never gives a size below nothing', () => {
    for (const [w, h] of [[0, 0], [200, 100], [500, 300]] as const) {
      const at = arrange(w, h, { ...wish, lower: true, split: true, tabs: true });
      for (const box of [at.graph, at.lower, at.tools]) expect(Math.min(box.w, box.h)).toBeGreaterThanOrEqual(0);
    }
  });
});
