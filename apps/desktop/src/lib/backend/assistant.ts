// The assistant's side of the boundary (`src-tauri/src/assistant.rs`, an
// adapter of `ov_assistant::Host`). The window keeps no conversation model of
// its own: it reads the host's state and the events of the turn in progress.

import type { ImageAttachment } from '$lib/bindings/assistant/ImageAttachment';
import type { ProjectPolicy } from '$lib/bindings/assistant/ProjectPolicy';
import type { ContextCard } from '$lib/bindings/assistant/ContextCard';
import type { Conversation } from '$lib/bindings/assistant/Conversation';
import type { HostState } from '$lib/bindings/assistant/HostState';
import type { Listed } from '$lib/bindings/assistant/Listed';
import type { Mode } from '$lib/bindings/assistant/Mode';
import type { ModelInfo } from '$lib/bindings/assistant/ModelInfo';
import type { Progress } from '$lib/bindings/assistant/Progress';
import type { Proposal } from '$lib/bindings/assistant/Proposal';
import type { ProviderSettings } from '$lib/bindings/assistant/ProviderSettings';
import type { ProviderView } from '$lib/bindings/assistant/ProviderView';
import type { TransferKind } from '$lib/bindings/assistant/TransferKind';

export interface AssistantApi {
  settings(): Promise<ProviderView>;
  /** A key given goes to the platform's credential store and is never read back. */
  configure(settings: ProviderSettings, key: string | null, forgetKey: boolean): Promise<ProviderView>;
  /** The models the configured endpoint describes; sends no project data. */
  models(): Promise<ModelInfo[]>;
  /** A conversation in the project folder `root`: a new one, or `conversation` again. */
  start(root: string, mode: Mode, conversation: string | null): Promise<HostState>;
  /** Makes the open document `document` known to the tools; their name for it. */
  attach(document: number): Promise<string>;
  /** `images` are references: the backend reads their pixels. */
  send(text: string, card: ContextCard, images: ImageAttachment[]): Promise<void>;
  /** Continues the turn after an approval was decided or consent given. */
  proceed(): Promise<void>;
  /** The events of the turn after the number `after`. */
  progress(after: number): Promise<Progress>;
  cancel(): Promise<void>;
  state(): Promise<HostState>;
  accept(proposal: string): Promise<Proposal>;
  /** What the project allows (`.openvision/assistant.json`, written only through the window). */
  policy(root: string): Promise<ProjectPolicy>;
  setPolicy(root: string, remoteForbidden: boolean): Promise<ProjectPolicy>;
  /** Runs the workflow with the proposal on a copy; the document stays. */
  try(proposal: string): Promise<Proposal>;
  reject(proposal: string): Promise<void>;
  decide(request: string, grant: boolean): Promise<void>;
  consent(kinds: TransferKind[]): Promise<void>;
  mode(mode: Mode): Promise<void>;
  rename(title: string): Promise<void>;
  conversations(root: string): Promise<Listed[]>;
  conversation(root: string, id: string): Promise<Conversation>;
  deleteConversation(root: string, id: string): Promise<void>;
  /** The conversation as Markdown. */
  exportConversation(root: string, id: string): Promise<string>;
  renameConversation(root: string, id: string, title: string): Promise<void>;
  /** Asks where to keep the conversation as Markdown and writes it there; `null` when the person chose nothing. */
  exportTo(root: string, id: string, suggested: string): Promise<string | null>;
}
