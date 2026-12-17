import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import { actualTransform } from '../../test/pointing';
import DatasetStudio from './DatasetStudio.svelte';

let backend: FakeBackend;
let model: AppModel;

// There is no layout here: everything is as large as a window.
for (const side of ['clientWidth', 'clientHeight'] as const) vi.spyOn(HTMLElement.prototype, side, 'get').mockReturnValue(800);

beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  model = new AppModel(backend);
  await model.init();
});

const at = (id: string) => screen.getByTestId(id);
const text = (id: string) => at(id).textContent?.replace(/\s+/g, ' ').trim() ?? '';
const click = (id: string) => fireEvent.click(at(id));
const choose = (id: string, value: string) => fireEvent.change(at(id), { target: { value } });
const type = (id: string, value: string) => fireEvent.input(at(id), { target: { value } });
const edits = () => backend.data.callsTo('edit').map((r) => (r as { edit: Record<string, unknown> }).edit);
const last = <T>(list: T[]): T | undefined => list[list.length - 1];

/** The studio with the dataset of the fixtures. */
async function opened(tab: string | null = null): Promise<void> {
  await model.data.enter();
  await model.data.openAt('C:/sets/plates');
  render(DatasetStudio, { model });
  if (tab) await click(`data-tab-${tab}`);
}

describe('opening', () => {
  it('makes a dataset in a folder the person chooses', async () => {
    await model.data.enter();
    render(DatasetStudio, { model });
    await type('data-new-name', 'Plates');
    await click('data-create');
    await waitFor(() => expect(backend.data.callsTo('create')).toEqual([{ op: 'create', name: 'Plates', license: '' }]));
    await waitFor(() => expect(at('data-setup')).toBeTruthy());
  });

  it('shows why a dataset cannot be opened, and stays usable', async () => {
    await model.data.enter();
    backend.data.failures.set('overview', { kind: 'newer-format', message: 'it was written by a newer version' });
    await model.data.openAt('C:/sets/plates');
    render(DatasetStudio, { model });
    expect(text('data-error')).toContain('newer version');
    expect(at('data-create')).toBeTruthy();
  });

  it('begins with the samples, whatever was shown of the dataset before', async () => {
    await opened('annotate');
    await click('data-close');
    expect(at('data-create')).toBeTruthy();
    await model.data.openAt('C:/sets/plates');
    await waitFor(() => expect(text('data-total')).toBe('6 of 6 samples'));
  });
});

describe('a proposed label', () => {
  it('is not shown as chosen, so that choosing it confirms it', async () => {
    const [label] = backend.data.answers.sample!.annotations!;
    Object.assign(label!, { state: 'proposed', source: 'model', score: 0.6 });
    await opened('annotate');
    await waitFor(() => expect(at('label-proposed-bad').textContent).toBe('proposed'));
    expect((at('label-bad') as HTMLInputElement).checked).toBe(false);
    await click('label-bad');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'label', samples: ['s000001'], class: 'bad', present: true }]));
  });
});

describe('samples', () => {
  it('lists what the service finds, with what is known of one', async () => {
    await opened();
    expect(text('data-total')).toBe('6 of 6 samples');
    const all = await screen.findAllByTestId('data-sample');
    expect(all).toHaveLength(6);
    await fireEvent.click(all[0]!);
    expect(text('data-selected')).toBe('1 selected');
    expect(text('data-selection')).toContain('plate_0');
    expect(at('data-bulk-exposure')).toMatchObject({ value: '', placeholder: expect.stringContaining('missing') });
    expect(at('data-bulk-camera')).toHaveProperty('value', 'left');
  });

  it('lets the service filter, and never filters by itself', async () => {
    await opened();
    await choose('data-filter-kind', 'annotations');
    await choose('data-filter-class', 'dirt');
    await type('data-filter-from', '0.5');
    await click('data-filter-add');
    await waitFor(() => expect(text('data-condition')).toContain('Dirt, score 0.5 to …'));
    expect(last(backend.data.callsTo('page'))).toMatchObject({ query: { condition: { is: 'annotations', filter: { class: 'dirt', minimum_score: 0.5 } } } });
    // What is shown is what it answered, not a guess of the page.
    expect(screen.getAllByTestId('data-sample')).toHaveLength(6);
  });

  it('changes every sample a query finds without listing them', async () => {
    await opened();
    await click('data-select-all');
    await type('data-bulk-tags', 'seen, line-2');
    await fireEvent.keyDown(at('data-bulk-tags'), { key: 'Enter' });
    await waitFor(() => expect(edits()).toEqual([{ edit: 'tag', samples: { query: {} }, add: ['seen', 'line-2'] }]));
  });

  it('names the calibration of images by the checksum the service gives', async () => {
    await opened();
    await click('data-select-all');
    const link = { kind: 'calib.calibration', name: 'bench.ovcalib.json', checksum: 'sha256:44', path: 'C:/sets/bench.ovcalib.json' };
    backend.data.picked = link.path;
    backend.data.answers.resource = link;
    await click('data-bulk-calibration');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'set_calibration', samples: { query: {} }, calibration: link }]));
    expect(backend.data.callsTo('resource')[0]).toEqual({ op: 'resource', path: link.path });
  });

  it('changes only the group looked at when all of it is selected', async () => {
    await opened();
    await choose('data-group', 'partition');
    await waitFor(() => expect(screen.getByTestId('data-groups')).toBeTruthy());
    await fireEvent.click(within(at('data-groups')).getByText('train'));
    await click('data-select-all');
    await choose('data-bulk-label', 'bad');
    await waitFor(() => expect(edits()[0]).toMatchObject({ edit: 'label', samples: { query: { condition: { is: 'grouped', by: 'partition', value: 'train' } } } }));
  });

  it('says what all of them have, and where they differ', async () => {
    await opened();
    await click('data-select-all');
    const rows = model.data.pages.get(0)!;
    const having = (p: string | undefined) => rows.filter((r) => r.partition === p).length;
    expect(having('train')).toBeGreaterThan(0);
    expect(having('train')).toBeLessThan(rows.length);
    expect((at('data-bulk-partition') as HTMLSelectElement).selectedOptions[0]!.textContent).toBe('various');
    await choose('data-bulk-partition', 'train');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'set_partition', samples: { query: {} }, partition: 'train' }]));
  });

  it('looks for words when the hand rests, and changes only what it found', async () => {
    await opened();
    await type('data-search', 'plate');
    await type('data-search', 'plate_1');
    await waitFor(() => expect(last(backend.data.callsTo('page'))).toMatchObject({ query: { condition: { is: 'text', contains: 'plate_1' } } }));
    expect(backend.data.callsTo('page').filter((r) => JSON.stringify(r).includes('"plate"'))).toEqual([]);
    await click('data-select-all');
    await choose('data-bulk-label', 'bad');
    await waitFor(() => expect(edits()[0]).toMatchObject({ samples: { query: { condition: { is: 'text', contains: 'plate_1' } } } }));
  });

  it('orders by a column upwards, downwards and as added', async () => {
    await opened();
    await click('data-table');
    for (const sort of [[{ by: 'field:exposure', descending: false }], [{ by: 'field:exposure', descending: true }], []]) {
      await click('data-column-field:exposure');
      await waitFor(() => expect(last(backend.data.callsTo('page'))).toMatchObject({ sort }));
    }
  });

  it('is found again as it was left', async () => {
    await opened();
    model.data.look.size = 200;
    await fireEvent.scroll(at('data-samples'), { target: { scrollTop: 120 } });
    await click('data-tab-quality');
    await click('data-tab-samples');
    expect(at('data-samples').scrollTop).toBe(120);
    expect(model.data.look.size).toBe(200);
  });

  it('selects a range and adds to it', async () => {
    await opened();
    const all = await screen.findAllByTestId('data-sample');
    await fireEvent.click(all[1]!);
    await fireEvent.click(all[3]!, { shiftKey: true });
    expect([...model.data.selected]).toEqual(['s000002', 's000003', 's000004']);
    await fireEvent.click(all[2]!, { ctrlKey: true });
    expect([...model.data.selected]).toEqual(['s000002', 's000004']);
  });

  it('keeps a value nobody knows apart from one that is missing', async () => {
    await opened();
    await fireEvent.click((await screen.findAllByTestId('data-sample'))[0]!);
    const put = async (value: string) => {
      await type('data-bulk-exposure', value);
      await fireEvent.blur(at('data-bulk-exposure'));
    };
    await put('twelve');
    expect(text('data-facts')).toContain('“twelve” is not a number');
    expect(edits()).toEqual([]);
    await put('12.5');
    await waitFor(() => expect(edits()).toHaveLength(1));
    await type('data-bulk-exposure', 'log lost');
    await click('data-unknown-exposure');
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits().map((e) => e.value)).toEqual([12.5, { unknown: 'log lost' }]);
  });

  it('cannot change a frozen version', async () => {
    await opened();
    await choose('data-version', 'v0001');
    await waitFor(() => expect(text('data-frozen')).toContain('v0001 is frozen'));
    await fireEvent.click((await screen.findAllByTestId('data-sample'))[0]!);
    expect(screen.queryByTestId('data-bulk')).toBeNull();
    expect(at('data-undo')).toHaveProperty('disabled', true);
  });
});

