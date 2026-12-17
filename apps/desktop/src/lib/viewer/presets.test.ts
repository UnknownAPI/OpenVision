// Overlay presets (P96): how every layer looks, set in one gesture; built-in
// ones act on the layers there are, saved ones are copies.
import { describe, expect, it } from 'vitest';
import { builtInLook, matchingPreset, newLayer, presetOf, savePreset, type LayerLook } from './layers';

const a = newLayer('find:circle', []);
const b = { ...newLayer('roi:value', [a]), visible: false, group: 'tools' };
const look: LayerLook = { layers: [a, b], hiddenGroups: ['tools'], labelsHidden: false, opacity: 0.5 };

describe('overlay presets', () => {
  it('shows every layer and group, with or without text, for the built-in ones', () => {
    const everything = builtInLook('Everything', look.layers);
    expect(everything.layers.every((l) => l.visible)).toBe(true);
    expect(everything).toMatchObject({ hiddenGroups: [], labelsHidden: false, opacity: 1 });
    expect(builtInLook('Shapes only', look.layers).labelsHidden).toBe(true);
    // Styles, order and locks stay as they are.
    expect(everything.layers.map((l) => [l.key, l.style.color, l.group])).toEqual(look.layers.map((l) => [l.key, l.style.color, l.group]));
  });

  it('says which preset the overlays look like, and none when they were changed since', () => {
    expect(matchingPreset(builtInLook('Everything', look.layers), [])).toBe('Everything');
    expect(matchingPreset(builtInLook('Shapes only', look.layers), [])).toBe('Shapes only');
    const inspection = presetOf(' Inspection ', look);
    expect(inspection.name).toBe('Inspection');
    expect(matchingPreset(look, [inspection])).toBe('Inspection');
    expect(matchingPreset({ ...look, opacity: 0.4 }, [inspection])).toBeNull();
    // Without layers there is nothing a built-in preset could be.
    expect(matchingPreset({ layers: [], hiddenGroups: [], labelsHidden: false, opacity: 1 }, [])).toBeNull();
  });

  it('keeps a copy: changing the layers afterwards does not change the preset', () => {
    const layers = [{ ...a, style: { ...a.style } }];
    const kept = presetOf('Mine', { ...look, layers });
    layers[0]!.style.color = '#000000';
    expect(kept.layers[0]!.style.color).toBe(a.style.color);
  });

  it('replaces one of the same name and refuses empty and built-in names', () => {
    const first = savePreset([], presetOf('Inspection', look))!;
    const again = savePreset(first, presetOf('Inspection', { ...look, opacity: 1 }))!;
    expect(again).toHaveLength(1);
    expect(again[0]!.opacity).toBe(1);
    expect(savePreset(first, presetOf('Everything', look))).toBeNull();
    expect(savePreset(first, presetOf('  ', look))).toBeNull();
  });
});

import { cycle, hitSceneItems, type SceneLayer } from './layers';
import { instanceOf } from './instances';
import type { ValueSummary } from '$lib/bindings/ValueSummary';

describe('overlapping instances', () => {
  const circle = (radius: number) => ({ frame: 'image', shapes: [{ kind: 'circle' as const, x: 0, y: 0, radius }] });
  const scene: SceneLayer[] = [
    { key: 'plates:value', path: 'plates', style: a.style, overlays: [circle(10)], selection: false, locked: false },
    { key: 'blobs:value', path: 'blobs', style: a.style, overlays: [circle(10), circle(12), circle(50)], selection: false, locked: false, items: [0, 1, 2] },
    { key: 'grid:value', path: 'grid', style: a.style, overlays: [circle(11)], selection: false, locked: true },
  ];
  const identity = (x: number, y: number): [number, number] => [x, y];

  it('finds every unlocked item under the pointer, topmost first', () => {
    const found = hitSceneItems(scene, () => true, identity, 1, 11, 0);
    expect(found.map((c) => [c.key, c.item])).toEqual([
      ['blobs:value', 1],
      ['blobs:value', 0],
      ['plates:value', null],
    ]);
  });

  it('takes the next one when the click falls on the same ones again, and the first otherwise', () => {
    const found = hitSceneItems(scene, () => true, identity, 1, 11, 0);
    expect(cycle(found, null)).toBe(0);
    expect(cycle(found, { candidates: found, taken: 0 })).toBe(1);
    expect(cycle(found, { candidates: found, taken: 2 })).toBe(0);
    expect(cycle(found, { candidates: found.slice(1), taken: 0 })).toBe(0);
    expect(cycle([], null)).toBe(-1);
  });

  it('says an item of a list in words: which of how many, and its values', () => {
    const value = { kind: 'list', type: 'x', len: 7, items: [{ kind: 'struct', type: 'b', fields: [{ name: 'area', value: 12 }] }, 3.5] } as unknown as ValueSummary;
    expect(instanceOf('blobs:value', value, 0)).toEqual({ key: 'blobs:value', item: 0, of: 7, facts: [{ name: 'area', text: '12' }] });
    expect(instanceOf('blobs:value', value, 1)?.facts).toEqual([{ name: 'value', text: '3.5' }]);
    // Not sent (beyond the summary) or no list: nothing to say.
    expect(instanceOf('blobs:value', value, 5)).toBeNull();
    expect(instanceOf('blobs:value', 3 as unknown as ValueSummary, 0)).toBeNull();
  });
});
