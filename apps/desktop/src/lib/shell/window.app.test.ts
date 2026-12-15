// The window from the person's side: one bar at the top that is the same in
// every place, properties that come with a chosen node and go without one, and
// one bar below the graph that becomes what can be done with several nodes.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import { contributePlace } from '$lib/shell/places';
import InspectionPlace from '../../test/InspectionPlace.svelte';

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

const place = () => screen.getByTestId('place');

describe('the bar at the top', () => {
  it('names the place and keeps its position in every place', async () => {
    const { model } = await ready();
    render(App, { model });
    expect(place().dataset.value).toBe('workflow');
    const before = place().closest('[data-testid="top-bar"]');
    expect(before).not.toBeNull();
    await fireEvent.click(place());
    await fireEvent.click(await screen.findByTestId('open-learn'));
    await waitFor(() => expect(place().dataset.value).toBe('learn'));
    expect(model.bench.learn.center).toBe(true);
    // The same switch, in the same bar, now names the Learning Center.
    expect(place().closest('[data-testid="top-bar"]')).not.toBeNull();
    await fireEvent.click(place());
    await fireEvent.click(await screen.findByTestId('open-workflow'));
    await waitFor(() => expect(place().dataset.value).toBe('workflow'));
  });

  it('goes through the places from the keyboard', async () => {
    const { model } = await ready();
    render(App, { model });
    place().focus();
    await fireEvent.keyDown(place(), { key: 'ArrowDown' });
    const list = await screen.findByTestId('place-list');
    await waitFor(() => expect(document.activeElement?.getAttribute('data-item')).toBe('workflow'));
    // A letter goes to the first place it begins.
    await fireEvent.keyDown(list, { key: 'c' });
    expect(document.activeElement?.getAttribute('data-item')).toBe('calibrate');
    await fireEvent.keyDown(list, { key: 'l' });
    expect(document.activeElement?.getAttribute('data-item')).toBe('learn');
    await fireEvent.click(document.activeElement as HTMLElement);
    await waitFor(() => expect(model.bench.learn.center).toBe(true));
  });

  it('takes in a place that is contributed, beside its own, and keeps the others as they were', async () => {
    const { model } = await ready();
    const away = contributePlace({ id: 'acme.line', name: 'Production line', hint: 'Stations of the line', keys: ['Alt+5'], component: InspectionPlace as never });
    try {
      render(App, { model });
      model.bench.shell.side = 'outputs';
      await fireEvent.click(place());
      await fireEvent.click(await screen.findByTestId('open-acme.line'));
      await waitFor(() => expect(place().dataset.value).toBe('acme.line'));
      expect(screen.getByTestId('contributed-body').textContent).toContain('Inspections of');
      expect(screen.getByRole('region', { name: 'Production line' })).toBeTruthy();
      expect(screen.queryByTestId('toolbar')).toBeNull();
      // Its keys go there and the workflow's back, where it was left.
      await fireEvent.keyDown(window, { key: '1', code: 'Digit1', altKey: true });
      await waitFor(() => expect(place().dataset.value).toBe('workflow'));
      expect(model.bench.shell.side).toBe('outputs');
      await fireEvent.keyDown(window, { key: '5', code: 'Digit5', altKey: true });
      await waitFor(() => expect(screen.getByTestId('contributed-body')).toBeTruthy());
      // Another place leaves it; it is not shown under that one.
      await fireEvent.keyDown(window, { key: '2', code: 'Digit2', altKey: true });
      await waitFor(() => expect(place().dataset.value).toBe('datasets'));
      expect(screen.queryByTestId('contributed-body')).toBeNull();
    } finally {
      away();
    }
  });

  it('says outside the workflow only what matters there, over the place and moving nothing', async () => {
    const { model } = await ready();
    model.doc = { ...model.doc!, migrated_from: 3 };
    render(App, { model });
    expect(screen.getByTestId('migration-notice')).toBeTruthy();
    await fireEvent.keyDown(window, { key: '3', code: 'Digit3', altKey: true });
    await waitFor(() => expect(place().dataset.value).toBe('calibrate'));
    // The file's format waits for the workflow.
    expect(screen.queryByTestId('migration-notice')).toBeNull();
    model.notice = 'Saved a copy';
    const said = await screen.findByTestId('notice');
    expect(said.parentElement?.className).toContain('absolute');
    await fireEvent.keyDown(window, { key: '1', code: 'Digit1', altKey: true });
    await waitFor(() => expect(screen.getByTestId('migration-notice')).toBeTruthy());
  });

  it('holds the open workflow as a tab whose name opens the file menu', async () => {
    const { model } = await ready();
    render(App, { model });
    const tabs = screen.getByTestId('document-tabs');
    expect(tabs.closest('[data-testid="top-bar"]')).not.toBeNull();
    const name = screen.getByTestId('file-menu');
    expect(name.getAttribute('role')).toBe('tab');
    await fireEvent.click(name);
    expect(await screen.findByLabelText('Save as')).toBeTruthy();
  });
});

