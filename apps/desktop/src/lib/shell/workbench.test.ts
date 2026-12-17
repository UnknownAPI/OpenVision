import { flushSync } from 'svelte';
import { beforeEach, describe, expect, it } from 'vitest';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import { commands } from '$lib/extensibility/registry';
import { allCommands, can, command, heard } from './commands';
import { best } from './find';
import { settle } from './kept';
import { treeOf } from './tree';
import { Workbench } from './workbench.svelte';

beforeEach(() => {
  settle();
  localStorage.clear();
});

async function window(backend = new FakeBackend()) {
  const bench = new Workbench(backend);
  await bench.start();
  return { bench, backend };
}
const paths = (bench: Workbench) => bench.documents.map((m) => m.doc?.path);

describe('several workflows in one window', () => {
  it('opens a file beside work that is there, without a question', async () => {
    const { bench, backend } = await window();
    const first = bench.active;
    await first.edit({ op: 'set_metadata', name: 'changed', description: '' });
    const other = await bench.open('b.ovflow.json');
    expect(bench.active).toBe(other);
    expect(bench.documents).toEqual([first, other]);
    expect(first.doc?.dirty).toBe(true);
    expect(backend.callsTo('confirm')).toEqual([]);
  });

  it('opens it in the place of an empty one, and shows one that is open already', async () => {
    const backend = new FakeBackend();
    backend.doc = fixtures.emptyDocument();
    const { bench } = await window(backend);
    backend.openDocument = (path) => Promise.resolve((backend.doc = { ...fixtures.document(), path }));
    const a = await bench.open('a.ovflow.json');
    expect(bench.documents).toHaveLength(1);
    const b = await bench.open('b.ovflow.json');
    expect(await bench.open('a.ovflow.json')).toBe(a);
    expect(bench.active).toBe(a);
    expect(paths(bench)).toEqual(['a.ovflow.json', 'b.ovflow.json']);
    expect(b).not.toBe(a);
  });

  it('leaves nothing behind of a file that cannot be read, and says why where one is', async () => {
    const { bench, backend } = await window();
    backend.failures.set('openDocument', { kind: 'io', message: 'no such file', diagnostics: [] });
    expect(await bench.open('gone.ovflow.json')).toBeNull();
    expect(bench.documents).toHaveLength(1);
    expect(bench.active.error?.message).toBe('no such file');
    expect(backend.callsTo('closeDocument')).toHaveLength(1);
  });

  it('keeps edits, selection and undo of one away from another', async () => {
    const { bench, backend } = await window();
    const first = bench.active;
    const other = (await bench.open('b.ovflow.json'))!;
    other.select(['gray']);
    await other.edit({ op: 'set_metadata', name: 'only here', description: '' });
    expect(first.selection).toEqual([]);
    expect(first.doc?.dirty).toBe(false);
    expect(backend.doc.dirty).toBe(false);
  });

  it('asks before it closes what is not saved, and always has one', async () => {
    const { bench, backend } = await window();
    const first = bench.active;
    const other = (await bench.open('b.ovflow.json'))!;
    await other.edit({ op: 'set_metadata', name: 'changed', description: '' });
    backend.others.get(1)!.doc = { ...backend.others.get(1)!.doc, dirty: true };
    const closing = async (what: 'save' | 'lose' | null) => {
      const done = bench.close(other);
      expect(bench.unsaved?.name).toBe('b.ovflow.json');
      bench.unsaved!.answer(what);
      return done;
    };
    expect(await closing(null)).toBe(false);
    // What could not be written is not given up.
    const save = backend.others.get(1)!;
    save.saveDocument = () => Promise.reject({ kind: 'io', message: 'the disk is full' });
    expect(await closing('save')).toBe(false);
    expect(other.error?.message).toBe('the disk is full');
    expect(await closing('lose')).toBe(true);
    expect(bench.active).toBe(first);
    await bench.close(first);
    expect(bench.documents).toHaveLength(1);
    expect(bench.active.blank).toBe(true);
  });

  it('shows two beside each other; the one touched is worked on', async () => {
    const { bench } = await window();
    const first = bench.active;
    const b = (await bench.open('b.ovflow.json'))!;
    bench.split();
    expect(bench.panes).toEqual([b, first]);
    bench.focus = 1;
    expect(bench.active).toBe(first);
    // A third takes the place one works in, not the other.
    const c = await bench.open('c.ovflow.json');
    expect(bench.panes).toEqual([b, c]);
    bench.show(b);
    expect(bench.focus).toBe(0);
    await bench.close(b);
    expect(bench.panes).toEqual([c]);
  });

  it('pastes into one what was copied in another', async () => {
    const { bench } = await window();
    bench.active.select(['gray']);
    await bench.active.copySelection();
    const other = (await bench.open('b.ovflow.json'))!;
    expect(other.clipboard).not.toBeNull();
  });
});

