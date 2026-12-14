<script lang="ts">
  // Training, as a part of the Dataset Studio: experiments on frozen
  // versions, the models made of them, and which samples are worth a
  // review next. A view of the training service the command line and
  // agents use too.
  import { onMount } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { words } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';
  import { working } from '$lib/state/train.svelte';
  import TrainCompare from './TrainCompare.svelte';
  import TrainComputer from './TrainComputer.svelte';
  import TrainExperiment from './TrainExperiment.svelte';
  import TrainModelView from './TrainModelView.svelte';
  import TrainNew from './TrainNew.svelte';
  import TrainQueue from './TrainQueue.svelte';
  import TrainSelect from './TrainSelect.svelte';

  let { data }: { data: DataModel } = $props();
  const train = $derived(data.train);
  onMount(() => {
    void train.enter();
    return () => train.stop();
  });
  const waiting = $derived(train.experiments.filter((e) => train.marked.has(e.id) && e.status === 'draft').length);
  const entry = 'min-w-0 flex-1 px-2 py-1 text-left';
</script>

<div class="flex h-full min-h-0" data-testid="train">
  <nav class="ov-side w-64 overflow-y-auto pb-3" aria-label="Training">
    <div class="flex flex-wrap gap-1 p-2">
      <Button size="xs" onclick={() => (train.view = 'new')} data-testid="train-new">New training…</Button>
      <Button size="xs" variant="ghost" onclick={() => train.repeat()} title="Creates an experiment from a configuration file" data-testid="train-repeat">From a file…</Button>
    </div>
    <h3 class="flex items-center gap-1 px-2 pt-2 pb-1 text-[11px] font-medium text-muted-foreground">
      Experiments
      {#if train.marked.size > 0}
        <span class="ml-auto flex gap-1 font-normal">
          {#if waiting > 0}<Button size="xs" variant="outline" onclick={() => train.startMarked()} data-testid="train-start-marked">Train {waiting}</Button>{/if}
          <Button size="xs" variant="outline" disabled={data.busy !== null} onclick={() => train.compare()} data-testid="train-compare">Compare {train.marked.size}</Button>
        </span>
      {/if}
    </h3>
    <ul data-testid="train-experiments">
      {#each [...train.experiments].reverse() as e (e.id)}
        <li data-chosen={train.view === 'experiment' && train.detail?.experiment.id === e.id}>
          <input type="checkbox" class="ml-2 opacity-60 checked:opacity-100 hover:opacity-100" checked={train.marked.has(e.id)} onchange={() => train.mark(e.id)} aria-label="Mark {e.id}" data-testid="train-mark-{e.id}" />
          <button class={entry} onclick={() => train.open(e.id)} data-testid="experiment-{e.id}">
            <span class="block truncate">{e.name}</span>
            <span class="block truncate text-muted-foreground" class:text-destructive={e.status === 'failed'}>
              {e.id} · {words(e.status)}{#if working(e.status) && e.progress?.epochs}&nbsp;{e.progress.epoch ?? 0}/{e.progress.epochs}{/if} · {words(e.task)}
            </span>
            {#if working(e.status) && e.progress?.epochs}<progress class="mt-1 block h-1 w-full" max={e.progress.epochs} value={e.progress.epoch ?? 0} aria-label="Epochs of {e.id}"></progress>{/if}
          </button>
        </li>
      {:else}<li class="p-2 text-muted-foreground">No experiments yet. An experiment requires a frozen version with a training partition.</li>{/each}
    </ul>
    <h3 class="px-2 pt-3 pb-1 text-[11px] font-medium text-muted-foreground">Models</h3>
    <ul data-testid="train-models">
      {#each [...train.models].reverse() as m (m.id)}
        <li data-chosen={train.view === 'model' && train.model?.id === m.id}>
          <button class={entry} onclick={() => train.show(m.id)} data-testid="model-{m.id}">
            <span class="block truncate">{m.model} {m.version}</span>
            <span class="block truncate text-muted-foreground">{m.id} · {m.stage} · of {m.from.experiment}</span>
          </button>
        </li>
      {:else}<li class="p-2 text-muted-foreground">No models yet. Export one from an experiment.</li>{/each}
    </ul>
    <h3 class="flex items-center px-2 pt-3 pb-1 text-[11px] font-medium text-muted-foreground">
      Active learning
      <Button class="ml-auto" size="xs" variant="ghost" onclick={() => (train.view = 'select')} data-testid="select-new">Choose…</Button>
    </h3>
    <ul data-testid="train-selections">
      {#each [...train.selections].reverse() as s (s.id)}
        <li data-chosen={train.view === 'queue' && train.queue?.selection.id === s.id}>
          <button class={entry} onclick={() => train.openQueue(s.id)} data-testid="selection-{s.id}">
            <span class="block truncate">{s.name || (s.selector ?? 'at random')}</span>
            <span class="block truncate text-muted-foreground">{s.id} · {s.open} of {s.chosen} open</span>
          </button>
        </li>
      {/each}
    </ul>
    <h3 class="px-2 pt-3 pb-1 text-[11px] font-medium text-muted-foreground">Compute environment</h3>
    <ul>
      {#each train.backends as b (b.id)}
        <li data-chosen={train.view === 'computer' && train.environments[b.id] !== undefined}>
          <button class={entry} onclick={() => train.computer(b.id)} data-testid="backend-{b.id}">
            <span class="block truncate">{b.name}</span>
            <span class="block truncate text-muted-foreground">{b.remote ? 'Remote computer' : 'This computer'} · {b.architectures.length} architecture{b.architectures.length === 1 ? '' : 's'}</span>
          </button>
        </li>
      {/each}
    </ul>
  </nav>
  <div class="min-w-0 flex-1 overflow-y-auto p-4">
    {#if train.view === 'new'}<TrainNew {data} />
    {:else if train.view === 'experiment' && train.detail}{#key train.detail.experiment.id}<TrainExperiment {data} detail={train.detail} />{/key}
    {:else if train.view === 'compare' && train.comparison}<TrainCompare {data} comparison={train.comparison} />
    {:else if train.view === 'model' && train.model}{#key train.model.id}<TrainModelView {data} model={train.model} />{/key}
    {:else if train.view === 'select'}<TrainSelect {data} />
    {:else if train.view === 'queue' && train.queue}<TrainQueue {data} queue={train.queue} />
    {:else if train.view === 'computer'}<TrainComputer {data} />{/if}
  </div>
</div>
