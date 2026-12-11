<script lang="ts">
  // ai.class_score lists (ADR 0051): classes by rank with their scores and
  // whether each reached the threshold; none accepted is "unknown", a valid
  // answer. Registered for the item type, like an extension's inspector.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { flag, num, score, str } from './results';

  let { items, len, types, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
  const accepted = $derived(items.filter((i) => flag(i, 'accepted') === true).length);
  const unknown = $derived(items.length > 0 && items.every((i) => flag(i, 'accepted') === false));
</script>

{#if unknown}<div class="text-[10px] text-warning" data-testid="ai-classification-unknown">unknown: no class reached the threshold (a valid answer)</div>{/if}
<ResultTable
  {items}
  {len}
  {types}
  {source}
  kind="classes"
  rejected={(i) => flag(i, 'accepted') === false}
  columns={[
    { title: 'class', text: (i) => str(i, 'label') || String(num(i, 'class_id') ?? '') },
    { title: 'id', text: (i) => String(num(i, 'class_id') ?? ''), mono: true },
    { title: 'score', text: score, mono: true },
    { title: 'kind', text: (i) => str(i, 'score_kind') },
  ]}
/>
{#if !unknown && accepted > 0}<div class="sr-only">{accepted} accepted</div>{/if}
