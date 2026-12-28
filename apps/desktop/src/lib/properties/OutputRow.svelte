<script lang="ts">
  // One output of a node: what the last run gave for it, and what can be done
  // with that. The actions are quiet until the line is pointed at or reached.
  import { Select } from '$lib/components/ui/select';
  import ChartLine from '@lucide/svelte/icons/chart-line';
  import Eye from '@lucide/svelte/icons/eye';
  import FileDown from '@lucide/svelte/icons/file-down';
  import Grid3x3 from '@lucide/svelte/icons/grid-3x3';
  import LogOut from '@lucide/svelte/icons/log-out';
  import Shapes from '@lucide/svelte/icons/shapes';
  import type { InterfaceId } from '$lib/bindings/InterfaceId';
  import type { Plot } from '$lib/bindings/Plot';
  import type { TensorSummary } from '$lib/bindings/TensorSummary';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { fileName, formatValue, typeColor } from '$lib/format';
  import type { NodeView, OutputRow } from '$lib/graph/projection';
  import TensorWindowView from '$lib/inspectors/TensorWindowView.svelte';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import PlotView from '$lib/panels/PlotView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { isConcrete, typeIdText } from '$lib/types';
  import { focusOverlay } from '$lib/viewer/plot';
  import { carry } from '$lib/graph/carry.svelte';
  import { resultOf } from '$lib/graph/results';
  import { freshInterfaceId } from './names';

  let { model, view, row }: { model: AppModel; view: NodeView; row: OutputRow } = $props();

  const path = $derived(model.pathOf(view.nodeId));
  const result = $derived(model.outputsOf(view.nodeId).find((r) => r.port === row.id) ?? null);
  const image = $derived(result?.image ?? null);
  const plots = $derived(result?.plots ?? []);
  /** While values are tried, and after a change: what it was, where that can be said in a word and is something else. */
  const was = $derived.by(() => {
    const before = model.scope === null ? model.change.was(view.nodeId, row.id) : null;
    if (before === null) return null;
    const said = [before.value, row.value].map((v) => (v === null || v === undefined ? '' : formatValue(v, model.types)));
    return before.image || said[0] === said[1] || said[0]!.length > 40 ? null : said[0]!;
  });
  const overlays = $derived(result?.overlays ?? []);
  const tensor = $derived(tensorOf(row.value));
  /**
   * Plots, tensors and saving reach the last finished run's values by the
   * node's path: its id, or inside subgraph runs `call/0/node` (D2).
   */
  /** A value of one word stands beside its name. */
  const flat = $derived.by(() => {
    const { value } = row;
    if (value === null || typeof value !== 'object') return String(value ?? row.valueText).length <= 28;
    return 'kind' in value && (value.kind === 'enum' || value.kind === 'quantity' || (value.kind === 'optional' && (value.value === null || typeof value.value !== 'object')));
  });
  const reachable = $derived(path !== null && !view.stale && !model.debug.paused && model.change.runBefore === null);
  const drawn = $derived(path !== null && model.shownOverlays.includes(`${path}:${row.id}`));
  const suffix = $derived.by(() => {
    const format = result?.resource;
    if (!format) return null;
    for (const type of model.types.values()) if (type.resource?.format === format) return type.resource.suffix;
    return null;
  });

  function tensorOf(value: ValueSummary | null): TensorSummary | null {
    return value !== null && typeof value === 'object' && 'element' in value && 'shape' in value ? (value as TensorSummary) : null;
  }

  const published = $derived<InterfaceId | null>(
    Object.entries(model.current?.outputs ?? {}).find(([, output]) => output?.source.node === view.nodeId && output.source.port === row.id)?.[0] ?? null,
  );
  function publish() {
    if (!row.type) return;
    if (published) return void model.edit({ op: 'remove_workflow_output', id: published });
    if (!isConcrete(row.type)) return;
    const id = freshInterfaceId(`${view.nodeId}_${row.id}`, Object.keys(model.current?.outputs ?? {}));
    void model.edit({ op: 'set_workflow_output', id, output: { type: row.type, source: { node: view.nodeId, port: row.id } } });
  }

  let plotOpen = $state(false);
  let plotIndex = $state(0);
  let tensorOpen = $state(false);
  let plot = $state.raw<Plot | null>(null);
  let plotError = $state<string | null>(null);
  // Asked for again whenever it, its index or the run changes.
  $effect(() => {
    const index = plotIndex;
    void model.run;
    plot = null;
    plotError = null;
    if (!plotOpen || !reachable || path === null) return;
    let current = true;
    model.backend.outputPlot(path, row.id, index).then(
      (answer) => {
        if (current) plot = answer;
      },
      (error: unknown) => {
        if (current) plotError = error instanceof Error ? error.message : String(error);
      },
    );
    return () => {
      current = false;
      model.plotFocus = null;
    };
  });
