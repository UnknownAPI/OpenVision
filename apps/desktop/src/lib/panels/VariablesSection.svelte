<script lang="ts">
  // The workflow's variables: declaration, scope, value or source, and the
  // value the editor supplies for a configuration variable when running.
  //
  // Everything shown is the backend's declaration; every change is one
  // `set_variable` command. Bindings name a variable by its identifier, so
  // the display name is edited freely here.
  import Move from '@lucide/svelte/icons/move';
  import Plus from '@lucide/svelte/icons/plus';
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
  import { formatLiteral } from '$lib/format';
  import { initialLiteral, isSerializable } from '$lib/types';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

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
    if (ok) newId = '';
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

<div class="px-2 pt-2 pb-0.5 text-[10px] font-semibold text-muted-foreground">Variables</div>
{#each variables as [id, variable] (id)}
  {@const scope = SCOPES.find((entry) => entry.value === variable.scope)}
  {@const key = drafting?.id === id ? 'expression' : sourceKey(variable.source)}
  <div class="border-b px-2 py-1" data-testid="variable-{id}">
    <div class="flex items-center gap-1.5">
      <Input
        class="h-6 min-w-0 flex-1 px-1.5 text-xs"
        aria-label="Name of variable {id}"
        placeholder={id}
        value={variable.name ?? ''}
        onchange={(event) => declare(id, { ...variable, name: event.currentTarget.value })}
      />
      <span class="truncate font-mono text-[10px] text-muted-foreground" title="Identifier. Bindings refer to it, so the name can change freely.">{id}</span>
      <button
        class="p-0.5 text-muted-foreground hover:text-destructive"
        title="Remove this variable and every binding to it"
        aria-label="Remove variable {id}"
        onclick={() => model.edit({ op: 'remove_variable', id })}
      >
        <Trash2 class="size-3" />
      </button>
    </div>
    <div class="mt-1 flex items-center gap-1.5">
      <select
        class="ov-select w-28 shrink-0"
        aria-label="Scope of {id}"
        title={scope?.hint}
        value={variable.scope}
        onchange={(event) => declare(id, withScope(variable, event.currentTarget.value as VariableScope))}
      >
        {#each SCOPES as entry (entry.value)}
          <option value={entry.value}>{entry.label}</option>
        {/each}
      </select>
      <div class="min-w-0 flex-1">
        <TypePicker value={variable.type} {types} label="Type of {id}" onchange={(type) => setType(id, variable, type)} />
      </div>
    </div>
    {#if variable.scope === 'execution'}
      <div class="mt-1 flex items-center gap-1.5" title="Evaluated once in every run, when first needed.">
        <span class="w-12 shrink-0 text-[10px] text-muted-foreground">Source</span>
        <select
          class="ov-select min-w-0 flex-1 font-mono"
          aria-label="Source of {id}"
          value={key}
          onchange={(event) => setSource(id, variable, event.currentTarget.value)}
        >
          {#if key === ''}<option value="">choose…</option>{/if}
          {#each sources.filter((source) => source.key !== `variable:${id}`) as source (source.key)}
            <option value={source.key}>{source.label}</option>
          {/each}
          <option value="expression">expression…</option>
          {#if key !== '' && key !== 'expression' && !sources.some((source) => source.key === key)}
            <option value={key}>{key} (missing)</option>
          {/if}
        </select>
      </div>
      {#if key === 'expression'}
        <div class="mt-1">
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
    {:else if isSerializable(variable.type, types)}
      <div class="mt-1 flex items-center gap-1.5">
        <span class="w-12 shrink-0 text-[10px] text-muted-foreground">{valueLabel(variable.scope)}</span>
        <div class="min-w-0 flex-1">
          <ValueField
            value={variable.value ?? null}
            type={variable.type}
            {types}
            label="{valueLabel(variable.scope)} of {id}"
            placeholder={variable.scope === 'constant' ? 'required' : variable.scope === 'state' ? 'none: set before reading' : 'no default'}
            onchange={(value) => declare(id, { ...variable, value })}
          />
        </div>
      </div>
      {#if handlesFor(variable.type) && variable.value != null}
        {@const active = editingInImage(id)}
        <div class="mt-1 flex justify-end">
          <Button
            variant={active ? 'secondary' : 'outline'}
            size="xs"
            aria-pressed={active}
            data-testid="edit-variable-in-image-{id}"
            title="Drag the handles of its {valueLabel(variable.scope).toLowerCase()} value in the image viewer"
            onclick={() => (active ? model.editInImage(null) : model.editVariableInImage(id, variable.type))}
          >
            <Move />{active ? 'Editing in image' : 'Edit in image'}
          </Button>
        </div>
      {/if}
      {#if variable.scope === 'configuration'}
        <div class="mt-1 flex items-center gap-1.5" title="Value the editor supplies when running. Stored in the layout file; the workflow keeps its default.">
          <span class="w-12 shrink-0 text-[10px] text-muted-foreground">Run with</span>
          <div class="min-w-0 flex-1">
            <ValueField
              value={runVariables[id] ?? null}
              type={variable.type}
              {types}
              label="Run value of {id}"
              placeholder={variable.value == null ? 'required' : `default ${formatLiteral(variable.value)}`}
              onchange={(value) => setRunValue(id, value)}
            />
          </div>
          {#if runVariables[id] !== undefined}
            <button class="text-[10px] text-muted-foreground hover:text-foreground" title="Use the default again" onclick={() => setRunValue(id, null)}>
              reset
            </button>
          {/if}
        </div>
      {/if}
    {:else}
      <div class="mt-1 text-[10px] text-muted-foreground">Values of this type cannot be written as constants; use an execution variable.</div>
    {/if}
    {#if variable.scope === 'state'}
      <button
        class="mt-1 text-[10px] text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
        title="Adds a node that writes this variable to the graph shown. Order it against every node that reads or writes the variable."
        aria-label="Add a node that sets {id}"
        onclick={() => model.addSet(id)}
      >
        + Set node
      </button>
    {/if}
    {#each problems(id) as diagnostic, index (index)}
      <div class="mt-0.5 text-[10px]" class:text-destructive={diagnostic.severity === 'error'} class:text-warning={diagnostic.severity === 'warning'} data-testid="variable-problem">
        {diagnostic.message} <span class="font-mono opacity-70">[{diagnostic.code}]</span>
      </div>
    {/each}
  </div>
{:else}
  <div class="px-2 py-1 text-[10px] text-muted-foreground">No variables. A variable names a value that several inputs share.</div>
{/each}
<form
  class="flex items-center gap-1 border-b p-1.5"
  onsubmit={(event) => {
    event.preventDefault();
    void add();
  }}
>
  <Input class="h-6 min-w-0 flex-1 px-1.5 font-mono text-xs" placeholder="new_variable_id" aria-label="New variable id" bind:value={newId} spellcheck={false} />
  <select
    class="ov-select w-24 shrink-0"
    aria-label="New variable scope"
    value={newScope}
    onchange={(event) => (newScope = event.currentTarget.value as VariableScope)}
  >
    {#each SCOPES as entry (entry.value)}
      <option value={entry.value}>{entry.label}</option>
    {/each}
  </select>
  <TypePicker value={newType} {types} label="New variable type" onchange={(type) => (newType = type ?? newType)} />
  <Button type="submit" variant="outline" size="icon-xs" title="Add variable" aria-label="Add variable" disabled={!newId.trim()}>
    <Plus />
  </Button>
</form>
