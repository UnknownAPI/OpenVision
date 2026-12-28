// The annotation editor's state: the sample on screen, what is selected
// and which tool is used. A finished gesture is one change sent to the
// service; what it means for a geometry is the type's own business there.

import type { Annotation } from '$lib/bindings/data/Annotation';
import type { AnnotationChange } from '$lib/bindings/data/AnnotationChange';
import type { Applied } from '$lib/bindings/data/Applied';
import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import type { DrawnAnnotation } from '$lib/bindings/data/DrawnAnnotation';
import type { MaskOperation } from '$lib/bindings/data/MaskOperation';
import type { OutputRule } from '$lib/bindings/data/OutputRule';
import type { Query } from '$lib/bindings/data/Query';
import type { DataEdit } from '$lib/bindings/data/DataEdit';
import type { Assumption } from '$lib/bindings/Assumption';
import type { Carried } from '$lib/bindings/data/Carried';
import type { Form } from '$lib/graph/forms.svelte';
import type { Geometry } from '$lib/bindings/data/Geometry';
import type { ReviewState } from '$lib/bindings/data/ReviewState';
import type { Sample } from '$lib/bindings/data/Sample';
import type { Suggestion } from '$lib/bindings/data/Suggestion';
import type { WorkflowUse } from '$lib/bindings/data/WorkflowUse';
import type { Gesture } from '$lib/bindings/Gesture';
import type { TypeId } from '$lib/bindings/TypeId';
import type { Loose, ShownSample } from '$lib/backend/data';
import type { ViewTransform } from '$lib/viewer/transform';
import type { DataModel } from './data.svelte';
import { WorkflowChoice } from './workflow-choice.svelte';

export type Point = [number, number];
/** The prompts an answer of the assistant is for: how many points of each kind, and the box. */
export interface AskedPrompts {
  positive: number;
  negative: number;
  corners: [Point, Point] | null;
}
const same = (a: [Point, Point] | null, b: [Point, Point] | null) => JSON.stringify(a) === JSON.stringify(b);
export type AnnotateTool = 'select' | 'brush' | 'eraser' | 'fill' | 'assist' | 'assist-box' | { draw: TypeId };

/** Distance of a duplicate from the original, in pixels. */
const APART = 10;
/** A sample that takes longer to arrive than this is told of, in ms. */
const LATE = 150;

/** How a picture is looked at. */
export class Look {
  view = $state.raw<ViewTransform>({ scale: 1, x: 0, y: 0 });
  opacity = $state(0.45);
  labels = $state(true);
}

/** A stroke of the brush from where it was let go of until the service has answered. */
export interface Stroke {
  sample: string;
  path: Point[];
  radius: number;
  erase: boolean;
  color: string;
}

export class AnnotateModel {
  readonly #data: DataModel;

  /** The sample's place in the list, for the next and the previous one. */
  index = $state<number | null>(null);
  id = $state<string | null>(null);
  role = $state<string | null>(null);
  sample = $state.raw<Sample | null>(null);
  shown = $state.raw<ShownSample | null>(null);
  /** Annotations selected, the last one first. */
  selected = $state.raw<string[]>([]);
  handle = $state<string | null>(null);

  tool = $state.raw<AnnotateTool>('select');
  /** The class new annotations get. */
  cls = $state<string | null>(null);
  /** The tool each class was last drawn with. */
  readonly used = new Map<string, AnnotateTool>();
  radius = $state(8);
  /** Painting takes pixels away from the other areas. */
  exclusive = $state(false);
  /** Classes and annotations not shown. */
  hidden = $state.raw<ReadonlySet<string>>(new Set());
  opacity = $state(0.45);
  labels = $state(true);
  /** Where the picture is on screen, shared by the pictures side by side. */
  view = $state.raw<ViewTransform>({ scale: 1, x: 0, y: 0 });

  /** Another sample beside this one. */
  beside = $state.raw<{ id: string; shown: ShownSample; sample: Sample } | null>(null);
  /** Whether the person wants both pictures to move together. */
  link = $state(true);
  /** Where the other picture is while they do not. */
  other = new Look();

