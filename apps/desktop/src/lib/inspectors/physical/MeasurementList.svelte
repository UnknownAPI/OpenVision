<script lang="ts">
  // A list of physical measurements, one row each; linked to the viewer
  // like other results (ADR 0059).
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { str } from '$lib/inspectors/ai/results';
  import { emphasis, emphasize } from '$lib/state/emphasis.svelte';
  import type { TypeMap } from '$lib/types';
  import { items as listed, measured } from './results';

  let { items, len, source }: { items: ValueSummary[]; len: number; types: TypeMap; source: string | null } = $props();
  const emphasised = $derived(source !== null && emphasis.current?.key === source ? emphasis.current.item : null);
</script>

<div class="text-[10px]" data-testid="physical-measurements">
  <div class="text-muted-foreground">{len} measurement{len === 1 ? '' : 's'}{len > items.length ? ` (${items.length} shown)` : ''}</div>
  <table class="w-full border-collapse">
    <thead><tr class="border-b text-left text-muted-foreground"><th class="font-normal">#</th><th class="font-normal">measurand</th><th class="font-normal">value</th></tr></thead>
    <tbody>
      {#each items as item, i (i)}
        {@const text = measured(item)}
        {@const missing = listed(item, 'not_evaluated').filter((v) => typeof v === 'string')}
        <tr class="cursor-pointer border-b hover:bg-accent {emphasised === i ? 'bg-amber-400/25' : ''}" aria-selected={emphasised === i} data-testid="physical-row-{i}" onclick={() => source !== null && emphasize(source, i)}>
          <td class="pr-1 font-mono text-muted-foreground">{i}</td>
          <td class="pr-1.5">{str(item, 'measurand')}</td>
          <td class="font-mono {text ? '' : 'text-destructive'}" title={missing.length > 0 ? `not in the uncertainty: ${missing.join(', ')}` : ''}>{text ?? `${str(item, 'status')}: ${str(item, 'reason')}`}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
