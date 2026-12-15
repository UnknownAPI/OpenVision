<script lang="ts">
  // The inputs of the workflow, or of the subgraph that is open, as a table in
  // the order and the groups the workflow gives them: the name and the value it
  // runs with. What declares an input (its name, type, description, default and
  // group) opens under its name, apart from the run value, which belongs to the
  // editor and not to the workflow.
  import Plus from '@lucide/svelte/icons/plus';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import type { InterfaceId } from '$lib/bindings/InterfaceId';
  import type { Literal } from '$lib/bindings/Literal';
  import type { Type } from '$lib/bindings/Type';
  import type { WorkflowInput } from '$lib/bindings/WorkflowInput';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import TypePicker from '$lib/editors/TypePicker.svelte';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { formatLiteral, typeColor } from '$lib/format';
  import { carry } from '$lib/graph/carry.svelte';
  import FileChoice from '$lib/properties/FileChoice.svelte';
  import Arranged, { type Arranging } from '$lib/interface/Arranged.svelte';
  import GroupField from '$lib/interface/GroupField.svelte';
  import NameField from '$lib/interface/NameField.svelte';
  import { partsOf, withSide } from '$lib/interface/arrange';
  import { inputPlace } from '$lib/shell/drops';
  import type { AppModel } from '$lib/state/app.svelte';
  import { formatType, isSerializable, shapeOf } from '$lib/types';

  /** `view`: the whole panel is this list; it says what it is for instead of its name. */
  let { model, view = false }: { model: AppModel; view?: boolean } = $props();

  /** From this many on there is a field to find one. */
  const MANY = 8;

  const inside = $derived(model.scope !== null);
  const types = $derived(model.types);
  const inputs = $derived((Object.entries(model.current?.inputs ?? {}) as [InterfaceId, WorkflowInput][]).map(([id, input]) => ({ id, input })));
  const given = $derived(model.doc?.layout.run_inputs ?? {});

  let wanted = $state('');
  let only = $state(false);
  const changed = $derived(inside ? 0 : inputs.filter(({ id }) => given[id] !== undefined).length);
  const missing = $derived(inside ? [] : inputs.filter(({ id, input }) => given[id] === undefined && input.default == null && shapeOf(input.type, types) !== 'optional').map(({ id }) => id));
  const parts = $derived(partsOf(model.current?.interface.inputs, inputs.map(({ id }) => id)));
  /** `null`: all of them, nothing is looked for. */
  const seen = $derived.by(() => {
    const words = wanted.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length === 0 && (!only || changed === 0)) return null;
    const found = inputs.filter(({ id, input }) => words.every((w) => `${id} ${input.description ?? ''} ${formatType(input.type, types)}`.toLowerCase().includes(w)) && (!only || changed === 0 || given[id] !== undefined));
    return new Set(found.map(({ id }) => id));
  });
  const arrange = (next: typeof parts) => model.edit({ op: 'arrange_interface', interface: withSide(model.current?.interface, 'inputs', next) });
  let arranged = $state<ReturnType<typeof Arranged>>();
  /** What is in a folded group and has to be known: what is missing before what is set. */
  function says(members: string[]) {
    const [lack, set] = [missing, inside ? [] : Object.keys(given)].map((ids) => ids.filter((id) => members.includes(id)).length) as [number, number];
    return lack > 0 ? { text: `${lack} required`, warning: true } : { text: set > 0 ? `${set} overridden` : '', warning: false };
  }
  async function require() {
    (await arranged?.reveal(missing[0]!))?.querySelector<HTMLElement>('.value :is(input, button, select)')?.focus();
  }
  /** What it runs with becomes the default of the workflow. */
  async function settle(id: InterfaceId, input: WorkflowInput) {
    if (await declare(id, { ...input, default: given[id] ?? null })) run(id, null);
  }

  /** The properties of nodes that take each input. */
  const uses = $derived.by(() => {
    const found = new Map<InterfaceId, { node: string; port: string }[]>();
    for (const node of model.graph.nodes) {
      for (const row of node.data.inputs) if (row.kind === 'input') found.set(row.detail, [...(found.get(row.detail) ?? []), { node: node.id, port: row.id }]);
    }
    return found;
  });
  /** The property that reads a file of this name, where one does: what it reads is what is offered. */
  function reader(id: InterfaceId) {
    for (const use of uses.get(id) ?? []) {
      const type = model.current?.nodes[use.node]?.type;
      const names = model.filePorts.find((port) => port.port === use.port && port.definition.id === type);
      if (names) return { node: use.node, names };
    }
    return null;
  }

  let opened = $state<InterfaceId | null>(null);
  const declare = (id: InterfaceId, input: WorkflowInput) => model.edit({ op: 'set_workflow_input', id, input });
  const run = (id: InterfaceId, value: Literal | null) => void model.updateLayout({ op: 'set_run_input', id, value });
  /** A default written for the old type says nothing about the new one. */
  const retype = (id: InterfaceId, { default: _dropped, ...rest }: WorkflowInput, type: Type | null) => type !== null && void declare(id, { ...rest, type });

  let adding = $state(false);
  let newId = $state('');
  let newType = $state<Type>('core.float');
  let field = $state<HTMLInputElement | null>(null);
  async function add() {
    const id = newId.trim();
    if (!id || !(await declare(id, { type: newType }))) return;
    newId = '';
    adding = false;
  }
  function begin() {
    adding = !adding;
    if (adding) setTimeout(() => field?.focus());
  }
