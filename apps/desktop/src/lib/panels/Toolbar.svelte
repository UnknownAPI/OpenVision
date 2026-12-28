<script lang="ts">
  // The bar below the graph: running it, taking back, what state it is in,
  // stepping while it is debugged, finding a node and seeing all of it. While
  // several nodes are chosen the tools of the view give way to what can be done
  // with them, so that there is one bar, not two; running stays where it is.
  import ArrowDownToLine from '@lucide/svelte/icons/arrow-down-to-line';
  import ArrowUpFromLine from '@lucide/svelte/icons/arrow-up-from-line';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import FastForward from '@lucide/svelte/icons/fast-forward';
  import ImageIcon from '@lucide/svelte/icons/image';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import Map from '@lucide/svelte/icons/map';
  import Maximize from '@lucide/svelte/icons/maximize';
  import Minus from '@lucide/svelte/icons/minus';
  import PanelLeft from '@lucide/svelte/icons/panel-left';
  import Pause from '@lucide/svelte/icons/pause';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import Plus from '@lucide/svelte/icons/plus';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import StepForward from '@lucide/svelte/icons/step-forward';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import { Button } from '$lib/components/ui/button';
  import { formatDuration } from '$lib/format';
  import { carry } from '$lib/graph/carry.svelte';
  import GraphTools from '$lib/graph/GraphTools.svelte';
  import SelectionTools from '$lib/graph/SelectionTools.svelte';
  import { withKeys, zoomGraph } from '$lib/shell/commands';
  import { glide } from '$lib/shell/motion';
  import RunBar from '$lib/shell/RunBar.svelte';
  import ChangeList from './ChangeList.svelte';
  import MoreTools from './MoreTools.svelte';
  import StateLine from './StateLine.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let {
    model,
    side = model.shell.side !== null,
  }: {
    model: AppModel;
    /** What has room: a panel left out in a small window is called back from here. */
    side?: boolean;
  } = $props();

  const doc = $derived(model.doc);
  const shell = $derived(model.shell);
  const report = $derived(model.run?.report ?? null);
  const debug = $derived(model.debug);
  const paused = $derived(debug.paused);
  const several = $derived(model.selection.length > 1);
  const change = $derived(model.change);
  const line = $derived(change.line);
  /** A run that failed says so itself, unless a look says something newer. */
  const telling = $derived(line !== null && !paused && !model.running && doc?.valid === true && (report?.status === 'completed' || line.state !== 'Up to date'));
  let chip = $state<HTMLElement>();
  const flow = () => carry.surfaceOf(model)?.flow;
  const sep = 'mx-1 h-4 w-px shrink-0 bg-border group-data-[tightest=true]/bar:mx-0.5';
</script>

