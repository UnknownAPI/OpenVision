<script lang="ts">
  // ai.keypoint lists (ADR 0054): name, position in the frame, score and
  // whether it is visible; an invisible keypoint keeps its row.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { flag, point, score, str } from './results';

  let { items, len, types, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
</script>

<ResultTable
  {items}
  {len}
  {types}
  {source}
  kind="keypoints"
  rejected={(i) => flag(i, 'visible') === false}
  columns={[
    { title: 'Name', text: (i) => str(i, 'name') },
    { title: 'Point', text: (i) => point(i, 'point'), mono: true },
    { title: 'Score', text: score, mono: true },
    { title: 'Visible', text: (i) => str(i, 'visible') },
  ]}
/>
