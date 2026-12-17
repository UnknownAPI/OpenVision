// Components of the application alone in a page, with answers of the test
// backend, to find out what costs time (bench.mjs). Not the application.
import { mount } from 'svelte';
import '@xyflow/svelte/dist/style.css';
import './app.css';
import App from '../src/App.svelte';
import DatasetStudio from '../src/lib/data/DatasetStudio.svelte';
import { AppModel } from '../src/lib/state/app.svelte';
import { FakeBackend, fixtures } from '../src/test/fake-backend';
import { installTestInterface } from '../src/lib/viewer/probe';
import files from '../src/test/fixtures/workbench-answers.json';
import type { EditCommand } from '../src/lib/bindings/EditCommand';
import type { Answers } from '../src/lib/bindings/data/Answers';

Object.assign(globalThis, { process: { cwd: () => '.', env: {} } });
const what = new URLSearchParams(location.search);
// The playground (playground.html) asks for reduced motion per frame: what the
// system would say, for this page only.
if (what.get('motion') === 'still') {
  const asked = window.matchMedia.bind(window);
  window.matchMedia = (query: string) => (query.includes('prefers-reduced-motion') ? ({ ...asked(query), matches: true, media: query } as MediaQueryList) : asked(query));
  const still = document.createElement('style');
  still.textContent = '*,*::before,*::after{transition-duration:0s!important;animation-duration:0s!important}';
  document.head.append(still);
}
const target = document.getElementById('app')!;
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
const state = { thumbnails: 0, pages: 0, late: 0 };
Object.assign(window, { bench: state });