  clipboard = $state.raw<{ sample: string; annotations: string[] } | null>(null);

  /** The workflow that finds what is pointed at. */
  readonly assistant: WorkflowChoice;
  positive = $state.raw<Point[]>([]);
  negative = $state.raw<Point[]>([]);
  corners = $state.raw<[Point, Point] | null>(null);
  /** What the assistant found, and for which of the prompts: how many points of each kind and which box. */
  suggestion = $state.raw<{ found: Suggestion; shown: ShownSample; prompts: AskedPrompts } | null>(null);
  /**
   * The suggestion answers the prompts there are now. While newer ones are
   * being answered it is an answer to something else: drawn faint, never kept.
   */
  readonly fresh = $derived.by(() => {
    const asked = this.suggestion?.prompts;
    return !!asked && asked.positive === this.positive.length && asked.negative === this.negative.length && same(asked.corners, this.corners);
  });
  /** The prompts given since the suggestion shown was asked for: drawn as waiting while they are answered. */
  readonly waiting = $derived.by(() => {
    const asked = this.suggestion?.prompts;
    return {
      positive: this.positive.slice(asked?.positive ?? 0),
      negative: this.negative.slice(asked?.negative ?? 0),
      corners: asked && same(asked.corners, this.corners) ? null : this.corners,
    };
  });
  assisting = $state(false);

  /** The sample asked for. The one on screen is still the last one, by name, picture and tools. */
  opening = $state.raw<{ id: string; index: number | null } | null>(null);
  /** The sample that was annotated last, when the dataset was open before. */
  last = $state<string | null>(null);
  /** That takes long enough to be told. */
  late = $state(false);
  /** Where a step leads that was made before the last one arrived. */
  #going: number | null = null;
  /** Painted and not answered yet: drawn until it is. */
  strokes = $state.raw<Stroke[]>([]);
  /** The area the strokes since then went to. */
  #painted: { sample: string; class: string; id: string } | null = null;

  #asked = 0;
  /** The question on its way; none once it is not wanted any more. */
  #question: number | null = null;
  /** Whether prompts were given since it was asked. */
  #again = false;

  constructor(data: DataModel) {
    this.#data = data;
    this.assistant = new WorkflowChoice(data);
  }

  reset(): void {
    this.last = null;
    this.index = null;
    this.id = null;
    this.opening = null;
    this.late = false;
    this.#going = null;
    this.strokes = [];
    this.#painted = null;
    this.role = null;
    this.sample = null;
    this.shown = null;
    this.beside = null;
    this.clipboard = null;
    this.hidden = new Set();
    this.cls = null;
    this.used.clear();
    this.tool = 'select';
    this.select([]);
    this.forgetPrompts();
  }

