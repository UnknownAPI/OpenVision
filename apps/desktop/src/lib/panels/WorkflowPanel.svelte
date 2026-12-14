<script lang="ts">
  // Workflow explorer: metadata, public inputs and outputs, and the nodes.
  import Plus from '@lucide/svelte/icons/plus';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import type { InterfaceId } from '$lib/bindings/InterfaceId';
  import type { Literal } from '$lib/bindings/Literal';
  import type { WorkflowInput } from '$lib/bindings/WorkflowInput';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import type { Type } from '$lib/bindings/Type';
  import TypePicker from '$lib/editors/TypePicker.svelte';
  import ValueField from '$lib/editors/ValueField.svelte';
  import { formatLiteral } from '$lib/format';
  import { formatType } from '$lib/types';
  import { carry } from '$lib/graph/carry.svelte';
  import { inputPlace } from '$lib/shell/drops';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import Changes from './Changes.svelte';
  import VariablesSection from './VariablesSection.svelte';

  let { model }: { model: AppModel } = $props();

  // The graph that is shown: the workflow, or the subgraph that is open.
  const workflow = $derived(model.current);
  const inside = $derived(model.scope);
  const inputs = $derived(Object.entries(workflow?.inputs ?? {}) as [InterfaceId, WorkflowInput][]);
  const outputs = $derived(Object.entries(workflow?.outputs ?? {}));
  const runInputs = $derived(model.doc?.layout.run_inputs ?? {});
  const types = $derived(model.types);

  let name = $state('');
  let description = $state('');
  let category = $state('');
  /** The subgraph shown, for what only a subgraph has (its category). */
  const subgraph = $derived(inside === null ? null : (model.doc?.workflow.subgraphs?.[inside] ?? null));
  let newId = $state('');
  let newType = $state<Type>('core.float');

  $effect(() => {
    name = workflow?.name ?? '';
    description = workflow?.description ?? '';
    category = subgraph?.category ?? '';
  });

  /** Saves name, description and category of the shown graph if one changed. */
  function saveInfo() {
    if (!workflow) return;
    if (inside === null) {
      if (name !== workflow.name || description !== workflow.description) void model.edit({ op: 'set_metadata', name, description });
    } else if (name !== workflow.name || description !== workflow.description || category !== (subgraph?.category ?? '')) {
      void model.edit({ op: 'set_subgraph', id: inside, name, description, category });
    }
  }

  async function addInput() {
    const id = newId.trim();
    if (!id) return;
    const ok = await model.edit({ op: 'set_workflow_input', id, input: { type: newType } });
    if (ok) newId = '';
  }

  function setRunInput(id: InterfaceId, value: Literal | null) {
    void model.updateLayout({ op: 'set_run_input', id, value });
  }
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="workflow-panel">
  {#if inside !== null}<div class="ov-section">Subgraph {inside}</div>{/if}
  {#if workflow}
    <div class="min-h-0 flex-1 overflow-y-auto" use:scrolled={[model.memory, 'workflow']} data-testid="workflow-scroll">
      <div class="flex items-center gap-1.5 px-3 py-1">
        <span class="text-[11px] text-muted-foreground">Name</span>
        <Input
          class="h-6 px-1.5 text-xs"
          aria-label={inside === null ? 'Workflow name' : 'Subgraph name'}
          bind:value={name}
          onblur={saveInfo}
          onkeydown={(event) => {
            if (event.key === 'Enter') (event.currentTarget as HTMLInputElement).blur();
          }}
        />
      </div>
      <div class="flex flex-col gap-1 px-3 py-1">
        <textarea
          class="min-h-10 rounded bg-field px-1.5 py-1 text-xs"
          placeholder="Description"
          aria-label={inside === null ? 'Workflow description' : 'Subgraph description'}
          bind:value={description}
          onblur={saveInfo}
        ></textarea>
        {#if inside !== null}
          <div class="flex items-center gap-1.5">
            <span class="text-[11px] text-muted-foreground">Category</span>
            <Input
              class="h-6 px-1.5 text-xs"
              placeholder="e.g. Measurement/Regions"
              aria-label="Subgraph category"
              title="Where the node library lists this function; / separates levels"
              bind:value={category}
              onblur={saveInfo}
              onkeydown={(event) => {
                if (event.key === 'Enter') (event.currentTarget as HTMLInputElement).blur();
              }}
            />
          </div>
        {/if}
      </div>

      <div class="px-3 pt-3 pb-1 text-xs font-semibold">Inputs</div>
      {#each inputs as [id, input] (id)}
        <div class="px-3 py-1.5" data-testid="workflow-input-{id}">
          <div class="flex items-center gap-1.5">
            <span class="truncate font-mono text-xs">{id}</span>
            <span class="text-[11px] text-muted-foreground">{formatType(input.type, types)}</span>
            <button
              class="ml-auto p-0.5 text-muted-foreground hover:text-destructive"
              title="Remove this workflow input"
              aria-label="Remove input {id}"
              onclick={() => model.edit({ op: 'remove_workflow_input', id })}
            >
              <Trash2 class="size-3" />
            </button>
          </div>
          {#if inside === null}
          <div class="ov-place mt-1 flex items-center gap-1.5" use:carry.takes={input.type === 'core.string' ? inputPlace(model, id) : null} data-testid="run-with-{id}" title="Value the editor supplies when running. Stored in the layout file, not in the workflow.">
            <span class="w-12 shrink-0 text-[11px] text-muted-foreground">Run with</span>
            <div class="min-w-0 flex-1">
              <ValueField
                value={runInputs[id] ?? null}
                type={input.type}
                {types}
                label="Run value of {id}"
                placeholder={input.default == null ? 'required' : `default ${formatLiteral(input.default)}`}
                onchange={(value) => setRunInput(id, value)}
              />
            </div>
            {#if runInputs[id] !== undefined}
              <button class="text-[11px] text-muted-foreground hover:text-foreground" title="Use the default again" onclick={() => setRunInput(id, null)}>
                reset
              </button>
            {/if}
          </div>
          {:else if input.default != null}
            <div class="mt-0.5 text-[11px] text-muted-foreground">default {formatLiteral(input.default)}</div>
          {/if}
        </div>
      {:else}
        <div class="px-3 py-1 text-[11px] text-muted-foreground">{inside === null ? 'No workflow inputs.' : 'This subgraph takes no inputs.'}</div>
      {/each}
      <form
        class="flex flex-wrap items-center gap-1 px-3 py-1"
        onsubmit={(event) => {
          event.preventDefault();
          void addInput();
        }}
      >
        <Input class="h-7 basis-full px-2 font-mono text-xs" placeholder="new_input_id" aria-label="New input id" bind:value={newId} spellcheck={false} />
        <TypePicker value={newType} {types} label="New input type" onchange={(type) => (newType = type ?? newType)} />
        <Button type="submit" variant="outline" size="icon-xs" title="Add workflow input" aria-label="Add workflow input" disabled={!newId.trim()}>
          <Plus />
        </Button>
      </form>

      <VariablesSection {model} />

      <div class="px-3 pt-3 pb-1 text-xs font-semibold">{inside === null ? 'Published outputs' : 'Outputs'}</div>
      {#each outputs as [id, output] (id)}
        {#if output}
          <div class="flex items-center gap-1.5 px-3 py-1.5" data-testid="workflow-output-{id}">
            <button class="min-w-0 flex-1 text-left" title="Select the source node" onclick={() => model.focusNode(output.source.node)}>
              <div class="truncate font-mono text-xs">{id}</div>
              <div class="truncate text-[11px] text-muted-foreground">
                {output.source.node}.{output.source.port} · {formatType(output.type, types)}{output.unit ? ` · ${output.unit}` : ''}
              </div>
            </button>
            <button
              class="p-0.5 text-muted-foreground hover:text-destructive"
              title="Stop publishing this output"
              aria-label="Remove output {id}"
              onclick={() => model.edit({ op: 'remove_workflow_output', id })}
            >
              <Trash2 class="size-3" />
            </button>
          </div>
        {/if}
      {:else}
        <div class="px-3 py-1 text-[11px] text-muted-foreground">Nothing published. Publish a node output from the inspector.</div>
      {/each}

      <div class="px-3 pt-3 pb-1 text-xs font-semibold">Nodes</div>
      {#each model.graph.nodes as node (node.id)}
        <button
          class="flex w-full items-center gap-1.5 px-3 py-1 text-left hover:bg-accent"
          class:bg-chosen={model.selection.includes(node.id)}
          onclick={() => model.focusNode(node.id)}
        >
          <span class="truncate font-mono text-xs" class:text-destructive={node.data.errors.length > 0 || !node.data.known}>{node.id}</span>
          <span class="ml-auto truncate text-[11px] text-muted-foreground">{node.data.title}</span>
        </button>
      {:else}
        <div class="px-3 py-1 text-[11px] text-muted-foreground">Drag a node from the library onto the canvas.</div>
      {/each}

      {#if model.doc?.dirty || model.comparedWith !== null}<Changes {model} />{/if}
    </div>
  {/if}
</section>
