<script lang="ts">
  // calib.decision: the answer, the rule that gave it, and the limits
  // before and after the guard band. `indeterminate` and `invalid` are
  // answers of their own, never shown as a rejected part.
  import type { ImageInfo } from '$lib/bindings/ImageInfo';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { field, flag, str } from '$lib/inspectors/ai/results';
  import { formatValue } from '$lib/format';
  import type { TypeMap } from '$lib/types';
  import { OUTCOME } from './results';

  let { value, types = new Map() }: { value: ValueSummary; image: ImageInfo | null; types?: TypeMap } = $props();
  const outcome = $derived(str(value, 'outcome'));
  const rows = $derived([
    ['value', str(value, 'value')],
    ['limits', str(value, 'limits')],
    ['accepted', flag(value, 'uncertainty_used') ? str(value, 'acceptance') : ''],
    ['rule', formatValue(field(value, 'rule') ?? null, types)],
  ]);
</script>

<div class="text-xs" data-testid="physical-decision">
  <div class="flex flex-wrap items-baseline gap-x-2">
    <span class="text-muted-foreground">{str(value, 'measurand')}</span>
    <span class="text-sm font-semibold {OUTCOME[outcome] ?? ''}" data-testid="physical-outcome">{outcome}</span>
  </div>
  <div class="text-[10px]" data-testid="physical-decision-reason">{str(value, 'reason')}</div>
  <table class="text-[10px]">
    <tbody>
      {#each rows as [name, text] (name)}{#if text}<tr><td class="pr-2 text-muted-foreground">{name}</td><td class="font-mono">{text}</td></tr>{/if}{/each}
    </tbody>
  </table>
</div>
