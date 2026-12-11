<script lang="ts">
  // ai.anomaly_region lists (ADR 0059): the connected regions of the cells
  // at or above the pixel threshold, highest peak first, with peak and
  // mean normalised scores, area and bounds in the frame. A row and its
  // region's overlay in the image viewer are linked. The geometry is the
  // anomaly map's cell grid, not a contour at source resolution.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { field, num, point, round, score, size } from './results';

  let { items, len, types, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
</script>

<ResultTable
  {items}
  {len}
  {types}
  {source}
  kind="regions"
  empty="No region (no cell at or above the pixel threshold)."
  columns={[
    { title: 'score', text: score, mono: true },
    { title: 'mean', text: (i) => round(num(i, 'mean_score') ?? 0), mono: true },
    { title: 'cells', text: (i) => String(num(i, 'cells') ?? ''), mono: true },
    { title: 'pixels', text: (i) => round(num(i, 'pixels') ?? 0), mono: true },
    { title: 'centre', text: (i) => point(field(i, 'bounds') ?? i, 'center'), mono: true },
    { title: 'size', text: (i) => size(i, 'bounds'), mono: true },
  ]}
/>