describe('the panel views', () => {
  it('lists inputs, variables and outputs as views of their own, with how many there are', async () => {
    const { model } = await ready();
    render(App, { model });
    await fireEvent.click(screen.getByTestId('panel-view'));
    const inputs = await screen.findByTestId('view-inputs');
    expect(inputs.textContent).toContain(String(Object.keys(model.doc!.workflow.inputs).length));
    await fireEvent.click(inputs);
    await waitFor(() => expect(screen.getByTestId('panel-view').dataset.value).toBe('inputs'));
    expect(screen.getByTestId('inputs-view')).toBeTruthy();
    // The overview leads to them as well.
    await fireEvent.click(screen.getByTestId('panel-view'));
    await fireEvent.click(await screen.findByTestId('view-workflow'));
    await fireEvent.click(await screen.findByTestId('summary-outputs'));
    await waitFor(() => expect(screen.getByTestId('panel-view').dataset.value).toBe('outputs'));
  });
});

describe('what follows the selection', () => {
  it('shows the properties while a node is chosen and gives their room back when none is', async () => {
    const { model } = await ready();
    render(App, { model });
    expect(screen.queryByLabelText('Properties')).toBeNull();
    model.focusNode('threshold');
    await waitFor(() => expect(screen.getByLabelText('Properties')).toBeTruthy());
    model.select([]);
    await waitFor(() => expect(screen.queryByLabelText('Properties')).toBeNull());
  });

  it('gives the tools of the view in the bar below the graph to several nodes, and keeps running where it was', async () => {
    const { model } = await ready();
    render(App, { model });
    const bar = screen.getByTestId('toolbar');
    const run = screen.getByText('Run');
    expect(screen.getByTestId('zoom-in')).toBeTruthy();
    model.select(['threshold', 'invert']);
    await tick();
    expect(bar.dataset.several).toBe('true');
    expect(screen.getByTestId('selection-count').textContent).toContain('2 selected');
    expect(screen.queryByTestId('zoom-in')).toBeNull();
    // Run, Debug, Live, the state, finding and notes stay, in the same element.
    expect(screen.getByLabelText('Find node')).toBeTruthy();
    expect(screen.getByText('Run')).toBe(run);
    expect(screen.getByTestId('debug-run')).toBeTruthy();
    expect(screen.getByTestId('auto-run')).toBeTruthy();
    expect(screen.getByTestId('lower-toggle')).toBeTruthy();
    await fireEvent.click(screen.getByTestId('clear-selection'));
    await tick();
    expect(model.selection).toEqual([]);
    expect(screen.getByTestId('toolbar').dataset.several).toBe('false');
    expect(screen.getByTestId('zoom-in')).toBeTruthy();
  });

  it('runs again on every change while Live is on, and says so', async () => {
    const { model } = await ready();
    render(App, { model });
    const live = screen.getByTestId('auto-run');
    expect(live.getAttribute('role')).toBe('switch');
    expect(live.getAttribute('aria-checked')).toBe('false');
    await fireEvent.click(live);
    expect(model.autoRun).toBe(true);
    expect(live.getAttribute('aria-checked')).toBe('true');
  });
});

