// The project as a whole: what it is called, a new one from a template, files
// moved between its folders by a drag, closing the window with unsaved work, and
// pretrained models fetched only after the person saw what they agree to.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
import type { RenamePlan } from '$lib/bindings/RenamePlan';
import type { DownloadOffer } from '$lib/bindings/workbench/DownloadOffer';
import { carry } from '$lib/graph/carry.svelte';
import PretrainedModels from '$lib/panels/PretrainedModels.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { settle } from './kept';
import ProjectExplorer from './ProjectExplorer.svelte';
import { Workbench } from './workbench.svelte';

type Ask = { op: string; [key: string]: unknown };

beforeEach(() => {
  settle();
  localStorage.clear();
});
afterEach(async () => {
  carry.cancel();
  await waitFor(() => expect(carry.phase).toBe('idle'));
  document.elementFromPoint = () => null;
});

const FOLDER = 'C:/work/station';
const identity = (name: string, description?: string) => ({ format: 'openvision.project', format_version: 1, name, created: '2026-12-15T10:00:00.000Z', ...(description ? { description } : {}) });
const entry = (path: string, category: ProjectEntry['category'] = 'image'): ProjectEntry => ({ path, category, bytes: 1, references: [] });

/** A window whose service answers `answers` by operation, and records what it was asked. */
async function opened(answers: Record<string, (request: Ask) => unknown>) {
  const backend = new FakeBackend();
  const asked: Ask[] = [];
  backend.workbench = (async (request: Ask) => {
    asked.push(request);
    const answer = answers[request.op];
    if (!answer) return request.op === 'usage' ? { used_by: [], may_concern: [] } : { total: 0, entries: [], truncated: false };
    return answer(request);
  }) as never;
  const bench = new Workbench(backend);
  await bench.start();
  return { bench, backend, asked, ops: () => asked.map((a) => a.op) };
}

describe('the identity of a project', () => {
  it('is read when a folder is opened, written only when a person names it, and shown as the window title', async () => {
    let stored: ReturnType<typeof identity> | null = null;
    const { bench, ops } = await opened({
      project_identity: () => stored,
      project_describe: (r) => (stored = identity((r.name as string | undefined) ?? 'station', (r.description as string | undefined) ?? stored?.description)),
    });
    await bench.enter(FOLDER);
    await waitFor(() => expect(ops()).toContain('project_identity'));
    // Opening writes nothing: the project is called after its folder.
    expect(ops().filter((op) => op.startsWith('project_'))).toEqual(['project_identity']);
    expect(bench.project.identity).toBeNull();
    expect(bench.project.name).toBe(bench.project.folderName);
    flushSync();
    expect(document.title).toBe(`${bench.project.folderName} – OpenVision Studio`);

    expect(await bench.project.describe('Station A', 'Brackets after pressing')).toBeNull();
    expect(bench.project.name).toBe('Station A');
    flushSync();
    expect(document.title).toBe('Station A – OpenVision Studio');
    // Another folder: its own identity, never the one before.
    stored = identity('Line 2');
    await bench.enter('C:/work/line');
    await waitFor(() => expect(bench.project.name).toBe('Line 2'));
  });

  it('keeps the name of the folder where it cannot be read, and says why', async () => {
    const { bench } = await opened({
      project_identity: () => {
        throw { kind: 'newer-format', message: '`openvision.project.json` has version 2', diagnostics: [] };
      },
    });
    await bench.enter(FOLDER);
    await waitFor(() => expect(bench.project.identityError).toContain('version 2'));
    expect(bench.project.name).toBe('station');
    expect(bench.project.error).toBeNull();
  });
});

