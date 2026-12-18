<script lang="ts">
  // The calibration: how well it fits, how the pictures kept apart judge
  // it, what speaks against it, its plots, and saving it.
  import { DateField } from '$lib/components/ui/field';
  import type { Plot } from '$lib/bindings/Plot';
  import type { About } from '$lib/bindings/About';
  import { Button } from '$lib/components/ui/button';
  import { Input } from '$lib/components/ui/input';
  import SettingRow from '$lib/properties/SettingRow.svelte';
  import { Section } from '$lib/components/ui/section';
  import { titled } from '$lib/data/show';
  import PlotView from '$lib/panels/PlotView.svelte';
  import ResourceSummaryView from '$lib/panels/ResourceSummaryView.svelte';
  import type { StudioModel } from '$lib/state/studio.svelte';

  let { studio }: { studio: StudioModel } = $props();
  const fit = $derived(studio.view?.fit ?? null);
  const kept = $derived(studio.view?.views.some((v) => v.validation) ?? false);
  let about = $state<About>({ name: '', author: '', created: '', notes: '', height: '', height_uncertainty: '' });
  /** The view a series is about, where it is about one. */
  const viewOf = (plot: Plot, series: string) => studio.view?.views.find((v) => v.name === plot.series.find((x) => x.id === series)?.label)?.name;
  const against = $derived([...(fit?.warnings ?? []), ...(fit?.validation_warnings ?? [])]);
  const px = (v: number) => `${v.toFixed(4)} px`;
  function save(): void {
    // The day it was made, unless somebody wrote another.
    const height = about.height.trim();
    void studio.saveCalibration({ ...about, height, height_uncertainty: height === '' ? '' : about.height_uncertainty, created: about.created || new Date().toISOString().slice(0, 10) });
  }
</script>

