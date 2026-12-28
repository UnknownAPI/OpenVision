// The way through the Dataset Studio: Set up, Label and Check, and every
// option of them where Appendix A of the specification puts it
// (docs/specifications/m9.4-live-workflow-and-dataset.md, criteria 79 to 90).
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Answers } from '$lib/bindings/data/Answers';
import type { Row } from '$lib/bindings/data/Row';
import { FakeBackend } from '../../test/fake-backend';
import { allCommands, can } from '$lib/shell/commands';
import { AppModel } from '$lib/state/app.svelte';
import DatasetStudio from './DatasetStudio.svelte';
import { GROUPS, OPTIONS, optionsIn, type GroupId } from './options';

let backend: FakeBackend;
let model: AppModel;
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
const press = (key: string) => fireEvent.keyDown(document.body, { key });
const edits = () => backend.data.callsTo('edit').map((r) => (r as { edit: Record<string, unknown> }).edit);
const rows = () => backend.data.answers.page!.rows;

async function opened(tab?: string): Promise<void> {
  await model.data.enter();
  await model.data.openAt('C:/sets/plates');
  render(DatasetStudio, { model });
  if (tab) await click(`data-tab-${tab}`);
}
/** Takes away what is known of the samples from the third on. */
function unlabelled(from = 2): void {
  for (const row of rows().slice(from)) row.annotations = [];
}
/** The service says a label was given, as it does. */
function carriesOut(): void {
  const ask = backend.data.ask.bind(backend.data);
  vi.spyOn(backend.data, 'ask').mockImplementation(async (path, version, request, by, ...rest) => {
    const edit = (request as { edit?: { edit: string; samples: string[]; class: string; present: boolean } }).edit;
    if (request.op === 'edit' && edit?.edit === 'label')
      for (const row of rows() as Row[]) if (edit.samples.includes(row.id)) row.annotations = edit.present ? [{ class: edit.class, source: 'human', state: 'in_progress', truth: true } as never] : [];
    return ask(path, version, request, by, ...(rest as []));
  });
}
const suggest = (n: number, cls: string, score = 0.875) => (rows()[n]!.annotations = [{ class: cls, source: 'propagation', state: 'proposed', truth: false, score } as never]);

describe('the tabs', () => {
  it('are the work in its order, with samples and the editor beside them', async () => {
    await opened();
    expect(within(screen.getByRole('tablist', { name: 'Dataset' })).getAllByRole('tab').map((t) => t.dataset.testid)).toEqual(['setup', 'label', 'check', 'train', 'evaluate'].map((t) => `data-tab-${t}`));
    expect(screen.queryByText('Proposals')).toBeNull();
    for (const [tab, there] of [['samples', 'data-filter'], ['annotate', 'annotate-sample']] as const) {
      await click(`data-tab-${tab}`);
      await waitFor(() => expect(at(there)).toBeTruthy());
    }
  });

  it('open on Set up while nothing can be labelled, and Label says why and leads there', async () => {
    backend.data.answers.overview!.samples = 0;
    await opened();
    expect(at('data-setup')).toBeTruthy();
    expect(text('data-waits-setup')).toBe('1');
    await click('data-tab-label');
    expect(text('label-wants')).toContain('There is no picture to label yet');
    await click('label-to-setup');
    expect(at('data-setup')).toBeTruthy();
  });
});

