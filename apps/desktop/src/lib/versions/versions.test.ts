// The view of what is not committed, driven as a person does. What git and
// the comparison answer is tested in `crates/ov-workbench/tests/versions.rs`.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { ChangedFile } from '$lib/bindings/workbench/ChangedFile';
import type { Commit } from '$lib/bindings/workbench/Commit';
import type { GitStatus } from '$lib/bindings/workbench/GitStatus';
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
import type { VersionComparison } from '$lib/bindings/workbench/VersionComparison';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import VersionsView from './VersionsView.svelte';

beforeAll(registerBuiltins);
let backend: FakeBackend;
let model: AppModel;
const FOLDER = 'C:/line';
const PART = 'part.ovflow.json';

const file = (path: string, more: Partial<ChangedFile> = {}): ChangedFile => ({ path, untracked: false, conflicted: false, ...more });
const status = (files: ChangedFile[], more: Partial<GitStatus> = {}): GitStatus => ({ root: FOLDER, branch: 'main', head: 'a'.repeat(40), ahead: 0, behind: 0, files, staged_elsewhere: [], index: 'i1', ...more });
const compared = (more: Partial<VersionComparison>): VersionComparison => ({ sentences: [], cut: false, ...more });
const commit = (id: string, subject: string, parents: string[] = []): Commit => ({ id, parents, author: 'A Person', date: '2026-12-01T10:00:00+01:00', subject, body: '' });
const asked = (op: string) => backend.callsTo('workbench').flatMap(([r]) => ((r as { op: string }).op === op ? [r as Record<string, unknown>] : []));

beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  model = new AppModel(backend);
  await model.init();
  const bench = model.bench;
  bench.project.folder = FOLDER;
  bench.project.all = [{ path: PART, category: 'workflow', references: [] } as unknown as ProjectEntry];
  bench.shell.show('versions');
});
function show(now: GitStatus) {
  backend.files.git_status = { status: now };
  render(VersionsView, { model });
}

