import { describe, expect, it } from 'vitest';
import type { Overlay } from '$lib/bindings/Overlay';
import type { OutputView } from '$lib/bindings/OutputView';
import { PALETTE, SELECTION_STYLE, filterLayers, groupsOf, hitScene, moveLayer, newLayer, pickLayers, sceneOf, shapeDistance, type Layer } from './layers';
import type { RunValue } from './overlays';
import { dashes, drawOverlay } from './draw';

const overlay = (shapes: Overlay['shapes']): Overlay => ({ frame: 'camera', shapes });
const value = (path: string, port: string, overlays: Overlay[]): RunValue => ({
  key: `${path}:${port}`,
  path,
  port,
  output: { port, value: { type: 'x' }, image: null, overlays } as unknown as OutputView,
});
const identity = (x: number, y: number): [number, number] => [x, y];

describe('overlay layers', () => {
  const circle = value('find', 'circle', [overlay([{ kind: 'circle', x: 50, y: 50, radius: 10 }])]);
  const box = value('roi', 'value', [overlay([{ kind: 'polyline', points: [[0, 0], [20, 0], [20, 20], [0, 20]], closed: true }])]);
  const plain = value('count', 'value', []);

  it('gives new layers distinct colours and keeps the order they are moved to', () => {
    const a = newLayer('a', []);
    const b = newLayer('b', [a]);
    expect([a.style.color, b.style.color]).toEqual([PALETTE[0], PALETTE[1]]);
    const c = newLayer('c', [a, b]);
    expect(moveLayer([a, b, c], 'c', -2).map((l) => l.key)).toEqual(['c', 'a', 'b']);
    expect(moveLayer([a, b, c], 'a', 5).map((l) => l.key)).toEqual(['b', 'c', 'a']);
  });

  it('draws visible layers in their order, then the selected node’s other outputs', () => {
    const layers: Layer[] = [
      { key: box.key, visible: true, style: { color: '#f00', width: 3, opacity: 0.5 }, group: '', locked: false },
      { key: circle.key, visible: false, style: { color: '#0f0', width: 1, opacity: 1 }, group: '', locked: false },
    ];
    const scene = sceneOf([circle, box, plain], layers, 'find', { hidden: false, opacity: 0.5 });
    expect(scene.map((l) => [l.key, l.selection, l.style])).toEqual([
      // Hidden layers stay hidden even when their node is selected.
      [box.key, false, { color: '#f00', width: 3, opacity: 0.25, labels: true }],
    ]);
    const selected = sceneOf([circle, box, plain], [layers[0]!], 'find', { hidden: false, opacity: 1 });
    expect(selected.map((l) => [l.key, l.selection, l.style.color])).toEqual([
      [box.key, false, '#f00'],
      [circle.key, true, SELECTION_STYLE.color],
    ]);
    expect(sceneOf([circle, box], layers, 'find', { hidden: true, opacity: 1 })).toEqual([]);
  });

  it('draws the shapes without text when labels are switched off, per layer or for all', () => {
    const labelled: Overlay = {
      frame: 'camera',
      style: { label: 'capsule' } as Overlay['style'],
      shapes: [
        { kind: 'circle', x: 5, y: 5, radius: 2 },
        { kind: 'label', x: 1, y: 1, text: 'ok' },
      ],
    };
    const item = value('caps', 'value', [labelled]);
    const layer: Layer = { key: item.key, visible: true, style: { color: '#f00', width: 1, opacity: 1 }, group: '', locked: false };
    const styleOf = (layers: Layer[], hideLabels?: boolean) => sceneOf([item], layers, null, { hidden: false, opacity: 1, hideLabels })[0]!.style;
    expect(styleOf([layer]).labels).toBe(true);
    expect(styleOf([{ ...layer, style: { ...layer.style, labels: false } }]).labels).toBe(false);
    expect(styleOf([layer], true).labels).toBe(false);
    // What reaches the canvas: strokes always, text only with labels.
    const texts: string[] = [];
    let strokes = 0;
    const context = new Proxy(
      {},
      {
        get: (_, name) =>
          name === 'fillText' ? (t: string) => texts.push(t) : name === 'stroke' ? () => strokes++ : () => undefined,
        set: () => true,
      },
    ) as unknown as CanvasRenderingContext2D;
    drawOverlay(context, labelled, identity, 1, 100, styleOf([layer]), false);
    expect([texts.sort(), strokes]).toEqual([['capsule', 'ok'], 1]);
    texts.length = 0;
    drawOverlay(context, labelled, identity, 1, 100, styleOf([layer], true), false);
    expect([texts, strokes]).toEqual([[], 2]);
  });

  it('measures how far a point is from each kind of shape', () => {
    expect(shapeDistance({ kind: 'point', x: 3, y: 4 }, identity, 1, 0, 0)).toBe(5);
    expect(shapeDistance({ kind: 'circle', x: 0, y: 0, radius: 5 }, identity, 2, 13, 0)).toBe(3);
    expect(shapeDistance({ kind: 'line', x: 0, y: 0, dx: 1, dy: 0 }, identity, 1, 500, 7)).toBe(7);
    expect(shapeDistance({ kind: 'polyline', points: [[0, 0], [10, 0], [10, 10]], closed: true }, identity, 1, 4, 4)).toBeCloseTo(0, 9); // on the closing edge
    expect(shapeDistance({ kind: 'polyline', points: [[0, 0], [10, 0], [10, 10]], closed: false }, identity, 1, 4, 4)).toBe(4);
    expect(shapeDistance({ kind: 'axes', x: 0, y: 0, angle: 0, length: 10, name: 'part' }, identity, 1, 5, 2)).toBe(2);
  });

  it('finds the topmost layer with a shape under the pointer', () => {
    const layers: Layer[] = [newLayer(box.key, []), newLayer(circle.key, [])];
    const scene = sceneOf([circle, box], layers, null, { hidden: false, opacity: 1 });
    expect(hitScene(scene, () => true, identity, 1, 60, 50)?.key).toBe(circle.key);
    expect(hitScene(scene, () => true, identity, 1, 20, 10)?.key).toBe(box.key);
    expect(hitScene(scene, () => true, identity, 1, 35, 35)).toBeNull();
    // Overlays of another frame are not drawn and cannot be hit.
    expect(hitScene(scene, () => false, identity, 1, 60, 50)).toBeNull();
  });
});

