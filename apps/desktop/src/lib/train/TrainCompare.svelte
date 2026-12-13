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
    <Button class="ml-auto" size="xs" variant="outline" onclick={() => data.train.report(names)}>Report…</Button>
  </header>
  {#if !comparison.same_data}<p class="text-amber-600 dark:text-amber-400" data-testid="comparison-other-data">They were not validated with the same prepared pictures: their numbers do not compare. Evaluate their models on the same part instead.</p>{/if}
  {#each comparison.notes as n, i (i)}<p class="ov-text">{n}</p>{/each}
  <Facts title="Set differently" testid="comparison-differences" columns={['what', ...names]} rows={comparison.differences.map((d) => [d.path, ...d.values.map(said)])} />
  <Facts
    title="Of the best checkpoint, on the validation part"
    testid="comparison-numbers"
    columns={['', ...names]}
    rows={[
      ...metrics.map((m) => [words(m), ...all.map((e) => (e.best[m] == null ? '—' : number(e.best[m]!)))]),
      ['best epoch', ...all.map((e) => said(e.best_epoch))],
      ['time', ...all.map((e) => duration(e.seconds))],
      ['memory', ...all.map((e) => (e.peak_memory_mb === null ? '—' : `${number(e.peak_memory_mb)} MB`))],
      ['state', ...all.map((e) => words(e.status))],
    ]}
  />
  <div class="grid gap-3 md:grid-cols-2">{#each plots as plot (plot.title)}<PlotView {plot} />{/each}</div>
</div>
