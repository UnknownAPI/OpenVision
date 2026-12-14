<script lang="ts">
  // Work in the background, in the status bar: there only while there is
  // some or the list is open, so it takes no place otherwise.
  import { onMount } from 'svelte';
  import { words } from '$lib/data/show';
  import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
  import type { AppModel } from '$lib/state/app.svelte';
  import { isOver } from '$lib/state/tasks.svelte';

  let { model, below = false }: { model: AppModel; below?: boolean } = $props();
  const tasks = $derived(model.tasks);
  let open = $state(false);
  onMount(() => tasks.follow());

  function far(t: TaskRecord): string {
    const { done, of, stage } = t.progress;
    return [of > 0 ? `${done} of ${of}` : '', stage ?? '', t.waits_for ? `waits for ${t.waits_for}` : ''].filter(Boolean).join(' · ');
  }
</script>

{#if tasks.active.length > 0 || open}
  <span class="relative">
    <button class="h-7 rounded-md px-2 whitespace-nowrap hover:bg-accent" aria-expanded={open} onclick={() => (open = !open)} data-testid="tasks-open">{tasks.active.length === 0 ? 'nothing in the background' : `${tasks.active.length} in the background`}</button>
    {#if open}
      <div class="ov-float absolute right-0 z-50 max-h-80 w-96 overflow-y-auto p-3 text-xs text-foreground {below ? 'top-8' : 'bottom-8'}" role="dialog" aria-label="Work in the background" data-testid="tasks">
        {#each tasks.tasks.slice(0, 20) as t (t.id)}
          <div class="flex items-start gap-2 border-b py-1" data-testid="task-{t.id}" data-status={t.status}>
            <div class="min-w-0 flex-1">
              <div class="truncate" title={t.kind}>{t.title}</div>
              <div class="text-muted-foreground">{words(t.status)}{t.cancel_requested && t.status === 'cancelling' ? ': asked to stop' : ''} · {far(t) || `${Math.round(t.seconds)} s`} · {t.program.name}</div>
              {#if t.progress.of > 0 && !isOver(t)}<progress class="h-1 w-full" max={t.progress.of} value={t.progress.done}></progress>{/if}
              {#if t.failure}<div class="text-destructive">{t.failure.message}</div>{/if}
            </div>
            {#if !isOver(t) && t.status !== 'cancelling'}<button class="underline" onclick={() => tasks.stop(t.id)} data-testid="task-stop-{t.id}">Stop</button>{/if}
          </div>
        {:else}
          <p class="text-muted-foreground">Nothing has run for this dataset.</p>
        {/each}
      </div>
    {/if}
  </span>
{/if}
