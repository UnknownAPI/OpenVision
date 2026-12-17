// Trying values (docs/experiments.md): a person sees what other values
// would do while the workflow stays as it is, and keeps them as one change.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { PreviewRequest } from '$lib/bindings/PreviewRequest';
import type { PreviewView } from '$lib/bindings/PreviewView';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { extent, SETTLE_MS } from '$lib/state/trying.svelte';
import { FakeBackend } from '../../test/fake-backend';
import Inspector from './Inspector.svelte';

beforeAll(registerBuiltins);
let backend: FakeBackend;
let model: AppModel;
let asked: PreviewRequest[];
let sequence: number;

function answer(request: PreviewRequest): PreviewView {
  const run = backend.nextRun;
  return {
    sequence: ++sequence,
    revision: request.revision,
    level: request.level,
    content_hash: 'sha256:0',
    temporary: [],
    authoritative: false,
    report: run.report,
    node_outputs: run.node_outputs,
    ran: 1,
    reused: 1,
    latency_ns: 1000,
    ...(request.level === 'approximate' ? { reduction: { input: 'image', factor: 4, node_lengths: [] } } : {}),
  } as unknown as PreviewView;
}

beforeEach(async () => {
  backend = new FakeBackend();
  asked = [];
  sequence = 0;
  backend.onPreview = (request) => {
    asked.push(request);
    return answer(request);
  };
  model = new AppModel(backend);
  await model.init();
  model.focusNode('threshold');
  render(Inspector, { model });
});

const rest = () => new Promise((resolve) => setTimeout(resolve, SETTLE_MS + 60));
const levels = () => asked.map((r) => r.level);