describe('what is kept for the next window', () => {
  it('opens again what was open, shows the same one and passes over what is gone', async () => {
    const was = await window();
    was.bench.project.folder = 'C:/parts';
    await was.bench.open('C:/parts/b.ovflow.json');
    await was.bench.open('C:/parts/c.ovflow.json');
    was.bench.show(was.bench.documents[1]!);
    flushSync();
    settle();

    const backend = new FakeBackend();
    backend.doc = fixtures.emptyDocument();
    backend.openDocument = (path) => (path.includes('c.') ? Promise.resolve((backend.doc = { ...fixtures.document(), path })) : Promise.reject({ kind: 'io', message: 'gone', diagnostics: [] }));
    const { bench } = await window(backend);
    expect(bench.project.folder).toBe('C:/parts');
    expect(paths(bench).at(-1)).toBe('C:/parts/c.ovflow.json');
    expect(bench.active.notice).toContain('b.ovflow.json');
    expect(bench.active.error).toBeNull();
  });

  it('is for the file the window was started with, if it was', async () => {
    localStorage.setItem('openvision.projects', JSON.stringify({ version: 1, value: [['', { documents: ['x.ovflow.json'], active: null, beside: null, memory: {} }]] }));
    const { bench } = await window();
    expect(bench.documents).toHaveLength(1);
  });

  it('brings one back to the graph, the place and the panel one left, as far as they are still there', async () => {
    const { bench } = await window();
    const model = (await bench.open('b.ovflow.json'))!;
    model.select(['gray']);
    model.bottomTab = 'timings';
    model.imageView = { width: 64, height: 48, cx: 10, cy: 12, scale: 4 };
    model.memory.set('scroll:inspector', 120);
    await model.updateLayout({ op: 'set_viewport', viewport: { x: -40, y: 25, zoom: 1.5 } });
    flushSync();
    settle();
    const kept = JSON.parse(localStorage.getItem('openvision.places')!);
    const place = kept.value.find(([file]: [string]) => file === 'b.ovflow.json')[1];
    place.selection.push('a node that is gone');
    place.scopePath = ['a subgraph that is gone'];
    localStorage.setItem('openvision.places', JSON.stringify(kept));

    const closed = bench.close(model);
    bench.unsaved!.answer('lose');
    await closed;
    localStorage.setItem('openvision.places', JSON.stringify(kept));
    const again = (await bench.open('b.ovflow.json'))!;
    expect(again.selection).toEqual(['gray']);
    expect(again.scopePath).toEqual([]);
    expect(again.bottomTab).toBe('timings');
    expect(again.imageView?.scale).toBe(4);
    expect(again.memory.get('scroll:inspector', 0)).toBe(120);
  });

  it('is nothing when another version wrote it', async () => {
    localStorage.setItem('openvision.places', JSON.stringify({ version: 99, value: [['b.ovflow.json', { bottomTab: 'results' }]] }));
    const { bench } = await window();
    const model = (await bench.open('b.ovflow.json'))!;
    expect(model.bottomTab).toBe('problems');
  });
});