{#snippet status()}
  <button
    bind:this={chip}
    class="mx-1 flex h-[30px] {telling ? 'max-w-[44rem]' : 'max-w-[16rem]'} min-w-[4.5rem] items-center gap-1.5 overflow-hidden group-data-[tightest=true]/bar:max-w-[30px] group-data-[tightest=true]/bar:min-w-[30px] group-data-[tightest=true]/bar:px-2 rounded-[10px] bg-field px-3 text-xs hover:bg-accent"
    title={telling && change.tellable ? `${[line!.state, line!.what, line!.outputs].filter(Boolean).join(': ')}. Click for every output.` : shell.lower ? 'Hide the bottom panel' : 'Problems, results, timings, debugging, dataset and resources'}
    aria-expanded={telling && change.tellable ? change.open : shell.lower}
    aria-haspopup={telling && change.tellable ? 'dialog' : undefined}
    data-tells={telling && change.tellable}
    onclick={() => (telling && change.tellable ? (change.open = !change.open) : (shell.lower = !shell.lower))}
    data-testid="lower-toggle"
  >
    <span class="flex min-w-0 items-center gap-1.5 truncate" data-testid="toolbar-status">
      {#if paused}
        <Pause class="size-3.5 shrink-0 text-warning" />
        <span class="truncate" data-testid="debug-status">Paused {paused.when} <span class="font-mono">{[...paused.frames.map((f) => f.node), paused.node].join(' › ')}</span></span>
      {:else if model.running}
        <LoaderCircle class="size-3.5 shrink-0 animate-spin text-primary" />
        <span class="truncate">
          {model.stopping || model.progress?.cancelling ? 'Stopping…' : debug.active ? 'Debugging…' : 'Running…'}
          {#if model.progress}<span class="text-muted-foreground">{model.progress.operations} node{model.progress.operations === 1 ? '' : 's'}, {(model.progress.elapsed_ms / 1000).toFixed(1)} s</span>{/if}
        </span>
      {:else if doc && !doc.valid}
        <CircleX class="size-3.5 shrink-0 text-destructive" />
        <span class="text-destructive">{model.errorCount} error{model.errorCount === 1 ? '' : 's'}</span>
      {:else if telling && line}
        <StateLine {line} />
      {:else if report}
        <CircleX class="size-3.5 shrink-0 text-destructive" />
        <span class="truncate text-destructive">
          Run {report.status} in {formatDuration(report.total_duration_ns)}{model.runIsStale ? ' (out of date)' : ''}
        </span>
      {:else if doc}
        <CircleCheck class="size-3.5 shrink-0 text-success" /><span class="text-muted-foreground">Valid</span>
      {/if}
    </span>
    {#if model.warningCount > 0}<span class="shrink-0 text-warning">{model.warningCount} warning{model.warningCount === 1 ? '' : 's'}</span>{/if}
  </button>
  {#if change.open && change.tellable}<ChangeList {model} anchor={chip} />{/if}
{/snippet}

<div class="group/bar ov-sheet pointer-events-auto relative z-10 flex h-11 max-w-full min-w-0 items-center gap-0.5 px-1.5" role="toolbar" aria-label={several ? 'Workflow and selected nodes' : 'Workflow'} data-testid="toolbar" data-several={several}>
  <!-- Run, debug, Live, undo and the state stay where they are whatever is chosen. -->
  {#if !side}
    <Button variant="ghost" size="icon-sm" title="Show the panel" aria-label="Show the panel" onclick={() => shell.callSide()} data-testid="show-panel"><PanelLeft /></Button>
  {/if}
  <RunBar {model} />
  <span class={sep}></span>
  <!-- What has a key and a gesture besides goes first when the graph is narrow; the menu at the end has it then. -->
  <Button variant="ghost" size="icon-sm" class="@max-[30rem]:hidden group-data-[tight=true]/bar:hidden" title={withKeys(model.shell, 'edit.undo', 'Undo')} aria-label="Undo" disabled={!doc?.can_undo} onclick={() => model.undo()}><Undo2 /></Button>
  <Button variant="ghost" size="icon-sm" class="@max-[30rem]:hidden group-data-[tight=true]/bar:hidden" title={withKeys(model.shell, 'edit.redo', 'Redo')} aria-label="Redo" disabled={!doc?.can_redo} onclick={() => model.redo()}><Redo2 /></Button>
  {@render status()}
  {#if debug.active}
    <div class="flex shrink-0 items-center" data-testid="debug-controls">
      <Button variant="ghost" size="icon-sm" title="Continue to the next breakpoint (F8)" aria-label="Continue" disabled={!paused} onclick={() => debug.command('continue')} data-testid="debug-continue"><FastForward /></Button>
      <Button variant="ghost" size="icon-sm" title="Step over: next node of this graph (F10)" aria-label="Step over" disabled={!paused} onclick={() => debug.command('step_over')} data-testid="debug-step-over"><StepForward /></Button>
      <Button variant="ghost" size="icon-sm" title="Step into: next node, also inside a subgraph (F11)" aria-label="Step into" disabled={!paused} onclick={() => debug.command('step_into')} data-testid="debug-step-into"><ArrowDownToLine /></Button>
      <Button variant="ghost" size="icon-sm" title="Step out: next node of the graph around (Shift+F11)" aria-label="Step out" disabled={!paused} onclick={() => debug.command('step_out')} data-testid="debug-step-out"><ArrowUpFromLine /></Button>
      <Button variant="ghost" size="icon-sm" title="Pause before the next node" aria-label="Pause" disabled={!!paused} onclick={() => debug.command('pause')} data-testid="debug-pause"><Pause /></Button>
    </div>
  {/if}
  <span class={sep}></span>
  <GraphTools {model} />
  <span class={sep}></span>
  {#if several}
    <!-- Several nodes chosen: what can be done with them, in place of the tools of the view. -->
    <SelectionTools {model} />
  {:else}
    <Button variant="ghost" size="icon-sm" class="@max-[42rem]:hidden" title={withKeys(model.shell, 'view.zoom-out', 'Zoom out')} aria-label="Zoom out" onclick={() => zoomGraph(model, 1 / 1.2)} data-testid="zoom-out"><Minus /></Button>
    <Button variant="ghost" size="icon-sm" class="@max-[42rem]:hidden" title={withKeys(model.shell, 'view.zoom-in', 'Zoom in')} aria-label="Zoom in" onclick={() => zoomGraph(model, 1.2)} data-testid="zoom-in"><Plus /></Button>
    <Button variant="ghost" size="icon-sm" title={withKeys(model.shell, 'view.fit', 'Show the whole graph')} aria-label="Show the whole graph" onclick={() => void flow()?.fitView({ duration: glide(200), padding: '8%' })} data-testid="fit-view"><Maximize /></Button>
    <Button variant="ghost" size="icon-sm" class="@max-[42rem]:hidden {shell.minimap ? 'text-primary' : ''}" title={shell.minimap ? 'Hide the overview map' : 'Show an overview map of the graph'} aria-label="Overview map" aria-pressed={shell.minimap} onclick={() => (shell.minimap = !shell.minimap)} data-testid="minimap-toggle"><Map /></Button>
  {/if}
  {#if !shell.viewer}
    <Button variant="ghost" size="icon-sm" title="Show image viewer" aria-label="Show image viewer" onclick={() => (shell.viewer = true)} data-testid="show-viewer"><ImageIcon /></Button>
  {/if}
  {#if !shell.inspector}
    <Button variant="ghost" size="icon-sm" title={withKeys(model.shell, 'view.inspector', 'Show the properties again')} aria-label="Show the properties" onclick={() => (shell.inspector = true)} data-testid="show-inspector"><PanelRight /></Button>
  {/if}
  <MoreTools {model} class={several ? '' : '@min-[42rem]:hidden'} ids={[...(several ? ['debug.start', 'graph.comment'] : []), 'edit.undo', 'edit.redo', 'view.zoom-in', 'view.zoom-out', 'view.fit', 'view.minimap', 'view.inspector', 'view.pin-inspector']} />
</div>