describe('one change after the other', () => {
  it('sends each with the revision the last one gave', async () => {
    await opened();
    const revision = model.data.overview!.revision;
    await Promise.all([model.data.edit({ edit: 'tag', samples: ['s000001'], add: ['a'] }), model.data.edit({ edit: 'tag', samples: ['s000001'], add: ['b'] })]);
    expect(backend.data.callsTo('edit').map((r) => (r as { expected_revision: number }).expected_revision)).toEqual([revision, revision + 1]);
  });

  it('shows a refusal and leaves what is on screen', async () => {
    await opened();
    backend.data.failures.set('edit', { kind: 'partition-locked', message: 'test is locked' });
    expect(await model.data.edit({ edit: 'tag', samples: ['s000004'], add: ['a'] })).toBeNull();
    await waitFor(() => expect(text('data-error')).toContain('test is locked'));
    expect(text('data-total')).toBe('6 of 6 samples');
  });
});

describe('pictures asked for quickly', () => {
  it('shows beside the first the sample asked for last, whichever answer ends last', async () => {
    await opened();
    const data = backend.data;
    const show = data.show.bind(data);
    // The answer for the first sample is held back until the second one is there.
    let release: () => void = () => {};
    const held = new Promise<void>((done) => (release = done));
    vi.spyOn(data, 'show').mockImplementation(async (...args) => {
      const answer = await show(...args);
      if (args[4] === 'beside' && (args[2] as { sample?: string }).sample === 's000001') await held;
      return answer;
    });
    const first = model.data.annotate.compare('s000001');
    await model.data.annotate.compare('s000002');
    expect(model.data.annotate.beside?.id).toBe('s000002');
    release();
    await first;
    expect(model.data.annotate.beside?.id).toBe('s000002');
  });
});

