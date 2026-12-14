<script lang="ts">
  import ArrowDownToLine from '@lucide/svelte/icons/arrow-down-to-line';
  import ArrowUpFromLine from '@lucide/svelte/icons/arrow-up-from-line';
  import Bug from '@lucide/svelte/icons/bug';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import FastForward from '@lucide/svelte/icons/fast-forward';
  import Pause from '@lucide/svelte/icons/pause';
  import StepForward from '@lucide/svelte/icons/step-forward';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import FileInput from '@lucide/svelte/icons/file-input';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import LayoutTemplate from '@lucide/svelte/icons/layout-template';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import Moon from '@lucide/svelte/icons/moon';
  import Play from '@lucide/svelte/icons/play';
  import Redo2 from '@lucide/svelte/icons/redo-2';
  import Database from '@lucide/svelte/icons/database';
  import Ruler from '@lucide/svelte/icons/ruler';
  import Save from '@lucide/svelte/icons/save';
  import SaveAll from '@lucide/svelte/icons/save-all';
  import Square from '@lucide/svelte/icons/square';
  import Sun from '@lucide/svelte/icons/sun';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import { Button } from '$lib/components/ui/button';
  import { fileName, formatDuration } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const doc = $derived(model.doc);
  const report = $derived(model.run?.report ?? null);
  const debug = $derived(model.debug);
  const paused = $derived(debug.paused);
</script>

