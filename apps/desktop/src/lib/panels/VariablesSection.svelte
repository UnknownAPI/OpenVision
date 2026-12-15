<script lang="ts">
  // The workflow's variables: declaration, scope, value or source, and the
  // value the editor supplies for a configuration variable when running.
  //
  // Everything shown is the backend's declaration; every change is one
  // `set_variable` command. Bindings name a variable by its identifier, so
  // the display name is edited freely here.
  import { Select } from '$lib/components/ui/select';
  import Lock from '@lucide/svelte/icons/lock';
  import Move from '@lucide/svelte/icons/move';
  import Plus from '@lucide/svelte/icons/plus';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import SquareFunction from '@lucide/svelte/icons/square-function';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import type { Binding } from '$lib/bindings/Binding';
  import type { Literal } from '$lib/bindings/Literal';
  import type { Type } from '$lib/bindings/Type';
  import type { Variable } from '$lib/bindings/Variable';
  import type { VariableId } from '$lib/bindings/VariableId';
  import type { VariableScope } from '$lib/bindings/VariableScope';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import ExpressionEditor from '$lib/editors/ExpressionEditor.svelte';
  import TypePicker from '$lib/editors/TypePicker.svelte';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { expressionFor } from '$lib/expression';
  import { formatLiteral, typeColor } from '$lib/format';
  import { initialLiteral, isSerializable, shapeOf } from '$lib/types';
  import type { AppModel } from '$lib/state/app.svelte';

  /** `view`: the whole panel is this list; it says what it is for instead of its name. */
  let { model, view = false }: { model: AppModel; view?: boolean } = $props();

  const workflow = $derived(model.current);
  const variables = $derived(Object.entries(workflow?.variables ?? {}) as [VariableId, Variable][]);
  // Only the workflow itself has configuration variables a run can set.
  const runVariables = $derived(model.scope === null ? (model.doc?.layout.run_variables ?? {}) : {});
  const types = $derived(model.types);

  const SCOPES: { value: VariableScope; label: string; hint: string }[] = [
    { value: 'constant', label: 'Constant', hint: 'Fixed in the workflow file.' },
    { value: 'configuration', label: 'Configuration', hint: 'Set by whoever runs the workflow; the value here is the default.' },
    { value: 'execution', label: 'Execution', hint: 'Computed once in every run from its source.' },
    { value: 'state', label: 'State', hint: 'Mutable: starts every run with the value here and is written by Set nodes, whose order must be stated.' },
  ];

  let opened = $state<VariableId | null>(null);
  let adding = $state(false);
  let field = $state<HTMLInputElement | null>(null);
  function begin() {
    adding = !adding;
    if (adding) setTimeout(() => field?.focus());
  }
  let newId = $state('');
  let newType = $state<Type>('core.float');
  let newScope = $state<VariableScope>('constant');

  /** What the stored value of a variable of this scope is. */
  function valueLabel(scope: VariableScope): string {
    return scope === 'constant' ? 'Value' : scope === 'state' ? 'Initial' : 'Default';
  }

  function declare(id: VariableId, variable: Variable) {
    return model.edit({ op: 'set_variable', id, variable });
  }

  /** A declaration that is valid for `scope`, keeping what still applies. */
  function withScope(variable: Variable, scope: VariableScope): Variable {
    const { value, source, ...rest } = variable;
    if (scope === 'execution') return { ...rest, scope, ...(source ? { source } : {}) };
    const kept = value ?? (scope === 'constant' ? initialLiteral(variable.type, types) : undefined);
    return { ...rest, scope, ...(kept === undefined || kept === null ? {} : { value: kept }) };
  }

  async function add() {
    const id = newId.trim();
    if (!id) return;
    const ok = await declare(id, withScope({ type: newType, scope: newScope }, newScope));
    if (!ok) return;
    newId = '';
    adding = false;
  }

  function setType(id: VariableId, variable: Variable, type: Type | null) {
    if (type === null) return;
    // A value written for the old type says nothing about the new one.
    const { value: _dropped, ...rest } = variable;
    void declare(id, withScope({ ...rest, type }, variable.scope));
  }

  function setRunValue(id: VariableId, value: Literal | null) {
    void model.updateLayout({ op: 'set_run_variable', id, value });
  }

  /** Every place an execution variable can take its value from. */
  const sources = $derived.by(() => {
    const list: { key: string; label: string; binding: Binding }[] = [];
    for (const node of model.graph.nodes) {
      for (const output of node.data.outputs) {
        list.push({
          key: `connection:${node.id}:${output.id}`,
          label: `${node.id}.${output.id}`,
          binding: { connection: { node: node.id, port: output.id } },
        });
      }
    }
    for (const id of Object.keys(workflow?.inputs ?? {})) {
      list.push({ key: `input:${id}`, label: `input ${id}`, binding: { input: id } });
    }
    for (const [id, variable] of variables) {
      list.push({ key: `variable:${id}`, label: `variable ${variable.name || id}`, binding: { variable: id } });
    }
    return list;
  });

  function sourceKey(binding: Binding | null | undefined): string {
    if (!binding) return '';
    if ('connection' in binding) return `connection:${binding.connection.node}:${binding.connection.port}`;
    if ('input' in binding) return `input:${binding.input}`;
    if ('variable' in binding) return `variable:${binding.variable}`;
    if ('expression' in binding) return 'expression';
    return 'const';
  }

  // An expression being written for a variable whose source is not one yet.
  let drafting = $state<{ id: VariableId; seed: string } | null>(null);

  function setSource(id: VariableId, variable: Variable, key: string) {
    if (key === 'expression') {
      drafting = { id, seed: expressionFor(variable.source) };
      return;
    }
    drafting = null;
    const found = sources.find((source) => source.key === key);
    if (found) void declare(id, { ...variable, source: found.binding });
  }

  /** Whether values of the type are edited by dragging handles over an image. */
  function handlesFor(type: Type): boolean {
    return typeof type === 'string' && types.get(type)?.overlay === 'editable';
  }

  function editingInImage(id: VariableId): boolean {
    const target = model.editTarget;
    return target !== null && target.kind === 'variable' && target.scope === model.scope && target.id === id;
  }

  function problems(id: VariableId) {
    return model.scopeDiagnostics.filter((d) => d.location.variable === id);
  }