describe('Set up', () => {
  it('says of each step that it is done or what is missing', async () => {
    const { overview } = backend.data.answers;
    overview!.header.schema.classes = [];
    await opened();
    expect([at('step-pictures').dataset.done, at('step-classes').dataset.done]).toEqual(['true', 'false']);
    expect(text('step-pictures-says')).toBe('6 pictures');
    expect(text('step-classes-says')).toBe('no class yet');
    expect(screen.queryByTestId('to-label')).toBeNull();
    // The first class that is a label makes the dataset one of one label per sample.
    await fireEvent.input(at('class-new'), { target: { value: 'Good part' } });
    await click('class-add');
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect(edits()[0]!.schema).toMatchObject({ single_label: true, classes: [{ id: 'good-part', name: 'Good part', role: 'label' }] });
  });

  it('says in one press whether a part of a class is accepted', async () => {
    await opened('setup');
    expect(at('class-accepts-bad').getAttribute('aria-checked')).toBe('false');
    await click('class-accepts-bad');
    await waitFor(() => expect(edits()).toHaveLength(1));
    expect((edits()[0]!.schema as { classes: { id: string; acceptance?: string }[] }).classes.find((c) => c.id === 'bad')?.acceptance).toBe('accept');
  });

  it('shows how it would divide before it does', async () => {
    const test = backend.data.answers.overview!.header.partitions.find((p) => p.id === 'test')!;
    test.locked = false;
    backend.data.answers.preview_split!.report = { ...backend.data.answers.preview_split!.report, counts: { train: 5, test: 1 }, strata: { bad: { train: 3, test: 1 }, good: { train: 2 } } };
    backend.data.answers.split = { ...backend.data.answers.preview_split!, applied: { revision: 1, summary: '', samples: [], annotations: [] } } as unknown as Answers['split'];
    await opened('setup');
    await waitFor(() => expect(text('divide-lanes')).toContain('1 of 4 kept'));
    await click('keep-25');
    await waitFor(() => expect(backend.data.callsTo('preview_split').at(-1)).toMatchObject({ shares: expect.arrayContaining([{ partition: 'test', share: 25 }]) }));
    expect(backend.data.callsTo('split')).toEqual([]);
    await waitFor(() => expect(at('divide-do')).toHaveProperty('disabled', false));
    await click('divide-do');
    await waitFor(() => expect(backend.data.callsTo('split')).toHaveLength(1));
  });

  it('says that nothing can be added to a locked test partition', async () => {
    await opened('setup');
    await waitFor(() => expect(text('step-divide')).toContain('The test partition is locked'));
  });
});

describe('Label', () => {
  it('labels with a key, and the next without a label comes by itself', async () => {
    unlabelled();
    carriesOut();
    await opened();
    await waitFor(() => expect(at('label-one').dataset.sample).toBe('s000001'));
    await press('ArrowRight');
    await press('ArrowRight');
    expect(at('label-one').dataset.sample).toBe('s000003');
    await press('2');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'label', samples: ['s000003'], class: 'bad', present: true }]));
    await waitFor(() => expect(at('label-one').dataset.sample).toBe('s000004'));
    // The same key on one that has the label takes it off, and stays there.
    await press('ArrowLeft');
    await waitFor(() => expect(at('say-bad').getAttribute('aria-pressed')).toBe('true'));
    await press('2');
    await waitFor(() => expect(edits()[1]).toEqual({ edit: 'label', samples: ['s000003'], class: 'bad', present: false }));
    expect(at('label-one').dataset.sample).toBe('s000003');
  });

  it('labels several at once, as one change', async () => {
    await opened();
    const all = await screen.findAllByTestId('data-sample');
    await fireEvent.click(all[1]!);
    await fireEvent.click(all[3]!, { shiftKey: true });
    expect(text('data-selected')).toBe('3 selected');
    await press('1');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'label', samples: ['s000002', 's000003', 's000004'], class: 'good', present: true }]));
  });

  it('keeps its keys to the pictures: a field has its own', async () => {
    await opened();
    await click('options-shown');
    await fireEvent.click(at('option-filter').querySelector('button')!);
    await fireEvent.keyDown(within(at('option-filter')).getByPlaceholderText('Name, tag or text'), { key: '1' });
    expect(edits()).toEqual([]);
  });

  it('cannot change a locked partition or a frozen version, and says so', async () => {
    await opened();
    await fireEvent.click((await screen.findAllByTestId('data-sample'))[3]!);
    expect(text('label-one')).toContain('Its partition is locked');
    await press('1');
    expect(edits()).toEqual([]);
  });

  it('offers what can suggest, each with what it would suggest or why it cannot', async () => {
    unlabelled();
    await opened();
    await waitFor(() => expect(model.data.label.counts.bare).toBeDefined());
    await click('suggest');
    for (const id of ['workflow', 'file', 'alike']) expect(text(`source-${id}-says`)).not.toBe('');
    // Several classes could be what it finds: that is for a person to say.
    await waitFor(() => expect(text('source-workflow-says')).toBe('Choose what its outputs become'));
    expect(text('source-workflow')).toContain('as it was last saved');
    await waitFor(() => expect(text('source-alike-says')).toContain('without a label'));
    await click('source-workflow');
    await waitFor(() => expect(at('option-suggest-outputs').querySelector('button')!.getAttribute('aria-expanded')).toBe('true'));
  });

  it('says why the open workflow cannot suggest', async () => {
    await opened();
    backend.data.failures.set('workflow', { kind: 'invalid-file', message: 'it is not a workflow' });
    await click('suggest');
    await waitFor(() => expect(text('source-workflow-says')).toBe('it is not a workflow'));
    expect(at('source-workflow')).toHaveProperty('disabled', true);
  });

  it('shows what look-alikes suggest before it is stored', async () => {
    unlabelled();
    backend.data.answers.propose_alike = { ...backend.data.answers.propose! };
    await opened();
    await waitFor(() => expect(model.data.label.counts['class:bad']).toBeDefined());
    await click('suggest');
    await click('source-alike');
    await waitFor(() => expect(text('label-preview')).toContain('Nothing is stored yet'));
    expect(backend.data.callsTo('propose_alike')).toMatchObject([{ apply: false, request: { query: {} } }]);
    await click('label-preview-store');
    await waitFor(() => expect(backend.data.callsTo('propose_alike')).toHaveLength(2));
    expect(backend.data.callsTo('propose_alike')[1]).toMatchObject({ apply: true });
  });

  it('takes and strikes one by a key, and the rest is accepted as one step', async () => {
    unlabelled();
    suggest(2, 'bad');
    suggest(3, 'good');
    delete rows()[3]!.partition;
    await opened();
    await waitFor(() => expect(text('suggested-s000003')).toBe('Bad 88 %'));
    await fireEvent.click((await screen.findAllByTestId('data-sample'))[2]!);
    expect(text('label-says')).toContain('Suggested by look-alikes');
    await press('a');
    await waitFor(() => expect(edits()).toEqual([{ edit: 'label', samples: ['s000003'], class: 'bad', present: true }]));
    await click('strike-s000004');
    await waitFor(() => expect(edits()[1]).toEqual({ edit: 'review_proposals', samples: ['s000004'], class: 'good', state: 'rejected' }));
    await waitFor(() => expect(at('label-accept-rest')).toBeTruthy());
    await click('label-accept-rest');
    await waitFor(() => expect(edits()).toHaveLength(3));
    // Both classes in one change: one undo takes all of it back.
    expect(edits()[2]).toMatchObject({ edit: 'batch', edits: [{ edit: 'review_proposals', class: 'good', state: 'accepted' }, { edit: 'review_proposals', class: 'bad', state: 'accepted' }] });
  });
});

