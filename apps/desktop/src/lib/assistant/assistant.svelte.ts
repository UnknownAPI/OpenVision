// The assistant as the window shows it (spec section 8). The conversation is
// the host's: this model reads its state and the events of the turn in
// progress, and passes the person's decisions on. Changes to a document are
// proposals the person accepts; an accepted one comes back through the
// document's own refresh (`AppModel.refresh`, in order with every other change).

import type { AssistantApi } from '$lib/backend/assistant';
import type { ApprovalRequest } from '$lib/bindings/assistant/ApprovalRequest';
import type { AssistantEvent } from '$lib/bindings/assistant/AssistantEvent';
import type { ContextCard } from '$lib/bindings/assistant/ContextCard';
import type { ImageAttachment } from '$lib/bindings/assistant/ImageAttachment';
import type { PointedShape } from '$lib/bindings/assistant/PointedShape';
import type { NumberCheck } from '$lib/bindings/assistant/NumberCheck';
import type { Entry } from '$lib/bindings/assistant/Entry';
import type { Evidence } from '$lib/bindings/assistant/Evidence';
import type { HostState } from '$lib/bindings/assistant/HostState';
import type { Listed } from '$lib/bindings/assistant/Listed';
import type { Mode } from '$lib/bindings/assistant/Mode';
import type { Proposal } from '$lib/bindings/assistant/Proposal';
import type { ProviderView } from '$lib/bindings/assistant/ProviderView';
import type { ProjectPolicy } from '$lib/bindings/assistant/ProjectPolicy';
import type { TransferKind } from '$lib/bindings/assistant/TransferKind';
import type { TurnEnd } from '$lib/bindings/assistant/TurnEnd';

/** The image the viewer shows, and the part of it in view (`null`: all of it). */
export interface ViewedImage {
  handle: number;
  /** What the person sees it as: `node.port`, or a pinned image's name. */
  label: string;
  width: number;
  height: number;
  frame: string | null;
  region: { x: number; y: number; width: number; height: number } | null;
}

/** What the model needs of the window. */
export interface AssistantHost {
  readonly backend: { assistant: AssistantApi; confirm(message: string, sure?: { action?: string; danger?: boolean }): Promise<boolean> };
  readonly active: {
    id: number | null;
    doc: { path: string | null } | null;
    selection: string[];
    viewing: ViewedImage | null;
    refresh(): Promise<boolean>;
    revealNode(subgraph: null, node: string): void;
    showHandle(handle: number): boolean;
  };
  readonly project: { folder: string | null };
}

/** One line of the conversation as it is drawn. */
export type Item =
  | { kind: 'user'; text: string; references: string[] }
  | { kind: 'answer'; text: string; streaming: boolean; numbers?: NumberCheck[] }
  | { kind: 'step'; id: string; tool: string; ok: boolean | null; evidence: Evidence | null; summary: string; detail: unknown }
  | { kind: 'proposal'; proposal: Proposal }
  | { kind: 'pointed'; reference: string; count: number; note: string; image: number | null }
  | { kind: 'approval'; request: ApprovalRequest; open: boolean }
  | { kind: 'notice'; text: string }
  | { kind: 'error'; code: string; message: string };

export const MODES: { id: Mode; name: string; hint: string }[] = [
  { id: 'read_and_explain', name: 'Explain', hint: 'Reads the project and explains; changes nothing and runs nothing.' },
  { id: 'suggest', name: 'Suggest', hint: 'Reads, and proposes changes you accept or reject.' },
  { id: 'interactive', name: 'Interactive', hint: 'Also runs workflows and checks; changes stay proposals.' },
  { id: 'experiment', name: 'Experiment', hint: 'Also writes experiment files and starts trainings, each with your approval.' },
];

export const KINDS: Record<TransferKind, string> = {
  project_text: 'project text',
  workflow_structure: 'workflow structure',
  image: 'images',
  dataset_statistics: 'dataset statistics',
};

/** How often the events of a turn are read while it runs. */
const PACE = 120;

const dir = (path: string) => path.replace(/[\\/][^\\/]*$/, '');

/** How an attached image is named to the person. */
export const nameOf = (i: ViewedImage): string =>
  i.region === null ? i.label : `${i.label} (${i.region.width}×${i.region.height} at ${i.region.x}, ${i.region.y})`;

