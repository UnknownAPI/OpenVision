<script lang="ts">
  // ai.class_area lists (ADR 0059): the classes a semantic segmentation
  // assigned, largest first, with their share of the label image and the
  // mean winning score. Pixels are cells × one cell's area in the reference
  // image: an area measured at the model's resolution, not a segmentation
  // at source resolution.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { num, round, str } from './results';

  // No overlay: the label image is the spatial result.
  let { items, len, types }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
  const pct = (i: ValueSummary) => {
    const f = num(i, 'fraction');
    return f === null ? '' : `${(f * 100).toFixed(1)} %`;
  };
</script>

<ResultTable
  {items}
  {len}
  {types}
  source={null}
  kind="classes present"
  empty="No class got a cell."
  columns={[
    { title: 'class', text: (i) => str(i, 'label') || String(num(i, 'class_id') ?? '') },
    { title: 'id', text: (i) => String(num(i, 'class_id') ?? ''), mono: true },
    { title: 'cells', text: (i) => String(num(i, 'cells') ?? ''), mono: true },
    { title: 'share', text: pct, mono: true },
    { title: 'pixels', text: (i) => round(num(i, 'pixels') ?? 0), mono: true },
    { title: 'mean score', text: (i) => round(num(i, 'mean_score') ?? 0), mono: true },
  ]}
/>
<div class="text-[10px] text-muted-foreground">Areas at the model's resolution (pixels: cells × one cell's area in the source).</div>