<header class="flex h-9 shrink-0 items-center gap-0.5 border-b bg-panel px-1.5" data-testid="toolbar">
  <span class="px-1.5 text-xs font-semibold tracking-tight">OpenVision</span>
  <div class="mx-1 h-4 w-px bg-border"></div>
  <Button variant="ghost" size="icon-sm" title="New workflow (Ctrl+N)" aria-label="New workflow" onclick={() => model.newDocument()}>
    <FilePlus />
  </Button>
  <Button variant="ghost" size="icon-sm" title="Open… (Ctrl+O)" aria-label="Open" onclick={() => model.open()}>
    <FolderOpen />
  </Button>
  <Button
    variant="ghost"
    size="icon-sm"
    title="New from template…: a copy of a workflow file as a new file (the template is never changed)"
    aria-label="New from template"
    onclick={() => model.newFromTemplate()}
  >
    <LayoutTemplate />
  </Button>
  <Button
    variant="ghost"
    size="icon-sm"
    title="Save (Ctrl+S)"
    aria-label="Save"
    disabled={!doc || (!doc.dirty && !doc.layout_dirty && doc.path !== null)}
    onclick={() => model.save()}
  >
    <Save />
  </Button>
  <Button variant="ghost" size="icon-sm" title="Save as… (Ctrl+Shift+S)" aria-label="Save as" disabled={!doc} onclick={() => model.saveAs()}>
    <SaveAll />
  </Button>
  <Button
    variant="ghost"
    size="icon-sm"
    title="Use a saved file…: adds the node that loads a saved resource (a pattern model, …), after checking the file"
    aria-label="Use a saved file"
    data-testid="use-resource-file"
    disabled={!doc || model.resourceSuffixes.length === 0}
    onclick={() => model.useResourceFile()}
  >
    <FileInput />
  </Button>
  <Button
    variant={model.studio.open ? 'secondary' : 'ghost'}
    size="sm"
    title="Calibration Studio: from pictures of a target to a calibration the workflow measures with"
    aria-pressed={model.studio.open}
    data-testid="open-studio"
    onclick={() => {
      if (model.studio.open) return model.studio.leave();
      model.data.leave();
      void model.studio.enter();
    }}
  >
    <Ruler />Calibrate
  </Button>
  <Button
    variant={model.data.open ? 'secondary' : 'ghost'}
    size="sm"
    title="Dataset Studio: collect, annotate and divide images, and evaluate workflows and models on them"
    aria-pressed={model.data.open}
    data-testid="open-data"
    onclick={() => {
      if (model.data.open) return model.data.leave();
      model.studio.leave();
      void model.data.enter();
    }}
  >
    <Database />Datasets
  </Button>
  <div class="mx-1 h-4 w-px bg-border"></div>
  <Button variant="ghost" size="icon-sm" title="Undo (Ctrl+Z)" aria-label="Undo" disabled={!doc?.can_undo} onclick={() => model.undo()}>
    <Undo2 />
  </Button>
  <Button variant="ghost" size="icon-sm" title="Redo (Ctrl+Y)" aria-label="Redo" disabled={!doc?.can_redo} onclick={() => model.redo()}>
    <Redo2 />
  </Button>
  <div class="mx-1 h-4 w-px bg-border"></div>
  <Button variant="ghost" size="sm" title="Validate the workflow (F7)" disabled={!doc} onclick={() => model.validate()}>
    <ListChecks />Validate
  </Button>
  {#if model.running}
    <Button variant="destructive" size="sm" title={model.stopping ? 'Asked to stop. What computes right now ends first; nothing more is begun' : 'Cancel the run'} disabled={model.stopping} onclick={() => model.cancelRun()} data-testid="run-cancel">
      <Square />{model.stopping ? 'Stopping…' : 'Cancel'}
    </Button>
  {:else}
    <Button size="sm" title="Run the workflow (F5)" disabled={!doc} onclick={() => model.runWorkflow()}>
      <Play />Run
    </Button>
    <Button
      variant="ghost"
      size="sm"
      title="Debug: run to the first breakpoint (Ctrl+F5); with Shift, pause before the first node"
      disabled={!doc}
      onclick={(e: MouseEvent) => debug.start(e.shiftKey)}
      data-testid="debug-run"
    >
      <Bug />Debug
    </Button>
  {/if}
  {#if debug.active}
    <div class="flex items-center gap-0.5 rounded border px-0.5" data-testid="debug-controls">
      <Button variant="ghost" size="icon-sm" title="Continue to the next breakpoint (F8)" aria-label="Continue" disabled={!paused} onclick={() => debug.command('continue')} data-testid="debug-continue">
        <FastForward />
      </Button>
      <Button variant="ghost" size="icon-sm" title="Step over: next node of this graph (F10)" aria-label="Step over" disabled={!paused} onclick={() => debug.command('step_over')} data-testid="debug-step-over">
        <StepForward />
      </Button>
      <Button variant="ghost" size="icon-sm" title="Step into: next node, also inside a subgraph (F11)" aria-label="Step into" disabled={!paused} onclick={() => debug.command('step_into')} data-testid="debug-step-into">
        <ArrowDownToLine />
      </Button>
      <Button variant="ghost" size="icon-sm" title="Step out: next node of the graph around (Shift+F11)" aria-label="Step out" disabled={!paused} onclick={() => debug.command('step_out')} data-testid="debug-step-out">
        <ArrowUpFromLine />
      </Button>
      <Button variant="ghost" size="icon-sm" title="Pause before the next node" aria-label="Pause" disabled={!!paused} onclick={() => debug.command('pause')} data-testid="debug-pause">
        <Pause />
      </Button>
    </div>
  {/if}
  <label
    class="flex items-center gap-1 text-xs"
    class:text-muted-foreground={model.autoRunBlockers.length > 0}
    title={model.autoRunBlockers.length > 0
      ? `Not run automatically: ${model.autoRunBlockers.map((b) => b.message).join('; ')}`
      : 'Run again after every edit or change of run inputs'}
  >
    <input
      type="checkbox"
      checked={model.autoRun}
      disabled={!doc || model.autoRunBlockers.length > 0}
      onchange={(e) => (model.autoRun = e.currentTarget.checked)}
      data-testid="auto-run"
    />
    on change
  </label>

  <div class="ml-3 flex min-w-0 items-center gap-1.5 text-xs" data-testid="toolbar-status">
    {#if paused}
      <Pause class="size-3.5 text-warning" />
      <span data-testid="debug-status">Paused {paused.when} <span class="font-mono">{[...paused.frames.map((f) => f.node), paused.node].join(' › ')}</span></span>
    {:else if model.running}
      <LoaderCircle class="size-3.5 animate-spin text-primary" /><span>{debug.active ? 'Debugging…' : 'Running…'}</span>
    {:else if doc && !doc.valid}
      <CircleX class="size-3.5 text-destructive" />
      <span class="text-destructive">{model.errorCount} error{model.errorCount === 1 ? '' : 's'}</span>
    {:else if report}
      {#if report.status === 'completed'}
        <CircleCheck class="size-3.5 text-success" />
      {:else}
        <CircleX class="size-3.5 text-destructive" />
      {/if}
      <span class:text-destructive={report.status !== 'completed'}>
        Run {report.status} in {formatDuration(report.total_duration_ns)}{model.runIsStale ? ' (out of date)' : ''}
      </span>
    {:else if doc}
      <CircleCheck class="size-3.5 text-success" /><span class="text-muted-foreground">Valid</span>
    {/if}
  </div>

  <div class="ml-auto flex items-center gap-2">
    <span class="max-w-80 truncate text-xs text-muted-foreground" title={doc?.path ?? 'Not saved yet'}>
      {fileName(doc?.path ?? null)}{doc?.dirty ? ' •' : ''}
    </span>
    <Button
      variant="ghost"
      size="icon-sm"
      title="Switch to {model.theme === 'dark' ? 'light' : 'dark'} theme"
      aria-label="Toggle theme"
      onclick={() => model.setTheme(model.theme === 'dark' ? 'light' : 'dark')}
    >
      {#if model.theme === 'dark'}<Sun />{:else}<Moon />{/if}
    </Button>
  </div>
</header>
