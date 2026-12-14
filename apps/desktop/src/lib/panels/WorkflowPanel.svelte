<script lang="ts">
  // Workflow explorer: what it is called, its inputs, variables and outputs, and the nodes.
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import { Input } from '$lib/components/ui/input';
  import { formatType } from '$lib/types';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import Changes from './Changes.svelte';
  import InputsSection from './InputsSection.svelte';
  import VariablesSection from './VariablesSection.svelte';

  let { model }: { model: AppModel } = $props();

  // The graph that is shown: the workflow, or the subgraph that is open.
  const workflow = $derived(model.current);
  const inside = $derived(model.scope);
  const outputs = $derived(Object.entries(workflow?.outputs ?? {}));
  const types = $derived(model.types);

  let name = $state('');
  let description = $state('');
  let category = $state('');
  /** The subgraph shown, for what only a subgraph has (its category). */
  const subgraph = $derived(inside === null ? null : (model.doc?.workflow.subgraphs?.[inside] ?? null));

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
  const what = $derived(inside === null ? 'Workflow' : 'Subgraph');
  const enter = (event: KeyboardEvent) => event.key === 'Enter' && (event.currentTarget as HTMLElement).blur();
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="workflow-panel">
  {#if inside !== null}<div class="ov-section">Subgraph {inside}</div>{/if}
  {#if workflow}
    <div class="min-h-0 flex-1 overflow-y-auto" use:scrolled={[model.memory, 'workflow']} data-testid="workflow-scroll">
      <div class="flex flex-col gap-1 px-3 py-1">
        <Input class="h-7 px-2 text-sm font-semibold" placeholder="Untitled" aria-label="{what} name" bind:value={name} onblur={saveInfo} onkeydown={enter} />
        <textarea class="ov-field min-h-12 resize-y" rows="2" placeholder="Description" aria-label="{what} description" bind:value={description} onblur={saveInfo}></textarea>
        {#if inside !== null}
          <Input class="h-7 px-2 text-xs" placeholder="Category, e.g. Measurement/Regions" aria-label="Subgraph category" title="Where the node library lists this subgraph; / separates levels" bind:value={category} onblur={saveInfo} onkeydown={enter} />
        {/if}
      </div>

      <InputsSection {model} />
      <VariablesSection {model} />

      <h3 class="ov-section">Outputs</h3>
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
              title="Remove this output from the workflow"
              aria-label="Remove output {id}"
              onclick={() => model.edit({ op: 'remove_workflow_output', id })}
            >
              <Trash2 class="size-3" />
            </button>
          </div>
        {/if}
      {:else}
        <div class="px-3 py-1 text-[11px] text-muted-foreground">No outputs. Publish one from the properties of a node.</div>
      {/each}

      <h3 class="ov-section">Nodes</h3>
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
