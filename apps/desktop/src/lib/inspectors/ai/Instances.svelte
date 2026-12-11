<script lang="ts">
  // ai.instance lists (ADR 0053): one row per instance with its class,
  // score and mask cells. Cells are counted on the model's mask grid: an
  // area in the source frame from them is not a source-resolution
  // segmentation.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { num, score, str } from './results';

  let { items, len, types, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
</script>

<ResultTable
  {items}
  {len}
  {types}
  {source}
  kind="instances"
  empty="No instance."
  columns={[
    { title: 'class', text: (i) => str(i, 'label') || String(num(i, 'class_id') ?? '') },
    { title: 'score', text: score, mono: true },
    { title: 'mask cells', text: (i) => String(num(i, 'cells') ?? ''), mono: true },
  ]}
/>