describe('Check', () => {
  it('fills itself, the gravest first, and lists what it did not find', async () => {
    const { check } = backend.data.answers;
    Object.assign(check!, { errors: 1, warnings: 1, findings: [{ code: 'undecided-proposal', level: 'warning', message: 'a suggestion waits', samples: ['s000001'] }, { code: 'outside-image', level: 'error', message: 'it lies outside', samples: ['s000002'] }] });
    await opened('check');
    await waitFor(() => expect(text('check-health')).toMatch(/things to look at/));
    const cards = [...at('data-check').querySelectorAll<HTMLElement>('[data-testid^="finding-"][data-level]')];
    expect(cards[0]!.dataset.testid).toBe('finding-check-outside-image');
    // The tab counts what the report lists.
    const grave = cards.filter((c) => c.dataset.level !== 'info').length;
    expect(text('check-health')).toContain(`${grave} things to look at`);
    expect(text('data-waits-check')).toBe(String(grave));
    expect(cards.map((c) => c.dataset.level)).toEqual([...cards.map((c) => c.dataset.level)].sort((a, b) => ['error', 'warning', 'info'].indexOf(a!) - ['error', 'warning', 'info'].indexOf(b!)));
    expect(within(cards[0]!).getAllByTestId('finding-sample')).toHaveLength(1);
    await waitFor(() => expect(text('check-clear')).toContain('identical images in two partitions'.replace(/^./, (c) => c.toUpperCase())));
    expect(text('check-needs')).toContain('it needs two annotators');
    expect(edits()).toEqual([]);
    // A fix leads to where it is put right.
    await click('fix-check-undecided-proposal');
    await waitFor(() => expect(model.data.conditions).toEqual([{ is: 'annotations', filter: { state: 'proposed' } }]));
    expect(model.data.tab).toBe('label');
  });

  it('goes on when one check cannot be made, and says why', async () => {
    backend.data.failures.set('duplicates', { kind: 'missing-image', message: 'a file is gone' });
    await opened('check');
    await waitFor(() => expect(text('check-needs')).toContain('Duplicates: a file is gone'));
    await waitFor(() => expect(backend.data.callsTo('explore')).toHaveLength(1));
    expect(model.data.error).toBeNull();
    // It is not tried again by itself, only when a person asks.
    await waitFor(() => expect(model.data.busy).toBeNull());
    await new Promise((done) => setTimeout(done, 50));
    expect(backend.data.callsTo('duplicates')).toHaveLength(1);
    await click('check-again');
    await waitFor(() => expect(backend.data.callsTo('duplicates')).toHaveLength(2));
  });

  it('runs what needs names only when it has them', async () => {
    await opened('check');
    await waitFor(() => expect(model.data.busy).toBeNull());
    await click('options-check');
    expect(text('set-check-agreement')).toBe('Not run: it needs two names');
    await fireEvent.click(at('option-check-agreement').querySelector('button')!);
    expect(at('quality-run')).toHaveProperty('disabled', true);
    for (const [id, value] of [['agreement-first', 'ann'], ['agreement-second', 'bob']] as const) await fireEvent.input(at(id), { target: { value } });
    expect(at('quality-run')).toHaveProperty('disabled', false);
    expect(text('set-check-agreement')).toBe('ann and bob');
  });
});