describe('styles given by the workflow', () => {
  it('uses a colour the workflow gave when it is one the viewer accepts', async () => {
    const { workflowColor, labelAnchor } = await import('./draw');
    const styled = (color: string): Overlay => ({ frame: 'camera', shapes: [{ kind: 'circle', x: 0, y: 0, radius: 10 }], style: { color } });
    expect(workflowColor(styled('Green'))).toBe('green');
    expect(workflowColor(styled('#00ff00'))).toBe('#00ff00');
    expect(workflowColor(styled('url(javascript:x)'))).toBeNull();
    expect(workflowColor({ frame: 'camera', shapes: [] })).toBeNull();
    const [x, y] = labelAnchor(styled('red'), identity, 1)!;
    expect([x, y].map((v) => Math.round(v * 100) / 100)).toEqual([7.07, -7.07]);
  });
});

describe('groups, locks, filters and picking', () => {
  const ring = value('find', 'ring', [overlay([{ kind: 'circle', x: 50, y: 50, radius: 10 }])]);
  const roi = value('roi', 'value', [overlay([{ kind: 'point', x: 50, y: 40 }])]);
  const layer = (key: string, group: string, locked = false): Layer => ({ ...newLayer(key, []), group, locked });

  it('hides a group as a whole and keeps each layer’s own visibility', () => {
    const layers = [layer(ring.key, 'results'), layer(roi.key, 'setup')];
    const shown = sceneOf([ring, roi], layers, null, { hidden: false, opacity: 1, hiddenGroups: ['setup'] });
    expect(shown.map((l) => l.key)).toEqual([ring.key]);
    expect(groupsOf([...layers, layer('x:y', 'results'), layer('a:b', '')])).toEqual(['results', 'setup']);
  });

  it('never picks a locked layer, and picks what lies under it', () => {
    const layers = [layer(ring.key, ''), layer(roi.key, '', true)];
    const scene = sceneOf([ring, roi], layers, null, { hidden: false, opacity: 1 });
    // The point (on top, locked) and the circle are both within reach of (50, 40).
    expect(hitScene(scene, () => true, identity, 1, 50, 40)?.key).toBe(ring.key);
  });

  it('filters by key or group', () => {
    const layers = [layer(ring.key, 'results'), layer(roi.key, 'setup')];
    expect(filterLayers(layers, 'RING').map((l) => l.key)).toEqual([ring.key]);
    expect(filterLayers(layers, 'setup').map((l) => l.key)).toEqual([roi.key]);
    expect(filterLayers(layers, ' ')).toHaveLength(2);
  });

  it('picks one layer per click, or adds and removes one with a modifier', () => {
    expect(pickLayers(['a'], 'b', false)).toEqual(['b']);
    expect(pickLayers(['a'], null, false)).toEqual([]);
    expect(pickLayers(['a'], 'b', true)).toEqual(['a', 'b']);
    expect(pickLayers(['a', 'b'], 'a', true)).toEqual(['b']);
    expect(pickLayers(['a'], null, true)).toEqual(['a']);
  });

  it('dashes and dots lines in proportion to their width', () => {
    expect(dashes('solid', 2)).toEqual([]);
    expect(dashes('dashed', 2)).toEqual([12, 8]);
    expect(dashes('dotted', 0.5)).toEqual([1, 2]);
  });
});