describe('annotating', () => {
  async function annotating(): Promise<HTMLElement> {
    await opened();
    await fireEvent.dblClick((await screen.findAllByTestId('data-sample'))[0]!);
    await waitFor(() => expect(at('annotate-sample').dataset.sample).toBe('s000001'));
    await waitFor(() => expect(model.data.annotate.shown).not.toBeNull());
    model.data.annotate.view = actualTransform(8);
    return at('data-canvas');
  }
  /** A press, moves and the release, at pixels of the image. */
  async function drag(canvas: HTMLElement, points: [number, number][], more: PointerEventInit = {}): Promise<void> {
    const place = ([x, y]: [number, number]) => ({ clientX: x * 8, clientY: y * 8, button: 0, ...more });
    await fireEvent.pointerDown(canvas, place(points[0]!));
    for (const p of points.slice(1)) await fireEvent.pointerMove(canvas, place(p));
    await fireEvent.pointerUp(canvas, place(last(points)!));
  }

  /** Takes a shape: the one in the hand's reach, or one of the others. */
  async function shape(id: string): Promise<void> {
    if (!screen.queryByTestId(`tool-${id}`)) await click('tool-shapes');
    await click(`tool-${id}`);
  }

  it('draws a rectangle with one gesture as one change, in pixels of the image', async () => {
    const canvas = await annotating();
    expect(model.data.annotate.cls).toBe('dirt');
    await shape('std.rectangle');
    await drag(canvas, [[10, 2], [14, 6], [20.5, 9.25]]);
    await waitFor(() => expect(edits()).toEqual([{ edit: 'draw', sample: 's000001', class: 'dirt', type: 'std.rectangle', points: [[10, 2], [20.5, 9.25]] }]));
  });

  it('makes a polygon of clicks and can take one back', async () => {
    const canvas = await annotating();
    await shape('std.polygon');
    for (const p of [[2, 2], [12, 2], [30, 25], [12, 12]] as [number, number][]) await drag(canvas, [p]);
    await fireEvent.keyDown(canvas, { key: 'Backspace' });
    await drag(canvas, [[12, 14]]);
    await fireEvent.keyDown(canvas, { key: 'Enter' });
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toMatchObject({ type: 'std.polygon', points: [[2, 2], [12, 2], [30, 25], [12, 14]] });
  });

  it('says when the outline would cross itself, and ends where it began', async () => {
    const canvas = await annotating();
    await shape('std.polygon');
    const over = ([x, y]: [number, number]) => fireEvent.pointerMove(canvas, { clientX: x * 8, clientY: y * 8 });
    for (const p of [[2, 2], [30, 2], [30, 25]] as [number, number][]) await drag(canvas, [p]);
    await over([12, 25]);
    expect(text('annotate-live')).toContain('18 px');
    await over([12, 0]);
    expect(text('annotate-live')).toBe('the outline crosses itself');
    await over([2.5, 2]);
    expect(text('annotate-live')).toBe('closes it, 3 corners');
    expect(edits()).toEqual([]);
    // A few pixels beside the first point is on it.
    await drag(canvas, [[2.5, 2]]);
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toMatchObject({ type: 'std.polygon', points: [[2, 2], [30, 2], [30, 25]] });
  });

  it('keeps the letters of the picture while a button beside it has the focus', async () => {
    await annotating();
    const tool = () => at('tool-select').getAttribute('aria-pressed');
    await shape('std.polygon');
    expect(tool()).toBe('false');
    await fireEvent.keyDown(at('beside-id'), { key: 'v' });
    expect(tool()).toBe('false');
    await fireEvent.keyDown(at('annotate-next'), { key: 'v' });
    expect(tool()).toBe('true');
  });

  it('takes a point back with Ctrl Z before it undoes a change', async () => {
    const canvas = await annotating();
    await shape('std.polygon');
    for (const p of [[2, 2], [30, 2]] as [number, number][]) await drag(canvas, [p]);
    const outside = vi.fn();
    window.addEventListener('keydown', outside);
    await fireEvent.keyDown(canvas, { key: 'z', ctrlKey: true });
    expect(canvas.dataset.clicked).toBe('1');
    expect(outside).not.toHaveBeenCalled();
    window.removeEventListener('keydown', outside);
  });

  it('chooses a class by its number, and takes the tool it was drawn with again', async () => {
    const canvas = await annotating();
    const { annotate } = model.data;
    const [first, second] = annotate.cls === 'dirt' ? ['dirt', 'print'] : ['print', 'dirt'];
    await shape('std.polygon');
    await fireEvent.keyDown(canvas, { key: '2' });
    expect(annotate.cls).toBe(second);
    annotate.tool = 'brush';
    await fireEvent.keyDown(canvas, { key: '1' });
    expect(annotate.cls).toBe(first);
    expect(annotate.tool).toEqual({ draw: 'std.polygon' });
    await fireEvent.keyDown(canvas, { key: '2' });
    expect(annotate.tool).toBe('brush');
    // Choosing a class is no change of the dataset.
    expect(edits()).toEqual([]);
  });

  it('lets go of a handle when something new is selected', async () => {
    const canvas = await annotating();
    const { annotate } = model.data;
    annotate.select(['a000007'], 'corner');
    const sample = backend.data.answers.sample!;
    backend.data.answers.sample = { ...sample, annotations: [...sample.annotations!, { ...sample.annotations![1]!, id: 'a000099' }] };
    // The service names what it made.
    const ask = backend.data.ask.bind(backend.data);
    backend.data.ask = (async (path: string, version: string | null, request: { op: string }, by: string) => {
      const answer = await ask(path, version, request as never, by);
      return request.op === 'edit' ? { ...(answer as object), annotations: ['a000099'] } : answer;
    }) as typeof backend.data.ask;
    await shape('std.rectangle');
    await drag(canvas, [[10, 2], [20, 9]]);
    await waitFor(() => expect(annotate.selected).toEqual(['a000099']));
    expect(annotate.handle).toBeNull();
    // Delete removes the new one, and not a corner it does not have.
    await fireEvent.keyDown(canvas, { key: 'Delete' });
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits()[1]).toMatchObject({ edit: 'remove_annotations', annotations: ['a000099'] });
  });

  it('takes away one thing at a time: a corner, the annotation, or what is being clicked', async () => {
    const canvas = await annotating();
    const { annotate } = model.data;
    const handles = annotate.shown!.drawing.annotations.find((a) => a.id === 'a000007')!.overlay!.handles!;
    const press = (key: string) => fireEvent.keyDown(canvas, { key });
    annotate.select(['a000007'], 'corner');
    const role = (as: 'vertex' | 'resize') => {
      annotate.shown = { ...annotate.shown!, drawing: { ...annotate.shown!.drawing, annotations: annotate.shown!.drawing.annotations.map((a) => (a.id === 'a000007' ? { ...a, overlay: { ...a.overlay!, handles: handles.map((h) => ({ ...h, role: as })) } } : a)) } };
    };
    role('vertex');
    await press('Delete');
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toMatchObject({ annotations: ['a000007'], change: { set: 'remove_vertex', handle: 'corner' } });
    // A handle that is no corner cannot be taken away: the annotation is meant.
    role('resize');
    annotate.handle = 'corner';
    await press('Delete');
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits()[1]).toMatchObject({ edit: 'remove_annotations' });
    // While a polygon is clicked, its last corner.
    await shape('std.polygon');
    annotate.select(['a000007']);
    for (const p of [[2, 2], [30, 2]] as [number, number][]) await drag(canvas, [p]);
    await press('Delete');
    expect(canvas.dataset.clicked).toBe('1');
    await press('Escape');
    expect(canvas.dataset.clicked).toBe('0');
    expect(edits()).toHaveLength(2);
  });

  it('makes no polygon that crosses itself', async () => {
    const canvas = await annotating();
    await shape('std.polygon');
    for (const p of [[2, 2], [30, 2], [30, 25]] as [number, number][]) await drag(canvas, [p]);
    await drag(canvas, [[12, 0]]);
    expect(canvas.dataset.clicked).toBe('3');
    expect(text('annotate-live')).toBe('the outline would cross itself');
    // Back to the first point it would go through the first edge.
    await drag(canvas, [[40, 25]]);
    await drag(canvas, [[40, 10]]);
    await fireEvent.keyDown(canvas, { key: 'Enter' });
    expect(edits()).toEqual([]);
    expect(Number(canvas.dataset.clicked)).toBeGreaterThan(3);
  });

  it('draws straight with Shift, and moves by the arrows as one change', async () => {
    const canvas = await annotating();
    await shape('std.rectangle');
    await drag(canvas, [[10, 2], [20, 11]], { shiftKey: true });
    await waitFor(() => expect(edits()).toHaveLength(1));
    const [from, to] = (edits()[0] as unknown as { points: [number, number][] }).points;
    expect(to![0] - from![0]).toBeCloseTo(to![1] - from![1], 9);
    await fireEvent.keyDown(canvas, { key: 'v' });
    model.data.annotate.select(['a000007']);
    for (let i = 0; i < 5; i++) await fireEvent.keyDown(canvas, { key: 'ArrowRight' });
    await fireEvent.keyDown(canvas, { key: 'ArrowDown', shiftKey: true });
    expect(edits()).toHaveLength(1);
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits()[1]).toMatchObject({ change: { set: 'transform', matrix: [1, 0, 5, 0, 1, 10, 0, 0, 1] } });
  });

  it('paints on with strokes faster than the answers: one area, every stroke seen', async () => {
    const canvas = await annotating();
    const { annotate } = model.data;
    await click('class-print');
    await click('tool-brush');
    let release = () => {};
    backend.data.held.set('edit', new Promise((done) => (release = done)));
    const ask = backend.data.ask.bind(backend.data);
    backend.data.ask = (async (path: string, version: string | null, request: { op: string; edit?: { edit: string } }, by: string) => {
      const answer = await ask(path, version, request as never, by);
      return request.op === 'edit' ? { ...(answer as object), annotations: request.edit?.edit === 'draw_mask' ? ['a000050'] : [] } : answer;
    }) as typeof backend.data.ask;
    await drag(canvas, [[10, 20], [18, 21]]);
    await drag(canvas, [[10, 24], [18, 25]]);
    expect(annotate.strokes).toHaveLength(2);
    backend.data.held.delete('edit');
    release();
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits().map((e) => e.edit)).toEqual(['draw_mask', 'change']);
    expect(edits()[1]).toMatchObject({ annotations: ['a000050'], change: { set: 'paint', erase: false } });
    await waitFor(() => expect(annotate.strokes).toEqual([]));
  });

  it('changes name, picture and tools at once when the next sample has arrived', async () => {
    const canvas = await annotating();
    const { annotate } = model.data;
    let release = () => {};
    backend.data.held.set('sample', new Promise((done) => (release = done)));
    await fireEvent.keyDown(canvas, { key: 'n' });
    await fireEvent.keyDown(canvas, { key: 'n' });
    await waitFor(() => expect(annotate.opening?.index).toBe(2));
    // The picture on screen is still that of the first, and so is its name.
    expect(annotate.id).toBe('s000001');
    expect(at('annotate-sample').dataset.sample).toBe('s000001');
    await waitFor(() => expect(at('annotate-late')).toBeTruthy());
    backend.data.held.delete('sample');
    release();
    await waitFor(() => expect(annotate.index).toBe(2));
    expect(annotate.id).not.toBe('s000001');
    expect(annotate.opening).toBeNull();
    // What others listen for is left to them.
    await fireEvent.keyDown(canvas, { key: 'p', ctrlKey: true });
    expect(annotate.opening).toBeNull();
  });

  it('zooms by two fingers also with the brush, and changes its size with the wheel and Ctrl', async () => {
    const canvas = await annotating();
    const { annotate } = model.data;
    await click('class-print');
    await click('tool-brush');
    const [radius, { scale }] = [annotate.radius, annotate.view];
    // jsdom's wheel event knows no modifier keys.
    const wheel = (deltaY: number) => fireEvent(canvas, Object.assign(new Event('wheel', { bubbles: true, cancelable: true }), { deltaY, deltaMode: 0, ctrlKey: true, clientX: 80, clientY: 80 }));
    await wheel(-6);
    expect(annotate.radius).toBe(radius);
    expect(annotate.view.scale).toBeGreaterThan(scale);
    await wheel(-100);
    expect(annotate.radius).toBeGreaterThan(radius);
  });

  it('keeps a handle at its distance from the hand', async () => {
    const canvas = await annotating();
    await drag(canvas, [[4, 6]]);
    await drag(canvas, [[12.5, 12.25], [15.5, 16.25]]);
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toMatchObject({ change: { set: 'handle', handle: 'corner', to: [15, 16] } });
  });

  it('selects by a click, moves by a drag and changes a corner by its handle', async () => {
    const canvas = await annotating();
    // The outline of the rectangle from (4, 4) to (12, 12).
    await drag(canvas, [[4, 6]]);
    expect(model.data.annotate.selected).toEqual(['a000007']);
    await drag(canvas, [[4, 6], [7, 8]]);
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toEqual({ edit: 'change', sample: 's000001', annotations: ['a000007'], change: { set: 'transform', matrix: [1, 0, 3, 0, 1, 2, 0, 0, 1] } });
    await drag(canvas, [[12, 12], [15, 16]]);
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits()[1]).toMatchObject({ change: { set: 'handle', handle: 'corner', to: [15, 16] } });
  });

  it('gives up a gesture with Escape and changes nothing', async () => {
    const canvas = await annotating();
    await shape('std.rectangle');
    await fireEvent.pointerDown(canvas, { clientX: 80, clientY: 16, button: 0 });
    await fireEvent.pointerMove(canvas, { clientX: 160, clientY: 60, button: 0 });
    await fireEvent.keyDown(canvas, { key: 'Escape' });
    await fireEvent.pointerUp(canvas, { clientX: 160, clientY: 60, button: 0 });
    expect(edits()).toEqual([]);
    expect(model.data.annotate.tool).toEqual({ draw: 'std.rectangle' });
  });

  it('paints an area as one stroke', async () => {
    const canvas = await annotating();
    await click('class-print');
    await click('tool-brush');
    await type('brush-radius', '3');
    await drag(canvas, [[10, 20], [12, 20], [18, 21]]);
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toMatchObject({ edit: 'draw_mask', class: 'print', path: [[10, 20], [12, 20], [18, 21]], radius: 3, exclusive: false });
  });

  it('asks the workflow about the box drawn and stores only what is kept', async () => {
    const canvas = await annotating();
    backend.data.answers.workflow = {
      name: 'Bright in the box', uses_model: false, problems: [], variables: [],
      inputs: [
        { id: 'image', type: 'core.image', description: '', required: true, usual: { from: 'image' } },
        { id: 'box', type: 'std.rectangle', description: '', required: false, usual: { from: 'box' } },
      ],
      outputs: [{ id: 'mask', type: 'core.image', description: '', placed: false, fields: [] }],
    };
    await model.data.annotate.assistant.load('C:/sets/in_box.ovflow.json');
    model.data.annotate.assistant.become('mask', { as: 'annotations', class: 'dirt' });
    await waitFor(() => expect(at('tool-assist-box')).toBeTruthy());
    // It is told of no points, so there is no tool to give any.
    expect(screen.queryByTestId('tool-assist')).toBeNull();
    await click('class-print');
    await click('tool-assist-box');
    await drag(canvas, [[22, 14], [36, 28]]);
    await waitFor(() => expect(at('assist-accept')).toBeTruthy());
    expect(backend.data.callsTo('assist')[0]).toMatchObject({ request: { sample: 's000001', prompts: { corners: [[22, 14], [36, 28]] }, rules: [{ output: 'mask', becomes: { class: 'print' } }] } });
    expect(edits()).toEqual([]);
    await click('assist-accept');
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]).toMatchObject({ edit: 'annotate', sample: 's000001' });
  });

  it('answers the newest prompts, and none for a sample that was left', async () => {
    await annotating();
    backend.data.answers.workflow = {
      name: 'Promptable', uses_model: true, problems: [], variables: [],
      inputs: [
        { id: 'image', type: 'core.image', description: '', required: true, usual: { from: 'image' } },
        { id: 'positive', type: 'std.point2d', description: '', required: false, usual: { from: 'positive_points' } },
        { id: 'negative', type: 'std.point2d', description: '', required: false, usual: { from: 'negative_points' } },
        { id: 'mask', type: 'std.mask', description: '', required: false, usual: { from: 'mask' } },
      ],
      outputs: [{ id: 'mask', type: 'core.image', description: '', placed: false, fields: [] }],
    };
    const annotate = model.data.annotate;
    await annotate.assistant.load('C:/sets/promptable.ovflow.json');
    annotate.assistant.become('mask', { as: 'annotations', class: 'dirt' });
    const asked = () => backend.data.callsTo('assist').map((r) => (r as { request: { prompts: Record<string, unknown> } }).request.prompts);
    const holding = () => {
      let release = () => {};
      backend.data.held.set('assist', new Promise((done) => (release = done)));
      return () => {
        backend.data.held.delete('assist');
        release();
      };
    };
    let answer = holding();
    const first = annotate.prompt({ positive: [10, 10] });
    await waitFor(() => expect(asked()).toHaveLength(1));
    expect(at('assist-busy')).toBeTruthy();
    // Two more while it is computed: one more question, with all of them.
    await annotate.prompt({ positive: [12, 10] });
    await annotate.prompt({ negative: [30, 20] });
    expect(annotate.suggestion).toBeNull();
    answer();
    await first;
    expect(asked()).toEqual([{ positive: [[10, 10]], negative: [] }, { positive: [[10, 10], [12, 10]], negative: [[30, 20]] }]);
    expect(annotate.suggestion).not.toBeNull();
    expect(annotate.assisting).toBe(false);

    // From the area it found.
    await click('assist-refine');
    await waitFor(() => expect(asked()).toHaveLength(3));
    expect(asked()[2]).toMatchObject({ positive: [[10, 10], [12, 10]], mask: annotate.suggestion!.found.annotations[0]!.geometry });

    // Away and back while it is computed: the answer is for prompts that are gone.
    await waitFor(() => expect(annotate.assisting).toBe(false));
    answer = holding();
    const left = annotate.prompt({ positive: [14, 10] });
    await waitFor(() => expect(asked()).toHaveLength(4));
    const id = annotate.id!;
    await annotate.open('s000002');
    await annotate.open(id);
    expect(annotate.assisting).toBe(false);
    expect(backend.data.callsTo('cancel')).toHaveLength(1);
    // A question about what is looked at now does not wait for it.
    const now = annotate.prompt({ positive: [16, 10] });
    await waitFor(() => expect(asked()).toHaveLength(5));
    expect(asked()[4]).toEqual({ positive: [[16, 10]], negative: [] });
    annotate.forgetPrompts();
    answer();
    await Promise.all([left, now]);
    expect(annotate.suggestion).toBeNull();
    expect(model.data.notice).toBeNull();
  });

  it('shows a point at once, waiting, and never keeps an answer to earlier points', async () => {
    const canvas = await annotating();
    backend.data.answers.workflow = {
      name: 'Promptable', uses_model: true, problems: [], variables: [],
      inputs: [
        { id: 'image', type: 'core.image', description: '', required: true, usual: { from: 'image' } },
        { id: 'positive', type: 'std.point2d', description: '', required: false, usual: { from: 'positive_points' } },
      ],
      outputs: [{ id: 'mask', type: 'core.image', description: '', placed: false, fields: [] }],
    };
    const annotate = model.data.annotate;
    await annotate.assistant.load('C:/sets/promptable.ovflow.json');
    annotate.assistant.become('mask', { as: 'annotations', class: 'dirt' });
    const holding = () => {
      let release = () => {};
      backend.data.held.set('assist', new Promise((done) => (release = done)));
      return () => {
        backend.data.held.delete('assist');
        release();
      };
    };
    // Before the model has said anything: the point is there and waits.
    let answer = holding();
    const first = annotate.prompt({ positive: [10, 10] });
    await waitFor(() => expect(canvas.dataset.pending).toBe('true'));
    expect(canvas.dataset.prompts).toBe('1');
    expect(annotate.waiting.positive).toEqual([[10, 10]]);
    expect(at('assist-busy')).toBeTruthy();
    answer();
    await first;
    await waitFor(() => expect(at('assist-found').dataset.fresh).toBe('true'));
    expect(canvas.dataset.pending).toBeUndefined();
    expect(annotate.waiting.positive).toEqual([]);

    // A second point: the answer shown is for the first only, until the new one is there.
    answer = holding();
    const second = annotate.prompt({ positive: [12, 10] });
    await waitFor(() => expect(canvas.dataset.prompts).toBe('2'));
    expect(annotate.fresh).toBe(false);
    expect(annotate.waiting.positive).toEqual([[12, 10]]);
    await waitFor(() => expect(at('assist-found').dataset.fresh).toBe('false'));
    expect((at('assist-accept') as HTMLButtonElement).disabled).toBe(true);
    await annotate.accept();
    expect(backend.data.callsTo('edit')).toEqual([]);
    answer();
    await second;
    await waitFor(() => expect(at('assist-found').dataset.fresh).toBe('true'));
    expect((at('assist-accept') as HTMLButtonElement).disabled).toBe(false);
    expect(annotate.suggestion?.prompts).toEqual({ positive: 2, negative: 0, corners: null });
  });

  it('corrects text and reviews with a note', async () => {
    await annotating();
    await click('annotation-a000012');
    await type('review-note', 'too large');
    await click('review-needs_correction');
    await waitFor(() => expect(edits()[0]).toEqual({ edit: 'review', sample: 's000001', annotations: ['a000012'], state: 'needs_correction', note: 'too large' }));
  });

  it('changes nothing in a locked partition', async () => {
    const sample = backend.data.answers.sample!;
    sample.partition = 'test';
    const canvas = await annotating();
    await drag(canvas, [[4, 6], [9, 9]]);
    await fireEvent.keyDown(canvas, { key: 'Delete' });
    expect(edits()).toEqual([]);
    expect(at('tool-shapes')).toHaveProperty('disabled', true);
    expect(at('tool-brush')).toHaveProperty('disabled', true);
  });
});

