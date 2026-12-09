<script lang="ts">
  import { SvelteFlowProvider } from '@xyflow/svelte';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import type { AppModel } from '$lib/state/app.svelte';
  import { runTitle, siblingRuns } from './trace';
  import GraphCanvas from './GraphCanvas.svelte';

  let { model }: { model: AppModel } = $props();

  const names = $derived(model.doc?.workflow.subgraphs ?? {});
  /** The runs of the node whose run is shown: iterations, attempts, branches. */
  const siblings = $derived(model.nestedRun ? siblingRuns(model.run?.report ?? null, model.shownRun) : []);
  const shownIndex = $derived(model.shownRun[model.shownRun.length - 1]?.index ?? 0);
  const shownNode = $derived(model.shownRun[model.shownRun.length - 1]?.node ?? '');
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
      {#if model.nestedRun}
        <span class="ml-2 flex items-center gap-1 text-[10px]" data-testid="run-context">
          <span class="text-muted-foreground">Results of</span>
          <span class="font-mono">{shownNode}</span>
          {#if siblings.length > 1}
            <select
              class="h-4 border bg-background px-0.5 font-mono text-[10px]"
              title="Which run of this node the canvas shows"
              data-testid="run-select"
              value={shownIndex}
              onchange={(event) => model.showSiblingRun(Number(event.currentTarget.value))}
            >
              {#each siblings as run, index (index)}
                <option value={index}>{runTitle(run)}{run.status === 'completed' ? '' : ` — ${run.status}`}</option>
              {/each}
            </select>
          {:else}
            <span>{runTitle(model.nestedRun)}</span>
          {/if}
          <span class:text-success={model.nestedRun.status === 'completed'} class:text-destructive={model.nestedRun.status !== 'completed'}>
            {model.nestedRun.status}
          </span>
        </span>
      {:else}
        <span class="ml-2 text-[10px] text-muted-foreground" data-testid="run-context-none">
          No run shown. Open the subgraph from a node that ran it, or pick a run under Timings.
        </span>
      {/if}
    {/if}
  </nav>
  <div class="min-h-0 flex-1">
    <SvelteFlowProvider>
      <GraphCanvas {model} />
    </SvelteFlowProvider>
  </div>
</div>