</script>

{#if view}<p class="px-3 pt-1 pb-2 text-[11px] leading-snug text-muted-foreground">What the workflow is given when it runs. A run value is used only for runs started here; the default is saved with the workflow.</p>{/if}
<div class="flex items-center gap-1 pr-3">
  {#if view}<span class="flex-1"></span>{:else}<h3 class="ov-section flex-1">Inputs</h3>{/if}
  {#if missing.length > 0}
    <button class="ov-quiet text-warning" title="Set a value before running: {missing.join(', ')}" onclick={require} data-testid="inputs-missing">{missing.length} required</button>
  {/if}
  {#if changed > 0 && inputs.length >= MANY}
    <button class="ov-quiet" aria-pressed={only} class:text-primary={only} title="Show only inputs that run with another value than their default" onclick={() => (only = !only)} data-testid="inputs-changed">{changed} overridden</button>
  {/if}
  <button class="ov-quiet" aria-expanded={adding} aria-label="New input" title="Declare an input" onclick={begin} data-testid="input-new"><Plus class="size-3.5" />{#if view}<span class="text-xs">New input</span>{/if}</button>
</div>
{#if inputs.length >= MANY}
  <div class="px-3 pb-1"><input class="ov-field w-full" type="search" placeholder="Find an input" aria-label="Find an input" bind:value={wanted} data-testid="find-input" /></div>
{/if}
<form
  class="ov-add mx-3 mb-2 flex flex-wrap items-center gap-1.5 rounded-lg bg-muted p-2"
  hidden={!adding}
  data-opener="input-new"
  onsubmit={(event) => {
    event.preventDefault();
    void add();
  }}
>
  <Input class="h-7 basis-full px-2 font-mono text-xs" placeholder="identifier, e.g. part_width" aria-label="New input id" bind:value={newId} bind:ref={field} spellcheck={false} />
  <TypePicker value={newType} {types} label="New input type" onchange={(type) => (newType = type ?? newType)} />
  <Button type="submit" class="ml-auto" size="xs" aria-label="Add workflow input" disabled={!newId.trim()}>Add input</Button>
</form>

<Arranged bind:this={arranged} {parts} shown={seen} side="input" onarrange={arrange} {says} {row} />
{#if inputs.length === 0 || seen?.size === 0}
  <p class="px-3 py-1 text-[11px] text-muted-foreground">{inputs.length > 0 ? 'No matching input.' : inside ? 'This subgraph has no inputs.' : 'No inputs. Declare one to run the workflow with different values.'}</p>
{/if}

{#snippet row(id: InterfaceId, arranging: Arranging)}
  {@const input = model.current?.inputs[id]}
  {#if input}
  {@const own = given[id] !== undefined}
  {@const file = reader(id)}
  {@const wide = ['struct', 'list'].includes(shapeOf(input.type, types) ?? '')}
  {@const used = uses.get(id) ?? []}
  <div class="ov-property" data-testid="workflow-input-{id}">
    <div class="line" class:wide>
      <button class="name" aria-expanded={opened === id} title={input.description || 'Definition of this input'} onclick={() => (opened = opened === id ? null : id)} data-testid="input-about-{id}">
        <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(input.type, types)}"></span>
        <span class="truncate">{id}</span>{#if wide && !own && !inside && input.default != null}<span class="text-[11px] text-muted-foreground">default</span>{/if}<span class="sr-only">{formatType(input.type, types)}</span>
      </button>
      {#if own && !inside}
        <button class="changed" aria-label="Use the default of {id}" title={input.default == null ? 'Clear the run value' : `Runs with ${formatLiteral(given[id] ?? null)}. Use the default again: ${formatLiteral(input.default)}`} onclick={() => run(id, null)} data-testid="input-reset-{id}"></button>
      {/if}
      <div class="value">
        {#if !inside}
          <div class="ov-place flex items-center" use:carry.takes={input.type === 'core.string' ? inputPlace(model, id) : null} data-testid="run-with-{id}" title="Run value: used when you run here. Stored with the layout; the workflow keeps its default.">
            <div class="min-w-0 flex-1">
              <ValueField value={given[id] ?? (wide ? input.default : null) ?? null} type={input.type} {types} label="Run value of {id}" placeholder={input.default == null ? 'required' : `default ${formatLiteral(input.default)}`} onchange={(value) => run(id, value)} />
            </div>
            {#if file}<FileChoice {model} node={file.node} names={file.names} label={id} onchoose={(path) => run(id, model.written(path))} />{/if}
          </div>
        {:else}
          <div class="truncate px-1.5 leading-6 text-muted-foreground">{input.default == null ? 'required' : `default ${formatLiteral(input.default)}`}</div>
        {/if}
      </div>
    </div>
    {#if opened === id}
      <div class="about" data-testid="input-definition-{id}">
        {#if own && !inside && isSerializable(input.type, types)}
          <div class="mb-1 flex flex-wrap items-center gap-1 rounded-md bg-muted px-2 py-1">
            <span class="min-w-0 flex-1 truncate" title="Only runs started here use it">Runs here with {formatLiteral(given[id] ?? null)}</span>
            <button class="ov-quiet text-foreground" title="Writes it into the workflow, for every run that gives no value" onclick={() => settle(id, input)} data-testid="input-settle-{id}">Make default</button>
          </div>
        {/if}
        <NameField {model} {id} side="input" onrenamed={(to) => (opened = to)} />
        <label class="ov-row"><span>Description</span><input class="ov-field" value={input.description ?? ''} placeholder="What this input expects" onchange={(event) => declare(id, { ...input, description: event.currentTarget.value })} /></label>
        <div class="ov-row"><span>Type</span><TypePicker value={input.type} {types} label="Type of input {id}" onchange={(type) => retype(id, input, type)} /></div>
        {#if isSerializable(input.type, types)}
          <div class="ov-row">
            <span>Default</span>
            <div class="flex items-center gap-1">
              <div class="min-w-0 flex-1"><ValueField value={input.default ?? null} type={input.type} {types} label="Default of input {id}" placeholder="none: required" onchange={(value) => declare(id, { ...input, default: value })} /></div>
              {#if input.default != null}<button class="ov-quiet" title="Without a default the input is required" onclick={() => declare(id, { ...input, default: null })}>Clear</button>{/if}
            </div>
          </div>
        {/if}
        <GroupField {id} {arranging} />
        <div class="ov-row">
          <span>Used by</span>
          <div class="flex flex-wrap gap-1">
            {#each used as use (`${use.node}.${use.port}`)}<button class="ov-chip max-w-full truncate font-mono text-foreground" title="Select {use.node}.{use.port}" onclick={() => model.focusNode(use.node)}>{use.node}.{use.port}</button>{:else}Nothing{/each}
          </div>
        </div>
        <button class="ov-quiet mt-1 hover:text-destructive" title={used.length > 0 ? 'Deletes the input and its bindings. You can undo this.' : 'Deletes the input. You can undo this.'} aria-label="Remove input {id}" onclick={() => model.edit({ op: 'remove_workflow_input', id })}><Trash2 class="size-3" />Delete input</button>
      </div>
    {/if}
  </div>
  {/if}
{/snippet}
