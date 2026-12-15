<script lang="ts">
  // The workflow at a glance: what it is called and for, how many inputs,
  // variables and outputs it has (each opens its own view), and its nodes.
  import { Input } from '$lib/components/ui/input';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import Changes from './Changes.svelte';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';

  let { model }: { model: AppModel } = $props();

  // The graph that is shown: the workflow, or the subgraph that is open.
  const workflow = $derived(model.current);
  const inside = $derived(model.scope);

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

      <div class="grid grid-cols-3 gap-1.5 px-3 pt-2 pb-1" data-testid="interface-summary">
        {#each [['inputs', 'Inputs', Object.keys(workflow.inputs).length], ['variables', 'Variables', Object.keys(workflow.variables).length], ['outputs', 'Outputs', Object.keys(workflow.outputs).length]] as const as [id, name, count] (id)}
          <button class="card" title="Open {name.toLowerCase()}" onclick={() => model.shell.show(id)} data-testid="summary-{id}">
            <span class="text-lg leading-none font-semibold tabular-nums">{count}</span>
            <span class="flex items-center gap-1 text-[11px] text-muted-foreground">{name}<ArrowRight class="size-3" /></span>
          </button>
        {/each}
      </div>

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

<style>
  .card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.375rem;
    border-radius: 10px;
    background: var(--field);
    padding: 0.5rem 0.625rem;
    text-align: left;
    transition: background var(--motion-press) var(--ease);
  }
  .card:hover {
    background: var(--accent);
  }
  .card:focus-visible {
    outline: 2px solid var(--ring);
  }
</style>