describe('what is not committed', () => {
  it('works without a repository, and says so', async () => {
    backend.files.git_status = { without: ['no-repository', 'not a repository'] };
    render(VersionsView, { model });
    await waitFor(() => expect(screen.getByTestId('versions-without').textContent).toContain('Everything else works without one'));
    expect(screen.queryByTestId('changed')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says a difference by what it means and leads to it in the graph', async () => {
    show(status([file(PART, { unstaged: 'modified' }), file('notes.txt', { unstaged: 'modified' })]));
    await waitFor(() => screen.getByTestId(`changed-${PART}`));
    backend.files.git_compare = compared({ sentences: ['Changed dark.threshold from 120 to 145'] });
    await fireEvent.click(screen.getByTestId(`look-changed-${PART}`));
    await waitFor(() => expect(screen.getByTestId('difference').textContent).toContain('Changed dark.threshold from 120 to 145'));
    expect(asked('git_compare')[0]).toMatchObject({ path: PART, from: 'index', to: 'working' });
    backend.files.git_version = 'C:/temp/part.ovflow.json';
    await fireEvent.click(screen.getByTestId('compare-in-graph'));
    await waitFor(() => expect(model.bench.active?.comparedWith).toBe('C:/temp/part.ovflow.json'));
    expect(model.bench.active?.comparedAs).toBe('the last commit');
    expect(model.bench.shell.side).toBe('workflow');
    // Nothing of that changed a file.
    for (const op of ['git_stage', 'git_commit', 'git_resolve']) expect(asked(op)).toEqual([]);
  });

  it('shows lines where a file is not understood, without what git says of it', async () => {
    show(status([file('notes.txt', { unstaged: 'modified' })]));
    await waitFor(() => screen.getByTestId('look-changed-notes.txt'));
    backend.files.git_compare = compared({ text: 'diff --git a/notes.txt b/notes.txt\nindex 1..2\n--- a/notes.txt\n+++ b/notes.txt\n@@ -1,2 +1,2 @@\n one\n--- a comment\n+two\n' });
    await fireEvent.click(screen.getByTestId('look-changed-notes.txt'));
    await waitFor(() => screen.getByTestId('lines'));
    const lines = [...screen.getByTestId('lines').children].map((l) => l.textContent);
    expect(lines).toEqual(['@@ -1,2 +1,2 @@', ' one', '--- a comment', '+two']);
    expect(screen.queryByTestId('compare-in-graph')).toBeNull();
  });

  it('names open files whose changes git cannot see', async () => {
    model.doc = { ...model.doc!, path: `${FOLDER}/${PART}`, dirty: true };
    show(status([]));
    await waitFor(() => expect(screen.getByTestId('versions-unsaved').textContent).toContain(PART));
  });

  it('keeps the answer of the folder that is open when a late one comes', async () => {
    const { versions, project } = model.bench;
    backend.files.git_status = { status: status([file(PART, { unstaged: 'modified' })]) };
    const first = versions.load();
    project.folder = 'C:/other';
    backend.files.git_status = { status: status([]) };
    await Promise.all([first, versions.load()]);
    expect(versions.changed).toEqual([]);
  });
});

describe('a commit', () => {
  const staged = file(PART, { staged: 'modified' });
  it('is prepared from what is staged, edited, and made of what was looked at', async () => {
    show(status([file(PART, { unstaged: 'modified' })], { index: 'i0' }));
    await waitFor(() => screen.getByTestId(`stage-${PART}`));
    expect(screen.queryByTestId('commit')).toBeNull();
    backend.files.git_stage = { status: status([staged]) };
    backend.files.git_propose = { subject: 'part: Changed dark.threshold', body: '', index: 'i1' };
    await fireEvent.click(screen.getByTestId(`stage-${PART}`));
    await waitFor(() => expect((screen.getByTestId('commit-subject') as HTMLInputElement).value).toBe('part: Changed dark.threshold'));
    await fireEvent.input(screen.getByTestId('commit-subject'), { target: { value: 'Darker parts are found' } });
    // What somebody wrote is not replaced by another proposal.
    backend.files.git_status = { status: status([staged], { index: 'i2' }) };
    backend.files.git_propose = { subject: 'Another', body: '', index: 'i2' };
    await model.bench.versions.load();
    expect(model.bench.versions.subject).toBe('Darker parts are found');
    backend.files.git_commit = 'b'.repeat(40);
    await fireEvent.click(screen.getByTestId('commit'));
    await waitFor(() => expect(asked('git_commit')).toEqual([{ op: 'git_commit', folder: FOLDER, message: 'Darker parts are found\n', index: 'i2' }]));
    await waitFor(() => expect(model.bench.versions.written).toBe(false));
  });

  it('says what else it would have, and keeps the message when a hook refuses', async () => {
    backend.files.git_propose = { subject: 'part', body: 'why', index: 'i1' };
    show(status([staged], { staged_elsewhere: ['../other.txt'] }));
    await waitFor(() => expect(screen.getByTestId('staged-elsewhere').textContent).toContain('../other.txt'));
    await waitFor(() => expect(screen.getByTestId<HTMLButtonElement>('commit').disabled).toBe(false));
    await fireEvent.click(screen.getByTestId('commit'));
    // `git_commit` has no answer here: the backend refuses it.
    await waitFor(() => expect(screen.getByTestId('versions-error').textContent).toContain('git_commit'));
    expect((screen.getByTestId('commit-body') as HTMLTextAreaElement).value).toBe('why');
  });
});

describe('what was before', () => {
  it('shows commits, what one changed, and the workflow now beside it', async () => {
    const [now, then] = ['c'.repeat(40), 'd'.repeat(40)];
    backend.files.git_history = { commits: [commit(now, 'Raise it', [then]), commit(then, 'First')], more: false };
    model.doc = { ...model.doc!, path: `${FOLDER}/${PART}` };
    backend.files.git_status = { status: status([]) };
    render(VersionsView, { model });
    await model.bench.versions.historyOf(model.doc.path);
    await waitFor(() => screen.getByTestId(`commit-${now}`));
    expect(asked('git_history').at(-1)).toMatchObject({ path: PART, offset: 0 });
    backend.files.git_files = [{ path: PART, state: 'modified' }];
    await fireEvent.click(screen.getByTestId(`commit-${now}`));
    await waitFor(() => screen.getByTestId(`committed-${PART}`));
    backend.files.git_compare = compared({ sentences: ['Changed dark.threshold from 120 to 145'] });
    await fireEvent.click(screen.getByTestId(`committed-${PART}`));
    await waitFor(() => expect(asked('git_compare')[0]).toMatchObject({ from: then, to: now }));
    backend.files.git_version = 'C:/temp/v/part.ovflow.json';
    await fireEvent.click(screen.getByTestId(`now-and-${PART}`));
    await waitFor(() => expect(model.bench.active?.comparedAs).toBe('commit ccccccc'));
  });
});

describe('a conflict', () => {
  it('is written only when everything is decided, and is not staged by that', async () => {
    const change = { part: 'value', kind: 'changed', id: 'dark', port: 'threshold' } as never;
    show(status([file(PART, { conflicted: true })], { underway: 'merge' }));
    await waitFor(() => screen.getByTestId('underway'));
    backend.files.git_conflict = {
      merge: { ours: [], theirs: [], both: [], conflicts: [{ id: 'k', why: 'both sides changed it', theirs: change }] },
      conflicts: { k: ['Changed dark.threshold from 120 to 145', 'Changed dark.threshold from 120 to 130'] },
      ours: ['Added blur'],
      theirs: [],
    };
    await fireEvent.click(screen.getByTestId(`review-${PART}`));
    await waitFor(() => expect(screen.getByTestId('conflict').textContent).toContain('Added blur'));
    expect(screen.getByTestId<HTMLButtonElement>('resolve').disabled).toBe(true);
    await fireEvent.click(screen.getByTestId('theirs-k'));
    backend.files.git_resolve = ['Changed dark.threshold from 130 to 145'];
    await fireEvent.click(screen.getByTestId('resolve'));
    await waitFor(() => expect(asked('git_resolve')).toEqual([{ op: 'git_resolve', folder: FOLDER, path: PART, decided: { k: 'theirs' } }]));
    await waitFor(() => expect(model.bench.versions.conflict).toBeNull());
    expect(asked('git_stage')).toEqual([]);
  });
});