describe('stopping long work', () => {
  it('says at once that it was asked to stop, and forgets it with the work', async () => {
    await opened();
    let end: () => void = () => undefined;
    backend.data.cancel = (() => new Promise(() => undefined)) as typeof backend.data.cancel;
    const work = model.data.work('Looking', () => new Promise<void>((done) => (end = done)));
    const button = await screen.findByTestId('data-cancel');
    await fireEvent.click(button);
    expect(button.textContent).toContain('Stopping');
    expect(model.data.busy).not.toBeNull();
    end();
    await work;
    expect(model.data.stopping).toBeNull();
    expect(screen.queryByTestId('data-cancel')).toBeNull();
  });
});

describe('pictures of samples', () => {
  it('does not show one picture for all samples whose checksum is not known', async () => {
    await opened();
    const asked: string[] = [];
    let made = 0;
    vi.spyOn(URL, 'createObjectURL').mockImplementation(() => `blob:${++made}`);
    backend.data.thumbnail = ((_path: string, _version: string | null, sample: string) => {
      asked.push(sample);
      return Promise.resolve(new ArrayBuffer(8));
    }) as typeof backend.data.thumbnail;
    const first = await model.data.thumbnail('s1', '');
    const second = await model.data.thumbnail('s2', '');
    expect(first).not.toBe(second);
    expect(await model.data.thumbnail('s1', '')).toBe(first);
    expect(asked.filter((s) => s === 's1' || s === 's2')).toEqual(['s1', 's2']);
  });

  it('makes what is looked at now first, and not what has gone out of sight', async () => {
    await opened();
    const asked: string[] = [];
    const answer: (() => void)[] = [];
    backend.data.thumbnail = ((_path: string, _version: string | null, sample: string) => {
      asked.push(sample);
      return new Promise<ArrayBuffer>((done) => answer.push(() => done(new ArrayBuffer(8))));
    }) as typeof backend.data.thumbnail;
    // What the list itself still waits for is answered before this begins.
    await waitFor(() => { for (const go of answer.splice(0)) go(); expect(asked.length).toBeGreaterThan(0); });
    await new Promise((done) => setTimeout(done, 50));
    for (const go of answer.splice(0)) go();
    await new Promise((done) => setTimeout(done, 20));
    const seen = new Set(['a', 'b', 'c', 'd', 'late', 'now']);
    asked.length = 0;
    const pictures = ['a', 'b', 'c', 'd', 'gone', 'late', 'gone too', 'now'].map((s) => model.data.thumbnail(s, `sum-${s}`, () => seen.has(s)));
    await waitFor(() => expect(asked).toEqual(['a', 'b', 'c', 'd']));
    for (let i = 0; i < 6; i++) {
      await waitFor(() => expect(answer.length).toBeGreaterThan(i));
      answer[i]!();
    }
    expect(await Promise.all(pictures)).toHaveLength(8);
    expect(asked).toEqual(['a', 'b', 'c', 'd', 'now', 'late']);
    expect(await pictures[4]).toBeNull();
  });
});

