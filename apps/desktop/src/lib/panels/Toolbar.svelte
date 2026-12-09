<script lang="ts">
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import FilePlus from '@lucide/svelte/icons/file-plus';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import ListChecks from '@lucide/svelte/icons/list-checks';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import Moon from '@lucide/svelte/icons/moon';
  import Play from '@lucide/svelte/icons/play';
  import Redo2 from '@lucide/svelte/icons/redo-2';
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
    <Button variant="destructive" size="sm" title="Cancel the run" onclick={() => model.cancelRun()}>
      <Square />Cancel
    </Button>
  {:else}
    <Button size="sm" title="Run the workflow (F5)" disabled={!doc} onclick={() => model.runWorkflow()}>
      <Play />Run
    </Button>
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
    {#if model.running}
      <LoaderCircle class="size-3.5 animate-spin text-primary" /><span>Running…</span>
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
