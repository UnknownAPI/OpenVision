<script lang="ts">
  import { formatDuration } from '$lib/format';
  import Tasks from './Tasks.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  const doc = $derived(model.doc);
  const report = $derived(model.run?.report ?? null);
</script>

<footer class="flex h-6 shrink-0 items-center gap-3 border-t bg-panel px-2 text-[11px] text-muted-foreground" data-testid="status-bar" data-runs={model.runsEnded}>
  <span class="max-w-[40%] truncate" title={doc?.path ?? ''} data-testid="document-path" data-loaded={doc !== null}>{doc?.path ?? 'Untitled (not saved)'}</span>
  {#if doc}
    <!-- Showcase: "Saved (layout changed)" read as "the layout was saved". The
         workflow and the editor layout (positions, view, run values) are
         saved together; say which one has changes. -->
    <span
      data-testid="save-state"
      title={doc.layout_dirty
        ? 'The editor layout (node positions, groups, the view, or the run values of inputs and variables) has changes that are not saved yet; saving writes it next to the workflow.'
        : ''}
      >{doc.dirty ? 'Modified' : doc.layout_dirty ? 'Saved · layout changes not saved' : 'Saved'}</span
    >
    <span>Revision {doc.revision}</span>
    <span>{Object.keys(doc.workflow.nodes).length} nodes</span>
    <button class="hover:text-foreground" onclick={() => (model.bottomTab = 'problems')}>
      <span class:text-destructive={model.errorCount > 0}>{model.errorCount} errors</span>,
      <span class:text-warning={model.warningCount > 0}>{model.warningCount} warnings</span>
    </button>
    {#if doc.migrated_from !== null}
      <span
        class="text-warning"
        data-testid="migration-notice"
        title="The file on disk is unchanged. Saving writes the current format and keeps the original next to it as a .v{doc.migrated_from}.bak file."
      >
        Upgraded from format v{doc.migrated_from} (not yet saved)
      </span>
    {/if}
    {#if doc.layout_warning}
      <span class="truncate text-warning" title={doc.layout_warning}>Layout: {doc.layout_warning}</span>
    {/if}
  {/if}
  <span class="ml-auto">
    {#if model.running}
      <span data-testid="run-progress">
        Running…{#if model.progress}
          {model.progress.operations} node{model.progress.operations === 1 ? '' : 's'} executed{model.progress.iterations > 0 ? `, ${model.progress.iterations} iterations` : ''},
          {(model.progress.elapsed_ms / 1000).toFixed(1)} s{model.progress.cancelling || model.stopping ? ' — stopping' : ''}
        {/if}
      </span>
    {:else if report}
      Last run: {report.status}, {formatDuration(report.total_duration_ns)}{model.runIsStale ? ' (out of date)' : ''}
    {:else}
      Not run yet
    {/if}
  </span>
  <Tasks {model} />
  {#if model.catalog}
    <span title={model.catalog.extensions.map((e) => `${e.name} ${e.version.major}.${e.version.minor}.${e.version.patch} (${e.license})`).join('\n')}>
      {model.catalog.nodes.length} node types · {model.catalog.extensions.length} extensions
    </span>
  {/if}
</footer>
