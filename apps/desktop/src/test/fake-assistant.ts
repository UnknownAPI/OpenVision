// The assistant's backend in tests: a host that answers each message with
// the events the test gave it, keeps the conversation as entries and applies
// nothing itself (accepting a proposal only marks it).
import type { AssistantApi } from '$lib/backend/assistant';
import type { AssistantEvent } from '$lib/bindings/assistant/AssistantEvent';
import type { ContextCard } from '$lib/bindings/assistant/ContextCard';
import type { ImageAttachment } from '$lib/bindings/assistant/ImageAttachment';
import type { Entry } from '$lib/bindings/assistant/Entry';
import type { ChangedReference } from '$lib/bindings/assistant/ChangedReference';
import type { ResumeNote } from '$lib/bindings/assistant/ResumeNote';
import type { Listed } from '$lib/bindings/assistant/Listed';
import type { HostState } from '$lib/bindings/assistant/HostState';
import type { Listing } from '$lib/bindings/assistant/Listing';
import type { ModelInfo } from '$lib/bindings/assistant/ModelInfo';
import type { Mode } from '$lib/bindings/assistant/Mode';
import type { Proposal } from '$lib/bindings/assistant/Proposal';
import type { ProviderSettings } from '$lib/bindings/assistant/ProviderSettings';
import type { ProviderView } from '$lib/bindings/assistant/ProviderView';
import type { TurnEnd } from '$lib/bindings/assistant/TurnEnd';

const usage = { input_tokens: null, output_tokens: null, cached_input_tokens: null, cache_write_tokens: null, cost: null, cost_source: null };

/** What a Tauri command that returns nothing answers: `null`, not `undefined`. */
const NOTHING = null as unknown as void;

export function proposalFixture(id = 'p1'): Proposal {
  return {
    id,
    document: 'd1',
    base_revision: 3,
    summary: 'Raise the threshold to 140.',
    operations: [{ op: 'set_binding', node: 'threshold', port: 'level', binding: { const: 140 } }],
    check: { outcome: { executable: true, diagnostics: [] } },
    changes: {
      revision: 3,
      same_meaning: false,
      layout_differs: false,
      changes: [{ part: 'parameter', kind: 'changed', id: 'threshold', port: 'level', before: { const: 128 }, after: { const: 140 } }],
      impact: { nodes: ['threshold', 'measure'], outputs: ['ok'] },
      graphs: [],
    },
    status: 'proposed',
  };
}

export class FakeAssistant implements AssistantApi {
  calls: [string, ...unknown[]][] = [];
  view: ProviderView = { settings: null, has_key: false, transfer: null, fixture: true };
  /** What each message is answered with, in order. */
  turns: { events: AssistantEvent[]; end: TurnEnd }[] = [];
  /** Events handed out per read, to test reading in parts. */
  chunk = 2;
  #mode: Mode = 'suggest';
  #entries: Entry[] = [];
  #proposals = new Map<string, Proposal>();
  #events: AssistantEvent[] = [];
  #end: TurnEnd | null = null;
  #given = 0;
  listing: Listing = { all: true, groups: [], full_chars: 40000 };
  changed: ChangedReference[] = [];
  resumed: ResumeNote | null = null;

