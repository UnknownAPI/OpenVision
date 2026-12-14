<script lang="ts">
  // The chosen samples, with why each was chosen and where its review
  // stands. Annotating happens where it always does.
  import type { Queue } from '$lib/bindings/training/Queue';
  import { Button } from '$lib/components/ui/button';
  import DataThumb from '$lib/data/DataThumb.svelte';
  import { number } from '$lib/data/show';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data, queue }: { data: DataModel; queue: Queue } = $props();
  const train = $derived(data.train);
  const s = $derived(queue.selection);
  const of = $derived(s.population);
  let open = $state(true);
  const shown = $derived(s.chosen.map((c, i) => ({ c, waiting: queue.waiting[i] ?? 'gone' })).filter((x) => !open || x.waiting === 'open' || x.waiting === 'deferred'));
  const SAID = { open: 'to review', deferred: 'later', skipped: 'left out', done: 'reviewed', gone: 'not in the dataset any more' };
  async function remove(): Promise<void> {
    if (await data.app.backend.confirm(`Delete selection ${s.id}? Its annotations are kept. This cannot be undone.`, { action: 'Delete', danger: true })) await train.removeSelection(s.id);
  }
</script>

<div class="flex flex-col gap-3" data-testid="queue">
  <header class="flex flex-wrap items-center gap-2">
    <h2 class="text-sm font-semibold">{s.request.name || s.selector?.name || 'At random'}</h2>
    <span class="font-mono">{s.id}</span>
    <span data-testid="queue-open">{queue.open} of {s.chosen.length} to review</span>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={open} data-testid="queue-only-open" />only those</label>
    <span class="ml-auto flex gap-1">
      {#if s.model.length > 0 && !s.proposed}<Button size="xs" variant="outline" disabled={data.busy !== null} onclick={() => train.propose()} title="Adds the model's predictions as unreviewed proposals" data-testid="queue-propose">Propose annotations</Button>{/if}
      <Button size="xs" variant="ghost" onclick={remove}>Delete</Button>
    </span>
  </header>
  <p class="text-muted-foreground" data-testid="queue-population">
    Of {of.found} samples {of.eligible} could be chosen: {of.locked} are locked, {of.test} kept for tests, {of.annotated} annotated already, {of.alike + of.alike_annotated} nearly the same as another{of.unrated ? `, ${of.unrated} could not be rated` : ''}{of.not_looked_at ? `, ${of.not_looked_at} were not looked at` : ''}.
    {#if s.proposed}{s.proposed.annotations} annotations were proposed for {s.proposed.samples} of them.{/if}
  </p>
  {#each s.notes as n, i (i)}<p class="ov-text text-muted-foreground">{n}</p>{/each}
  <ul class="grid grid-cols-[repeat(auto-fill,minmax(13rem,1fr))] gap-2">
    {#each shown as { c, waiting } (c.sample)}
      <li class="flex flex-col border rounded-md" data-testid="queue-{c.sample}">
        <button class="h-28" onclick={() => train.annotate(c.sample)} aria-label="Annotate {c.sample}"><DataThumb {data} row={{ id: c.sample, name: c.sample, sha256: '' }} /></button>
        <div class="flex flex-1 flex-col gap-0.5 p-1.5">
          <p class="flex"><span class="font-mono">{c.place}. {c.sample}</span><span class="ml-auto text-muted-foreground">{SAID[waiting]}</span></p>
          <p class="ov-text flex-1">{c.why.join('; ')}{c.rating === undefined ? '' : ` (${number(c.rating)})`}</p>
          {#if c.predicted?.labels.length}<p class="truncate text-muted-foreground">{c.predicted.labels.map((l) => `${data.className(l.class)} ${number(l.score, 2)}`).join(', ')}</p>{/if}
          {#if c.alike?.length}<p class="text-muted-foreground">stands for {c.alike.length} more</p>{/if}
          <div class="flex gap-1">
            <Button size="xs" variant="outline" onclick={() => train.annotate(c.sample)} data-testid="queue-annotate-{c.sample}">Annotate</Button>
            {#if waiting === 'open'}<Button size="xs" variant="ghost" onclick={() => train.judge([c.sample], 'deferred')}>Later</Button><Button size="xs" variant="ghost" onclick={() => train.judge([c.sample], 'skipped')} data-testid="queue-skip-{c.sample}">Leave out</Button>
            {:else if waiting === 'skipped' || waiting === 'deferred'}<Button size="xs" variant="ghost" onclick={() => train.judge([c.sample], null)}>Back</Button>{/if}
          </div>
        </div>
      </li>
    {:else}<li class="col-span-full flex items-center gap-2 text-muted-foreground">Nothing left to review. {#if data.draft && data.overview?.changed}<Button size="xs" variant="outline" onclick={() => (data.freezing = true)} data-testid="queue-freeze">Freeze a version…</Button> Then start a training with it.{/if}</li>{/each}
  </ul>
</div>
