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
  import Empty from './Empty.svelte';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const evaluate = $derived(data.evaluate);
  const optimize = $derived(data.optimize);
  onMount(() => {
    void evaluate.load().then(() => optimize.load());
    return () => optimize.stopWatching();
  });

  async function improve(): Promise<void> {
    if (evaluate.study && (await optimize.begin(evaluate.study.record.definition))) evaluate.part = 'search';
  }
  async function removeSearch(id: string): Promise<void> {
    if (await data.app.backend.confirm(`Delete search ${id} and its trials? This cannot be undone.`, { action: 'Delete', danger: true })) await optimize.remove(id);
  }

  async function remove(id: string): Promise<void> {
    if (await data.app.backend.confirm(`Delete study ${id} and its results? This cannot be undone.`, { action: 'Delete', danger: true })) await evaluate.remove(id);
  }
</script>

<div class="flex h-full min-h-0" data-testid="data-evaluate">
  <nav class="ov-side w-64" aria-label="Studies">
    <div class="flex flex-wrap gap-1 p-2">
      <Button size="xs" onclick={() => (evaluate.part = 'new')} data-testid="study-new">New study…</Button>
      <Button size="xs" variant="ghost" onclick={() => (evaluate.part = 'table')} data-testid="study-table">Import measurements…</Button>
    </div>
    <ul class="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-2">
      {#each evaluate.list.studies as s (s.id)}
        <li class="group/row flex items-center rounded-lg pr-1 {evaluate.part === 'study' && evaluate.id === s.id ? 'bg-chosen' : 'hover:bg-accent'}">
          <button
            class="min-w-0 flex-1 px-2 py-1 text-left"
            onclick={() => {
              evaluate.part = 'study';
              void evaluate.open(s.id);
            }}
            data-testid="study-{s.id}"
          >
            <span class="block truncate">{s.definition.name}</span>
            <span class="block truncate text-muted-foreground">{s.id} · {s.definition.version} · {s.samples} samples{s.status === 'incomplete' ? ' · not finished' : ''}</span>
          </button>
          <Button size="xs" variant="ghost" class="opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100" aria-label="Delete {s.id}" onclick={() => remove(s.id)}>×</Button>
        </li>
      {:else}
        <li class="p-2 text-muted-foreground">No studies yet. A study requires a frozen version and a workflow.</li>
      {/each}
      {#if optimize.list.optimizations.length > 0}<li class="px-2 pt-3 pb-1 text-[11px] font-semibold text-muted-foreground">Optimizations</li>{/if}
      {#each optimize.list.optimizations as o (o.id)}
        <li class="group/row flex items-center rounded-lg pr-1 {evaluate.part === 'search' && optimize.id === o.id ? 'bg-chosen' : 'hover:bg-accent'}">
          <button
            class="min-w-0 flex-1 px-2 py-1 text-left"
            onclick={() => {
              evaluate.part = 'search';
              void optimize.open(o.id);
            }}
            data-testid="optimization-{o.id}"
          >
            <span class="block truncate">{o.name}</span>
            <span class="block truncate text-muted-foreground">{o.id} · {o.trials} trials, {o.usable} usable{o.status === 'ended' ? '' : ` · ${o.status}`}</span>
          </button>
          <Button size="xs" variant="ghost" class="opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100" aria-label="Delete {o.id}" onclick={() => removeSearch(o.id)}>×</Button>
        </li>
      {/each}
      {#each optimize.list.broken as b (b.id)}<li class="ov-text p-2 text-destructive">{b.id}: {b.message}</li>{/each}
      {#each evaluate.list.broken as b (b.id)}<li class="ov-text p-2 text-destructive">{b.id}: {b.problem}</li>{/each}
    </ul>
  </nav>
  <div class="min-w-0 flex-1 overflow-y-auto">
    {#if evaluate.part === 'new'}<EvaluateNew {data} {types} done={() => (evaluate.part = 'study')} />
    {:else if evaluate.part === 'table'}<div class="p-4"><EvaluateMeasure {data} table /></div>
    {:else if evaluate.part === 'search' && optimize.about}<OptimizeNew {data} done={() => (evaluate.part = 'search')} />
    {:else if evaluate.part === 'search' && optimize.view}
      <OptimizeStudy
        {data}
        evaluated={(study) => {
          evaluate.part = 'study';
          void evaluate.load().then(() => evaluate.open(study));
        }}
      />
    {:else if evaluate.study}<EvaluateStudy {data} {improve} />
    {:else}
      <div>
        {#if evaluate.list.studies.length > 0}<p class="ov-text p-6 text-muted-foreground">Select a study to see its metrics and the samples behind each result.</p>
        {:else}
          <Empty title="No evaluations yet" action={data.overview?.versions.length ? 'New study…' : 'Freeze a version…'} onact={() => (data.overview?.versions.length ? (evaluate.part = 'new') : (data.freezing = true))} testid="evaluate-none">
            A study measures the performance of a workflow or model against ground truth.{data.overview?.versions.length ? '' : ' Requires a frozen version, so results remain reproducible.'}
          </Empty>
        {/if}
      </div>
    {/if}
  </div>
</div>
