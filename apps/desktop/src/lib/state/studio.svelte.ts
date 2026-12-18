// The Calibration Studio's state: what the headless service reports
// (`StudioView`), what the person looks at, and the measurements they try.
// Nothing here detects, fits, corrects or measures; every change is a
// `StudioCommand` sent with the revision it was made for, one at a time.

import type { About } from '$lib/bindings/About';
import type { CalibrationComparison } from '$lib/bindings/CalibrationComparison';
import type { Correction } from '$lib/bindings/Correction';
import type { MeasureTool } from '$lib/bindings/MeasureTool';
import type { Method } from '$lib/bindings/Method';
import type { MethodChoice } from '$lib/bindings/MethodChoice';
import type { MethodKind } from '$lib/bindings/MethodKind';
import type { PlaneMeasurement } from '$lib/bindings/PlaneMeasurement';
import type { Plot } from '$lib/bindings/Plot';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import type { SavedCalibration } from '$lib/bindings/SavedCalibration';
import type { StudioCommand } from '$lib/bindings/StudioCommand';
import type { StudioView } from '$lib/bindings/StudioView';
import type { Task } from '$lib/bindings/Task';
import type { ViewState } from '$lib/bindings/ViewState';
import { toBackendError, type BackendError } from '$lib/backend/api';
import type { ShownView } from '$lib/backend/studio';
import type { AppModel } from './app.svelte';

export type Point = [number, number];

/** How many positions a tool takes; `null`: as many as the person gives. */
export const TOOL_POINTS: Record<MeasureTool, { name: string; points: number | null; least: number; hint: string }> = {
  distance: { name: 'Distance', points: 2, least: 2, hint: 'two positions' },
  point_line: { name: 'Point to line', points: 3, least: 3, hint: 'the position, then two on the line' },
  width: { name: 'Width or gap', points: 4, least: 4, hint: 'two on one edge, then two on the other' },
  angle: { name: 'Angle', points: 4, least: 4, hint: 'two on each line' },
  path: { name: 'Path', points: null, least: 2, hint: 'positions in order; Enter ends' },
  area: { name: 'Area', points: null, least: 3, hint: 'corners in order; Enter ends' },
  circle: { name: 'Circle', points: null, least: 3, hint: 'at least three on the edge; Enter ends' },
};

/** What a press on the image does. */
export type StudioTool = 'select' | 'place' | MeasureTool;

export interface TriedMeasurement {
  id: number;
  tool: MeasureTool;
  view: string;
  points: Point[];
  result: PlaneMeasurement | { error: string };
}

/** A calibration file the person works with in this window. */
export interface ListedFile {
  path: string;
  info: ResourceInfo | null;
  /** Why it could not be read. */
  error: string | null;
  /** What an image was found to speak against, by the last check. */
  check: { image: string; reasons: string[] } | null;
}

const POLL_MS = 150;
const CALIBRATION = 'openvision.calibration';

