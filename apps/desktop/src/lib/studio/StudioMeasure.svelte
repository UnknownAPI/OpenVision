<script lang="ts">
  // Measurements a person tries on the calibrated plane: value, expanded
  // uncertainty with its parts and what is not in it, and the verdict
  // against limits. They are not results of a workflow and are not saved.
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import SettingRow from '$lib/properties/SettingRow.svelte';
  import { Section } from '$lib/components/ui/section';
  import { titled } from '$lib/data/show';
  import { TOOL_POINTS, type StudioModel } from '$lib/state/studio.svelte';
  import type { MeasureTool } from '$lib/bindings/MeasureTool';

  let { studio }: { studio: StudioModel } = $props();
  const fit = $derived(studio.view?.fit ?? null);
  const OUTCOME: Record<string, string> = { pass: 'text-success', fail: 'text-destructive', indeterminate: 'text-warning', invalid: 'text-destructive' };
  /** As many digits as the uncertainty carries, two of it. */
  function digits(value: number, u: number | null): string {
    if (u === null || !(u > 0)) return value.toFixed(4);
    return value.toFixed(Math.min(9, Math.max(0, 1 - Math.floor(Math.log10(u)))));
  }
</script>

{#if !fit?.has_plane}
  <p class="p-2 text-muted-foreground">Measuring requires a calibrated plane. Select a method that calibrates one.</p>
{:else}
  <div class="flex flex-col gap-2 p-2">
    <div class="flex flex-wrap gap-1" data-testid="studio-measure-tools">
      {#each Object.entries(TOOL_POINTS) as [id, t] (id)}
        <Button variant={studio.tool === id ? 'secondary' : 'outline'} size="xs" aria-pressed={studio.tool === id} title={t.hint} onclick={() => studio.setTool(id as MeasureTool)} data-testid="studio-measure-{id}">{t.name}</Button>
      {/each}
    </div>
    <Section title="Limits" folds testid="studio-limits" summary={[studio.lower || studio.upper ? `${studio.lower || '−∞'} to ${studio.upper || '∞'}` : 'No limits', studio.sigma ? `σ ${studio.sigma} px` : 'σ unknown'].join(' · ')}>
      <SettingRow name="Pointing (1σ)" description="Standard deviation of each selected position, in pixels. Leave empty if unknown." source={studio.sigma.trim() ? 'set' : 'unset'}>
        <Input class="h-6 w-full" placeholder="px, unknown if empty" aria-label="Pointing uncertainty, one standard deviation, in pixels" inputmode="decimal" bind:value={studio.sigma} data-testid="studio-sigma" />
      </SettingRow>
      <SettingRow name="Lower limit" description="In {fit.unit}, or in degrees for an angle" source={studio.lower.trim() ? 'set' : 'unset'}>
        <Input class="h-6 w-full" placeholder="{fit.unit}, or ° for an angle" aria-label="Lower limit" inputmode="decimal" bind:value={studio.lower} data-testid="studio-lower" />
      </SettingRow>
      <SettingRow name="Upper limit" description="In {fit.unit}, or in degrees for an angle" source={studio.upper.trim() ? 'set' : 'unset'}>
        <Input class="h-6 w-full" placeholder="{fit.unit}, or ° for an angle" aria-label="Upper limit" inputmode="decimal" bind:value={studio.upper} data-testid="studio-upper" />
      </SettingRow>
      <label class="flex items-center gap-1.5" title="Results that use such points are marked as extrapolated"><input type="checkbox" bind:checked={studio.extrapolate} /> Allow points outside the calibrated region</label>
    </Section>
    {#if studio.points.length > 0}
      <div class="flex items-center gap-2">
        <span>{studio.points.length} {studio.points.length === 1 ? 'point' : 'points'} selected</span>
        <Button variant="outline" size="xs" onclick={() => studio.finish()} data-testid="studio-measure-finish">Measure</Button>
        <Button variant="ghost" size="xs" onclick={() => (studio.points = [])}>Clear</Button>
      </div>
    {/if}
  </div>
  <ul data-testid="studio-tried">
    {#each studio.tried as t (t.id)}
      <li class="border-t px-2 py-1" data-testid="studio-tried-{t.id}">
        <div class="text-muted-foreground">#{t.id} {TOOL_POINTS[t.tool].name} in {t.view}</div>
        {#if 'error' in t.result}
          <div class="text-destructive">{t.result.error}</div>
        {:else if t.result.value === null}
          <div class="text-destructive">{t.result.status}: {t.result.reason}</div>
        {:else}
          {@const r = t.result}
          <div class="flex flex-wrap items-baseline gap-x-3">
            <span class="font-mono text-sm" data-testid="studio-tried-{t.id}-value"
              >{digits(r.value!, r.expanded)}{r.expanded !== null ? ` ± ${digits(r.expanded, r.expanded)}` : ''} {r.unit}</span
            >
            {#if r.expanded !== null}<span class="text-muted-foreground">k = {r.coverage_factor}</span>{:else}<span class="text-warning">Uncertainty unknown</span>{/if}
            {#if r.outcome}<span class="font-semibold {OUTCOME[r.outcome] ?? ''}" data-testid="studio-tried-{t.id}-outcome">{titled(r.outcome)}</span>{/if}
            {#if r.extrapolated}<span class="text-warning">Outside the calibrated region</span>{/if}
          </div>
          {#if r.decision}<div class="text-muted-foreground">{r.decision}</div>{/if}
          {#if r.budget.length + r.not_evaluated.length > 0}
            <details>
              <summary class="text-muted-foreground">Uncertainty budget</summary>
              <table class="w-full border-collapse">
                <tbody>
                  {#each r.budget as line (line.source)}<tr class="border-b"><td>{line.source}</td><td class="text-right font-mono">{line.amount.toPrecision(2)} {r.unit}</td></tr>{/each}
                </tbody>
              </table>
              {#if r.not_evaluated.length > 0}<div class="text-warning">Not evaluated: {r.not_evaluated.join(', ')}</div>{/if}
            </details>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/if}