describe('commands', () => {
  const press = (key: string, more: Partial<KeyboardEventInit> = {}) => new KeyboardEvent('keydown', { key, ...more });

  it('have an id, a name and keys of their own', () => {
    const all = allCommands();
    expect(new Set(all.map((c) => c.id)).size).toBe(all.length);
    const keys = all.flatMap((c) => c.keys ?? []);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it('are heard where they can be done', async () => {
    const { bench } = await window();
    expect(heard(bench, press('F5'))?.id).toBe('run.run');
    expect(heard(bench, press('s', { ctrlKey: true }))?.id).toBe('file.save');
    expect(heard(bench, press('F8'))).toBeNull(); // nothing is paused
    bench.data.open = true;
    expect(heard(bench, press('F5'))).toBeNull(); // the workflow is behind the studio
    expect(heard(bench, press('k', { ctrlKey: true }))?.id).toBe('go.anything');
  });

  it('leave undo to a text field', async () => {
    const { bench, backend } = await window();
    backend.doc = { ...backend.doc, can_undo: true };
    await bench.active.refresh();
    const field = document.createElement('input');
    const event = press('z', { ctrlKey: true });
    Object.defineProperty(event, 'target', { value: field });
    expect(heard(bench, event)).toBeNull();
    expect(heard(bench, press('z', { ctrlKey: true }))?.id).toBe('edit.undo');
  });

  it('take in one that is contributed', async () => {
    const { bench } = await window();
    let done = 0;
    const remove = commands.register('acme.measure', { id: 'acme.measure', name: 'Measure all', group: 'Acme', keys: ['Alt+M'], run: () => (done += 1) });
    void heard(bench, press('m', { altKey: true }))?.run(bench);
    expect(done).toBe(1);
    expect(can(bench, command('acme.measure'))).toBe(true);
    remove();
  });
});

describe('finding', () => {
  const things = ['Save as…', 'Save', 'Step over', 'Autosave', 'Find circle'].map((name) => ({ name }));
  it('puts first what begins with it', () => {
    expect(best('save', things, 9).map((t) => t.name)).toEqual(['Save', 'Save as…', 'Autosave']);
    expect(best('circ fin', things, 9).map((t) => t.name)).toEqual(['Find circle']);
    expect(best('nothing like it', things, 9)).toEqual([]);
  });
});

describe('the files of a project', () => {
  const entry = (path: string) => ({ path, category: 'workflow' as const, bytes: 1, references: [] });
  it('stand in their folders; one that holds only another is one line with it', () => {
    const tree = treeOf(['a/b/c/x.json', 'a/b/c/y.json', 'top.json', 'd/z.json'].map(entry));
    expect(tree.files.map((f) => f.path)).toEqual(['top.json']);
    expect(tree.folders.map((f) => [f.name, f.path, f.files.length])).toEqual([
      ['a/b/c', 'a/b/c', 2],
      ['d', 'd', 1],
    ]);
  });

  it('are the service’s answer to what is asked, the last question counting', async () => {
    const { bench, backend } = await window();
    const answers: ((page: unknown) => void)[] = [];
    backend.workbench = ((request: unknown) => {
      backend.calls.push(['workbench', request]);
      return new Promise((done) => answers.push(done as never));
    }) as never;
    bench.project.folder = 'C:/parts';
    bench.project.query = 'a';
    const first = bench.project.load();
    bench.project.query = 'ab';
    const second = bench.project.load();
    answers[1]!({ total: 1, entries: [entry('ab.json')], truncated: false });
    answers[0]!({ total: 2, entries: [entry('a.json'), entry('ab.json')], truncated: false });
    await Promise.all([first, second]);
    expect(bench.project.entries?.map((e) => e.path)).toEqual(['ab.json']);
  });

  it('are renamed when nothing that names them is unsaved, and shown as their files are then', async () => {
    const { bench, backend } = await window();
    const model = bench.active;
    const file = 'C:/parts/part.ovflow.json';
    backend.doc = { ...backend.doc, path: file, dirty: true, layout_dirty: false };
    await model.refresh();
    const plan = { path: 'a.png', to: 'b.png', changes: [{ path: 'part.ovflow.json', places: 1 }], records: [], refused: [], done: false };
    const asked: unknown[] = [];
    backend.workbench = (async (request: { op: string; preview?: boolean }) => {
      if (request.op !== 'project_rename') return request.op === 'usage' ? { used_by: [], may_concern: [] } : { total: 0, entries: [], truncated: false };
      asked.push(request.preview ?? false);
      return { ...plan, done: !request.preview };
    }) as never;
    bench.project.folder = 'C:/parts';
    await bench.project.rename('a.png');
    bench.project.renaming!.to = 'b.png';
    expect(await bench.project.finishRename()).toBe(false);
    expect(bench.project.unsaved).toEqual(['part.ovflow.json']);
    expect(asked).toEqual([true]);
    backend.doc = { ...backend.doc, dirty: false };
    backend.onDisk = { ...backend.doc };
    await model.refresh();
    expect(await bench.project.finishRename()).toBe(true);
    expect(asked).toEqual([true, true, false]);
    expect(backend.callsTo('reloadDocument')).toHaveLength(1);
    expect(bench.project.renaming).toBeNull();
  });

  it('are made where one works, and never in the place of another', async () => {
    const { bench, backend } = await window();
    backend.workbench = (async () => ({ total: 1, entries: [entry('flows/plate.ovflow.json')], truncated: false })) as never;
    bench.project.folder = 'C:/parts';
    expect(await bench.project.create('workflow', 'flows/Plate')).toBe('flows/Plate.ovflow.json is there already.');
    expect(await bench.project.create('workflow', '../plate')).toBe('That cannot be the name of a file.');
    expect(backend.callsTo('saveDocument')).toEqual([]);
    expect(await bench.project.create('workflow', 'flows/cover')).toBeNull();
    expect(bench.active.doc?.path).toBe('C:/parts/flows/cover.ovflow.json');
    expect(await bench.project.create('dataset', 'flows')).toBe('flows is there already.');
    expect(await bench.project.create('dataset', 'sets/covers')).toBeNull();
    const asked = [backend, ...backend.others.values()].flatMap((b) => b.data.callsTo('create'));
    expect(asked).toEqual([{ op: 'create', name: 'covers', license: '' }]);
    expect(bench.data.open).toBe(true);
  });

  it('are shown among the others from the menu and from the node that reads them', async () => {
    const { bench, backend } = await window();
    const model = { path: 'models/in/plate.ovpattern.json', category: 'resource' as const, bytes: 1, references: [] };
    const flow = { ...entry('flows/plate.ovflow.json'), references: [{ path: model.path, from: 'load_model', missing: false }, { path: 'gone.png', from: 'part/load', missing: true }] };
    backend.workbench = (async () => ({ total: 2, entries: [flow, model], truncated: false })) as never;
    bench.project.folder = 'C:/parts';
    await bench.project.load();
    const open = 'C:/parts/flows/plate.ovflow.json';
    expect(bench.project.filesOf(open, null, 'load_model').map((r) => r.path)).toEqual([model.path]);
    expect(bench.project.filesOf(open, 'part', 'load')).toMatchObject([{ missing: true }]);
    expect(bench.project.filesOf('C:/elsewhere/plate.ovflow.json', null, 'load_model')).toEqual([]);

    // A search would hide it.
    bench.project.query = 'flows';
    await bench.project.reveal(model.path);
    expect(bench.shell.side).toBe('project');
    expect(bench.project.query).toBe('');
    expect(bench.project.memory.get('fold:models', false) && bench.project.memory.get('fold:models/in', false)).toBe(true);
    expect(bench.project.sought).toEqual({ path: model.path });
  });

  it('are known among the open documents, however the path is written', async () => {
    const { bench } = await window();
    bench.project.folder = 'C:\\parts\\';
    expect(bench.project.inside('c:/Parts/in/x.json')).toBe('in/x.json');
    expect(bench.project.inside('C:/partsother/x.json')).toBeNull();
  });
});

it('a model by itself has a window of its own', () => {
  const model = new AppModel(new FakeBackend());
  expect(model.bench.active).toBe(model);
});
