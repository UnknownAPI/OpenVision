// An expression typed against the last run, a profile or recording stopped
// where it was begun, and what a preview did not compute again
// (docs/expressions.md, docs/tasks.md, docs/experiments.md).
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { Answers } from '$lib/bindings/workbench/Answers';
import type { PreviewRequest } from '$lib/bindings/PreviewRequest';
import type { PreviewView } from '$lib/bindings/PreviewView';
import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { SETTLE_MS } from '$lib/state/trying.svelte';
import { FakeBackend } from '../../test/fake-backend';
import known from '../../test/fixtures/workbench-answers.json';
import ExpressionPlayground from './ExpressionPlayground.svelte';
import Inspector from './Inspector.svelte';
import ProfileSummary from './ProfileSummary.svelte';
import Recordings from './Recordings.svelte';

beforeAll(registerBuiltins);
let backend: FakeBackend;
let model: AppModel;

beforeEach(async () => {
  backend = new FakeBackend();
  backend.files = { ...backend.files, ...(structuredClone(known) as unknown as Partial<Answers>) };
  model = new AppModel(backend);
  await model.init();
});
const text = (id: string) => screen.getByTestId(id).textContent?.replace(/\s+/g, ' ').trim() ?? '';

describe('an expression tried against the last run', () => {
  const type = (id: string) => id as never;

  it('shows its type and value, or its problem with the code', async () => {
    backend.typed.set('$count.count * 2', { expression: '$count.count * 2', revision: 1, ty: type('core.int'), value: 24 as never, problem: null });
    backend.typed.set('$count.count +', {
      expression: '$count.count +',
      revision: 1,
      ty: null,
      value: null,
      problem: { code: 'expression-syntax', message: 'an operand is missing', start: 14, end: 14, line: 1, column: 15 },
    });
    render(ExpressionPlayground, { model });
    const input = screen.getByTestId<HTMLInputElement>('expression-input');
    await fireEvent.input(input, { target: { value: '$count.count * 2' } });
    await fireEvent.click(screen.getByTestId('expression-evaluate'));
    await waitFor(() => expect(screen.getByTestId('expression-answer').dataset.expression).toBe('$count.count * 2'));
    expect(text('expression-value')).toContain('24');
    expect(text('expression-type').toLowerCase()).toContain('int');
    expect(screen.getByTestId('expression-answer').dataset.code).toBe('');

    await fireEvent.input(input, { target: { value: '$count.count +' } });
    await fireEvent.click(screen.getByTestId('expression-evaluate'));
    await waitFor(() => expect(screen.getByTestId('expression-answer').dataset.code).toBe('expression-syntax'));
    expect(text('expression-problem')).toContain('an operand is missing');
    expect(backend.callsTo('evaluateExpression')).toEqual([['$count.count * 2'], ['$count.count +']]);
    // Nothing ran and nothing changed.
    expect(backend.callsTo('runWorkflow')).toEqual([]);
    expect(model.doc?.dirty).toBe(false);
  });

  it('says that there are no values before a run', async () => {
    render(ExpressionPlayground, { model });
    await fireEvent.input(screen.getByTestId('expression-input'), { target: { value: '1 + 1' } });
    await fireEvent.click(screen.getByTestId('expression-evaluate'));
    await waitFor(() => expect(screen.getByTestId('expression-answer').dataset.code).toBe('no-run'));
  });
});

describe('a profile or a recording stopped where it was begun', () => {
  const task = (over: Partial<TaskRecord>): TaskRecord =>
    ({ id: 'k0001', kind: 'workflow.profile', title: 'Where the time of part goes', by: { name: 'Ada' }, status: 'running', program: { name: 'ov', process: 2 }, created: 2, ...over }) as unknown as TaskRecord;
  const cancelled = { kind: 'cancelled', message: 'the profile was stopped; nothing was measured', diagnostics: [] };

  it('stops the profile through its task and says it was stopped, not that it failed', async () => {
    let fail: (e: unknown) => void = () => undefined;
    backend.profileWorkflow = () => new Promise((_, reject) => (fail = reject));
    backend.windowWork = [task({ subject: model.doc?.path ?? undefined }), task({ id: 'k0002', kind: 'workflow.record', title: 'Recording of part' })];
    render(ProfileSummary, { model });
    expect(screen.queryByTestId('profile-stop')).toBeNull();
    await fireEvent.click(screen.getByTestId('profile-measure'));
    await fireEvent.click(await screen.findByTestId('profile-stop'));
    await waitFor(() => expect(backend.callsTo('cancelWindowTask')).toEqual([['k0001']]));
    expect(text('profile-stop')).toBe('Stopping…');
    fail(cancelled);
    await waitFor(() => screen.getByTestId('profile-stopped'));
    expect(screen.queryByTestId('profile-stop')).toBeNull();
    expect(screen.queryByTestId('profile')).toBeNull();
    expect(model.error).toBeNull();
  });

  it('stops a recording, keeps nothing open and shows no error', async () => {
    let fail: (e: unknown) => void = () => undefined;
    backend.recordWorkflow = () => new Promise((_, reject) => (fail = reject));
    backend.folderPath = 'C:/runs';
    backend.windowWork = [task({ id: 'k0007', kind: 'workflow.record', title: 'Recording of part' })];
    render(Recordings, { model });
    await fireEvent.click(screen.getByTestId('record-run'));
    await fireEvent.click(await screen.findByTestId('record-stop'));
    await waitFor(() => expect(backend.callsTo('cancelWindowTask')).toEqual([['k0007']]));
    fail({ ...cancelled, message: 'the recording was stopped; nothing was kept' });
    await waitFor(() => screen.getByTestId('record-stopped'));
    expect(model.error).toBeNull();
    expect(backend.callsTo('workbench').some(([r]) => (r as { op: string }).op === 'recording')).toBe(false);
  });

  it('shows another failure as an error', async () => {
    backend.profileWorkflow = () => Promise.reject({ kind: 'invalid-workflow', message: 'broken', diagnostics: [] });
    render(ProfileSummary, { model });
    await fireEvent.click(screen.getByTestId('profile-measure'));
    await waitFor(() => expect(model.error).not.toBeNull());
    expect(screen.queryByTestId('profile-stopped')).toBeNull();
  });
});

describe('a preview of tried values', () => {
  it('names the nodes whose results were reused rather than run again', async () => {
    backend.onPreview = (request: PreviewRequest) => {
      const run = backend.nextRun;
      const nodes = run.report.nodes.map((n) => (['load', 'gray'].includes(n.node) ? { ...n, cache: { outcome: 'reused' } } : n));
      return { sequence: 1, revision: request.revision, level: request.level, content_hash: 'sha256:0', temporary: [], authoritative: false, report: { ...run.report, nodes }, node_outputs: run.node_outputs, ran: 1, reused: 2, latency_ns: 1000 } as unknown as PreviewView;
    };
    model.focusNode('threshold');
    render(Inspector, { model });
    await fireEvent.click(screen.getByTestId('try-values'));
    model.trying.set('threshold', 90);
    await new Promise((resolve) => setTimeout(resolve, SETTLE_MS + 60));
    await waitFor(() => expect(text('try-reused')).toContain('load, gray'));
  });
});