if (what.get('page') === 'nothing') {
  // What a turn of the wheel takes when nobody does anything with it.
  target.innerHTML = '<canvas width="800" height="600" style="background:#333"></canvas>';
  const context = target.querySelector('canvas')!.getContext('2d')!;
  let n = 0;
  addEventListener('wheel', (e) => { e.preventDefault(); n += 1; context.fillStyle = n % 2 ? '#555' : '#666'; context.fillRect(0, 0, 40, 40); }, { passive: false });
} else if (what.get('page') === 'still') {
  // As many pictures of the same size, all there from the beginning.
  const canvas = new OffscreenCanvas(256, 192);
  canvas.getContext('2d')!.fillRect(20, 20, 100, 90);
  const url = URL.createObjectURL(await canvas.convertToBlob());
  target.innerHTML = `<div data-testid="still" style="height:800px;width:1060px;overflow-y:auto">${Array.from({ length: 1400 }, (_, i) => `<div style="display:inline-block;width:140px;height:174px;padding:2px"><img src="${url}" width="130"><br>picture ${i}</div>`).join('')}</div>`;
} else {
  const backend = new FakeBackend();
  backend.files = { ...backend.files, ...(files as object) };
  backend.folderPath = 'C:/work/calibration';
  // As it is started without a file.
  if (what.get('empty')) backend.doc = fixtures.emptyDocument();
  // A chain of additions of the given size, wired as the session wires it.
  if (what.get('chain')) (await import('./chain')).chain(backend, Number(what.get('chain')));
  if (what.get('picture')) {
    await (await import('./picture')).picture(backend);
    installTestInterface(window);
  }
  // Work that left something behind: nested runs, a pause, tasks, recordings.
  const work = what.get('work');
  if (work) {
    backend.doc = work === 'failed' || work === 'nested' ? fixtures.componentsDocument() : { ...fixtures.document(), path: 'C:/work/part.ovflow.json', dirty: true };
    backend.nextRun = work === 'failed' ? fixtures.componentsFailedRun() : work === 'nested' ? fixtures.componentsRun() : fixtures.run();
    backend.onDisk = fixtures.document();
    const task = (id: string, title: string, status: string, over = {}) => ({ id, kind: 'optimization.run', title, by: { name: 'Ada' }, status, program: { name: 'ov', process: 2 }, created: '2026-12-14T10:00:00Z', priority: 'normal', needs: {}, progress: { done: 0, of: 0 }, seconds: 73, ...over });
    backend.windowWork = [task('k0006', 'Analysis of Plates with a long name that does not fit', 'interrupted', { kind: 'dataset.analyse' }), task('k0005', 'Training t0004', 'running', { kind: 'training.run', progress: { done: 12, of: 40, stage: 'epochs' } }), task('k0004', 'Search o0002', 'running', { progress: { done: 4, of: 16 } }), task('k0003', 'Study e0004', 'queued', { kind: 'evaluation.run' }), task('k0002', 'Training t0003', 'failed', { kind: 'training.run', failure: { code: 'out-of-memory', message: 'The worker stopped: not enough memory for a batch of 32 images.' } }), task('k0001', 'Recording of part', 'completed', { kind: 'workflow.record', result: { recording: 'C:/runs/a' } })] as never;
    const file = (path: string, more = {}) => ({ path, untracked: false, conflicted: false, ...more });
    backend.files.git_status = { status: { root: 'C:/work', branch: 'feature/darker-parts', upstream: 'origin/main', head: 'a'.repeat(40), ahead: 2, behind: 1, staged_elsewhere: ['../other.txt'], index: 'i1', ...(work === 'merge' ? { underway: 'merge' } : {}), files: [...(work === 'merge' ? [file('line/part.ovflow.json', { conflicted: true })] : []), file('part_inspection.ovflow.json', { staged: 'modified' }), file('line/limits.ovtolerance.json', { staged: 'added' }), file('defect_area.ovflow.json', { unstaged: 'modified' }), file('images/nominal.png', { untracked: true }), file('old.ovflow.json', { unstaged: 'deleted' })] } } as never;
    backend.files.git_compare = { sentences: ['Changed threshold.threshold from 120 to 145', 'Added node blur (Gaussian Blur)'], cut: false } as never;
    backend.files.git_history = { more: true, commits: ['Darker parts are found', 'Allow a tolerance of 0.2 mm', 'First version of the part inspection'].map((subject, i) => ({ id: String.fromCharCode(98 + i).repeat(40), parents: ['a'.repeat(40)], author: 'Ada', date: '2026-12-01T10:00:00+01:00', subject, body: i === 0 ? 'The lamp was replaced.' : '' })) } as never;
    backend.files = { ...backend.files, experiment_run: { run: (files as unknown as { experiment: { runs: unknown[] } }).experiment.runs[0], recording: null } as never };
    const outputs = fixtures.run().node_outputs;
    backend.pauses = [{ sequence: 1, frames: [], node: 'threshold', when: 'before', reason: 'breakpoint', node_outputs: Object.fromEntries(['load', 'gray', 'invert'].map((id) => [id, outputs[id] ?? []])), variables: [], around: [], watches: [] }] as never;
  }
  const model = new AppModel(backend);
  // As the application starts: with what was open before, if anything was.
  await model.bench.start();
  if (what.get('density') === 'comfortable') model.shell.density = 'comfortable';
  if (what.get('page') === 'window') {
    // The whole window as it is at work, to look at it (shell.mjs).
    if (what.get('inputs')) {
      const { editInterface, manyInputs } = await import('../src/test/interface');
      manyInputs(backend.doc);
      const other = backend.onEdit;
      backend.onEdit = (doc, command) => (other?.(doc, command), editInterface(doc, command as EditCommand));
      await model.validate();
    }
    if (what.get('theme')) model.bench.setTheme(what.get('theme') as 'light');
    // Enough of what the backend does to put down an Invert (placing.mjs).
    backend.offer = (command) => {
      const of = command.op === 'within' ? command.command : command;
      const known = fixtures.insertionOffer();
      if (of.op === 'add_node' && of.node_type === known.definition.id) return known;
      const definition = of.op === 'add_node' ? backend.catalog.nodes.find((n) => n.definition.id === of.node_type)!.definition : { ...known.definition, inputs: [], outputs: [] };
      return { node: 'new_node', definition, inputs: {}, outputs: {}, connections: [] };
    };
    backend.onEdit ??= (doc, command) => {
      const c = command as EditCommand;
      if (c.op === 'add_node' && c.id) {
        doc.workflow.nodes[c.id] = { type: c.node_type, type_version: 1 };
        doc.layout.nodes[c.id] = c.position!;
        doc.node_types[c.id] = structuredClone(doc.node_types.invert)!;
      } else if (c.op === 'connect') {
        const node = doc.workflow.nodes[c.to_node] as { inputs?: Record<string, unknown> };
        node.inputs = { ...node.inputs, [c.to_port]: { connection: { node: c.from_node, port: c.from_port } } };
      }
    };
    mount(App, { target, props: { model } });
    Object.assign(window, { model, backend });
    if (what.get('studio')) {
      const { studioFixtures } = await import('../src/test/fake-studio');
      backend.studio.view = studioFixtures.view();
      await model.studio.enter();
    }
  } else if (what.get('page') === 'annotate') {
    if (what.get('theme')) model.bench.setTheme(what.get('theme') as 'light');
    await (await import('./sample')).annotated(backend);
    backend.data.searches = (await import('../src/test/fake-data')).optimizeAnswers();
    await model.data.enter();
    await model.data.openAt('C:/sets/plates');
    target.style.cssText = 'height:100vh;display:flex;flex-direction:column;overflow:hidden';
    mount(DatasetStudio, { target, props: { model } });
    const edits = () => backend.data.callsTo('edit').map((r) => (r as { edit: unknown }).edit);
    Object.defineProperty(window, 'edits', { get: edits });
    Object.assign(window, { model, backend });
    await wait(50);
    document.querySelector<HTMLElement>(`[data-testid="data-tab-${what.get('tab') ?? 'annotate'}"]`)!.click();
  } else if (what.get('page') === 'samples') {
    const total = Number(what.get('samples') ?? 2000);
    const template = (await backend.data.ask('', null, { op: 'page', query: { all: [] }, sort: [], offset: 0, limit: 1 } as never, '')) as Answers['page'];
    const ask = backend.data.ask.bind(backend.data);
    backend.data.ask = (async (path: string, version: string | null, request: { op: string; offset?: number; limit?: number }, by: string) => {
      if (request.op !== 'page') return ask(path, version, request as never, by);
      state.pages += 1;
      await wait(Number(what.get('page_ms') ?? 8));
      const rows = Array.from({ length: Math.min(request.limit!, total - request.offset!) }, (_, i) => {
        const n = request.offset! + i;
        return { ...template.rows[n % template.rows.length]!, id: `s${String(n).padStart(6, '0')}`, name: `picture_${n}`, sha256: `sha-${n}` };
      });
      return { ...template, total, rows };
    }) as typeof backend.data.ask;
    // Pictures of their own size and content, as the service makes them.
    const images = await Promise.all(Array.from({ length: 24 }, async (_, k) => {
      const canvas = new OffscreenCanvas(256, 192);
      const context = canvas.getContext('2d')!;
      const data = context.createImageData(256, 192);
      for (let i = 0; i < data.data.length; i += 4) { const v = 60 + ((i * (k + 3)) >> 9) % 120 + Math.random() * 30; data.data.set([v, v, v, 255], i); }
      context.putImageData(data, 0, 0);
      return (await canvas.convertToBlob({ type: 'image/png' })).arrayBuffer();
    }));
    // The service answers one after another, as on one disk.
    let turn = Promise.resolve();
    backend.data.thumbnail = ((_p: string, _v: string | null, sample: string) => {
      state.thumbnails += 1;
      turn = turn.then(() => wait(Number(what.get('thumbnail_ms') ?? 2)));
      return turn.then(() => images[Number(sample.slice(1)) % images.length]!.slice(0));
    }) as typeof backend.data.thumbnail;
    await model.data.enter();
    await model.data.openAt('C:/sets/plates');
    // The studio's own place in the window.
    target.style.cssText = 'height:100vh;display:flex;flex-direction:column;overflow:hidden';
    mount(DatasetStudio, { target, props: { model } });
  } else {
    const nodes = Number(what.get('nodes') ?? 50);
    const doc = backend.doc;
    const [id, one] = Object.entries(doc.workflow.nodes)[0]!;
    const many = Object.fromEntries(Array.from({ length: nodes }, (_, i) => [`n${i}`, { ...one, inputs: {} }]));
    backend.doc = { ...doc, workflow: { ...doc.workflow, nodes: many, outputs: {} }, layout: { ...doc.layout, viewport: { x: 60, y: 60, zoom: 0.6 }, nodes: Object.fromEntries(Object.keys(many).map((k, i) => [k, { ...doc.layout.nodes[id], x: (i % 25) * 260, y: Math.floor(i / 25) * 160 }])) } } as typeof doc;
    await model.init();
    mount(App, { target, props: { model } });
    Object.assign(window, { model, backend });
  }
}
document.documentElement.dataset.ready = 'true';
