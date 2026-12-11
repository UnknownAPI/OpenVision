// The AI result inspectors (ADR 0059): registered for item types through
// the list-inspector registry, shown in place of the generic list view,
// and linked to the image viewer through the emphasis state; the scene
// draws the emphasised item on top and a click on an overlay finds its
// item.
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { OutputView } from '$lib/bindings/OutputView';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import ValueView from '$lib/inspectors/ValueView.svelte';
import { registerAiInspectors } from './register';
import { clearEmphasis, emphasis, emphasize } from '$lib/state/emphasis.svelte';
import { hitSceneItem, sceneOf } from '$lib/viewer/layers';

const point = (x: number, y: number): ValueSummary => ({ kind: 'struct', type: 'std.point2d', fields: [{ name: 'x', value: x }, { name: 'y', value: y }] }) as unknown as ValueSummary;
const detection = (label: string, score: number, x: number): ValueSummary =>
  ({
    kind: 'struct',
    type: 'ai.detection',
    fields: [
      { name: 'class_id', value: 1 },
      { name: 'label', value: label },
      { name: 'score', value: score },
      { name: 'center', value: point(x, 10) },
      { name: 'bounds', value: { kind: 'struct', type: 'std.rectangle', fields: [{ name: 'center', value: point(x, 10) }, { name: 'width', value: 8 }, { name: 'height', value: 4 }] } },
    ],
  }) as unknown as ValueSummary;
const list = (type: string, items: ValueSummary[]): ValueSummary => ({ kind: 'list', type: { type: 'core.list', args: [type] }, len: items.length, items }) as unknown as ValueSummary;
const classScore = (label: string, score: number, accepted: boolean): ValueSummary =>
  ({ kind: 'struct', type: 'ai.class_score', fields: [{ name: 'class_id', value: 0 }, { name: 'label', value: label }, { name: 'score', value: score }, { name: 'accepted', value: accepted }, { name: 'score_kind', value: { kind: 'enum', type: 'ai.score_kind', variant: 'softmax' } }] }) as unknown as ValueSummary;

beforeAll(() => registerAiInspectors());
afterEach(() => clearEmphasis());

describe('AI result inspectors', () => {
  it('shows detections as a table linked to the viewer', async () => {
    render(ValueView, { value: list('ai.detection', [detection('dog', 0.92, 30), detection('cow', 0.69, 60)]), types: new Map(), source: 'decode:detections' });
    expect(screen.getByTestId('ai-results-detections').textContent).toContain('2 detections');
    expect(screen.getByTestId('ai-row-detections-0').textContent).toContain('dog');
    expect(screen.getByTestId('ai-row-detections-0').textContent).toContain('0.920');
    expect(screen.getByTestId('ai-row-detections-1').textContent).toContain('8 × 4');
    await fireEvent.click(screen.getByTestId('ai-row-detections-1'));
    expect(emphasis.current).toEqual({ key: 'decode:detections', item: 1 });
    expect(screen.getByTestId('ai-row-detections-1').getAttribute('aria-selected')).toBe('true');
    // A second click on the same row lets go.
    await fireEvent.click(screen.getByTestId('ai-row-detections-1'));
    expect(emphasis.current).toBeNull();
  });

  it('says unknown when no class reached the threshold, and can hide the classes below it', async () => {
    render(ValueView, { value: list('ai.class_score', [classScore('dark', 0.4, false), classScore('bright', 0.35, false)]), types: new Map() });
    expect(screen.getByTestId('ai-classification-unknown').textContent).toContain('unknown');
    expect(screen.getByTestId('ai-row-classes-0').textContent).toContain('softmax');
    await fireEvent.click(screen.getByTestId('ai-results-classes-rejected'));
    expect(screen.queryByTestId('ai-row-classes-0')).toBeNull();
  });

  it('draws the emphasised item on top and finds the item of a clicked overlay', () => {
    const box = (x: number) => ({ frame: 'image', shapes: [{ kind: 'point', x, y: 10 }] });
    const output = { port: 'detections', value: 0, image: null, overlays: [box(30), box(60)], overlay_items: [0, 1] } as unknown as OutputView;
    const values = [{ key: 'decode:detections', path: 'decode', port: 'detections', output }];
    const layer = { key: 'decode:detections', visible: true, style: { color: '#fff', width: 1, opacity: 1 }, group: '', locked: false };
    emphasize('decode:detections', 1);
    const scene = sceneOf(values, [layer], null, { hidden: false, opacity: 1, emphasis: emphasis.current });
    expect(scene).toHaveLength(2);
    expect(scene[1]!.emphasis).toBe(true);
    expect(scene[1]!.overlays).toEqual([box(60)]);
    const identity = (x: number, y: number): [number, number] => [x, y];
    const hit = hitSceneItem(scene, () => true, identity, 1, 30, 10);
    expect(hit?.item).toBe(0);
    expect(hit?.layer.key).toBe('decode:detections');
  });
});
