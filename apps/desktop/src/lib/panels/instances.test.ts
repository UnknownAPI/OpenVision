// Instance selection in the image viewer (P105): a click on an item of a list
// drawn over the image emphasises it, shows its values and its row; a click
// again where several overlap takes the next of them.
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import type { RunView } from '$lib/bindings/RunView';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { registerBuiltins } from '$lib/extensibility/builtins';
import ValueView from '$lib/inspectors/ValueView.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { clearEmphasis, emphasis } from '$lib/state/emphasis.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import ImageViewer from './ImageViewer.svelte';

beforeAll(registerBuiltins);
beforeEach(clearEmphasis);

const blob = (area: number, x: number): ValueSummary =>
  ({ kind: 'struct', type: 'test.blob', fields: [{ name: 'area', value: area }, { name: 'x', value: x }] }) as unknown as ValueSummary;
const list = { kind: 'list', type: { list: 'test.blob' }, len: 2, items: [blob(120, 3), blob(45, 3)] } as unknown as ValueSummary;

/** Two blobs drawn over each other: the second one on top. */
function overlapping(): RunView {
  const run = fixtures.spatialRun();
  const [ring] = run.node_outputs.ring!;
  run.node_outputs.ring = [
    {
      ...ring!,
      value: list,
      overlays: [
        { frame: 'image', shapes: [{ kind: 'circle', x: 3, y: 3, radius: 2 }] },
        { frame: 'image', shapes: [{ kind: 'circle', x: 3, y: 3, radius: 1.5 }] },
      ],
      overlay_items: [0, 1],
    },
  ];
  return run;
}

describe('instance selection', () => {
  it('shows the chosen instance with its values, and goes round overlapping ones click by click', async () => {
    const backend = new FakeBackend();
    backend.doc = fixtures.spatialDocument();
    backend.nextRun = overlapping();
    const model = new AppModel(backend);
    await model.init();
    render(ImageViewer, { model });
    render(ValueView, { value: list, types: model.types, source: 'ring:value' });
    await model.runWorkflow();
    await fireEvent.change(screen.getByLabelText('Image output'), { target: { value: 'load:image' } });
    model.toggleOverlay('ring', 'value');
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('2 overlays'));

    const area = screen.getByRole('application');
    // Frame point (x, y) is at screen (x/4 - ½, y/4 - ½) (see spatial.test.ts).
    const at = { clientX: 5 / 4 - 0.5, clientY: 3 / 4 - 0.5, pointerId: 1 };
    const click = async () => {
      await fireEvent.pointerDown(area, at);
      await fireEvent.pointerUp(area, at);
    };
    await click();
    // The topmost first: its card, its values, its row.
    expect(emphasis.current).toEqual({ key: 'ring:value', item: 1 });
    let card = await screen.findByTestId('instance-card');
    expect(card.textContent).toContain('Item 2 of 2');
    expect(card.textContent).toContain('area');
    expect(card.textContent).toContain('45');
    expect(screen.getByTestId('instance-choices').textContent).toBe('1 of 2 here');
    expect(screen.getByTestId('value-item-1').getAttribute('aria-selected')).toBe('true');

    // Again on the same place: the one below it.
    await click();
    expect(emphasis.current).toEqual({ key: 'ring:value', item: 0 });
    card = await screen.findByTestId('instance-card');
    await waitFor(() => expect(card.textContent).toContain('Item 1 of 2'));
    expect(card.textContent).toContain('120');
    expect(screen.getByTestId('instance-choices').textContent).toBe('2 of 2 here');
    await waitFor(() => expect(screen.getByTestId('value-item-0').getAttribute('aria-selected')).toBe('true'));
    // And round again.
    await click();
    expect(emphasis.current).toEqual({ key: 'ring:value', item: 1 });

    // A row of the results chooses it in the image, too.
    await fireEvent.click(screen.getByTestId('value-item-0'));
    expect(emphasis.current).toEqual({ key: 'ring:value', item: 0 });
    await waitFor(() => expect(screen.getByTestId('instance-card').textContent).toContain('Item 1 of 2'));
    expect(screen.queryByTestId('instance-choices')).toBeNull();
    // Nothing of it is an edit.
    expect(backend.callsTo('applyEdit')).toEqual([]);
  });
});