describe('the graph from the keyboard', () => {
  it('zooms and shows the whole graph by keys, also when the buttons have folded away', async () => {
    const { model } = await ready();
    const { heard } = await import('./commands');
    const press = (key: string, more: KeyboardEventInit = {}) => heard(model.bench, new KeyboardEvent('keydown', { key, ctrlKey: true, ...more }))?.id;
    expect(press('=')).toBe('view.zoom-in');
    expect(press('+', { shiftKey: true })).toBe('view.zoom-in');
    expect(press('-')).toBe('view.zoom-out');
    expect(press('0')).toBe('view.fit');
  });

  it('finds a node from the keyboard and shows its properties', async () => {
    const { model } = await ready();
    render(App, { model });
    await fireEvent.keyDown(window, { key: 'f', code: 'KeyF', ctrlKey: true });
    const field = screen.getByTestId('find-node') as HTMLInputElement;
    expect(document.activeElement).toBe(field);
    await fireEvent.input(field, { target: { value: 'threshold' } });
    await fireEvent.submit(field.form!);
    await waitFor(() => expect(model.selection).toEqual(['threshold']));
    await waitFor(() => expect(screen.getByRole('complementary', { name: 'Properties' })).toBeTruthy());
  });
});

describe('the Live switch', () => {
  it('shows what the runs of the document are doing, as the model knows it', async () => {
    const { model, backend } = await ready();
    render(App, { model });
    const live = () => screen.getByTestId('auto-run');
    expect(live().dataset.state).toBe('off');
    await fireEvent.click(live());
    let open!: () => void;
    backend.runGate = new Promise((resolve) => (open = resolve));
    await model.updateLayout({ op: 'set_run_input', id: 'threshold', value: 90 });
    // A change waits a moment for the next one, then runs.
    await waitFor(() => expect(live().dataset.state).toBe('pending'));
    await waitFor(() => expect(live().dataset.state).toBe('running'));
    expect(live().title).toContain('running');
    model.stopping = true;
    await tick();
    expect(live().dataset.state).toBe('cancelling');
    model.stopping = false;
    open();
    await waitFor(() => expect(live().dataset.state).toBe('idle'));
    // Off, it says off whatever the runs do.
    await fireEvent.click(live());
    expect(live().dataset.state).toBe('off');
  });
});

describe('the properties, put away or pinned', () => {
  it('stay away when put away, and come back from the bar below the graph', async () => {
    const { model } = await ready();
    render(App, { model });
    model.focusNode('threshold');
    await waitFor(() => expect(screen.getByLabelText('Properties')).toBeTruthy());
    await fireEvent.click(screen.getByTestId('hide-inspector'));
    await waitFor(() => expect(screen.queryByLabelText('Properties')).toBeNull());
    model.focusNode('invert');
    await tick();
    expect(screen.queryByLabelText('Properties')).toBeNull();
    await fireEvent.click(screen.getByTestId('show-inspector'));
    await waitFor(() => expect(screen.getByLabelText('Properties')).toBeTruthy());
  });

  it('stay while nothing is chosen when pinned', async () => {
    const { model } = await ready();
    render(App, { model });
    model.focusNode('threshold');
    await waitFor(() => expect(screen.getByLabelText('Properties')).toBeTruthy());
    await fireEvent.click(screen.getByTestId('pin-inspector'));
    model.select([]);
    await new Promise((resolve) => setTimeout(resolve, 400));
    expect(screen.getByLabelText('Properties')).toBeTruthy();
    expect(screen.getByTestId('inspector').textContent).toContain('Select a node');
    model.bench.shell.pinned = false;
  });

  it('do not go and come when one choice follows another at once', async () => {
    const { model } = await ready();
    render(App, { model });
    model.focusNode('threshold');
    await waitFor(() => expect(screen.getByLabelText('Properties')).toBeTruthy());
    const aside = screen.getByLabelText('Properties');
    model.select([]);
    await tick();
    model.focusNode('invert');
    await new Promise((resolve) => setTimeout(resolve, 400));
    expect(screen.getByLabelText('Properties')).toBe(aside);
  });
});

describe('keys of the places', () => {
  it('hear Option and a digit on a Mac, where it types a sign, and never in a text field', async () => {
    const { model } = await ready();
    const { heard } = await import('./commands');
    model.bench.learn.center = true;
    const mac = new KeyboardEvent('keydown', { key: '¡', code: 'Digit1', altKey: true });
    expect(heard(model.bench, mac)?.id).toBe('go.workflow');
    const field = document.createElement('input');
    document.body.append(field);
    const typed = new KeyboardEvent('keydown', { key: '¡', code: 'Digit1', altKey: true });
    Object.defineProperty(typed, 'target', { value: field });
    expect(heard(model.bench, typed)).toBeNull();
    field.remove();
  });
});
