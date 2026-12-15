<script lang="ts">
  // Old experiments of the folder (docs/experiments.md): how large and how old
  // each is, and the chosen ones deleted after a question that names them.
  // Only experiment files inside the folder can go; the service checks it.
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import { formatBytes } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  const tried = $derived(model.experiment);
  const list = $derived(tried.older);
  const when = (seconds: number | null) => (seconds === null ? 'unknown date' : new Date(seconds * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }));
  const chosenBytes = $derived((list?.experiments ?? []).filter((e) => tried.picked.includes(e.path)).reduce((sum, e) => sum + e.bytes, 0));
</script>

{#if list}
  <div class="flex h-full min-h-0 flex-col text-xs" data-testid="experiment-cleanup">
    <div class="flex shrink-0 items-center gap-2 px-3 pb-2">
      <span class="font-semibold">Experiments</span>
      <span class="min-w-0 flex-1 truncate text-muted-foreground" title={tried.olderIn ?? ''}>{list.experiments.length} in {tried.olderIn}, {formatBytes(list.bytes)}; the oldest first</span>
      <Button size="xs" variant="outline" disabled={tried.picked.length === 0} onclick={() => (tried.confirming = true)} data-testid="experiment-delete">Delete {tried.picked.length}…</Button>
      <Button size="icon-xs" variant="ghost" title="Close the list" aria-label="Close the list of experiments" onclick={() => tried.closeOlder()}><X /></Button>
    </div>
    {#if tried.confirming}
      <div class="mx-3 mb-2 rounded-lg bg-muted px-2 py-1.5" role="alertdialog" aria-label="Delete experiments" data-testid="experiment-confirm">
        <p class="ov-text">Delete {tried.picked.length === 1 ? 'this experiment' : `these ${tried.picked.length} experiments`} ({formatBytes(chosenBytes)}) for good? This cannot be undone. Workflows and recordings are not touched.</p>
        <ul class="my-1 font-mono">
          {#each tried.picked as path (path)}<li class="truncate" data-testid="experiment-confirm-file">{path}</li>{/each}
        </ul>
        <div class="flex gap-2">
          <Button size="xs" variant="destructive" onclick={() => tried.removePicked()} data-testid="experiment-delete-confirm">Delete</Button>
          <Button size="xs" variant="outline" onclick={() => (tried.confirming = false)}>Keep them</Button>
        </div>
      </div>
    {/if}
    <div class="min-h-0 flex-1 overflow-auto px-3 pb-2">
      {#each list.experiments as entry (entry.path)}
        <label class="flex items-center gap-2 rounded-md px-1 py-1 hover:bg-accent" data-testid="experiment-entry">
          <input type="checkbox" class="size-3.5 accent-primary" checked={tried.picked.includes(entry.path)} onchange={(e) => tried.pick(entry.path, e.currentTarget.checked)} aria-label="Choose {entry.path}" />
          <span class="min-w-0 flex-1 truncate"><span class="font-mono">{entry.path}</span>{#if entry.name}<span class="text-muted-foreground"> · {entry.name}</span>{/if}</span>
          <span class="w-20 text-right tabular-nums text-muted-foreground">{formatBytes(entry.bytes)}</span>
          <span class="w-40 text-right text-muted-foreground">{when(entry.modified)}</span>
        </label>
      {:else}<p class="text-muted-foreground">There are no experiments in this folder.</p>{/each}
    </div>
  </div>
{/if}
