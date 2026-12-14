<script lang="ts">
  // Evaluation studies: what a workflow says of a frozen version, held
  // against what is known. What was found stays as it was found.
  import { onMount } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { TypeMap } from '$lib/types';
  import EvaluateMeasure from './EvaluateMeasure.svelte';
  import EvaluateNew from './EvaluateNew.svelte';
  import EvaluateStudy from './EvaluateStudy.svelte';
  import OptimizeNew from './OptimizeNew.svelte';
  import OptimizeStudy from './OptimizeStudy.svelte';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const evaluate = $derived(data.evaluate);
  const optimize = $derived(data.optimize);
  let view = $state<'study' | 'new' | 'table' | 'search'>('study');
  onMount(() => {
    void evaluate.load().then(() => optimize.load());
    return () => optimize.stopWatching();
  });

  async function improve(): Promise<void> {
    if (evaluate.study && (await optimize.begin(evaluate.study.record.definition))) view = 'search';
  }
  async function removeSearch(id: string): Promise<void> {
    if (await data.app.backend.confirm(`Delete the search ${id} with its trials? This cannot be undone.`)) await optimize.remove(id);
  }

  async function remove(id: string): Promise<void> {
    if (await data.app.backend.confirm(`Delete the study ${id} with its results? This cannot be undone.`)) await evaluate.remove(id);
  }
</script>

<div class="flex h-full min-h-0" data-testid="data-evaluate">
  <nav class="flex w-60 shrink-0 flex-col border-r bg-panel" aria-label="Studies">
    <div class="flex gap-1 p-2">
      <Button size="xs" onclick={() => (view = 'new')} data-testid="study-new">New study…</Button>
      <Button size="xs" variant="ghost" onclick={() => (view = 'table')} data-testid="study-table">Readings from a table…</Button>
    </div>
    <ul class="min-h-0 flex-1 overflow-y-auto">
      {#each evaluate.list.studies as s (s.id)}
        <li class="flex items-center border-b hover:bg-accent {view === 'study' && evaluate.id === s.id ? 'bg-accent' : ''}">
          <button
            class="min-w-0 flex-1 px-2 py-1 text-left"
            onclick={() => {
              view = 'study';
              void evaluate.open(s.id);
            }}
            data-testid="study-{s.id}"
          >
            <span class="block truncate">{s.definition.name}</span>
            <span class="block truncate text-muted-foreground">{s.id} · {s.definition.version} · {s.samples} samples{s.status === 'incomplete' ? ' · not finished' : ''}</span>
          </button>
          <Button size="xs" variant="ghost" aria-label="Delete {s.id}" onclick={() => remove(s.id)}>×</Button>
        </li>
      {:else}
        <li class="p-2 text-muted-foreground">No study yet. One needs a frozen version and a workflow.</li>
      {/each}
      {#if optimize.list.optimizations.length > 0}<li class="border-b px-2 pt-3 pb-1 text-[11px] font-semibold text-muted-foreground">Searches for better settings</li>{/if}
      {#each optimize.list.optimizations as o (o.id)}
        <li class="flex items-center border-b hover:bg-accent {view === 'search' && optimize.id === o.id ? 'bg-accent' : ''}">
          <button
            class="min-w-0 flex-1 px-2 py-1 text-left"
            onclick={() => {
              view = 'search';
              void optimize.open(o.id);
            }}
            data-testid="optimization-{o.id}"
          >
            <span class="block truncate">{o.name}</span>
            <span class="block truncate text-muted-foreground">{o.id} · {o.trials} trials, {o.usable} usable{o.status === 'ended' ? '' : ` · ${o.status}`}</span>
          </button>
          <Button size="xs" variant="ghost" aria-label="Delete {o.id}" onclick={() => removeSearch(o.id)}>×</Button>
        </li>
      {/each}
      {#each optimize.list.broken as b (b.id)}<li class="ov-text p-2 text-destructive">{b.id}: {b.message}</li>{/each}
      {#each evaluate.list.broken as b (b.id)}<li class="ov-text p-2 text-destructive">{b.id}: {b.problem}</li>{/each}
    </ul>
  </nav>
  <div class="min-w-0 flex-1 overflow-y-auto">
    {#if view === 'new'}<EvaluateNew {data} {types} done={() => (view = 'study')} />
    {:else if view === 'table'}<div class="p-4"><EvaluateMeasure {data} table /></div>
    {:else if view === 'search' && optimize.about}<OptimizeNew {data} done={() => (view = 'search')} />
    {:else if view === 'search' && optimize.view}
      <OptimizeStudy
        {data}
        evaluated={(study) => {
          view = 'study';
          void evaluate.load().then(() => evaluate.open(study));
        }}
      />
    {:else if evaluate.study}<EvaluateStudy {data} {improve} />
    {:else}<p class="p-6 text-muted-foreground">Choose a study, or make one.</p>{/if}
  </div>
</div>
