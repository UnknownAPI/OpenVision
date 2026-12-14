<script lang="ts">
  // ai.ocr_character lists (ADR 0059): what a CTC decoder emitted, one row
  // per character with its class, the time step it came from, its position
  // along the line (0 start, 1 end of the model input, padding included)
  // and the score of its step. The recognised text above the table.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import type { TypeMap } from '$lib/types';
  import ResultTable from './ResultTable.svelte';
  import { num, round, score, str } from './results';

  let { items, len, types, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
  const text = $derived(items.map((i) => str(i, 'text')).join(''));
</script>

<div class="text-[11px]" data-testid="ai-ocr-text">text: <span class="font-mono">{text}</span>{#if len > items.length} …{/if}</div>
<ResultTable
  {items}
  {len}
  {types}
  {source}
  kind="characters"
  empty="No character (only blanks)."
  columns={[
    { title: 'Character', text: (i) => str(i, 'text'), mono: true },
    { title: 'Class', text: (i) => String(num(i, 'class_id') ?? ''), mono: true },
    { title: 'Step', text: (i) => String(num(i, 'step') ?? ''), mono: true },
    { title: 'Position', text: (i) => round(num(i, 'position') ?? 0), mono: true },
    { title: 'Score', text: score, mono: true },
  ]}
/>