</script>

{#if view}<p class="px-3 pt-1 pb-2 text-[11px] leading-snug text-muted-foreground">Values several properties share. Change one here and every property bound to it follows.</p>{/if}
<div class="flex items-center gap-1 pr-3">
  {#if view}<span class="flex-1"></span>{:else}<h3 class="ov-section flex-1">Variables</h3>{/if}
  <button class="ov-quiet" aria-expanded={adding} aria-label="New variable" title="Declare a variable: a value that several properties share" onclick={begin} data-testid="variable-new"><Plus class="size-3.5" />{#if view}<span class="text-xs">New variable</span>{/if}</button>
</div>
<form
  class="ov-add mx-3 mb-2 flex flex-wrap items-center gap-1.5 rounded-lg bg-muted p-2"
  hidden={!adding}
  data-opener="variable-new"
  onsubmit={(event) => {
    event.preventDefault();
    void add();
  }}
>
  <Input class="h-7 basis-full px-2 font-mono text-xs" placeholder="identifier, e.g. tolerance" aria-label="New variable id" bind:value={newId} bind:ref={field} spellcheck={false} />
  <Select class="w-32 shrink-0" aria-label="New variable scope" value={newScope} onchange={(event) => (newScope = event.currentTarget.value as VariableScope)}>
    {#each SCOPES as entry (entry.value)}<option value={entry.value} title={entry.hint}>{entry.label}</option>{/each}
  </Select>
  <TypePicker value={newType} {types} label="New variable type" onchange={(type) => (newType = type ?? newType)} />
  <Button type="submit" class="ml-auto" size="xs" aria-label="Add variable" disabled={!newId.trim()}>Add variable</Button>
</form>
{#each variables as [id, variable] (id)}
  {@const scope = SCOPES.find((entry) => entry.value === variable.scope)}
  {@const key = drafting?.id === id ? 'expression' : sourceKey(variable.source)}
  {@const literal = isSerializable(variable.type, types)}
  {@const runs = variable.scope === 'configuration' && model.scope === null}
  {@const wide = variable.scope !== 'execution' && ['struct', 'list'].includes(shapeOf(variable.type, types) ?? '')}
  {@const open = opened === id}
  <div class="ov-property" data-testid="variable-{id}">
    <div class="line" class:wide>
      <button class="name" aria-expanded={open} title="{variable.name ? `${variable.name} (${id})` : id}: {scope?.label}. {scope?.hint}" onclick={() => (opened = open ? null : id)} data-testid="variable-about-{id}">
        <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(variable.type, types)}"></span>
        <span class="truncate">{variable.name || id}</span>
        {#if wide && runs && runVariables[id] === undefined && variable.value != null}<span class="text-[11px] text-muted-foreground">default</span>{/if}
      </button>
      {#if runs && runVariables[id] !== undefined}
        <button class="changed" aria-label="Use the default of {id}" title="Use the default again" onclick={() => setRunValue(id, null)} data-testid="variable-reset-{id}"></button>
      {/if}
      <div class="value">
        {#if variable.scope === 'execution'}
          <Select class="w-full font-mono" aria-label="Source of {id}" title="Computed once in every run, when first needed" value={key} onchange={(event) => setSource(id, variable, event.currentTarget.value)}>
            {#if key === ''}<option value="">Choose a source</option>{/if}
            {#each sources.filter((source) => source.key !== `variable:${id}`) as source (source.key)}<option value={source.key}>{source.label}</option>{/each}
            <option value="expression">Expression</option>
            {#if key !== '' && key !== 'expression' && !sources.some((source) => source.key === key)}<option value={key}>{key} (missing)</option>{/if}
          </Select>
        {:else if !literal}
          <span class="leading-6 text-muted-foreground" title="Values of this type cannot be entered; choose the scope Execution and a source">No constant form</span>
        {:else if runs}
          <!-- Subgraphs with is what is wanted; its default is part of the declaration. -->
          <div title="Run value: used when you run here. Stored with the layout; the workflow keeps its default.">
            <ValueField value={runVariables[id] ?? (wide ? variable.value : null) ?? null} type={variable.type} {types} label="Run value of {id}" placeholder={variable.value == null ? 'required' : `default ${formatLiteral(variable.value)}`} onchange={(value) => setRunValue(id, value)} />
          </div>
        {:else}
          {@render stored(id, variable)}
        {/if}
      </div>
      <span class="source" title="{scope?.label}: {scope?.hint}">
        {#if variable.scope === 'constant'}<Lock class="size-3" />{:else if variable.scope === 'configuration'}<SlidersHorizontal class="size-3" />{:else if variable.scope === 'execution'}<SquareFunction class="size-3.5" />{:else}<RefreshCw class="size-3" />{/if}
        <span class="sr-only">{scope?.label}</span>
      </span>
    </div>
    {#if variable.scope === 'execution' && key === 'expression'}
      <div class="pt-1">
        <ExpressionEditor
          {model}
          target={{ kind: 'variable', variable: id }}
          text={variable.source && 'expression' in variable.source ? variable.source.expression : ''}
          seed={drafting?.id === id ? drafting.seed : ''}
          label="Expression for {id}"
          onapply={(text) => {
            drafting = null;
            void declare(id, { ...variable, source: { expression: text } });
          }}
          oncancel={() => (drafting = null)}
        />
      </div>
    {/if}
    {#if handlesFor(variable.type) && variable.value != null && variable.scope !== 'execution'}
      {@const active = editingInImage(id)}
      <Button class="my-1 ml-3.5" variant={active ? 'secondary' : 'outline'} size="xs" aria-pressed={active} data-testid="edit-variable-in-image-{id}" title="Drag the handles of its {valueLabel(variable.scope).toLowerCase()} value in the image viewer" onclick={() => (active ? model.editInImage(null) : model.editVariableInImage(id, variable.type))}>
        <Move />{active ? 'Editing in image' : 'Edit in image'}
      </Button>
    {/if}
    {#each problems(id) as diagnostic, index (index)}
      <div class="pl-3.5 text-[11px]" class:text-destructive={diagnostic.severity === 'error'} class:text-warning={diagnostic.severity === 'warning'} data-testid="variable-problem">
        {diagnostic.message} <span class="font-mono opacity-70">[{diagnostic.code}]</span>
      </div>
    {/each}
    <div class="about" hidden={!open} data-opener="variable-about-{id}">
      <label class="ov-row"><span>Name</span><Input class="h-6 px-1.5 text-xs text-foreground" aria-label="Name of variable {id}" placeholder={id} value={variable.name ?? ''} onchange={(event) => declare(id, { ...variable, name: event.currentTarget.value })} /></label>
      <div class="ov-row"><span>Identifier</span><span class="truncate font-mono" title="Bindings and expressions refer to it, so the name can change freely">{id}</span></div>
      <div class="ov-row">
        <span>Scope</span>
        <Select class="w-full" aria-label="Scope of {id}" value={variable.scope} onchange={(event) => declare(id, withScope(variable, event.currentTarget.value as VariableScope))}>
          {#each SCOPES as entry (entry.value)}<option value={entry.value} title={entry.hint}>{entry.label}</option>{/each}
        </Select>
      </div>
      <div class="ov-row"><span>Type</span><TypePicker value={variable.type} {types} label="Type of {id}" onchange={(type) => setType(id, variable, type)} /></div>
      {#if runs && literal}<div class="ov-row"><span>Default</span>{@render stored(id, variable)}</div>{/if}
      <div class="mt-1 flex flex-wrap gap-1">
        {#if variable.scope === 'state'}<button class="ov-quiet" title="Adds a node that writes this variable. Order it against every node that reads or writes the variable." aria-label="Add a node that sets {id}" onclick={() => model.addSet(id)}><Plus class="size-3" />Set node</button>{/if}
        <button class="ov-quiet hover:text-destructive" title="Deletes the variable and every binding to it. You can undo this." aria-label="Remove variable {id}" onclick={() => model.edit({ op: 'remove_variable', id })}><Trash2 class="size-3" />Delete variable</button>
      </div>
    </div>
  </div>
{:else}
  <p class="px-3 py-1 text-[11px] text-muted-foreground">No variables. A variable is a value that several properties share.</p>
{/each}

{#snippet stored(id: VariableId, variable: Variable)}
  <ValueField
    value={variable.value ?? null}
    type={variable.type}
    {types}
    label="{valueLabel(variable.scope)} of {id}"
    placeholder={variable.scope === 'constant' ? 'required' : variable.scope === 'state' ? 'none: set before reading' : 'no default'}
    onchange={(value) => declare(id, { ...variable, value })}
  />
{/snippet}