describe('classes, partitions and files', () => {
  it('shows what an import would do before it does it', async () => {
    await opened('setup');
    await click('import-folder');
    await waitFor(() => expect(at('import-do')).toHaveProperty('disabled', true));
    await click('import-preview');
    await waitFor(() => expect(text('import-report')).toContain('Preview: 6 samples'));
    expect(backend.data.callsTo('import')).toEqual([]);
    await click('import-do');
    await waitFor(() => expect(at('import-report').dataset.done).toBe('true'));
    expect(last(backend.data.callsTo('import'))).toMatchObject({ source: backend.folderPath, duplicates: 'skip' });
  });

  it('imports only what was shown: a changed setting asks to look again', async () => {
    await opened('setup');
    await click('import-folder');
    await click('import-preview');
    await waitFor(() => expect(at('import-do')).toHaveProperty('disabled', false));
    await fireEvent.click(at('import-confirmed'));
    await waitFor(() => expect(at('import-do')).toHaveProperty('disabled', true));
    expect(text('import-report')).toContain('Settings have changed');
    await click('import-preview');
    await waitFor(() => expect(at('import-do')).toHaveProperty('disabled', false));
  });

  it('keeps the identifier of a class that is renamed', async () => {
    await opened('setup');
    await click('setup-classes');
    await click('class-row-dirt');
    await choose('class-name', 'Contamination');
    await waitFor(() => expect(edits()).toHaveLength(1));
    const schema = edits()[0]!.schema as { classes: { id: string; name: string }[] };
    expect(schema.classes.find((c) => c.id === 'dirt')?.name).toBe('Contamination');
    expect(schema.classes).toHaveLength(5);
  });

  const schemaOf = (n: number) => (edits()[n] as unknown as { schema: { classes: ClassDefinition[] }; migrate: object }).schema.classes;

  it('asks a class only for what its type has, and writes what is structured as data', async () => {
    await opened('setup');
    await click('setup-classes');
    const label = model.data.overview!.header.schema.classes.find((c) => c.role === 'label')!;
    await click(`class-row-${label.id}`);
    expect(screen.queryByRole('group', { name: 'Geometry' })).toBeNull();
    expect(screen.queryByTestId('class-landmarks')).toBeNull();
    expect(at('class-acceptance')).toBeTruthy();
    await click('class-row-dirt');
    expect(screen.queryByTestId('class-acceptance')).toBeNull();
    expect(at('class-landmarks')).toBeTruthy();
    // An attribute that is one of several values.
    await type('attribute-new', 'Severity');
    await choose('attribute-kind', 'choice');
    expect(at('attribute-add')).toHaveProperty('disabled', true);
    await fireEvent.input(at('attribute-new-values'), { target: { value: 'light, heavy' } });
    await fireEvent.keyDown(at('attribute-new-values'), { key: 'Enter' });
    await click('attribute-add');
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(schemaOf(0).find((c) => c.id === 'dirt')!.attributes?.at(-1)).toEqual({ id: 'severity', name: 'Severity', kind: 'choice', allowed: ['light', 'heavy'] });
    // A rule says itself in the heading of the folded part.
    const least = screen.getByRole('spinbutton', { name: 'Count per sample, minimum' });
    await fireEvent.input(least, { target: { value: '2' } });
    await fireEvent.blur(least);
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(schemaOf(1).find((c) => c.id === 'dirt')!.minimum_count).toBe(2);
  });

  it('asks what becomes of the annotations of a class that is deleted', async () => {
    await opened('setup');
    await click('setup-classes');
    await click('class-row-dirt');
    await click('class-remove');
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(edits()).toHaveLength(0);
    await click('class-remove');
    await fireEvent.click(at('class-reassign'));
    const to = (at('class-reassign-to') as HTMLSelectElement).value;
    await click('class-delete-yes');
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(schemaOf(0).some((c) => c.id === 'dirt')).toBe(false);
    expect((edits()[0] as unknown as { migrate: object }).migrate).toEqual({ dirt: { do: 'become', class: to } });
  });

  it('locks and unlocks only with a reason', async () => {
    await opened('setup');
    await click('setup-partitions');
    expect(at('partition-test').dataset.locked).toBe('true');
    await click('partition-lock-test');
    expect(at('partition-lock-do')).toHaveProperty('disabled', true);
    await type('partition-reason', 'wrong label');
    await click('partition-lock-do');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'lock_partition', partition: 'test', locked: false, reason: 'wrong label' }]));
  });

  it('says what was not looked at for leakage', async () => {
    await opened('setup');
    await click('setup-partitions');
    await click('leakage-do');
    await waitFor(() => expect(text('leakage-not')).toContain('do not say which part they show'));
  });

  it('offers training data only of a frozen version', async () => {
    await opened('setup');
    await click('setup-export');
    expect(at('training-needs-version')).toBeTruthy();
    expect(at('training-do')).toHaveProperty('disabled', true);
  });
});

