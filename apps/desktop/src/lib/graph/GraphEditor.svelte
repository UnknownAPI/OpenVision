<script lang="ts">
  import { SvelteFlowProvider } from '@xyflow/svelte';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import type { AppModel } from '$lib/state/app.svelte';
  import GraphCanvas from './GraphCanvas.svelte';

  let { model }: { model: AppModel } = $props();

  const names = $derived(model.doc?.workflow.subgraphs ?? {});
</script>

<div class="flex h-full w-full flex-col">
  <!-- Where the canvas is: the workflow, or a subgraph opened from it. -->
  <nav class="flex h-6 shrink-0 items-center gap-0.5 border-b bg-panel px-2 text-xs" aria-label="Graph shown" data-testid="breadcrumbs">
    <button
      class="px-1 hover:bg-accent"
      class:font-semibold={model.scope === null}
      data-testid="crumb-root"
      onclick={() => model.leaveTo(0)}
    >
      {model.doc?.workflow.name || 'Workflow'}
    </button>
    {#each model.scopePath as subgraph, depth (depth)}
      <ChevronRight class="size-3 text-muted-foreground" />
      <button
        class="px-1 hover:bg-accent"
        class:font-semibold={depth === model.scopePath.length - 1}
        title="Subgraph {subgraph}"
        data-testid="crumb-{subgraph}"
        onclick={() => model.leaveTo(depth + 1)}
      >
        {names[subgraph]?.name || subgraph}
      </button>
    {/each}
    {#if model.scope !== null}
      <span class="ml-2 text-[10px] text-muted-foreground">
        Results of a run are shown on the workflow's own graph.
      </span>
    {/if}
  </nav>
  <div class="min-h-0 flex-1">
    <SvelteFlowProvider>
      <GraphCanvas {model} />
    </SvelteFlowProvider>
  </div>
</div>