  readonly annotations = $derived<ReadonlyMap<string, Annotation>>(new Map((this.sample?.annotations ?? []).map((a) => [a.id, a])));
  /** The one annotation selected. */
  readonly only = $derived<Annotation | null>(this.selected.length === 1 ? (this.annotations.get(this.selected[0]!) ?? null) : null);
  readonly definition = $derived.by<ClassDefinition | null>(() => (this.cls === null ? null : (this.#data.classes.get(this.cls) ?? null)));
  readonly locked = $derived.by(
    () => !this.#data.draft || (this.#data.overview?.header.partitions.some((p) => p.locked && p.id === this.sample?.partition) ?? false),
  );

  /** Positions only correspond between images of the same size. */
  readonly linkable = $derived(
    this.beside !== null && this.shown !== null && this.beside.shown.drawing.width === this.shown.drawing.width && this.beside.shown.drawing.height === this.shown.drawing.height,
  );
  readonly linked = $derived(this.link && this.linkable);

  /** The types annotations of the class can be drawn as, with their gesture. */
  typesOf(definition: ClassDefinition | null): { id: TypeId; name: string; gesture: Gesture }[] {
    if (!definition || definition.role === 'label') return [];
    const types = [...this.#data.app.types.values()];
    return types
      .filter((t) => t.creation && (definition.types?.length ? definition.types.includes(t.id) : true))
      .map((t) => ({ id: t.id, name: t.display_name, gesture: t.creation! }));
  }
  /** Whether the brush can make annotations of the class. */
  paints(definition: ClassDefinition | null): boolean {
    if (!definition || definition.role === 'label') return false;
    return !definition.types?.length || definition.types.some((t) => !this.#data.app.types.get(t)?.creation);
  }

  // Looking ----------------------------------------------------------------

  async open(id: string, index: number | null = null): Promise<void> {
    const opening = { id, index };
    this.opening = opening;
    // An answer about the sample that is left is not waited for.
    if (id !== this.id) this.forgetPrompts();
    const told = setTimeout(() => (this.late = this.opening !== null), LATE);
    await this.#data.guard(() => this.refresh());
    clearTimeout(told);
    if (this.opening === opening) {
      // It could not be read, and the message says why.
      this.opening = null;
      this.#going = null;
      if (this.id === null) [this.id, this.index] = [id, index];
    }
    if (this.opening === null) this.late = false;
  }

  /** Reads the sample and its picture again. */
  async refresh(applied?: Applied): Promise<void> {
    const { opening } = this;
    const id = opening?.id ?? this.id;
    if (id === null || this.#data.path === null) return;
    const turn = ++this.#asked;
    const version = this.#data.version;
    const role = id === this.id ? this.role : null;
    const [sample, shown] = await Promise.all([
      this.#data.ask({ op: 'sample', sample: id }),
      this.#data.api.show(this.#data.path, version, { of: 'sample', sample: id, ...(role === null ? {} : { role }) }, [...this.hidden], 'main'),
    ]);
    if (turn !== this.#asked) return;
    const before = this.annotations;
    // Name, picture, annotations and what the tools act on change at once.
    if (opening !== null && opening === this.opening) {
      if (id !== this.id) {
        this.select([]);
        this.forgetPrompts();
        this.role = null;
      }
      this.id = id;
      this.index = opening.index;
      this.opening = null;
      this.#going = null;
    }
    this.sample = sample;
    this.shown = shown;
    const made = (applied?.annotations ?? []).filter((a) => this.annotations.has(a) && !before.has(a));
    // The handle that was taken belongs to what was selected then.
    if (made.length > 0) this.select(made);
    else this.select(this.selected.filter((a) => this.annotations.has(a)), this.handle);
    // The last corner went: the one before it is the last now.
    if (this.handle !== null && this.taken === null) this.handle = this.#handles.filter((h) => h.role === 'vertex').at(-1)?.id ?? null;
  }

  readonly #handles = $derived(this.only === null ? [] : (this.shown?.drawing.annotations.find((a) => a.id === this.only!.id)?.overlay?.handles ?? []));
  /** The handle that is chosen, as it is drawn. */
  readonly taken = $derived(this.#handles.find((h) => h.id === this.handle) ?? null);
  /** Delete takes this corner, and not the annotation. */
  readonly corner = $derived(this.taken?.role === 'vertex' ? this.taken : null);

  /** The next or previous handle of the one annotation that is chosen. */
  takeNext(by: 1 | -1): void {
    const all = this.#handles;
    const at = all.findIndex((h) => h.id === this.handle);
    if (all.length > 0) this.handle = all[by === 1 ? (at + 1) % all.length : (at <= 0 ? all.length : at) - 1]!.id;
  }

  /** The next or previous sample of the list. */
  async step(by: 1 | -1): Promise<void> {
    // Pressed again before the last one arrived: one further.
    const next = (this.#going ?? (await this.#place(by))) + by;
    if (next < 0 || next >= this.#data.total) return;
    this.#going = next;
    let row = this.#data.row(next);
    if (!row) {
      this.#data.need(next, next);
      const page = await this.#data.answer({ op: 'page', query: this.#data.query as Loose<Query>, sort: this.#data.sort, offset: next, limit: 1 });
      row = page?.rows[0];
    }
    // Another step was made meanwhile: this one is only passed.
    if (this.#going !== next) return;
    if (row) await this.open(row.id, next);
    else this.#going = null;
  }
  /** Where the sample on screen is in the list as it is filtered and sorted now. */
  async #place(by: 1 | -1): Promise<number> {
    const { index, id } = this;
    if (index === null || id === null) return -1;
    const here = this.#data.row(index);
    if (!here || here.id === id) return index;
    // Where it was stands the one that came after it.
    return this.#data.placeOf(id) ?? (by === 1 ? index - 1 : index);
  }

  select(ids: string[], handle: string | null = null): void {
    this.selected = ids;
    this.handle = ids.length === 1 ? handle : null;
  }
  toggle(id: string): void {
    this.select(this.selected.includes(id) ? this.selected.filter((a) => a !== id) : [id, ...this.selected]);
  }
  selectAll(): void {
    this.select((this.shown?.drawing.annotations ?? []).filter((a) => this.visible(a)).map((a) => a.id));
  }

  visible(a: DrawnAnnotation): boolean {
    return !this.hidden.has(a.id) && !this.hidden.has(a.class);
  }
  async hide(what: string): Promise<void> {
    const next = new Set(this.hidden);
    if (!next.delete(what)) next.add(what);
    this.hidden = next;
    await this.#data.guard(() => this.refresh());
  }

  /** The sample asked for last beside the first: a late answer for another is dropped. */
  #besideAsked = 0;
  async compare(id: string | null): Promise<void> {
    const turn = ++this.#besideAsked;
    if (id === null || this.#data.path === null) {
      this.beside = null;
      return;
    }
    const path = this.#data.path;
    await this.#data.guard(async () => {
      const [sample, shown] = await Promise.all([
        this.#data.ask({ op: 'sample', sample: id }),
        this.#data.api.show(path, this.#data.version, { of: 'sample', sample: id }, [...this.hidden], 'beside'),
      ]);
      if (turn === this.#besideAsked) this.beside = { id, sample, shown };
    });
  }

  // Drawing ----------------------------------------------------------------

  #image(): { image?: string } {
    return this.role === null ? {} : { image: this.role };
  }

  async draw(type: TypeId, points: Point[]): Promise<void> {
    if (this.id === null || this.cls === null) return;
    await this.#data.edit({ edit: 'draw', sample: this.id, class: this.cls, type, points, ...this.#image() });
  }

  /** A shape from another picture, to be confirmed or corrected here. */
  async propose(geometry: Geometry, form: Form, assume: Assumption | null): Promise<boolean> {
    let made: string[] | null = null;
    await this.#data.change(async () => {
      const { applied } = await this.carried(geometry, form, assume, true);
      made = applied?.annotations ?? null;
      return applied;
    });
    if (made) this.select(made);
    return made !== null;
  }
  /** What the service says of a shape of another picture on this sample, and with `apply` makes of it. */
  carried(shape: Geometry, form: Form, assume: Assumption | null, apply: boolean): Promise<Carried> {
    const { drawn, picture, from } = form;
    if (this.id === null || this.cls === null) return Promise.reject(new Error('no sample is annotated'));
    const origin = drawn && drawn.dataset === this.#data.path ? { sample: drawn.sample, annotation: drawn.annotation, ...(drawn.image ? { image: drawn.image } : {}) } : {};
    return this.#data.ask({ op: 'carry', sample: this.id, class: this.cls, shape, from: { name: from, picture, ...origin }, ...this.#image(), ...(assume ? { assume } : {}), apply }, null);
  }

  /** A stroke of the brush or eraser: on the selected area, or a new one. */
  async stroke(path: Point[], erase: boolean, color = '#ffffff'): Promise<void> {
    const { id: sample, cls, radius, exclusive, only } = this;
    if (sample === null || path.length === 0) return;
    const target = only !== null && !only.locked && (erase || only.class === cls || cls === null) ? only.id : null;
    const image = this.#image();
    const drawn: Stroke = { sample, path, radius, erase, color };
    if (this.strokes.length === 0) this.#painted = null;
    this.strokes = [...this.strokes, drawn];
    await this.#data.edit(() => {
      // The hand is faster than the answer: the area the stroke before this one made is meant.
      const made = this.#painted;
      const on = target ?? (made?.sample === sample && (erase || made.class === cls) ? made.id : null);
      if (on !== null) return { edit: 'change', sample, annotations: [on], change: { set: 'paint', path, radius, erase, exclusive } };
      return erase || cls === null ? null : { edit: 'draw_mask', sample, class: cls, path, radius, exclusive, ...image };
    }, ({ annotations }) => {
      const made = annotations?.[0];
      if (made && cls !== null && target === null && !erase) this.#painted = { sample, class: cls, id: made };
    });
    this.strokes = this.strokes.filter((s) => s !== drawn);
  }

  /** One change of the selected annotations. */
  async change(change: Loose<AnnotationChange>): Promise<void> {
    if (this.id === null || this.selected.length === 0) return;
    await this.#data.edit({ edit: 'change', sample: this.id, annotations: this.selected, change });
  }
  async translate(dx: number, dy: number): Promise<void> {
    if (dx === 0 && dy === 0) return;
    await this.change({ set: 'transform', matrix: [1, 0, dx, 0, 1, dy, 0, 0, 1] });
  }
  async combine(operation: MaskOperation): Promise<void> {
    const [first, ...others] = this.selected;
    if (this.id === null || first === undefined || others.length === 0) return;
    await this.#data.edit({ edit: 'change', sample: this.id, annotations: [first], change: { set: 'combine', with: others, operation } });
  }
  async remove(): Promise<void> {
    if (this.id === null || this.selected.length === 0) return;
    // The next corner is chosen then: pressing again takes that one, and never the whole.
    if (this.corner) await this.change({ set: 'remove_vertex', handle: this.corner.id });
    else await this.#data.edit({ edit: 'remove_annotations', sample: this.id, annotations: this.selected });
  }
  async duplicate(): Promise<void> {
    if (this.id === null || this.selected.length === 0) return;
    await this.#data.edit({ edit: 'copy', sample: this.id, annotations: this.selected, to: this.id, offset: [APART, APART] });
  }
  copy(): void {
    if (this.id !== null && this.selected.length > 0) this.clipboard = { sample: this.id, annotations: this.selected };
  }
  async paste(): Promise<void> {
    const from = this.clipboard;
    if (this.id === null || from === null) return;
    const apart = from.sample === this.id ? APART : 0;
    await this.#data.edit({ edit: 'copy', sample: from.sample, annotations: from.annotations, to: this.id, offset: [apart, apart] });
  }
  /** The shapes that are suggested and nobody decided on, in their order. */
  get undecided(): string[] {
    return (this.sample?.annotations ?? []).filter((a) => a.geometry && a.state === 'proposed').map((a) => a.id);
  }
  /**
   * Takes or strikes what is selected, if it is suggested, and goes to the next
   * one that is; where nothing is selected, the first press shows which.
   */
  async decide(state: 'accepted' | 'rejected'): Promise<void> {
    const open = this.undecided;
    if (this.selected.length === 0) return this.select(open.slice(0, 1));
    if (!this.selected.every((id) => open.includes(id))) return;
    const at = open.indexOf(this.selected.at(-1)!);
    const next = [...open.slice(at + 1), ...open.slice(0, at)].find((id) => !this.selected.includes(id));
    await this.review(state);
    if (next !== undefined && this.undecided.includes(next)) this.select([next]);
  }
  async review(state: ReviewState, note = ''): Promise<void> {
    if (this.id === null || this.selected.length === 0) return;
    await this.#data.edit({ edit: 'review', sample: this.id, annotations: this.selected, state, ...(note.trim() === '' ? {} : { note: note.trim() }) });
  }
  /** Says or takes back that a label holds for the sample. */
  async label(cls: string, present: boolean): Promise<void> {
    if (this.id !== null) await this.#data.edit({ edit: 'label', samples: [this.id], class: cls, present });
  }

  // Assistance -------------------------------------------------------------

  forgetPrompts(): void {
    this.#dropQuestion();
    this.positive = [];
    this.negative = [];
    this.corners = null;
    this.suggestion = null;
  }

  /** A point on the object, or beside it; or the box around it. */
  async prompt(what: { positive: Point } | { negative: Point } | { corners: [Point, Point] }): Promise<void> {
    if ('positive' in what) this.positive = [...this.positive, what.positive];
    else if ('negative' in what) this.negative = [...this.negative, what.negative];
    else this.corners = what.corners;
    await this.assist();
  }

  /** An answer that was not given yet is not wanted any more. */
  #dropQuestion(): void {
    if (this.#question !== null) void this.#data.api.cancel(this.#question);
    this.#question = null;
    this.#again = false;
    this.assisting = false;
  }

  /** Whether the assistant is told of points. */
  readonly points = $derived.by(() => this.assistant.ready && Object.values(this.assistant.inputs).some((i) => i.from === 'positive_points'));

  /** Whether the assistant can start from what it found. */
  readonly refines = $derived.by(
    () => this.suggestion?.found.annotations.length === 1 && Object.values(this.assistant.use?.setup?.inputs ?? {}).some((from) => from?.from === 'mask'),
  );

  /**
   * Asks with every prompt given so far. What is given while a question is on
   * its way is asked once that is answered, which is soon: the assistant then
   * knows the picture. Only the answer to the newest prompts is shown, and
   * none for a sample that was left. With `refine` it starts from the area
   * it found.
   */
  async assist(refine = false): Promise<void> {
    const [id, path, use] = [this.id, this.#data.path, this.assistant.use];
    if (id === null || path === null || use === null) return;
    if (this.#question !== null) {
      this.#again = true;
      return;
    }
    const question = this.#data.newTask();
    const wanted = () => this.#question === question;
    this.#question = question;
    this.assisting = true;
    let mask = refine ? this.suggestion?.found.annotations[0]?.geometry : undefined;
    await this.#data.guard(async () => {
      do {
        this.#again = false;
        const prompts = { positive: this.positive, negative: this.negative, ...(this.corners ? { corners: this.corners } : {}), ...(mask ? { mask } : {}) };
        const asked: AskedPrompts = { positive: this.positive.length, negative: this.negative.length, corners: this.corners };
        const rules = this.assistant.rules.map((r) => this.#ruled(r)) as Loose<OutputRule>[];
        mask = undefined;
        try {
          const found = await this.#data.ask({ op: 'assist', workflow: use as Loose<WorkflowUse>, request: { sample: id, prompts, rules } }, undefined, question);
          if (!wanted() || this.#again) continue;
          const shown = await this.#data.api.show(path, this.#data.version, { of: 'given', sample: id, annotations: found.annotations }, [], 'suggestion');
          if (wanted() && !this.#again) this.suggestion = { found, shown, prompts: asked };
        } catch (problem) {
          // That a question was given up is no problem to tell.
          if (wanted()) throw problem;
        }
      } while (wanted() && this.#again);
    });
    if (!wanted()) return;
    this.#question = null;
    this.assisting = false;
  }
  /** What is found gets the class chosen in the editor. */
  #ruled(rule: OutputRule): OutputRule {
    return rule.becomes.as === 'annotations' && this.cls !== null ? { ...rule, becomes: { ...rule.becomes, class: this.cls } } : rule;
  }

  /** Stores the suggestion as proposals; they are confirmed like any other. An answer to earlier prompts is not kept. */
  async accept(): Promise<void> {
    const suggestion = this.suggestion;
    if (this.id === null || !suggestion || !this.fresh || suggestion.found.annotations.length === 0) return;
    const applied = await this.#data.edit({ edit: 'annotate', sample: this.id, annotations: suggestion.found.annotations as Loose<typeof suggestion.found.annotations> });
    if (applied) this.forgetPrompts();
  }
}
