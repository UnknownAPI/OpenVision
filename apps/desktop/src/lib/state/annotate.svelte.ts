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
export type AnnotateTool = 'select' | 'brush' | 'eraser' | 'fill' | 'assist' | 'assist-box' | { draw: TypeId };

/** Distance of a duplicate from the original, in pixels. */
const APART = 10;

/** How a picture is looked at. */
export class Look {
  view = $state.raw<ViewTransform>({ scale: 1, x: 0, y: 0 });
  opacity = $state(0.45);
  labels = $state(true);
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
  suggestion = $state.raw<{ found: Suggestion; shown: ShownSample } | null>(null);
  assisting = $state(false);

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
    this.index = null;
    this.id = null;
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
    if (id !== this.id) {
      this.select([]);
      this.forgetPrompts();
      this.role = null;
    }
    this.id = id;
    this.index = index;
    await this.#data.guard(() => this.refresh());
  }

  /** Reads the sample and its picture again. */
  async refresh(applied?: Applied): Promise<void> {
    const id = this.id;
    if (id === null || this.#data.path === null) return;
    const turn = ++this.#asked;
    const version = this.#data.version;
    const role = this.role;
    const [sample, shown] = await Promise.all([
      this.#data.ask({ op: 'sample', sample: id }),
      this.#data.api.show(this.#data.path, version, { of: 'sample', sample: id, ...(role === null ? {} : { role }) }, [...this.hidden], 'main'),
    ]);
    if (turn !== this.#asked) return;
    const before = this.annotations;
    this.sample = sample;
    this.shown = shown;
    const made = (applied?.annotations ?? []).filter((a) => this.annotations.has(a) && !before.has(a));
    // The handle that was taken belongs to what was selected then.
    if (made.length > 0) this.select(made);
    else this.select(this.selected.filter((a) => this.annotations.has(a)), this.handle);
  }

  /** The next or previous sample of the list. */
  async step(by: 1 | -1): Promise<void> {
    const next = (this.index ?? -1) + by;
    if (next < 0 || next >= this.#data.total) return;
    let row = this.#data.row(next);
    if (!row) {
      this.#data.need(next, next);
      const page = await this.#data.answer({ op: 'page', query: this.#data.query as Loose<Query>, sort: this.#data.sort, offset: next, limit: 1 });
      row = page?.rows[0];
    }
    if (row) await this.open(row.id, next);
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

  async compare(id: string | null): Promise<void> {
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
      this.beside = { id, sample, shown };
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

  /** A stroke of the brush or eraser: on the selected area, or a new one. */
  async stroke(path: Point[], erase: boolean): Promise<void> {
    if (this.id === null || path.length === 0) return;
    const target = this.only;
    const on = target !== null && !target.locked && (erase || target.class === this.cls || this.cls === null);
    if (on) await this.change({ set: 'paint', path, radius: this.radius, erase, exclusive: this.exclusive });
    else if (!erase && this.cls !== null) {
      await this.#data.edit({ edit: 'draw_mask', sample: this.id, class: this.cls, path, radius: this.radius, exclusive: this.exclusive, ...this.#image() });
    }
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
    if (this.handle !== null) {
      const handle = this.handle;
      this.handle = null;
      await this.change({ set: 'remove_vertex', handle });
    } else await this.#data.edit({ edit: 'remove_annotations', sample: this.id, annotations: this.selected });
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
        const rules = this.assistant.rules.map((r) => this.#ruled(r)) as Loose<OutputRule>[];
        mask = undefined;
        try {
          const found = await this.#data.ask({ op: 'assist', workflow: use as Loose<WorkflowUse>, request: { sample: id, prompts, rules } }, undefined, question);
          if (!wanted() || this.#again) continue;
          const shown = await this.#data.api.show(path, this.#data.version, { of: 'given', sample: id, annotations: found.annotations }, [], 'suggestion');
          if (wanted() && !this.#again) this.suggestion = { found, shown };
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

  /** Stores the suggestion as proposals; they are confirmed like any other. */
  async accept(): Promise<void> {
    const suggestion = this.suggestion;
    if (this.id === null || !suggestion || suggestion.found.annotations.length === 0) return;
    const applied = await this.#data.edit({ edit: 'annotate', sample: this.id, annotations: suggestion.found.annotations as Loose<typeof suggestion.found.annotations> });
    if (applied) this.forgetPrompts();
  }
}
