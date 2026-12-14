<script lang="ts">
  // Single results beside their picture: what is known solid, what was
  // found dashed.
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import { Look } from '$lib/state/annotate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import AnnotationCanvas from './AnnotationCanvas.svelte';
  import Facts from './Facts.svelte';
  import { field, number, words } from './show';

  let { data }: { data: DataModel } = $props();
  const evaluate = $derived(data.evaluate);
  const detail = $derived(evaluate.detail);
  const look = new Look();
  const classes = (list: string[]) => list.map((c) => data.className(c)).join(', ') || '—';

  /** The sample as the draft has it, to look at its annotations. */
  function annotate(sample: string): void {
    data.tab = 'annotate';
    void data.annotate.open(sample);
  }
</script>

<Resizable.PaneGroup direction="horizontal" class="min-h-80 flex-1 overflow-hidden rounded-lg border">
  <Resizable.Pane defaultSize={40} minSize={20}>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="h-full overflow-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      role="group"
      aria-label="Results; the arrows go from one to the next"
      tabindex="0"
      onkeydown={(e) => {
        const by = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : null;
        if (by === null) return;
        e.preventDefault();
        void evaluate.step(by);
      }}
      data-testid="results"
    >
      <table class="w-full text-left">
        <thead class="sticky top-0 bg-panel text-muted-foreground">
          <tr><th class="px-2 font-normal">sample</th><th class="px-2 font-normal">it is</th><th class="px-2 font-normal">found</th><th class="px-2 font-normal">score</th><th class="px-2 font-normal">run</th></tr>
        </thead>
        <tbody>
          {#each evaluate.page?.results ?? [] as r (r.sample)}
            <tr class="cursor-pointer border-t hover:bg-accent {detail?.sample.id === r.sample ? 'bg-chosen' : ''}" aria-current={detail?.sample.id === r.sample} {@attach (row) => { if (detail?.sample.id === r.sample) row.scrollIntoView?.({ block: 'nearest' }); }} onclick={() => evaluate.look(r.sample)} data-testid="result-{r.sample}">
              <td class="px-2"><button class="font-mono" tabindex="-1">{r.sample}</button></td>
              <td class="px-2">{classes(r.expected)}</td>
              <td class="px-2">{classes(r.predicted)}{r.predicted_acceptance ? ` (${r.predicted_acceptance})` : ''}</td>
              <td class="px-2">{r.score === undefined ? '' : number(r.score)}</td>
              <td class="px-2" class:text-destructive={r.state !== 'valid'}>{words(r.state)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </Resizable.Pane>
  <Resizable.Handle />
  <Resizable.Pane defaultSize={60} minSize={20}>
    {#if detail}
      <div class="flex h-full flex-col" data-testid="result-detail">
        <div class="min-h-0 flex-1"><AnnotationCanvas {data} shown={evaluate.shown} {look} testid="result-canvas" label="Result for {detail.sample.id}" /></div>
        <div class="max-h-48 overflow-y-auto border-t p-2">
          <p class="flex items-center gap-2">
            <span class="font-medium">{detail.sample.name}</span><span class="font-mono">{detail.sample.id}</span>
            <span class="text-muted-foreground">Solid: what is known. Dashed: what was found.</span>
            <Button class="ml-auto" size="xs" variant="ghost" onclick={() => annotate(detail!.sample.id)}>Look at its annotations</Button>
          </p>
          {#each detail.result.problems ?? [] as p, i (i)}<p class="ov-text text-destructive">{p.message}</p>{/each}
          {#if detail.evidence.objects}<p>{detail.evidence.objects.found} things found, {detail.evidence.objects.missed} missed, {detail.evidence.objects.false_found} found that are not there.</p>{/if}
          {#if detail.evidence.measurements?.length}
            <Facts columns={['measured', 'found', 'should be', 'decision']} rows={detail.evidence.measurements.map((m) => [`${m.quantity} [${m.unit}]`, m.measured === undefined ? 'nothing' : number(m.measured), m.reference === undefined ? '—' : number(m.reference), m.decision ? words(m.decision) : '—'])} />
          {/if}
          {#if detail.evidence.texts?.length}<Facts columns={['printed', 'read']} rows={detail.evidence.texts.map((t) => [t.reference, t.read])} />{/if}
          {#if Object.keys(detail.result.values ?? {}).length > 0}<Facts columns={['read', 'value']} rows={Object.entries(detail.result.values!).map(([k, v]) => [k, field(v)])} />{/if}
          {#if detail.result.duration_ms !== undefined}<p class="text-muted-foreground">{number(detail.result.duration_ms)} ms</p>{/if}
        </div>
      </div>
    {:else}<p class="p-3 text-muted-foreground">Choose a result to see it.</p>{/if}
  </Resizable.Pane>
</Resizable.PaneGroup>
