<script lang="ts">
  // Several experiments side by side: what was set differently, and what
  // came of it. Whether the numbers compare at all is said first.
  import type { ExperimentComparison } from '$lib/bindings/training/ExperimentComparison';
  import { Button } from '$lib/components/ui/button';
  import Facts from '$lib/data/Facts.svelte';
  import { number, words } from '$lib/data/show';
  import PlotView from '$lib/panels/PlotView.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import { duration, sideBySide } from './show';

  let { data, comparison }: { data: DataModel; comparison: ExperimentComparison } = $props();
  const all = $derived(comparison.experiments);
  const names = $derived(all.map((e) => e.id));
  const metrics = $derived([...new Set(all.flatMap((e) => Object.keys(e.best)))].sort());
  const plots = $derived(sideBySide(all));
  const said = (v: unknown) => (v === null || v === undefined ? '—' : typeof v === 'object' ? JSON.stringify(v) : String(v));
</script>

<div class="flex max-w-5xl flex-col gap-4" data-testid="comparison">
  <header class="flex items-center gap-2">
    <h2 class="text-sm font-semibold">{names.join(', ')}</h2>
    <Button class="ml-auto" size="xs" variant="outline" onclick={() => data.train.report(names)}>Export report…</Button>
  </header>
  {#if !comparison.same_data}<p class="text-warning" data-testid="comparison-other-data">These experiments used different validation data, so their metrics are not comparable. Evaluate the models on the same partition instead.</p>{/if}
  {#each comparison.notes as n, i (i)}<p class="ov-text">{n}</p>{/each}
  <Facts title="Configuration differences" testid="comparison-differences" columns={['Parameter', ...names]} rows={comparison.differences.map((d) => [d.path, ...d.values.map(said)])} />
  <Facts
    title="Best checkpoint, validation partition"
    testid="comparison-numbers"
    columns={['', ...names]}
    rows={[
      ...metrics.map((m) => [words(m), ...all.map((e) => (e.best[m] == null ? '—' : number(e.best[m]!)))]),
      ['Best epoch', ...all.map((e) => said(e.best_epoch))],
      ['Time', ...all.map((e) => duration(e.seconds))],
      ['Memory', ...all.map((e) => (e.peak_memory_mb === null ? '—' : `${number(e.peak_memory_mb)} MB`))],
      ['Status', ...all.map((e) => words(e.status))],
    ]}
  />
  <div class="grid gap-3 md:grid-cols-2">{#each plots as plot (plot.title)}<PlotView {plot} />{/each}</div>
</div>