describe('a sample to compare with', () => {
  it('is found by its name and shown at once', async () => {
    await opened('annotate');
    const field = at('beside-id') as HTMLInputElement;
    field.value = 'plate_1';
    await fireEvent.input(field);
    await waitFor(() => expect(last(backend.data.callsTo('page'))).toMatchObject({ query: { condition: { is: 'text', contains: 'plate_1' } } }));
    const option = await screen.findByRole('option', { name: /plate_1/ });
    await fireEvent.click(option);
    await waitFor(() => expect(model.data.annotate.beside?.id).toBe(field.value));
    await click('beside-close');
    expect(model.data.annotate.beside).toBeNull();
  });
});

describe('proposals', () => {
  it('are tried before they are stored', async () => {
    await opened('assist');
    backend.resourcePath = 'C:/sets/find.ovflow.json';
    await click('workflow-pick');
    await waitFor(() => expect(text('workflow-name')).toBe('Finder'));
    expect(at('propose-try')).toHaveProperty('disabled', true);
    await fireEvent.change(screen.getByLabelText('Target of blobs'), { target: { value: 'annotations' } });
    await click('propose-try');
    await waitFor(() => expect(text('proposal-counts')).toContain('5 annotations on 4 of 6 samples'));
    expect(backend.data.callsTo('propose')[0]).toMatchObject({ apply: false, workflow: { path: 'C:/sets/find.ovflow.json', setup: { inputs: { image: { from: 'image' } } } } });
    await click('propose-store');
    await waitFor(() => expect(last(backend.data.callsTo('propose'))).toMatchObject({ apply: true }));
  });
});