const refOf = (i: ViewedImage): NonNullable<ContextCard['image']> => ({
  reference: i.label,
  width: i.width,
  height: i.height,
  frame: i.frame,
  region: i.region === null ? null : [i.region.x, i.region.y, i.region.width, i.region.height],
});

export class AssistantModel {
  readonly #host: AssistantHost;
  open = $state(false);
  provider = $state.raw<ProviderView | null>(null);
  state = $state.raw<HostState | null>(null);
  /** The turn in progress, as its events say. */
  live = $state.raw<Item[]>([]);
  running = $state(false);
  /** What the last turn waits for. */
  waiting = $state.raw<TurnEnd | null>(null);
  error = $state<string | null>(null);
  draft = $state('');
  /** Nodes the next message is about. */
  references = $state.raw<string[]>([]);
  /** What the project allows; `null` until a folder is known. */
  policy = $state.raw<ProjectPolicy | null>(null);
  /** Regions the assistant pointed out in this session, over the image they were shown on. */
  pointed = $state.raw<{ document: string; image: number; frame: string; shapes: PointedShape[]; note: string }[]>([]);
  /** The proposal being tried on a copy. */
  trying = $state<string | null>(null);
  /** Images the next message is about: the backend reads their pixels. */
  images = $state.raw<ViewedImage[]>([]);
  conversations = $state.raw<Listed[]>([]);
  /** The folder of the conversation. */
  root = $state<string | null>(null);
  /** Turns begun: an answer for an older one is not shown. */
  #turn = 0;
  #seen = 0;
  #adopted = new Map<number, string>();
  #timer: ReturnType<typeof setTimeout> | null = null;

  constructor(host: AssistantHost) {
    this.#host = host;
  }

