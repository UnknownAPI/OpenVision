<script lang="ts">
  // ai.detection lists (ADR 0052): one row per detection after decoding,
  // with its class, score, centre and size in the source frame. A row and
  // its box in the image viewer are linked.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { num, point, score, size, str } from './results';

  let { items, len, types, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
</script>

<ResultTable
  {items}
  {len}
  {types}
  {source}
  kind="detections"
  empty="No detection (nothing above the score threshold)."
  columns={[
    { title: 'class', text: (i) => str(i, 'label') || String(num(i, 'class_id') ?? '') },
    { title: 'score', text: score, mono: true },
    { title: 'centre', text: (i) => point(i, 'center'), mono: true },
    { title: 'size', text: (i) => size(i, 'bounds'), mono: true },
  ]}
/>