describe('proposals and quality are built as the samples are', () => {
  it('has the filter above, the ways at the left, what was found in the middle and the settings at the side', async () => {
    await opened('assist');
    expect(within(at('assist-filter')).getByTestId('data-filter')).toBeTruthy();
    expect(text('assist-scope')).toContain('6 samples');
    expect(text('assist-empty')).toContain('not ground truth');
    expect(text('assist-way-generate')).toContain('No workflow');
    // One way at a time: its settings at the side.
    expect(at('assist-generate')).toBeTruthy();
    expect(screen.queryByTestId('review-many')).toBeNull();
    await click('assist-way-review');
    expect(at('review-many')).toBeTruthy();
    expect(screen.queryByTestId('assist-generate')).toBeNull();
    expect(at('assist-way-review').getAttribute('aria-current')).toBe('true');
    // The filter of the samples is the filter of the proposals.
    await type('data-search', 'plate');
    await waitFor(() => expect(model.data.search).toBe('plate'));

    // A preview stands in the middle, with what to do with it.
    await click('assist-way-generate');
    backend.resourcePath = 'C:/sets/find.ovflow.json';
    await click('workflow-pick');
    await waitFor(() => expect(text('assist-way-generate')).toContain('Finder'));
    await fireEvent.change(screen.getByLabelText('Target of blobs'), { target: { value: 'annotations' } });
    await click('propose-try');
    await waitFor(() => expect(within(at('assist-found-list')).getByTestId('proposal-counts')).toBeTruthy());
    expect(screen.queryByTestId('assist-empty')).toBeNull();
    expect(within(at('assist-found-list')).getByTestId('propose-store')).toBeTruthy();
  });

  it('lists each analysis with what it found, and keeps its settings at the side', async () => {
    await opened('quality');
    expect(within(at('quality-filter')).getByTestId('data-filter')).toBeTruthy();
    expect(text('quality-status-check')).toBe('Not run');
    expect(text('quality-empty')).toContain('Not run yet');
    // The checks need no settings: nothing at the side.
    expect(screen.queryByTestId('quality-settings')).toBeNull();
    await click('quality-run');
    await waitFor(() => expect(text('check-counts')).toContain('of 6 samples'));
    expect(text('quality-status-check')).not.toBe('Not run');
    expect(screen.queryByTestId('quality-empty')).toBeNull();
    await click('quality-agreement');
    expect(within(at('quality-settings')).getByTestId('agreement-first')).toBeTruthy();
    expect(at('quality-run')).toHaveProperty('disabled', true);
    await type('agreement-first', 'ann');
    await type('agreement-second', 'bob');
    expect(at('quality-run')).toHaveProperty('disabled', false);
    // The checks found before are still listed with what they found.
    expect(text('quality-status-check')).not.toBe('Not run');
  });
});

describe('quality', () => {
  it('shows what checks find, or that they find nothing', async () => {
    await opened('quality');
    await click('quality-run');
    await waitFor(() => expect(text('check-counts')).toContain('of 6 samples'));
    await click('quality-duplicates');
    await click('quality-run');
    await waitFor(() => expect(backend.data.callsTo('duplicates')[0]).toMatchObject({ near: {} }));
  });
});

describe('from what was found to its samples', () => {
  it('and back: the report is there, and what was filtered', async () => {
    await opened('quality');
    const filtered = [{ is: 'partition', partition: 'test' }] as never;
    await model.data.filter(filtered);
    await click('quality-run');
    await waitFor(() => expect(at('check-counts')).toBeTruthy());
    await model.data.lead(['s000001']);
    await waitFor(() => expect(at('data-total')).toBeTruthy());
    expect(model.data.conditions).toEqual([{ is: 'listed', samples: ['s000001'] }]);
    await click('data-back');
    await waitFor(() => expect(at('check-counts')).toBeTruthy());
    expect(model.data.conditions).toEqual(filtered);
    expect(model.data.before).toBeNull();
    expect(screen.queryByTestId('quality-earlier')).toBeNull();
  });

  it('is filtered and sorted as it was when it is opened again, and a filter that means nothing any more is given up', async () => {
    await opened();
    const filtered = [{ is: 'partition', partition: 'test' }] as never;
    await model.data.filter(filtered);
    await model.data.order([{ by: 'name' }]);
    model.data.close();
    await model.data.openAt('C:/sets/plates');
    expect([model.data.conditions, model.data.sort, model.data.tab]).toEqual([filtered, [{ by: 'name' }], 'samples']);
    model.data.close();
    backend.data.failures.set('page', { kind: 'unknown-partition', message: 'there is no “test”' });
    await model.data.openAt('C:/sets/plates');
    expect([model.data.conditions, model.data.sort, model.data.error]).toEqual([[], [], null]);
    // Another dataset has nothing of it.
    expect(JSON.parse(localStorage.getItem('openvision.datasets.places')!).value[0][0]).toBe('C:/sets/plates');
  });

  it('a class is still the one looked at after its samples were', async () => {
    await opened('setup');
    await click('setup-classes');
    const id = model.data.overview!.header.schema.classes[0]!.id;
    await click(`class-row-${id}`);
    await click('class-samples');
    expect(model.data.conditions).toEqual([{ is: 'annotations', filter: { class: id } }]);
    await waitFor(() => expect(model.data.before).not.toBeNull());
    await click('data-back');
    await waitFor(() => expect(at('class-form').textContent).toContain(id));
  });

  it('a second long work is not refused in silence', async () => {
    await opened();
    let end = () => {};
    const first = model.data.work('Checking', () => new Promise<void>((done) => (end = done)));
    expect(await model.data.work('Comparing images', async () => 1)).toBeNull();
    expect(text('data-notice')).toContain('“Checking” is still going on');
    end();
    await first;
  });
});

describe('where nothing is yet', () => {
  const without = (change: (o: Record<string, unknown>) => void) => {
    const overview = JSON.parse(JSON.stringify(backend.data.answers.overview)) as Record<string, unknown>;
    change(overview);
    backend.data.answers.overview = overview as never;
  };

  it('leads to making a version, which an evaluation needs', async () => {
    without((o) => (o.versions = []));
    backend.data.answers.studies = { ...backend.data.answers.studies!, studies: [] };
    await opened('evaluate');
    await waitFor(() => expect(at('evaluate-none')).toBeTruthy());
    expect(screen.queryByTestId('data-freeze-message')).toBeNull();
    await click('evaluate-none-next');
    expect(at('data-freeze-message')).toBeTruthy();
  });

  it('leads from a picture to annotate, where there is none, to importing some', async () => {
    without((o) => (o.samples = 0));
    await opened('annotate');
    await click('annotate-none-next');
    expect(at('setup-import').getAttribute('aria-current')).toBe('true');
  });
});

