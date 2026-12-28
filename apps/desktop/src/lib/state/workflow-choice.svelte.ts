// A workflow chosen to say something of samples: what its inputs get and
// what its outputs become. The service describes the workflow; this only
// remembers what was filled in.

import type { InputSource } from '$lib/bindings/data/InputSource';
import type { OutputRule } from '$lib/bindings/data/OutputRule';
import type { Target } from '$lib/bindings/data/Target';
import type { WorkflowInterface } from '$lib/bindings/data/WorkflowInterface';
import type { WorkflowUse } from '$lib/bindings/data/WorkflowUse';
import type { Literal } from '$lib/bindings/Literal';
import type { DataModel } from './data.svelte';

export class WorkflowChoice {
  readonly #data: DataModel;

  path = $state<string | null>(null);
  face = $state.raw<WorkflowInterface | null>(null);
  inputs = $state.raw<Record<string, InputSource>>({});
  variables = $state.raw<Record<string, Literal>>({});
  becomes = $state.raw<Record<string, Target>>({});

  constructor(data: DataModel) {
    this.#data = data;
  }

  async load(path: string): Promise<void> {
    const face = await this.#data.answer({ op: 'workflow', path });
    if (face) this.adopt(path, face);
  }
  /** One that was read already, with what its outputs become. */
  adopt(path: string, face: WorkflowInterface, becomes: Record<string, Target> = {}): void {
    this.path = path;
    this.face = face;
    this.inputs = this.usual;
    this.variables = {};
    this.becomes = becomes;
  }
  /** What the inputs get when nobody says anything else. */
  get usual(): Record<string, InputSource> {
    return Object.fromEntries((this.face?.inputs ?? []).flatMap((i) => (i.usual ? [[i.id, i.usual]] : [])));
  }
  async pick(): Promise<void> {
    const path = await this.#data.app.backend.pickResourcePath(['.ovflow.json']);
    if (path !== null) await this.load(path);
  }
  forget(): void {
    this.path = null;
    this.face = null;
  }

  input(id: string, source: InputSource | null): void {
    const { [id]: _, ...rest } = this.inputs;
    this.inputs = source ? { ...rest, [id]: source } : rest;
  }
  variable(id: string, value: Literal): void {
    this.variables = { ...this.variables, [id]: value };
  }
  become(output: string, target: Target | null): void {
    const { [output]: _, ...rest } = this.becomes;
    this.becomes = target ? { ...rest, [output]: target } : rest;
  }

  readonly use = $derived<WorkflowUse | null>(this.path === null ? null : { path: this.path, setup: { inputs: this.inputs, variables: this.variables } });
  readonly rules = $derived<OutputRule[]>(Object.entries(this.becomes).map(([output, becomes]) => ({ output, becomes })));
  /** Inputs that must get something and get nothing. */
  readonly missing = $derived((this.face?.inputs ?? []).filter((i) => i.required && !this.inputs[i.id]).map((i) => i.id));
  readonly ready = $derived(this.use !== null && this.missing.length === 0 && (this.face?.problems.length ?? 1) === 0);
}
