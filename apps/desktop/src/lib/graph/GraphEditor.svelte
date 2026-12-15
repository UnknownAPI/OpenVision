<script lang="ts">
  import { Select } from '$lib/components/ui/select';
  import type { Snippet } from 'svelte';
  import { SvelteFlowProvider } from '@xyflow/svelte';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import type { AppModel } from '$lib/state/app.svelte';
  import { runTitle, siblingRuns } from './trace';
  import Start from '$lib/learn/Start.svelte';
  import GraphCanvas from './GraphCanvas.svelte';

  let { model, notices, pane = 0 }: { model: AppModel; notices?: Snippet<[AppModel]>; pane?: number } = $props();

  const names = $derived(model.doc?.workflow.subgraphs ?? {});
  /** The runs of the node whose run is shown: iterations, attempts, branches. */
  const siblings = $derived(model.nestedRun ? siblingRuns(model.run?.report ?? null, model.shownRun) : []);
  const shownIndex = $derived(model.shownRun[model.shownRun.length - 1]?.index ?? 0);
  const shownNode = $derived(model.shownRun[model.shownRun.length - 1]?.node ?? '');
</script>

<SvelteFlowProvider>
<div class="relative flex h-full w-full flex-col">
  <!-- At the top of the graph, one below the other: where it is, then what the window has to say. -->
  <div class="@container pointer-events-none absolute inset-x-0 top-0 z-20 flex flex-col items-start gap-2 p-2" data-testid="graph-top">
  {#if model.scope !== null}
  <!-- Where the canvas is, inside a subgraph: the way back to the workflow. -->
  <nav class="ov-sheet pointer-events-auto flex max-w-full min-w-0 flex-wrap items-center gap-0.5 !rounded-xl p-[3px] text-xs" aria-label="Graph shown" data-testid="breadcrumbs">
    <button
      class="h-7 max-w-52 truncate rounded-md px-2.5 hover:bg-accent"
      class:font-semibold={model.scope === null}
      data-testid="crumb-root"
      onclick={() => model.leaveTo(0)}
    >
      {model.doc?.workflow.name || 'Workflow'}
    </button>
    {#each model.scopePath as subgraph, depth (depth)}
      <ChevronRight class="size-3 text-muted-foreground" />
      <button
        class="h-7 max-w-52 truncate rounded-md px-2.5 hover:bg-accent"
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
        <span class="ml-2 flex items-center gap-1 text-[11px]" data-testid="run-context">
          <span class="text-muted-foreground">Results of</span>
          <span class="font-mono">{shownNode}</span>
          {#if siblings.length > 1}
            <Select
              class="h-4 rounded-md bg-field px-1 font-mono text-[11px]"
              title="Which run of this node the canvas shows"
              data-testid="run-select"
              value={shownIndex}
              onchange={(event) => model.showSiblingRun(Number(event.currentTarget.value))}
            >
              {#each siblings as run, index (index)}
                <option value={index}>{runTitle(run)}{run.status === 'completed' ? '' : ` — ${run.status}`}</option>
              {/each}
            </Select>
          {:else}
            <span>{runTitle(model.nestedRun)}</span>
          {/if}
          <span class:text-success={model.nestedRun.status === 'completed'} class:text-destructive={model.nestedRun.status !== 'completed'}>
            {model.nestedRun.status}
          </span>
        </span>
      {:else}
        <span class="ml-2 text-[11px] text-muted-foreground" data-testid="run-context-none">
          No run shown. Open the subgraph from a node that ran it, or pick a run under Timings.
        </span>
      {/if}
    {/if}
  </nav>
  {/if}
  {#if notices}<div class="pointer-events-none flex flex-col gap-2 self-stretch">{@render notices(model)}</div>{/if}
  </div>
  <div class="relative min-h-0 flex-1">
    <GraphCanvas {model} {pane} />
    {#if pane === 0}<Start {model} />{/if}
  </div>
</div>
</SvelteFlowProvider>