{#if !fit}
  <p class="p-2 text-muted-foreground" data-testid="studio-no-results">No calibration yet. Add images of the target, then calibrate.</p>
{:else}
  <div class="flex flex-col gap-2 p-2" data-testid="studio-results">
    <div class="flex flex-wrap items-baseline gap-x-3">
      <span class="font-semibold">{fit.reference}</span>
      <span>{fit.method}</span>
      <span class={fit.status === 'validated' || fit.status === 'approved' ? 'text-success' : 'text-warning'} data-testid="studio-status">{titled(fit.status)}</span>
      {#if fit.stale}<span class="font-semibold text-warning" data-testid="studio-stale">Out of date. Calibrate again.</span>{/if}
      <Button
        class="ml-auto"
        size="xs"
        variant="ghost"
        title="Ask the assistant what this calibration says and how it could be better"
        onclick={() => void studio.assistant.explainCalibration(`${studio.view?.file ?? studio.view?.name ?? 'open in the calibration studio'} (${fit.reference}, ${fit.method}, ${fit.status})`)}
        data-testid="studio-ask">Ask about this calibration</Button
      >
    </div>
    <table class="border-collapse">
      <thead><tr class="border-b text-left text-muted-foreground"><th class="pr-3 font-normal"></th><th class="pr-3 font-normal">RMS</th><th class="pr-3 font-normal">Maximum</th><th class="font-normal">Points</th></tr></thead>
      <tbody class="font-mono">
        <tr class="border-b"><td class="pr-3 font-sans">Fit</td><td class="pr-3" data-testid="studio-rms">{px(fit.rms)}</td><td class="pr-3">{px(fit.max)}</td><td>{fit.points}{fit.excluded > 0 ? ` (${fit.excluded} excluded)` : ''}</td></tr>
        {#if fit.validation_rms !== null}
          <tr class="border-b"><td class="pr-3 font-sans">Validation</td><td class="pr-3" data-testid="studio-validation-rms">{px(fit.validation_rms)}</td><td class="pr-3">{fit.validation_max === null ? '' : px(fit.validation_max)}</td><td>{fit.validation_points ?? ''}</td></tr>
        {/if}
      </tbody>
    </table>
    {#if fit.validation_plane_rms}<div>Validation error on the plane: {fit.validation_plane_rms} (RMS).</div>{/if}
    {#if fit.validation_problem}<div class="text-destructive" data-testid="studio-validation-problem">{fit.validation_problem.message} [{fit.validation_problem.code}]</div>
    {:else if !kept}<div class="text-warning" data-testid="studio-not-validated">Not validated. Reserve images for validation that are not used for the fit.</div>{/if}
    {#if against.length > 0}
      <div class="rounded-lg bg-warning/10 px-3 py-2" data-testid="studio-warnings">
        <p class="pb-1 font-semibold text-warning">Warnings</p>
        <ul class="flex flex-col gap-1">
          {#each against as w, i (i)}<li>{w}</li>{/each}
        </ul>
      </div>
    {/if}
    <p class="text-muted-foreground">Reprojection errors describe how well the model fits the images. They are not measurement uncertainty.</p>
  </div>

  <div class="flex flex-col gap-2 p-2 pt-0">
  <Section title="Save calibration">
    <SettingRow name="Name" source={about.name.trim() ? 'set' : 'unset'}><Input class="h-6 w-full" aria-label="Name" bind:value={about.name} data-testid="studio-about-name" /></SettingRow>
    <SettingRow name="Part height" description="Height of the measured surface above the target plane, towards the camera. Requires a plane calibrated with a camera." source={about.height.trim() ? 'set' : 'default'} fallback="on the target plane">
      <Input class="h-6 w-full" aria-label="Part height" placeholder="On the target plane, or e.g. 5 mm" bind:value={about.height} data-testid="studio-about-height" />
    </SettingRow>
    {#if about.height.trim() !== ''}
      <SettingRow name="Height uncertainty (1σ)" description="Standard uncertainty of the height. It contributes to every length. Enter 0 mm only if the height is exact." source={about.height_uncertainty.trim() ? 'set' : 'unset'}>
        <Input class="h-6 w-full" aria-label="Height uncertainty (1σ)" placeholder="0.05 mm" bind:value={about.height_uncertainty} data-testid="studio-about-height-uncertainty" />
      </SettingRow>
    {/if}
    <details>
      <summary class="py-1 text-muted-foreground">Author, date and notes{about.author || about.created || about.notes ? ' (set)' : ''}</summary>
      <SettingRow name="Author" source={about.author.trim() ? 'set' : 'unset'}><Input class="h-6 w-full" aria-label="Author" bind:value={about.author} /></SettingRow>
      <label class="ov-row"><span>Date</span><DateField class="w-full" bind:value={about.created} /></label>
      <SettingRow name="Notes" source={about.notes.trim() ? 'set' : 'unset'}><Input class="h-6 w-full" aria-label="Notes" bind:value={about.notes} /></SettingRow>
    </details>
    <div class="mt-1 flex flex-wrap gap-2">
      <Button size="xs" disabled={fit.stale} onclick={save} data-testid="studio-save-calibration">Save calibration…</Button>
      {#if studio.saved}
        <Button variant="outline" size="xs" onclick={() => studio.useInWorkflow(studio.saved!.path)} data-testid="studio-use">Use {studio.saved.reference} in workflow</Button>
      {/if}
    </div>
  </Section>
  </div>

  <div class="ov-section">Diagnostic plots</div>
  <div class="flex flex-col gap-3 p-2" data-testid="studio-plots">
    {#each studio.plots as plot, i (i)}
      <PlotView {plot} onpoint={plot.series.some((x) => viewOf(plot, x.id)) ? (at) => { const name = viewOf(plot, at.series); if (name) studio.select(name); } : undefined} />
    {/each}
  </div>
  <div class="p-2"><Section title="Calibration parameters" folds open={false}><ResourceSummaryView summary={fit.summary} testid="studio-fit-summary" /></Section></div>
{/if}