  get #api(): AssistantApi {
    return this.#host.backend.assistant;
  }

  /** The boundary, for the setup of the provider. */
  get backend(): AssistantApi {
    return this.#api;
  }

  readonly mode: Mode = $derived(this.state?.mode ?? 'suggest');
  readonly configured = $derived(this.provider?.fixture === true || (this.provider?.settings?.model ?? null) !== null);

  /** The conversation as it is drawn: what is kept, then the turn in progress. */
  readonly items: Item[] = $derived([...itemsOf(this.state), ...this.live]);

  /** The folder the assistant works in: the project's, or the workflow's. */
  #folder(): string | null {
    const path = this.#host.active.doc?.path ?? null;
    return this.#host.project.folder ?? (path ? dir(path) : null);
  }

  /**
   * Whether a command that answers nothing succeeded. Such a command answers
   * `null` through Tauri, which `#guard` would take for a failure.
   */
  async #done(work: () => Promise<unknown>): Promise<boolean> {
    return (await this.#guard(async () => (await work(), true))) === true;
  }

  async #guard<T>(work: () => Promise<T>): Promise<T | null> {
    try {
      this.error = null;
      return await work();
    } catch (e) {
      this.error = (e as { message?: string }).message ?? String(e);
      return null;
    }
  }

  /** Opens the sheet; the provider is read when it is not known yet. */
  async show(): Promise<void> {
    this.open = true;
    if (this.provider === null) await this.#guard(async () => (this.provider = await this.#api.settings()));
  }

  hide(): void {
    this.open = false;
  }

  /** Reads what the project of the conversation allows. */
  async loadPolicy(): Promise<void> {
    const root = this.#folder();
    this.policy = root === null ? null : await this.#guard(() => this.#api.policy(root));
  }

  /**
   * The person's choice for the project. Forbidding applies at once to the
   * open conversation; allowing again applies from the next one.
   */
  async setRemoteForbidden(on: boolean): Promise<void> {
    const root = this.#folder();
    if (root === null) return;
    const kept = await this.#guard(() => this.#api.setPolicy(root, on));
    if (kept) this.policy = kept;
  }

  async #ensure(): Promise<boolean> {
    if (this.state !== null && this.root === this.#folder()) return true;
    const root = this.#folder();
    if (root === null) {
      this.error = 'Open a project folder or save the workflow first: the assistant works in a folder.';
      return false;
    }
    const started = await this.#guard(() => this.#api.start(root, this.mode, null));
    if (!started) return false;
    this.root = root;
    this.state = started;
    this.#adopted.clear();
    return true;
  }

  /** A new conversation in the same folder. */
  async fresh(): Promise<void> {
    const root = this.#folder();
    if (root === null || this.running) return;
    const started = await this.#guard(() => this.#api.start(root, this.mode, null));
    if (!started) return;
    this.root = root;
    this.state = started;
    this.live = [];
    this.pointed = [];
    this.waiting = null;
    this.#adopted.clear();
  }

  /** A kept conversation again. */
  async resume(id: string): Promise<void> {
    const root = this.#folder();
    if (root === null || this.running) return;
    const started = await this.#guard(() => this.#api.start(root, this.mode, id));
    if (!started) return;
    this.root = root;
    this.state = started;
    this.live = [];
    this.pointed = [];
    this.waiting = null;
    this.#adopted.clear();
  }

  /** Another title for a kept conversation; the open one keeps it at once. */
  async renameConversation(id: string, title: string): Promise<void> {
    const root = this.#folder();
    const name = title.trim();
    if (root === null || name === '') return;
    const open = this.state?.conversation.id === id;
    if (open) await this.#guard(() => this.#api.rename(name));
    else await this.#guard(() => this.#api.renameConversation(root, id, name));
    if (open) await this.#reload();
    await this.listConversations();
  }

  /** Deletes a conversation after the person confirms. Nothing it refers to is deleted. */
  async deleteConversation(id: string): Promise<void> {
    const root = this.#folder();
    if (root === null || this.running) return;
    const listed = this.conversations.find((c) => c.id === id);
    const sure = await this.#host.backend.confirm(
      `Delete the conversation "${listed?.title ?? id}"? It cannot be restored. No workflow, model, study or experiment it refers to is deleted.`,
      { action: 'Delete', danger: true },
    );
    if (!sure) return;
    if (!(await this.#done(() => this.#api.deleteConversation(root, id)))) return;
    if (this.state?.conversation.id === id) await this.fresh();
    await this.listConversations();
  }

  /** Keeps a conversation as Markdown where the person chooses. */
  async exportConversation(id: string): Promise<string | null> {
    const root = this.#folder();
    if (root === null) return null;
    const title = this.conversations.find((c) => c.id === id)?.title ?? 'conversation';
    const suggested = `${title.replace(/[^\w\- ]+/g, '').trim() || 'conversation'}.md`;
    return (await this.#guard(() => this.#api.exportTo(root, id, suggested))) ?? null;
  }

  async listConversations(): Promise<void> {
    const root = this.#folder();
    if (root === null) return;
    const listed = await this.#guard(() => this.#api.conversations(root));
    if (listed) this.conversations = listed;
  }

  /** The tools' name for the document one works on. */
  async #document(): Promise<string | null> {
    const id = this.#host.active.id;
    if (id === null) return null;
    const known = this.#adopted.get(id);
    if (known) return known;
    const named = await this.#guard(() => this.#api.attach(id));
    if (named) this.#adopted.set(id, named);
    return named;
  }

  #card(document: string | null, extra: Partial<ContextCard> = {}): ContextCard {
    const selection = [...new Set([...this.references, ...this.#host.active.selection])];
    return {
      project: this.#host.project.folder,
      place: 'workflow',
      workflow: document === null ? null : { document, path: null, revision: 0, content_hash: '', errors: 0, warnings: 0 },
      selection,
      image: this.images.length === 0 ? null : refOf(this.images[0]!),
      dataset: null,
      tasks: [],
      ...extra,
    };
  }

  /** Sends what the person wrote, with what they have in front of them. */
  async ask(text: string = this.draft, extra: Partial<ContextCard> = {}): Promise<void> {
    const message = text.trim();
    if (message === '') return;
    // Asked from somewhere while an answer runs: kept as the next message,
    // for the person to send when the answer is done.
    if (this.running) {
      this.draft = message;
      await this.show();
      return;
    }
    await this.show();
    if (!(await this.#ensure())) return;
    const document = await this.#document();
    const card = this.#card(document, extra);
    const images: ImageAttachment[] = document === null ? [] : this.images.map((i) => ({ document, image: i.handle, region: i.region, label: i.label }));
    const references = [...(card.selection ?? []), ...this.images.map(nameOf)];
    const sent = await this.#done(() => this.#api.send(message, card, images));
    if (!sent) return;
    if (text === this.draft) this.draft = '';
    this.references = [];
    this.images = [];
    this.live = [{ kind: 'user', text: message, references }];
    this.#follow();
  }

  /** Adds what the viewer shows to the next message, and opens the assistant. */
  async attachViewed(): Promise<void> {
    const shown = this.#host.active.viewing;
    if (shown === null) return;
    const same = (i: ViewedImage) => i.handle === shown.handle && JSON.stringify(i.region) === JSON.stringify(shown.region);
    if (!this.images.some(same)) this.images = [...this.images, shown];
    await this.show();
  }

  forgetImage(image: ViewedImage): void {
    this.images = this.images.filter((i) => i !== image);
  }

  /** The node a step read or changed in the document in front of the person, if it names one. */
  sourceOf(item: Item): string | null {
    if (item.kind !== 'step') return null;
    const args = (item.detail as { arguments?: { document?: unknown; node?: unknown } } | null)?.arguments;
    const id = this.#host.active.id;
    const here = id === null ? undefined : this.#adopted.get(id);
    if (typeof args?.node !== 'string' || here === undefined || args.document !== here) return null;
    return this.#host.active.doc !== null && (this.#host.active.doc as { workflow?: { nodes?: Record<string, unknown> } }).workflow?.nodes?.[args.node] ? args.node : null;
  }

  /** Whether the document in front of the person has a node of this name. */
  isNode(name: string): boolean {
    return Boolean((this.#host.active.doc as { workflow?: { nodes?: Record<string, unknown> } } | null)?.workflow?.nodes?.[name]);
  }

  /** Shows the node a step is about in the graph. */
  showSource(node: string): void {
    this.#host.active.revealNode(null, node);
  }

  /** The person's last question in this conversation, to ask again after a failure. */
  readonly lastQuestion = $derived.by(() => {
    const entries = this.state?.conversation.entries ?? [];
    for (let i = entries.length - 1; i >= 0; i--) {
      const e = entries[i]!;
      if (e.kind === 'user') return e.text;
    }
    return null;
  });

  async askAgain(): Promise<void> {
    if (this.lastQuestion !== null) await this.ask(this.lastQuestion);
  }

  /** Shows the image something was pointed out on; says so when a later run replaced it. */
  showPointed(image: number): void {
    if (!this.#host.active.showHandle(image)) this.error = 'That image was replaced by a later run: ask the assistant to look again.';
  }

  /** What the assistant pointed out on the image `handle` of the active document, as overlays in its frame. */
  marksOn(handle: number | null): { frame: string; shapes: PointedShape[]; note: string }[] {
    const id = this.#host.active.id;
    const here = id === null ? undefined : this.#adopted.get(id);
    if (handle === null || here === undefined) return [];
    return this.pointed.filter((p) => p.document === here && p.image === handle);
  }

  /**
   * Constants that proposals waiting for the person would set, in the
   * active document: drawn in the picture as proposals before anyone
   * accepts them. Spatial or not is the type's to say (`literalOverlays`).
   */
  readonly proposedConstants = $derived.by(() => {
    const id = this.#host.active.id;
    const here = id === null ? undefined : this.#adopted.get(id);
    const out: { proposal: string; node: string; port: string; literal: unknown }[] = [];
    for (const p of this.state?.proposals ?? []) {
      if (p.status !== 'proposed' || p.document !== here) continue;
      for (const op of p.operations as { op?: string; node?: string; port?: string; binding?: { const?: unknown } }[]) {
        if (op.op === 'set_binding' && op.node && op.port && op.binding && 'const' in op.binding) out.push({ proposal: p.id, node: op.node, port: op.port, literal: op.binding.const });
      }
    }
    return out;
  });

  /** "Explain this node", from where the node is. */
  explainNode(node: string): Promise<void> {
    this.references = [node];
    return this.ask(`Explain the node \`${node}\`: what it does in this workflow, what its settings mean here, and what it produced in the last run if there was one.`);
  }

  /** "Explain this bottleneck", from the profile; `measured` is what the engine measured, in words. */
  explainBottleneck(measured: string): Promise<void> {
    return this.ask(`${measured} Explain why this part takes the time it does and what could make the workflow faster with the same results. Propose only changes that keep the results; say what would have to be measured again to know.`);
  }

  /** "Analyse these failures", from the results of a study. `which` says the results, in words. */
  analyseFailures(study: string, which: string, dataset: { path: string; version: string | null }): Promise<void> {
    return this.ask(
      `Analyse ${which} of study ${study} on dataset ${dataset.path}${dataset.version ? ` version ${dataset.version}` : ''}. Look at the images and the workflow's intermediate results of these samples, find what they have in common, say what is established and what is not, and propose what to change in the workflow or what to annotate. Do not change acceptance thresholds or tolerances on your own: ask me.`,
      { place: 'data', dataset },
    );
  }

  /** "Explain this training", from an experiment. */
  explainTraining(experiment: string, dataset: { path: string; version: string | null } | null): Promise<void> {
    return this.ask(
      `Explain training experiment ${experiment}: its configuration, what its curves and metrics say on which partition, whether it over- or under-fits, and what to try next. A training metric approves nothing: say what a study would have to show.`,
      { place: 'training', dataset },
    );
  }

  /** "Explain this calibration", from the calibration studio. */
  explainCalibration(what: string): Promise<void> {
    return this.ask(
      `Explain the calibration ${what}: what was estimated, how well the views agree, which views or regions are weak and what would make it better. Accepting a calibration is my decision.`,
      { place: 'calibration' },
    );
  }

  /** "Improve this node…", from where the node is. */
  improveNode(node: string): Promise<void> {
    this.references = [node];
    return this.ask(
      `Look at how the node \`${node}\` does its work in this workflow: its settings, its inputs and what it produced in the last run. Propose changes that would make it more robust or more exact, as a proposal I can try and accept, and say how each would be checked. Do not change acceptance thresholds or tolerances on your own: ask me.`,
    );
  }

  /** "Diagnose", from a failed run or a diagnostic. */
  diagnose(): Promise<void> {
    return this.ask('Diagnose the problems of this workflow: find the cause from its diagnostics and its last run, say what is established and what is not, and propose a fix if there is one.');
  }

  #follow(): void {
    const turn = ++this.#turn;
    this.#seen = 0;
    this.running = true;
    this.waiting = null;
    const read = async () => {
      if (turn !== this.#turn) return;
      const progress = await this.#guard(() => this.#api.progress(this.#seen));
      if (turn !== this.#turn) return;
      if (progress) {
        this.#seen = progress.next;
        this.live = apply(this.live, progress.events);
        for (const e of progress.events) {
          if (e.type === 'pointed_out') this.pointed = [...this.pointed, { document: e.document, image: e.image, frame: e.frame, shapes: e.shapes, note: e.note }];
        }
        if (!progress.running && progress.end) return void this.#ended(progress.end);
      }
      this.#timer = setTimeout(read, PACE);
    };
    void read();
  }

  async #ended(end: TurnEnd): Promise<void> {
    this.running = false;
    this.#timer = null;
    const state = await this.#guard(() => this.#api.state());
    if (state) {
      this.state = state;
      // What is kept now stands in the conversation; what the turn showed and
      // was not kept (a notice, an error) stays below it.
      this.live = this.live.filter((i) => i.kind === 'notice' || i.kind === 'error' || (i.kind === 'approval' && end.end === 'waiting_for_approval'));
    }
    this.waiting = end.end === 'waiting_for_approval' || end.end === 'waiting_for_transfer_consent' ? end : null;
    if (end.end === 'failed') this.live = [...this.live, { kind: 'error', code: end.code, message: end.message }];
    if (end.end === 'step_limit') this.live = [...this.live, { kind: 'notice', text: 'The assistant stopped after the most steps a turn may take. Ask it to go on if the work should continue.' }];
    // A change the assistant made itself (an approved operation) is shown.
    await this.#host.active.refresh();
  }

  async stop(): Promise<void> {
    await this.#guard(() => this.#api.cancel());
  }

  async #reload(): Promise<void> {
    const state = await this.#guard(() => this.#api.state());
    if (state) this.state = state;
  }

  /** One change of the document, one undo step. */
  /** Runs the workflow with the proposal on a copy, for the person to see what it gives. */
  async tryProposal(proposal: string): Promise<void> {
    this.trying = proposal;
    await this.#guard(() => this.#api.try(proposal));
    this.trying = null;
    await this.#reload();
  }

  async accept(proposal: string): Promise<void> {
    const done = await this.#guard(() => this.#api.accept(proposal));
    await this.#reload();
    if (done) await this.#host.active.refresh();
  }

  async reject(proposal: string): Promise<void> {
    await this.#guard(() => this.#api.reject(proposal));
    await this.#reload();
  }

  async decide(request: string, grant: boolean): Promise<void> {
    if (!(await this.#done(() => this.#api.decide(request, grant)))) return;
    await this.#continue();
  }

  async consent(kinds: TransferKind[]): Promise<void> {
    if (!(await this.#done(() => this.#api.consent(kinds)))) return;
    await this.#continue();
  }

  /** Declining consent ends the turn: nothing is sent. */
  decline(): void {
    this.waiting = null;
    this.live = [...this.live, { kind: 'notice', text: 'Nothing was sent. Choose a local model, or allow what the remote one needs.' }];
  }

  async #continue(): Promise<void> {
    if (!(await this.#done(() => this.#api.proceed()))) return;
    this.live = [];
    this.#follow();
  }

  async setMode(mode: Mode): Promise<void> {
    if (this.state === null) {
      if (!(await this.#ensure())) return;
    }
    if (!(await this.#done(() => this.#api.mode(mode)))) return;
    await this.#reload();
  }

  dispose(): void {
    this.#turn += 1;
    if (this.#timer) clearTimeout(this.#timer);
  }
}

/** The kept entries as lines; tool results stay folded until asked for. */
export function itemsOf(state: HostState | null): Item[] {
  if (!state) return [];
  const proposals = new Map(state.proposals.map((p) => [p.id, p]));
  const items: Item[] = [];
  for (const entry of state.conversation.entries as Entry[]) {
    switch (entry.kind) {
      case 'user':
        items.push({ kind: 'user', text: entry.text, references: entry.attachments ?? [] });
        break;
      case 'assistant':
        if (entry.text.trim() !== '') items.push({ kind: 'answer', text: entry.text, streaming: false, numbers: entry.numbers ?? [] });
        break;
      case 'tool':
        items.push({ kind: 'step', id: entry.id, tool: entry.tool, ok: entry.ok, evidence: entry.evidence, summary: entry.summary, detail: { arguments: entry.arguments, result: entry.result } });
        break;
      case 'proposal': {
        const proposal = proposals.get(entry.id);
        if (proposal) items.push({ kind: 'proposal', proposal });
        break;
      }
      case 'approval':
        break;
      case 'pointed_out':
        items.push({ kind: 'pointed', reference: entry.reference, count: entry.shapes.length, note: entry.note ?? '', image: entry.image ?? null });
        break;
      case 'error':
        items.push({ kind: 'error', code: entry.code, message: entry.message });
        break;
    }
  }
  // One card per proposal, at its newest place.
  const last = new Map<string, number>();
  items.forEach((item, i) => item.kind === 'proposal' && last.set(item.proposal.id, i));
  return items.filter((item, i) => item.kind !== 'proposal' || last.get(item.proposal.id) === i);
}

/** The lines of a turn after more of its events. */
export function apply(items: Item[], events: AssistantEvent[]): Item[] {
  const out = [...items];
  for (const e of events) {
    const last = out.at(-1);
    switch (e.type) {
      case 'text_delta':
        if (last?.kind === 'answer' && last.streaming) out[out.length - 1] = { ...last, text: last.text + e.text };
        else out.push({ kind: 'answer', text: e.text, streaming: true });
        break;
      case 'tool_started':
        out.push({ kind: 'step', id: e.id, tool: e.tool, ok: null, evidence: null, summary: `${e.tool}…`, detail: { arguments: e.arguments } });
        break;
      case 'tool_finished': {
        let at = -1;
        out.forEach((i, n) => i.kind === 'step' && i.id === e.id && (at = n));
        const step: Item = { kind: 'step', id: e.id, tool: e.tool, ok: e.ok, evidence: e.evidence, summary: e.summary, detail: at >= 0 ? (out[at] as { detail: unknown }).detail : null };
        if (at >= 0) out[at] = step;
        else out.push(step);
        break;
      }
      case 'proposal_made':
        out.push({ kind: 'proposal', proposal: e.proposal });
        break;
      case 'pointed_out':
        out.push({ kind: 'pointed', reference: e.reference, count: e.shapes.length, note: e.note, image: e.image });
        break;
      case 'answer_checked': {
        let at = -1;
        out.forEach((i, n) => i.kind === 'answer' && (at = n));
        if (at >= 0) out[at] = { ...(out[at] as Extract<Item, { kind: 'answer' }>), numbers: e.numbers };
        break;
      }
      case 'approval_requested':
        out.push({ kind: 'approval', request: e.request, open: true });
        break;
      case 'transfer_consent_required':
        break;
      case 'usage':
        break;
      case 'notice':
        out.push({ kind: 'notice', text: e.text });
        break;
      case 'error':
        out.push({ kind: 'error', code: e.code, message: e.message });
        break;
    }
  }
  return out.map((i) => (i.kind === 'answer' && i !== out.at(-1) ? { ...i, streaming: false } : i));
}