export class StudioModel {
  readonly #at: () => AppModel;
  /** The document one works on. */
  get #app(): AppModel {
    return this.#at();
  }
  /** The assistant of the window, asked from the studio. */
  get assistant() {
    return this.#at().bench.assistant;
  }

  /** Whether the studio takes the window in place of the graph. */
  open = $state(false);
  /** The part of the studio shown, kept while one works elsewhere. */
  tab = $state<'setup' | 'results' | 'measure' | 'files'>('setup');
  view = $state.raw<StudioView | null>(null);
  methods = $state.raw<Method[]>([]);
  error = $state.raw<BackendError | null>(null);
  notice = $state<string | null>(null);
  /** Images the last task could not use, with the reason. */
  problems = $state.raw<{ image: string; message: string }[]>([]);
  /** The task that runs, with the steps done and in all. */
  busy = $state.raw<{ label: string; done: number; total: number } | null>(null);
  /** Somebody asked it to stop; it may still have to end a step. */
  stopping = $state(false);

  selected = $state<string | null>(null);
  correction = $state<Correction | null>(null);
  shown = $state.raw<(ShownView & { view: string; what: Correction | null }) | null>(null);
  hiddenLayers = $state.raw<ReadonlySet<string>>(new Set(['distortion', 'coverage', 'grid']));
  plots = $state.raw<Plot[]>([]);
  feature = $state<number | null>(null);

  tool = $state<StudioTool>('select');
  /** The feature the `place` tool places. */
  placing = $state(0);
  points = $state.raw<Point[]>([]);
  tried = $state.raw<TriedMeasurement[]>([]);
  sigma = $state('');
  lower = $state('');
  upper = $state('');
  extrapolate = $state(false);
  readout = $state<{ text: string; ok: boolean } | null>(null);

  files = $state.raw<ListedFile[]>([]);
  comparison = $state.raw<CalibrationComparison | null>(null);
  saved = $state.raw<SavedCalibration | null>(null);

  current = $derived<ViewState | null>(this.view?.views.find((v) => v.name === this.selected) ?? null);

  #turn: Promise<unknown> = Promise.resolve();
  #shows = 0;
  #next = 1;
  #reading = false;

  constructor(at: () => AppModel) {
    this.#at = at;
  }

  get #api() {
    return this.#app.backend.studio;
  }

  methodsOf(kind: MethodKind): Method[] {
    return this.methods.filter((m) => m.kind === kind);
  }

  /** Runs `action`, and shows what went wrong. True when it worked. */
  async #guard(action: () => Promise<void>): Promise<boolean> {
    this.error = null;
    try {
      await action();
      return true;
    } catch (e) {
      this.error = toBackendError(e);
      return false;
    }
  }

  /** Changes are sent one at a time, each with the revision it follows. */
  #inOrder<T>(action: () => Promise<T>): Promise<T> {
    const next = this.#turn.then(action, action);
    this.#turn = next.catch(() => {});
    return next;
  }

  async enter(): Promise<void> {
    this.open = true;
    await this.#guard(async () => {
      if (this.methods.length === 0) this.methods = await this.#api.methods();
      const view = (await this.#api.state()) ?? (await this.#api.open(null));
      await this.#accept(view);
    });
  }

  leave(): void {
    this.open = false;
  }

  async #accept(view: StudioView): Promise<void> {
    const fitted = view.fit !== null;
    this.view = view;
    if (!view.views.some((v) => v.name === this.selected)) this.selected = view.views[0]?.name ?? null;
    if (!fitted) this.correction = null;
    this.feature = null;
    await this.refreshImage();
    this.plots = fitted ? await this.#api.plots() : [];
  }

  async refreshImage(): Promise<void> {
    const turn = ++this.#shows;
    const [view, what] = [this.selected, this.correction];
    if (view === null) {
      this.shown = null;
      return;
    }
    const shown = await this.#api.show(view, what);
    if (turn === this.#shows) this.shown = { ...shown, view, what };
  }

  /** Whether unsaved work may be dropped. */
  async #mayDrop(): Promise<boolean> {
    return !(this.view?.modified && this.view.views.length > 0) || this.#app.backend.confirm('Discard the changes of the calibration project? They are not saved.', { action: 'Discard', danger: true });
  }

  async newProject(): Promise<void> {
    if (!(await this.#mayDrop())) return;
    await this.#load(null);
  }

  async openProject(): Promise<void> {
    if (!(await this.#mayDrop())) return;
    const path = await this.#app.backend.pickResourcePath(['.ovobservations.json']);
    if (path !== null) await this.#load(path);
  }

  #load(path: string | null): Promise<boolean> {
    return this.#guard(async () => {
      const view = await this.#api.open(path);
      this.selected = null;
      this.correction = null;
      this.tried = [];
      this.points = [];
      this.problems = [];
      this.saved = null;
      await this.#accept(view);
    });
  }

  edit(...commands: StudioCommand[]): Promise<boolean> {
    return this.#inOrder(() =>
      this.#guard(async () => {
        if (this.view) await this.#accept(await this.#api.edit(commands, this.view.revision));
      }),
    );
  }
  undo(): Promise<boolean> {
    return this.#inOrder(() => this.#guard(async () => this.#accept(await this.#api.undo())));
  }
  redo(): Promise<boolean> {
    return this.#inOrder(() => this.#guard(async () => this.#accept(await this.#api.redo())));
  }

  async run(label: string, task: Task): Promise<boolean> {
    if (this.busy) return false;
    this.busy = { label, done: 0, total: 0 };
    this.problems = [];
    const poll = setInterval(() => {
      void this.#api.progress().then((p) => {
        if (p && this.busy) this.busy = { label, done: p[0], total: p[1] };
      });
    }, POLL_MS);
    const before = this.view?.views.length ?? 0;
    const ok = await this.#inOrder(() =>
      this.#guard(async () => {
        const { view, problems } = await this.#api.run(task);
        this.problems = problems.map(([image, e]) => ({ image, message: `${e.message} (${e.code})` }));
        if (task.type === 'add_views' && view.views.length > before) this.selected = view.views[before]!.name;
        await this.#accept(view);
      }),
    );
    clearInterval(poll);
    this.busy = null;
    this.stopping = false;
    return ok;
  }
  cancel(): void {
    this.stopping = this.busy !== null;
    void this.#api.cancel();
  }

  async addViews(validation: boolean): Promise<void> {
    const images = await this.#app.backend.pickImageFiles();
    if (images) await this.run('Looking for the target', { type: 'add_views', images, validation });
  }

  async loadTarget(): Promise<void> {
    const path = await this.#app.backend.pickResourcePath(['.ovtarget.json']);
    if (path !== null) await this.edit({ type: 'load_target', path });
  }

  async pickFile(suffix: string): Promise<string | null> {
    return this.#app.backend.pickResourcePath([suffix]);
  }

  select(view: string): Promise<boolean> {
    this.selected = view;
    this.feature = null;
    this.points = [];
    return this.#guard(() => this.refreshImage());
  }
  correct(what: Correction | null): Promise<boolean> {
    this.correction = what;
    this.points = [];
    return this.#guard(() => this.refreshImage());
  }
  toggleLayer(id: string): void {
    const next = new Set(this.hiddenLayers);
    if (!next.delete(id)) next.add(id);
    this.hiddenLayers = next;
  }

  setTool(tool: StudioTool): void {
    this.tool = tool;
    this.points = [];
  }

  /** The standard methods, for a choice that names none. */
  choice(kind: MethodKind): MethodChoice | null {
    const v = this.view;
    if (!v) return null;
    return kind === 'detector' ? v.detector : kind === 'estimator' ? v.estimator : kind === 'validator' ? v.validator : null;
  }

  /** A press on the original image of the shown view. */
  async press(at: Point, reach: number): Promise<void> {
    const view = this.current;
    if (!view || this.correction !== null) return;
    if (this.tool === 'select') {
      let best = reach;
      this.feature = null;
      view.positions.forEach(([x, y], i) => {
        const d = Math.hypot(x - at[0], y - at[1]);
        if (d <= best) [best, this.feature] = [d, view.features[i]!];
      });
    } else if (this.tool === 'place') {
      await this.edit({ type: 'place_feature', view: view.name, feature: this.placing, at, reason: 'placed by hand' });
    } else {
      this.points = [...this.points, at];
      if (this.points.length === TOOL_POINTS[this.tool].points) await this.finish();
    }
  }

  /** Measures what was pointed at, once there is enough of it. */
  async finish(): Promise<void> {
    const tool = this.tool;
    if (tool === 'select' || tool === 'place' || this.points.length < TOOL_POINTS[tool].least || this.selected === null) return;
    const points = this.points;
    this.points = [];
    const number = (text: string) => (text.trim() === '' || !Number.isFinite(Number(text)) ? null : Number(text));
    let result: TriedMeasurement['result'];
    try {
      result = await this.#api.measure({
        tool,
        points,
        sigma: number(this.sigma),
        lower: number(this.lower),
        upper: number(this.upper),
        extrapolate: this.extrapolate,
        rule: null,
      });
    } catch (e) {
      const error = toBackendError(e);
      result = { error: `${error.message} (${error.kind})` };
    }
    this.tried = [{ id: this.#next++, tool, view: this.selected, points, result }, ...this.tried].slice(0, 50);
  }

  /** Where the pointer is on the plane; one request at a time. */
  async point(at: Point | null): Promise<void> {
    if (at === null || !this.view?.fit?.has_plane || this.correction !== null) {
      this.readout = null;
      return;
    }
    if (this.#reading) return;
    this.#reading = true;
    try {
      const [p] = await this.#api.transform([at]);
      this.readout = p?.to
        ? { text: `(${p.to[0].toFixed(3)}, ${p.to[1].toFixed(3)}) ${this.view?.fit?.unit ?? ''}`, ok: true }
        : { text: p?.problem?.message ?? '', ok: false };
    } catch {
      this.readout = null;
    } finally {
      this.#reading = false;
    }
  }

  /** Saves through `write`; an existing file is replaced only on a yes. */
  async #write(path: string, write: (overwrite: boolean) => Promise<void>): Promise<boolean> {
    return this.#inOrder(() =>
      this.#guard(async () => {
        try {
          await write(false);
        } catch (e) {
          if (toBackendError(e).kind !== 'resource-exists') throw e;
          // The save dialog has asked already; the question is for paths chosen otherwise.
          if (!(await this.#app.backend.confirm(`Replace the existing file? ${path}`, { action: 'Replace', danger: true }))) return;
          await write(true);
        }
      }),
    );
  }

  async saveProject(): Promise<void> {
    const path = this.view?.file ?? (await this.#app.backend.pickResourceSavePath(`${this.view?.name || 'calibration'}.ovobservations.json`, '.ovobservations.json'));
    if (path === null) return;
    const ok = await this.#write(path, async (overwrite) => this.#accept(await this.#api.save(path, overwrite)));
    if (ok) this.notice = `Project saved: ${path}`;
  }
  async saveTarget(): Promise<void> {
    const path = await this.#app.backend.pickResourceSavePath('target.ovtarget.json', '.ovtarget.json');
    if (path !== null && (await this.#write(path, (overwrite) => this.#api.saveTarget(path, overwrite)))) this.notice = `Target saved: ${path}`;
  }
  async saveCalibration(about: About): Promise<void> {
    const name = (this.view?.fit?.reference ?? 'calibration').split('@')[0];
    const path = await this.#app.backend.pickResourceSavePath(`${name}.ovcalib.json`, '.ovcalib.json');
    if (path === null) return;
    const ok = await this.#write(path, async (overwrite) => {
      const [saved, view] = await this.#api.saveCalibration(path, about, overwrite);
      this.saved = saved;
      await this.#accept(view);
    });
    if (ok && this.saved) {
      this.notice = `Calibration saved: ${path}`;
      await this.list(path);
    }
  }

  // ---------------------------------------------- calibrations as files

  /** The calibration files the workflow reads and those opened here. */
  async refreshFiles(): Promise<void> {
    const uses = await this.#app.backend.resourceUses().catch(() => []);
    const used = uses.filter((u) => u.path !== null && u.info?.format.format === CALIBRATION).map((u) => u.path!);
    const paths = [...new Set([...this.files.map((f) => f.path), ...used])];
    for (const path of paths) await this.list(path);
  }

  async list(path: string): Promise<void> {
    let entry: ListedFile = { path, info: null, error: null, check: null };
    try {
      const info = await this.#app.backend.inspectResource(path);
      entry = { ...entry, info };
      if (info.format.format !== CALIBRATION) entry.error = `not a calibration: ${info.format.format}`;
    } catch (e) {
      entry.error = toBackendError(e).message;
    }
    const at = this.files.findIndex((f) => f.path === path);
    this.files = at < 0 ? [...this.files, entry] : this.files.map((f, i) => (i === at ? { ...entry, check: f.check } : f));
  }

  async addFile(): Promise<void> {
    const path = await this.pickFile('.ovcalib.json');
    if (path !== null) await this.list(path);
  }
  forget(path: string): void {
    this.files = this.files.filter((f) => f.path !== path);
  }
  compare(first: string, second: string): Promise<boolean> {
    this.comparison = null;
    return this.#guard(async () => {
      this.comparison = await this.#api.compare(first, second);
    });
  }
  async mark(path: string, status: string, note: string): Promise<void> {
    if (await this.#guard(async () => void (await this.#api.mark(path, status, note)))) await this.list(path);
  }
  async checkImage(path: string): Promise<void> {
    const image = (await this.#app.backend.pickImageFiles())?.[0];
    if (!image) return;
    await this.#guard(async () => {
      const reasons = await this.#api.check(path, image);
      this.files = this.files.map((f) => (f.path === path ? { ...f, check: { image, reasons } } : f));
    });
  }
  /** Adds the node that loads exactly this version to the workflow. */
  async useInWorkflow(path: string): Promise<void> {
    const node = await this.#app.useResourceFile(path);
    if (node !== null) this.notice = `The workflow reads ${path} in node \`${node}\`.`;
    else this.error = this.#app.error;
  }
}