describe('trying values', () => {
  it('shows a quick look, then the exact result, and leaves the document alone', async () => {
    const before = model.doc;
    await fireEvent.click(screen.getByTestId('try-values'));
    model.trying.set('threshold', 90);
    await rest();
    expect(levels()).toEqual(['approximate', 'exact']);
    expect(asked[1]).toMatchObject({ node: 'threshold', revision: before!.revision, changes: [{ op: 'set_binding', node: 'threshold', port: 'threshold', binding: { const: 90 } }] });
    expect(model.trying.shown?.level).toBe('exact');
    expect(model.doc).toBe(before);
    expect(backend.callsTo('applyEdits')).toEqual([]);
    expect(model.trying.valueOf('threshold', 'threshold')).toBe(90);
  });

  it('keeps what was tried as one change', async () => {
    await fireEvent.click(screen.getByTestId('try-values'));
    for (const v of [80, 85, 90]) model.trying.set('threshold', v);
    await waitFor(() => expect(screen.getByTestId('try-keep')).toHaveProperty('disabled', false));
    await fireEvent.click(screen.getByTestId('try-keep'));
    await waitFor(() => expect(model.trying.node).toBeNull());
    const edits = [...backend.callsTo('applyEdit'), ...backend.callsTo('applyEdits')];
    expect(edits).toHaveLength(1);
    expect(JSON.stringify(edits)).toContain('"const":90');
  });


  it('shows what it was and what it is, as the person switches', async () => {
    await model.runWorkflow();
    const last = model.run;
    backend.onPreview = (request) => {
      const view = answer(request);
      const changed = Object.fromEntries(Object.entries(view.node_outputs).filter(([node]) => node === 'count').map(([node, outputs]) => [node, outputs.map((o) => ({ ...o, value: 4321 }))]));
      return { ...view, node_outputs: changed };
    };
    model.focusNode('count');
    model.trying.begin('count');
    expect(model.trying.comparable).toBe(false);
    model.trying.look();
    await rest();
    expect(model.trying.comparable).toBe(true);
    const before = last!.node_outputs.count![0]!;
    expect(model.trying.was('count', before.port)?.value).toEqual(before.value);
    expect(model.outputsOf('count')[0]!.value).toBe(4321);
    expect((await screen.findByTestId(`was-${before.port}`)).textContent).toContain('before:');
    model.trying.before = true;
    expect(model.outputsOf('count')[0]!.value).toEqual(before.value);
    // One who goes on changing sees what that does.
    model.trying.look();
    expect(model.trying.before).toBe(false);
    model.trying.discard();
    expect(model.shownResults).toBe(last);
  });
  it('discards without a trace', async () => {
    await fireEvent.click(screen.getByTestId('try-values'));
    model.trying.set('threshold', 90);
    await rest();
    await fireEvent.click(screen.getByTestId('try-discard'));
    expect(model.trying.shown).toBeNull();
    expect(model.trying.valueOf('threshold', 'threshold')).not.toBe(90);
    expect([...backend.callsTo('applyEdit'), ...backend.callsTo('applyEdits')]).toEqual([]);
    expect(backend.callsTo('cancelPreview').length).toBeGreaterThan(0);
  });

  it('asks one question at a time and only the newest of those that wait', async () => {
    let release: (() => void) | null = null;
    backend.onPreview = (request) => {
      asked.push(request);
      return new Promise((resolve) => (release = () => resolve(answer(request))));
    };
    model.trying.begin('threshold');
    for (const v of [10, 20, 30, 40]) model.trying.set('threshold', v);
    await waitFor(() => expect(asked).toHaveLength(1));
    (release as unknown as () => void)();
    await waitFor(() => expect(asked).toHaveLength(2));
    expect(asked[1]!.changes).toEqual([{ op: 'set_binding', node: 'threshold', port: 'threshold', binding: { const: 40 } }]);
    (release as unknown as () => void)();
    await waitFor(() => expect(asked).toHaveLength(3));
    (release as unknown as () => void)();
    await waitFor(() => expect(model.trying.pending).toBe(false));
    // 20 and 30 were never computed.
    expect(levels()).toEqual(['approximate', 'approximate', 'exact']);
  });

  it('never shows an exact result for values that moved on', async () => {
    const waiting: (() => void)[] = [];
    backend.onPreview = (request) => {
      asked.push(request);
      return new Promise((resolve) => waiting.push(() => resolve(answer(request))));
    };
    model.trying.begin('threshold');
    model.trying.set('threshold', 10);
    waiting.shift()!();
    await rest();
    expect(levels()).toEqual(['approximate', 'exact']);
    const shown = model.trying.shown;
    model.trying.set('threshold', 20);
    waiting.shift()!();
    await waitFor(() => expect(asked).toHaveLength(3));
    expect(model.trying.shown).toBe(shown);
    model.trying.discard();
    waiting.splice(0).forEach((go) => go());
  });

  it('asks only for the exact result where a smaller picture does not do', async () => {
    backend.onPreview = (request) => {
      asked.push(request);
      if (request.level === 'approximate') throw { kind: 'preview', message: 'this node has no quick look', diagnostics: [] };
      return answer(request);
    };
    model.trying.begin('threshold');
    model.trying.set('threshold', 10);
    await rest();
    model.trying.set('threshold', 20);
    await rest();
    expect(levels()).toEqual(['approximate', 'exact', 'exact']);
    expect(model.trying.problem).toBeNull();
  });

  it('tries again quickly after an answer was overtaken', async () => {
    let first = true;
    backend.onPreview = (request) => {
      asked.push(request);
      if (first) {
        first = false;
        throw { kind: 'superseded', message: 'a newer one', diagnostics: [] };
      }
      return answer(request);
    };
    model.trying.begin('threshold');
    model.trying.set('threshold', 10);
    await rest();
    model.trying.set('threshold', 20);
    await rest();
    expect(levels()).toEqual(['approximate', 'exact', 'approximate', 'exact']);
  });

  it('ends when the workflow is run: a run is of the document', async () => {
    model.trying.begin('threshold');
    model.trying.set('threshold', 10);
    await model.runWorkflow();
    expect(model.trying.node).toBeNull();
    expect(model.shownResults).toBe(model.run);
  });

  it('offers a slider within what the node declares, else around the value there is', () => {
    expect(extent(5, { min: 1, max: 8 })).toEqual([1, 8]);
    expect(extent(100, null)).toEqual([0, 200]);
    expect(extent(5, { min: 1, max: null })).toEqual([1, 10]);
    expect(extent(-3, null)).toEqual([-6, 0]);
    expect(extent(0, null)).toEqual([-1, 1]);
  });
});