describe('a new project', () => {
  const templates = [
    { id: 'openvision.project.empty', title: 'Empty project', summary: 'Nothing', files: 0, bytes: 0 },
    { id: 'openvision.example.part-check', title: 'Part check', summary: 'Parts', files: 12, bytes: 120_000, license: 'Apache-2.0', open: 'part_check.ovflow.json' },
  ];

  it('is made from a template in a folder of its own, worked in, and its first file opened', async () => {
    const { bench, backend, asked } = await opened({
      project_templates: () => templates,
      project_create: (r) => ({ folder: r.folder, identity: identity(r.name as string), written: ['part_check.ovflow.json'], open: `${r.folder}/part_check.ovflow.json` }),
      project_identity: () => identity('Station A'),
    });
    await bench.project.startNew();
    expect(bench.project.starting?.templates).toHaveLength(2);
    expect(await bench.project.createProject('openvision.example.part-check', '  ', '')).toBe(false);
    expect(bench.project.starting?.refused).toBe('It needs a name.');
    backend.folderPath = 'C:/work';
    backend.openDocument = (path) => Promise.resolve((backend.doc = { ...backend.doc, path }));
    expect(await bench.project.createProject('openvision.example.part-check', 'Station A', 'Brackets')).toBe(true);
    expect(asked.find((a) => a.op === 'project_create')).toEqual({ op: 'project_create', template: 'openvision.example.part-check', folder: 'C:/work/Station A', name: 'Station A', description: 'Brackets' });
    expect(bench.project.starting).toBeNull();
    expect(bench.project.folder).toBe('C:/work/Station A');
    expect(bench.active.doc?.path).toBe('C:/work/Station A/part_check.ovflow.json');
  });

  it('is not made where the person chose no place, and says why the service refused', async () => {
    const { bench, backend, ops } = await opened({
      project_templates: () => templates,
      project_create: () => {
        throw { kind: 'folder-not-empty', message: '`C:/work/Station A` is not empty', diagnostics: [] };
      },
    });
    await bench.project.startNew();
    backend.folderPath = null;
    expect(await bench.project.createProject('openvision.project.empty', 'Station A', '')).toBe(false);
    expect(ops()).not.toContain('project_create');
    backend.folderPath = 'C:/work';
    expect(await bench.project.createProject('openvision.project.empty', 'Station A', '')).toBe(false);
    expect(bench.project.starting?.refused).toContain('is not empty');
    expect(bench.project.folder).toBeNull();
  });
});

describe('files moved between the folders of a project', () => {
  const plan = (over: Partial<RenamePlan> = {}): RenamePlan => ({ path: 'sample.ppm', to: 'more/sample.ppm', changes: [{ path: 'first.ovflow.json', places: 1 }], records: [], refused: [], done: false, ...over });

  it('move with what names them, as one change, and are refused with the reason', async () => {
    let refused: RenamePlan['refused'] = [{ code: 'pinned-content', message: '`model.ovmodel.json` names it, and its content must not change' }];
    const { bench, asked } = await opened({
      project: () => ({ total: 2, entries: [entry('sample.ppm'), entry('more/other.ppm')], truncated: false }),
      project_rename: (r) => plan({ refused, done: !r.preview && refused.length === 0 }),
    });
    await bench.enter(FOLDER);
    const p = bench.project;
    expect(p.movedTo('sample.ppm', '')).toBeNull();
    expect(p.movedTo('more/a.ppm', '')).toBe('a.ppm');
    expect(await p.move('sample.ppm', 'more')).toBe(false);
    expect(p.moveRefused?.reasons).toEqual(['`model.ovmodel.json` names it, and its content must not change']);
    expect(asked.filter((a) => a.op === 'project_rename').map((a) => a.preview ?? false)).toEqual([true]);
    refused = [];
    expect(await p.move('sample.ppm', 'more')).toBe(true);
    expect(p.moveRefused).toBeNull();
    expect(asked.filter((a) => a.op === 'project_rename').map((a) => [a.to, a.preview ?? false])).toEqual([
      ['more/sample.ppm', true],
      ['more/sample.ppm', true],
      ['more/sample.ppm', false],
    ]);
    expect(p.sought?.path).toBe('more/sample.ppm');
  });

  it('wait until an open workflow that would change is saved', async () => {
    const { bench, backend, ops } = await opened({ project_rename: () => plan() });
    backend.doc = { ...backend.doc, path: `${FOLDER}/first.ovflow.json`, dirty: true };
    await bench.active.refresh();
    await bench.enter(FOLDER);
    expect(await bench.project.move('sample.ppm', 'more')).toBe(false);
    expect(bench.project.moveRefused?.reasons).toEqual(['Save first: first.ovflow.json']);
    expect(ops().filter((op) => op === 'project_rename')).toHaveLength(1);
  });

  it('are dragged onto a folder in the explorer, which says what letting go does', async () => {
    const { bench, asked } = await opened({
      project: () => ({ total: 2, entries: [entry('sample.ppm'), entry('more/second.ovflow.json', 'workflow')], truncated: false }),
      project_rename: (r) => plan({ done: !r.preview }),
    });
    await bench.enter(FOLDER);
    render(ProjectExplorer, { model: bench.active });
    const file = await screen.findByTestId('file-sample.ppm');
    const folder = screen.getByTestId('folder-more');
    file.setPointerCapture = () => {};
    await fireEvent.pointerDown(file, { pointerId: 1, button: 0, clientX: 40, clientY: 100 });
    document.elementFromPoint = () => folder;
    await fireEvent.pointerMove(window, { pointerId: 1, clientX: 60, clientY: 100 });
    await fireEvent.pointerMove(window, { pointerId: 1, clientX: 60, clientY: 140 });
    await new Promise((done) => setTimeout(done, 300));
    await waitFor(() => expect(carry.does).toBe('Move sample.ppm to more'));
    await fireEvent.pointerUp(window, { pointerId: 1, clientX: 60, clientY: 140 });
    await waitFor(() => expect(asked.some((a) => a.op === 'project_rename' && !a.preview)).toBe(true));
    expect(asked.find((a) => a.op === 'project_rename' && !a.preview)).toMatchObject({ folder: FOLDER, path: 'sample.ppm', to: 'more/sample.ppm' });
  });
});

