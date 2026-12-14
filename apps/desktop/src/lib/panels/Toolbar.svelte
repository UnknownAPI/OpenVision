<script lang="ts">
  // The tools of the workflow, below the graph: taking back, what state it is
  // in, stepping while it is debugged, and what was put away.
  import ArrowDownToLine from '@lucide/svelte/icons/arrow-down-to-line';
  import ArrowUpFromLine from '@lucide/svelte/icons/arrow-up-from-line';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import FastForward from '@lucide/svelte/icons/fast-forward';
  import ImageIcon from '@lucide/svelte/icons/image';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import PanelLeft from '@lucide/svelte/icons/panel-left';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import Pause from '@lucide/svelte/icons/pause';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import StepForward from '@lucide/svelte/icons/step-forward';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import { Button } from '$lib/components/ui/button';
  import { formatDuration } from '$lib/format';
  import { withKeys } from '$lib/shell/commands';
  import RunBar from '$lib/shell/RunBar.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import Tasks from './Tasks.svelte';

  let {
    model,
    side = model.shell.side !== null,
    inspector = model.shell.inspector,
  }: {
    model: AppModel;
    /** What has room: a panel left out in a small window is called back from here. */
    side?: boolean;
    inspector?: boolean;
  } = $props();

  const doc = $derived(model.doc);
  const shell = $derived(model.shell);
  const report = $derived(model.run?.report ?? null);
  const debug = $derived(model.debug);
  const paused = $derived(debug.paused);
</script>

<div class="ov-sheet pointer-events-auto relative z-10 flex h-11 max-w-full min-w-0 items-center gap-0.5 px-2" role="toolbar" aria-label="Workflow" data-testid="toolbar">
  {#if !side}
    <Button variant="ghost" size="icon-sm" title="Show the panel" aria-label="Show the panel" onclick={() => shell.callSide()} data-testid="show-panel"><PanelLeft /></Button>
  {/if}
  <Button variant="ghost" size="icon-sm" title={withKeys(model.shell, 'edit.undo', 'Undo')} aria-label="Undo" disabled={!doc?.can_undo} onclick={() => model.undo()}><Undo2 /></Button>
  <Button variant="ghost" size="icon-sm" title={withKeys(model.shell, 'edit.redo', 'Redo')} aria-label="Redo" disabled={!doc?.can_redo} onclick={() => model.redo()}><Redo2 /></Button>
  <button
    class="mx-1 flex h-[30px] min-w-0 items-center gap-1.5 rounded-[10px] bg-field px-3 text-xs hover:bg-accent"
    title={shell.lower ? 'Put problems, results and timings away' : 'Problems, results, timings, debugging, dataset and resources'}
    aria-expanded={shell.lower}
    onclick={() => (shell.lower = !shell.lower)}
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
      {:else if report}
        {#if report.status === 'completed'}<CircleCheck class="size-3.5 shrink-0 text-success" />{:else}<CircleX class="size-3.5 shrink-0 text-destructive" />{/if}
        <span class="truncate" class:text-destructive={report.status !== 'completed'}>
          Run {report.status} in {formatDuration(report.total_duration_ns)}{model.runIsStale ? ' (out of date)' : ''}
        </span>
      {:else if doc}
        <CircleCheck class="size-3.5 shrink-0 text-success" /><span class="text-muted-foreground">Valid</span>
      {/if}
    </span>
    {#if model.warningCount > 0}<span class="shrink-0 text-warning">{model.warningCount} warning{model.warningCount === 1 ? '' : 's'}</span>{/if}
  </button>
  {#if debug.active}
    <div class="flex shrink-0 items-center" data-testid="debug-controls">
      <Button variant="ghost" size="icon-sm" title="Continue to the next breakpoint (F8)" aria-label="Continue" disabled={!paused} onclick={() => debug.command('continue')} data-testid="debug-continue"><FastForward /></Button>
      <Button variant="ghost" size="icon-sm" title="Step over: next node of this graph (F10)" aria-label="Step over" disabled={!paused} onclick={() => debug.command('step_over')} data-testid="debug-step-over"><StepForward /></Button>
      <Button variant="ghost" size="icon-sm" title="Step into: next node, also inside a subgraph (F11)" aria-label="Step into" disabled={!paused} onclick={() => debug.command('step_into')} data-testid="debug-step-into"><ArrowDownToLine /></Button>
      <Button variant="ghost" size="icon-sm" title="Step out: next node of the graph around (Shift+F11)" aria-label="Step out" disabled={!paused} onclick={() => debug.command('step_out')} data-testid="debug-step-out"><ArrowUpFromLine /></Button>
      <Button variant="ghost" size="icon-sm" title="Pause before the next node" aria-label="Pause" disabled={!!paused} onclick={() => debug.command('pause')} data-testid="debug-pause"><Pause /></Button>
    </div>
  {/if}
  <Tasks {model} />
  {#if !shell.viewer}
    <Button variant="ghost" size="icon-sm" title="Show the picture" aria-label="Show the picture" onclick={() => (shell.viewer = true)} data-testid="show-viewer"><ImageIcon /></Button>
  {/if}
  {#if !inspector}
    <RunBar {model} />
    <Button variant="ghost" size="icon-sm" title="Show the properties" aria-label="Show the properties" onclick={() => (shell.inspector = true)} data-testid="show-inspector"><PanelRight /></Button>
  {/if}
</div>
