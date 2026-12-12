<script lang="ts">
  // calib.length_result, calib.area_result, calib.angle_result: the value
  // with its expanded uncertainty, or why there is none; where the
  // uncertainty comes from, and what is not in it.
  import type { ImageInfo } from '$lib/bindings/ImageInfo';
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { flag, num, str } from '$lib/inspectors/ai/results';
  import type { TypeMap } from '$lib/types';
  import { items, measured, quantity, rounded } from './results';

  let { value }: { value: ValueSummary; image: ImageInfo | null; types?: TypeMap } = $props();
  const text = $derived(measured(value));
  const standard = $derived(quantity(value, 'uncertainty'));
  const low = $derived(quantity(value, 'low'));
  const high = $derived(quantity(value, 'high'));
  const budget = $derived(items(value, 'budget'));
  const missing = $derived(items(value, 'not_evaluated').filter((v) => typeof v === 'string'));
  const largest = $derived(Math.max(1e-300, ...budget.map((b) => num(b, 'amount') ?? 0)));
</script>

<div class="text-xs" data-testid="physical-measurement">
  <div class="flex flex-wrap items-baseline gap-x-2">
    <span class="text-muted-foreground">{str(value, 'measurand')}</span>
    {#if text}
      <span class="font-mono text-sm font-semibold" data-testid="physical-value">{text}</span>
      {#if standard}<span class="text-muted-foreground">k = {num(value, 'coverage_factor')}</span>
      {:else}<span class="text-warning" data-testid="physical-unknown">uncertainty unknown</span>{/if}
      {#if flag(value, 'extrapolated')}<span class="text-warning">outside the calibrated region</span>{/if}
    {:else}
      <span class="font-semibold text-destructive" data-testid="physical-status">{str(value, 'status')}</span>
    {/if}
  </div>
  {#if str(value, 'reason')}<div class={text ? 'text-warning' : 'text-destructive'} data-testid="physical-reason">{str(value, 'reason')}</div>{/if}
  {#if low && high && standard}<div class="text-muted-foreground">95 % interval: {rounded(low.value, standard.value)} to {rounded(high.value, standard.value)} {high.symbol}</div>{/if}
  {#if budget.length > 0}
    <table class="mt-1 w-full border-collapse text-[10px]" data-testid="physical-budget">
      <thead><tr class="border-b text-left text-muted-foreground"><th class="font-normal">source of uncertainty</th><th class="font-normal">known from</th><th class="text-right font-normal" title="Its part of the standard uncertainty of the result">part, {standard?.symbol ?? ''}</th></tr></thead>
      <tbody>
        {#each budget as b, i (i)}
          {@const amount = num(b, 'amount') ?? 0}
          <tr class="border-b" title={str(b, 'note')}>
            <td>{str(b, 'source')}<span class="block h-0.5 bg-primary" style="width: {(100 * amount) / largest}%"></span></td>
            <td class="text-muted-foreground">{str(b, 'evaluation')}</td>
            <td class="text-right font-mono">{rounded(amount, amount)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  {#if missing.length > 0}<div class="text-[10px] text-warning" data-testid="physical-missing">Not in the uncertainty: {missing.join(', ')}</div>{/if}
  <div class="text-[10px] text-muted-foreground">
    {str(value, 'method')}{str(value, 'calibration') ? ` · calibration ${str(value, 'calibration')}` : ''}{str(value, 'plane') ? ` · on ${str(value, 'plane')}` : ''}
  </div>
</div>