describe('closing the window with unsaved work', () => {
  async function dirtyWindow() {
    const { bench, backend } = await opened({});
    backend.doc = { ...backend.doc, path: 'C:/work/a.ovflow.json', dirty: true };
    await bench.active.refresh();
    return { bench, backend };
  }
  const about = { unsaved: ['a.ovflow.json'], working: [] };

  it('offers Save, Don’t save and Cancel', async () => {
    const { bench, backend } = await dirtyWindow();
    let closing = bench.mayClose(about);
    expect(bench.leaving?.unsaved).toEqual(['a.ovflow.json']);
    bench.leaving!.answer(null);
    expect(await closing).toBe(false);
    expect(backend.callsTo('saveDocument')).toEqual([]);
    closing = bench.mayClose(about);
    bench.leaving!.answer('save');
    expect(await closing).toBe(true);
    expect(backend.callsTo('saveDocument')).toEqual([[null]]);
    backend.doc = { ...backend.doc, dirty: true };
    await bench.active.refresh();
    closing = bench.mayClose(about);
    bench.leaving!.answer('lose');
    expect(await closing).toBe(true);
    expect(backend.callsTo('saveDocument')).toHaveLength(1);
  });

  it('does not replace a file another program changed, and stays open', async () => {
    const { bench, backend } = await dirtyWindow();
    backend.disk = { status: 'modified', actual: 'fnv1a64:1' } as never;
    const closing = bench.mayClose(about);
    bench.leaving!.answer('save');
    expect(await closing).toBe(false);
    expect(bench.active.error?.kind).toBe('externally_modified');
    expect(bench.active.doc?.dirty).toBe(true);
  });
});

describe('pretrained models', () => {
  const offer: DownloadOffer = {
    id: 'tiny',
    name: 'A tiny model',
    task: 'classification',
    origin: 'Made for the test.',
    licence: 'apache-2.0 (as its repository says)',
    licence_notes: 'Weights only.',
    files: [{ name: 'tiny.onnx', url: 'https://example.org/models/tiny.onnx', bytes: 2048, sha256: 'ab'.repeat(32) }],
  };

  it('are fetched only after licence, size, source and SHA-256 were shown and Download pressed', async () => {
    const { bench, asked } = await opened({
      downloads: () => [offer],
      download: (r) => ({ id: r.id, folder: r.folder, fetched: ['tiny.onnx'], kept: [], model: `${r.folder}/tiny.onnx` }),
    });
    await bench.enter(FOLDER);
    let closed = false;
    render(PretrainedModels, { model: bench.active, close: () => (closed = true) });
    await fireEvent.click(await screen.findByTestId('pretrained-tiny'));
    const confirm = screen.getByTestId('pretrained-confirm').textContent ?? '';
    expect(confirm).toContain('apache-2.0 (as its repository says)');
    expect(confirm).toContain('Made for the test.');
    expect(screen.getByTestId('pretrained-files').textContent).toContain(`SHA-256 ${'ab'.repeat(32)}`);
    expect(screen.getByTestId('pretrained-files').textContent).toContain('example.org');
    expect(asked.map((a) => a.op)).not.toContain('download');
    await fireEvent.click(screen.getByTestId('pretrained-download'));
    await screen.findByTestId('pretrained-done');
    expect(asked.find((a) => a.op === 'download')).toEqual({ op: 'download', id: 'tiny', folder: `${FOLDER}/pretrained/tiny`, licence: offer.licence });
    await fireEvent.click(screen.getByTestId('pretrained-close'));
    expect(closed).toBe(true);
  });

  it('say why a download was refused, and keep nothing', async () => {
    const { bench } = await opened({
      downloads: () => [offer],
      download: () => {
        throw { kind: 'integrity-mismatch', message: 'the file fetched has another SHA-256; it was deleted', diagnostics: [] };
      },
    });
    await bench.enter(FOLDER);
    render(PretrainedModels, { model: bench.active, close: () => {} });
    await fireEvent.click(await screen.findByTestId('pretrained-tiny'));
    await fireEvent.click(screen.getByTestId('pretrained-download'));
    expect((await screen.findByTestId('pretrained-refused')).textContent).toContain('it was deleted');
  });
});