describe('every option', () => {
  /** Appendix A, O1 to O38, in the tabs Set up, Label and Check. */
  const APPENDIX: Record<GroupId, string> = {
    pictures: 'O1 O2 O3',
    class: 'O4 O5 O6 O7 O8 O9',
    divide: 'O12 O13 O14',
    dataset: 'O10 O11 O15 O16 O17 O18',
    shown: 'O19 O20',
    suggest: 'O21 O22 O23 O24 O25 O26 O27 O30',
    many: 'O29 O28',
    check: 'O31 O32 O33 O34 O35 O36 O37 O38',
  };

  it('of the appendix is there, in its group', () => {
    expect(Object.fromEntries((Object.keys(GROUPS) as GroupId[]).map((g) => [g, optionsIn(g).map((o) => o.code).join(' ')]))).toEqual(APPENDIX);
    expect(new Set(OPTIONS.map((o) => o.code)).size).toBe(38);
  });

  it('is reached in its tab, says what is set, and opens in place, one at a time', async () => {
    await opened();
    for (const [group, { tab }] of Object.entries(GROUPS)) {
      await click(`data-tab-${tab}`);
      if (at(`options-${group}`).getAttribute('aria-expanded') === 'false') await click(`options-${group}`);
      for (const o of optionsIn(group as GroupId)) {
        expect(text(`set-${o.id}`), `${o.code} says what is set`).not.toBe('');
        const row = at(`option-${o.id}`).querySelector('button')!;
        await fireEvent.click(row);
        expect(row.getAttribute('aria-expanded'), o.code).toBe('true');
        // It has a form or says why there is none.
        expect(at(`option-${o.id}`).children[1]!.children[0]!.textContent!.trim() + at(`option-${o.id}`).querySelectorAll('input, select, button').length, o.code).not.toBe('1');
        expect(document.querySelectorAll('[data-testid^="option-"] > div > button[aria-expanded="true"]')).toHaveLength(1);
      }
    }
  });

  it('closes with Escape and leaves the focus on its row', async () => {
    await opened('setup');
    await click('options-divide');
    const row = at('option-split').querySelector('button')!;
    await fireEvent.click(row);
    await fireEvent.keyDown(within(at('option-split')).getAllByRole('button')[1]!, { key: 'Escape' });
    expect(row.getAttribute('aria-expanded')).toBe('false');
    expect(document.activeElement).toBe(row);
    expect(at('options-divide').getAttribute('aria-expanded')).toBe('true');
  });

  it('says that it is not as it started, on its row and its group, and goes back with one press', async () => {
    await opened('setup');
    await click('options-divide');
    expect(screen.queryByTestId('differs-divide')).toBeNull();
    model.data.forms.split.set.now.seed = 7;
    await waitFor(() => expect(text('differs-divide')).toBe('1 changed'));
    expect(text('set-split')).toContain('seed 7');
    await click('reset-split');
    expect(text('set-split')).toBe('Stratified · by class · seed 1');
    expect(screen.queryByTestId('differs-divide')).toBeNull();
  });

  it('is found by any of its words, and opened where it lives', async () => {
    await opened();
    const found = (word: string) => allCommands(model.bench).filter((c) => c.id.startsWith('dataset.option.') && `${c.name} ${c.also}`.toLowerCase().includes(word.toLowerCase()));
    expect(found('seed').map((c) => c.id)).toEqual(['dataset.option.split']);
    expect(found('IoU').map((c) => c.id)).toEqual(['dataset.option.class-rules']);
    expect(allCommands(model.bench).filter((c) => c.id.startsWith('dataset.option.') && can(model.bench, c))).toHaveLength(OPTIONS.length);
    await found('kappa')[0]!.run(model.bench);
    await waitFor(() => expect(at('option-check-agreement').querySelector('button')!.getAttribute('aria-expanded')).toBe('true'));
    await waitFor(() => expect(document.activeElement).toBe(at('option-check-agreement').querySelector('button')));
  });
});