</script>

<div class="output" data-testid="inspector-output-{row.id}">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="head" class:flat title="Drag to a property, a viewer or the watch list" onpointerdown={(event) => carry.press(event, resultOf(model, { node: view.nodeId, port: row.id, type: row.type, value: row.value, path, image: image !== null }), model)} data-testid="take-{row.id}">
    <span class="flex min-w-0 items-center gap-1.5">
      <span class="size-2 shrink-0 rounded-full" style="background:{typeColor(row.type, model.types)}"></span>
      <span class="truncate" title={row.description || row.name}>{row.name}</span>
      {#if row.diagnostic}
        <span class="rounded-md bg-muted px-1 text-2xs text-muted-foreground" data-testid="diagnostic-tag" title="A diagnostic output: filled only when a run asks for {row.diagnostic} diagnostics; results do not depend on it.">diagnostic</span>
      {/if}
      {#if row.omitted}
        <span class="rounded-md bg-muted px-1 text-2xs text-muted-foreground" data-testid="omitted-tag" title="The last run asked for fewer diagnostics: this output was not computed.">not computed</span>
      {/if}
    </span>
    <span class="min-w-0 truncate">
      {#if flat}{@render given()}{/if}
      <span class={flat ? 'sr-only' : 'font-mono text-2xs text-muted-foreground'} class:italic={!row.resolved} data-testid="port-type" title={typeIdText(row.type)}>{row.typeText}</span>
    </span>
    <div class="does">
      {#if image && path !== null}
        <button title="Show in the image viewer" onclick={() => model.showImage({ node: path, port: row.id })}><Eye class="size-3.5" /><span class="sr-only">View</span></button>
      {/if}
      {#if plots.length > 0 && reachable}
        <button aria-pressed={plotOpen} data-testid="plot-toggle-{row.id}" title="The diagnostic plot of this value" onclick={() => { plotOpen = !plotOpen; plotIndex = 0; }}><ChartLine class="size-3.5" /><span class="sr-only">Plot</span></button>
      {/if}
      {#if tensor && reachable}
        <button aria-pressed={tensorOpen} data-testid="tensor-toggle-{row.id}" title="Statistics and elements of this tensor" onclick={() => (tensorOpen = !tensorOpen)}><Grid3x3 class="size-3.5" /><span class="sr-only">Elements</span></button>
      {/if}
      {#if overlays.length > 0 && path !== null}
        <button aria-pressed={drawn} data-testid="overlay-toggle-{row.id}" title="Keep the overlay visible when the node is not selected" onclick={() => model.toggleOverlay(path, row.id)}><Shapes class="size-3.5" /><span class="sr-only">Overlay</span></button>
      {/if}
      {#if suffix !== null && reachable && path !== null}
        <button data-testid="export-{row.id}" title="Save this value as a resource file that a workflow can load ({suffix})" onclick={() => model.exportOutput(path, row.id, suffix)}><FileDown class="size-3.5" /><span class="sr-only">Save as file</span></button>
      {/if}
      <button aria-pressed={published !== null} data-testid="publish-{row.id}" title={published ? `An output of the workflow: ${published}. Click to remove` : 'Add as a workflow output'} onclick={publish}><LogOut class="size-3.5" /><span class="sr-only">{published ? 'Unpublish' : 'Publish'}</span></button>
    </div>
  </div>
  {#if !flat}<div class="min-w-0 overflow-hidden pl-3.5">{@render given()}</div>{/if}
  {#if was}<div class="pl-3.5 font-mono text-2xs text-muted-foreground" title="Value from the last run" data-testid="was-{row.id}">before: {was}</div>{/if}
  {#if published}<div class="pl-3.5 font-mono text-2xs text-primary" title="An output of the workflow">⇢ {published}</div>{/if}
  {#if plotOpen && reachable}
    <div class="mt-1 flex flex-col gap-1" data-testid="plot-panel-{row.id}">
      {#if plots.length > 1}
        <label class="flex items-center gap-1 text-2xs text-muted-foreground">
          Plot of
          <Select data-testid="plot-select" value={plotIndex} onchange={(event) => (plotIndex = Number((event.currentTarget as HTMLSelectElement).value))}>
            {#each plots as entry (entry.index)}<option value={entry.index}>{entry.label || 'the value'}</option>{/each}
          </Select>
          of {plots.length}
        </label>
      {/if}
      {#if plotError}
        <div class="text-2xs text-destructive" data-testid="plot-error">{plotError}</div>
      {:else if plot}
        {@const shown = plot}
        <PlotView plot={shown} onfocus={(x, marker) => (model.plotFocus = x === null ? null : focusOverlay(shown, x, marker))} />
      {:else}
        <div class="text-2xs text-muted-foreground">Computing the plot…</div>
      {/if}
    </div>
  {/if}
  {#if tensorOpen && reachable && tensor}
    <TensorWindowView
      summary={tensor}
      run={model.run}
      fetch={(index, offset, limit) => model.backend.tensorWindow(path ?? view.nodeId, row.id, index, offset, limit)}
      fetchMap={(index, maxSide) => model.backend.tensorFeatureMap(path ?? view.nodeId, row.id, index, maxSide)}
    />
  {/if}
  {#if model.resource?.action === 'saved' && model.resource.node === path && model.resource.port === row.id}
    {@const saved = model.resource.info}
    <div class="mt-0.5 text-2xs text-muted-foreground" data-testid="resource-saved">
      Saved {fileName(saved.files[0] ?? '')} ({saved.format.format} v{saved.version}{saved.summary.checksum ? `, checksum ${saved.summary.checksum}` : ''}, {saved.files.length} files)
    </div>
  {/if}
</div>

{#snippet given()}
  <span class={flat ? '' : 'block'} class:opacity-60={view.stale} title={view.stale ? 'From a run of an earlier revision' : typeIdText(row.type)}>
    {#if row.value === null && row.valueText}
      <span class="ov-value text-xs leading-6" data-testid="inspector-value-text">{row.valueText}</span>
    {:else if row.value === null}
      <span class="leading-6 text-muted-foreground" title="Run the workflow to compute it">no value yet</span>
    {:else}
      <ValueView value={row.value} types={model.types} {image} source={path === null ? null : `${path}:${row.id}`} />
    {/if}
  </span>
{/snippet}

<style>
  .output {
    padding: 0.0625rem 0.75rem;
  }
  .head {
    display: grid;
    grid-template-columns: minmax(0, auto) minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.375rem;
    min-height: 1.5rem;
  }
  /* One value in one line, under the values of the properties. */
  .head.flat {
    grid-template-columns: minmax(4.5rem, 36%) minmax(0, 1fr) auto;
  }
  .does {
    display: flex;
    flex-shrink: 0;
  }
  .does button {
    display: grid;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .does button:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .does button[aria-pressed='true'] {
    background: color-mix(in oklab, var(--primary) 15%, transparent);
    color: var(--primary);
  }
</style>