  #state(): HostState {
    return {
      conversation: { format: 'openvision.conversation', format_version: 1, id: 'c1', title: 'Conversation', created: 0, updated: 0, mode: this.#mode, provider: null, model: 'fixture-model', entries: [...this.#entries], usage, transfers: [] },
      mode: this.#mode,
      proposals: [...this.#proposals.values()],
      running: false,
      image_input: true,
      transfer: 'local',
      consented: [],
      spent: { usage, tool_calls: 0, requests: 0, seconds: 0 },
      limits: { usd: null, tokens: null, tool_calls: null, requests: null, seconds: null },
      listing: this.listing,
      changed: this.changed,
      resumed: this.resumed,
    };
  }

  settings = async () => this.view;
  configure = async (settings: ProviderSettings, key: string | null, forgetKey: boolean) => {
    this.calls.push(['configure', settings, key, forgetKey]);
    this.view = { ...this.view, settings, has_key: this.view.has_key || key !== null };
    return this.view;
  };
  listed: ModelInfo[] = [];
  models = async () => this.listed;
  start = async (root: string, mode: Mode, conversation: string | null) => {
    this.calls.push(['start', root, mode, conversation]);
    this.#mode = mode;
    return this.#state();
  };
  attach = async (document: number) => {
    this.calls.push(['attach', document]);
    return 'd1';
  };
  send = async (text: string, card: ContextCard, images: ImageAttachment[] = []) => {
    this.calls.push(['send', text, card, images]);
    const turn = this.turns.shift() ?? { events: [], end: { end: 'answered' } as TurnEnd };
    this.#entries.push({ kind: 'user', text });
    this.#begin(turn);
    return NOTHING;
  };
  #begin(turn: { events: AssistantEvent[]; end: TurnEnd }) {
    [this.#events, this.#end, this.#given] = [turn.events, turn.end, 0];
    const asked = new Map<string, unknown>();
    for (const e of turn.events) {
      if (e.type === 'tool_started') asked.set(e.id, e.arguments);
      if (e.type === 'pointed_out') this.#entries.push({ kind: 'pointed_out', reference: e.reference, shapes: e.shapes, note: e.note, document: e.document, image: e.image });
      if (e.type === 'tool_finished') this.#entries.push({ kind: 'tool', id: e.id, tool: e.tool, arguments: asked.get(e.id) ?? {}, ok: e.ok, evidence: e.evidence, summary: e.summary, result: '{}', images: 0 });
      if (e.type === 'proposal_made') {
        this.#proposals.set(e.proposal.id, e.proposal);
        this.#entries.push({ kind: 'proposal', id: e.proposal.id, status: 'proposed' });
      }
    }
    const text = turn.events.flatMap((e) => (e.type === 'text_delta' ? [e.text] : [])).join('');
    const numbers = turn.events.flatMap((e) => (e.type === 'answer_checked' ? e.numbers : []));
    if (text) this.#entries.push({ kind: 'assistant', text, numbers });
  }
  proceed = async () => {
    this.calls.push(['proceed']);
    this.#begin(this.turns.shift() ?? { events: [], end: { end: 'answered' } });
    return NOTHING;
  };
  progress = async (after: number) => {
    this.#given = Math.min(this.#events.length, Math.max(this.#given, after) + this.chunk);
    const running = this.#given < this.#events.length;
    return { events: this.#events.slice(after, this.#given), next: this.#given, running, end: running ? null : this.#end };
  };
  cancel = async () => (this.calls.push(['cancel']), NOTHING);
  state = async () => this.#state();
  accept = async (proposal: string) => {
    this.calls.push(['accept', proposal]);
    const p = { ...this.#proposals.get(proposal)!, status: 'accepted' as const, applied_revision: 4 };
    this.#proposals.set(proposal, p);
    return p;
  };
  /** What a trial of a proposal gives. */
  trial: unknown = {
    status: 'completed',
    authoritative: true,
    outputs: { count: { value: 12, validity: { state: 'valid' }, unit: 'px' } },
    before: { count: { value: 30, validity: { state: 'valid' }, unit: 'px' } },
    failed: [],
    diagnostics: [],
  };
  try = async (proposal: string) => {
    this.calls.push(['try', proposal]);
    const p = { ...this.#proposals.get(proposal)!, trial: this.trial };
    this.#proposals.set(proposal, p);
    return p;
  };
  remoteForbidden = false;
  policy = async (root: string) => {
    this.calls.push(['policy', root]);
    return { remote_forbidden: this.remoteForbidden };
  };
  setPolicy = async (root: string, remoteForbidden: boolean) => {
    this.calls.push(['setPolicy', root, remoteForbidden]);
    this.remoteForbidden = remoteForbidden;
    return { remote_forbidden: remoteForbidden };
  };
  reject = async (proposal: string) => {
    this.calls.push(['reject', proposal]);
    this.#proposals.set(proposal, { ...this.#proposals.get(proposal)!, status: 'rejected' });
    return NOTHING;
  };
  decide = async (request: string, grant: boolean) => (this.calls.push(['decide', request, grant]), NOTHING);
  consent = async (kinds: unknown) => (this.calls.push(['consent', kinds]), NOTHING);
  mode = async (mode: Mode) => {
    this.calls.push(['mode', mode]);
    this.#mode = mode;
    return NOTHING;
  };
  rename = async () => NOTHING;
  earlier: Listed[] = [];
  conversations = async () => [{ id: 'c1', title: 'Conversation', updated: 0, entries: this.#entries.length }, ...this.earlier];
  conversation = async () => this.#state().conversation;
  deleteConversation = async (root: string, id: string) => (this.calls.push(['delete', root, id]), NOTHING);
  exportConversation = async () => '';
  renameConversation = async (root: string, id: string, title: string) => (this.calls.push(['renameConversation', root, id, title]), NOTHING);
  /** Where the person chooses to export; `null`: they chose nothing. */
  exportPath: string | null = 'C:/project/conversation.md';
  exportTo = async (root: string, id: string) => {
    this.calls.push(['exportTo', root, id, this.exportPath]);
    return this.exportPath;
  };
}