describe('evaluation', () => {
  async function study(): Promise<void> {
    await opened('evaluate');
    await waitFor(() => expect(at('study-e0001')).toBeTruthy());
    await click('study-e0001');
    await waitFor(() => expect(at('study')).toBeTruthy());
  }

  it('shows numbers with what they are of, and undefined ones as such', async () => {
    const level = backend.data.answers.study!.summary!.levels[0]!;
    const precision = level.metrics.find((m) => m.id === 'objects.precision')!;
    precision.value = { undefined: 'no-predictions' };
    await study();
    const table = text('study-metrics-table');
    expect(table).toContain('5 / 6');
    expect(table).toContain('undefined (no predictions)');
    // The workflow looks for things, not for areas: nothing is said of them.
    expect(level.metrics.some((m) => m.id.startsWith('areas.'))).toBe(false);
    expect(within(at('study-gates')).getByText('Failed').dataset.verdict).toBe('fail');
  });

  it('shows a result with what is known and what was found', async () => {
    await study();
    await click('study-tab-results');
    await waitFor(() => expect(text('results-total')).toBe('6 results'));
    await click('result-s000001');
    await waitFor(() => expect(text('result-detail')).toContain('1 detected, 1 missed'));
    expect(last(backend.data.shown)?.of).toEqual({ of: 'result', study: 'e0001', sample: 's000001', level: 0 });
    await choose('results-filter', 'missed');
    await waitFor(() => expect(last(backend.data.callsTo('results'))).toMatchObject({ request: { filters: [{ is: 'missed' }], offset: 0 } }));
  });

  it('leads from a number to the results it is made of', async () => {
    await study();
    const level = backend.data.answers.study!.summary!.levels[0]!;
    expect(level.metrics.some((m) => m.id === 'objects.recall')).toBe(true);
    await click('metric-results-objects.recall');
    await waitFor(() => expect(last(backend.data.callsTo('results'))).toMatchObject({ request: { filters: [{ is: 'missed' }] } }));
    expect(text('results-only')).toBe('missed detection');
    await click('study-tab-summary');
    // A number per class cannot be said exactly by one filter: nothing is offered.
    expect(screen.queryByTestId('metric-results-labels.recall.bad')).toBeNull();
  });

  it('leads from a result to the annotations of all that are listed, and back to the result', async () => {
    await study();
    await click('study-tab-results');
    await waitFor(() => expect(at('result-s000001')).toBeTruthy());
    await choose('results-filter', 'missed');
    await click('result-s000001');
    await waitFor(() => expect(at('result-annotate')).toBeTruthy());
    const listed = model.data.evaluate.page!.results.map((r) => r.sample);
    await click('result-annotate');
    await waitFor(() => expect([model.data.tab, model.data.annotate.id]).toEqual(['annotate', 's000001']));
    expect(model.data.conditions).toEqual([{ is: 'listed', samples: listed }]);
    expect(text('data-back')).toBe('Evaluate · e0001');
    await click('data-back');
    await waitFor(() => expect(at('result-detail')).toBeTruthy());
    expect([model.data.evaluate.tab, model.data.evaluate.filters, model.data.conditions]).toEqual(['results', [{ is: 'missed' }], []]);
    // The same the other way, with the window's own way back.
    model.bench.way.go(-1);
    await waitFor(() => expect(model.data.tab).toBe('annotate'));
    await waitFor(() => expect(model.data.conditions).toEqual([{ is: 'listed', samples: listed }]));
  });

  it('leads from what went wrong to the choice of what to annotate next', async () => {
    await study();
    await click('study-tab-results');
    await choose('results-filter', 'missed');
    await waitFor(() => expect(at('results-choose')).toBeTruthy());
    await click('results-choose');
    await waitFor(() => expect(at('select-form')).toBeTruthy());
    expect((at('select-study') as HTMLSelectElement).value).toBe('e0001');
    await click('select-do');
    await waitFor(() => expect(backend.data.callsTo('select')[0]).toMatchObject({ hard: { study: 'e0001', results: [{ is: 'missed' }] } }));
  });

  it('goes through the results with the arrows', async () => {
    await study();
    await click('study-tab-results');
    await waitFor(() => expect(at('result-s000001')).toBeTruthy());
    await click('result-s000001');
    await waitFor(() => expect(last(backend.data.shown)?.of).toMatchObject({ sample: 's000001' }));
    await fireEvent.keyDown(at('results'), { key: 'ArrowDown' });
    await waitFor(() => expect(last(backend.data.shown)?.of).toMatchObject({ sample: 's000002' }));
  });

  it('moves the threshold from one that was looked at to the next', async () => {
    await study();
    await click('study-tab-thresholds');
    await waitFor(() => expect(screen.getAllByTestId('plot-cut').length).toBeGreaterThan(0));
    const points = backend.data.answers.thresholds!.points;
    const value = () => Number((at('threshold-value') as HTMLInputElement).value);
    await type('threshold-value', String(points[0]!.threshold));
    await fireEvent.keyDown(screen.getAllByTestId('plot-cut')[0]!, { key: 'ArrowRight' });
    expect(value()).toBe(points[1]!.threshold);
    expect(edits()).toEqual([]);
  });

  it('does not call a difference shown when it is not', async () => {
    await study();
    await click('study-tab-compare');
    await choose('compare-with', 'e0002');
    await click('compare-studies');
    await waitFor(() => expect(text('study-comparison')).toContain('No difference shown'));
  });

  it('records a threshold only with a reason', async () => {
    await study();
    await click('study-tab-thresholds');
    await waitFor(() => expect(at('threshold-value')).toBeTruthy());
    await type('threshold-value', '1');
    expect(at('threshold-choose')).toHaveProperty('disabled', true);
  });

  it('asks for a frozen version and something to evaluate', async () => {
    await opened('evaluate');
    await click('study-new');
    await type('study-name', 'Finder');
    expect(at('study-start')).toHaveProperty('disabled', true);
    await choose('study-version', 'v0001');
    await choose('study-partition', 'test');
    await model.data.evaluate.choice.load('C:/sets/find.ovflow.json');
    await type('study-score', 'count');
    await click('gate-add');
    await type('gate-maximum', '0.05');
    await waitFor(() => expect(at('study-start')).toHaveProperty('disabled', false));
    backend.data.answers.create_study = backend.data.answers.study!;
    backend.data.answers.run_study = backend.data.answers.study!;
    await click('study-start');
    await waitFor(() => expect(backend.data.callsTo('create_study')).toHaveLength(1));
    expect(backend.data.callsTo('create_study')[0]).toMatchObject({
      definition: {
        name: 'Finder',
        version: 'v0001',
        query: { condition: { is: 'partition', partition: 'test' } },
        predictions: { from: 'workflow', read: { score: { output: 'count' } } },
        gates: [{ metric: 'acceptance.false_acceptance', maximum: 0.05, basis: 'estimate' }],
      },
    });
    await waitFor(() => expect(backend.data.callsTo('run_study')).toHaveLength(1));
  });

  it('analyses readings from a table', async () => {
    await opened('evaluate');
    await click('study-table');
    await type('measure-csv', 'part,operator,trial,measured\n1,A,1,10.02');
    await click('measure-run');
    await waitFor(() => expect(text('gauge-components')).toContain('repeatability'));
    expect(backend.data.callsTo('analyze_measurements')[0]).toMatchObject({ quantity: 'width', unit: 'mm', analysis: { gauge: { factor: 'operator', layout: 'crossed' } } });
  });
});
