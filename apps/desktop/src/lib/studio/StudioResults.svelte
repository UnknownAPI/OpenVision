<script lang="ts">
  // The calibration: how well it fits, how the pictures kept apart judge
  // it, what speaks against it, its plots, and saving it.
  import type { Plot } from '$lib/bindings/Plot';
  import type { About } from '$lib/bindings/About';
  import { Button } from '$lib/components/ui/button';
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
  <p class="p-2 text-muted-foreground" data-testid="studio-no-results">No calibration yet: add pictures of the target and press Calibrate.</p>
{:else}
  <div class="flex flex-col gap-2 p-2" data-testid="studio-results">
    <div class="flex flex-wrap items-baseline gap-x-3">
      <span class="font-semibold">{fit.reference}</span>
      <span>{fit.method}</span>
      <span class={fit.status === 'validated' || fit.status === 'approved' ? 'text-success' : 'text-warning'} data-testid="studio-status">{fit.status}</span>
      {#if fit.stale}<span class="font-semibold text-warning" data-testid="studio-stale">out of date: calibrate again</span>{/if}
    </div>
    <table class="border-collapse">
      <thead><tr class="border-b text-left text-muted-foreground"><th class="pr-3 font-normal"></th><th class="pr-3 font-normal">root mean square</th><th class="pr-3 font-normal">largest</th><th class="font-normal">points</th></tr></thead>
      <tbody class="font-mono">
        <tr class="border-b"><td class="pr-3 font-sans">Fit</td><td class="pr-3" data-testid="studio-rms">{px(fit.rms)}</td><td class="pr-3">{px(fit.max)}</td><td>{fit.points}{fit.excluded > 0 ? ` (${fit.excluded} left out)` : ''}</td></tr>
        {#if fit.validation_rms !== null}
          <tr class="border-b"><td class="pr-3 font-sans">Validation</td><td class="pr-3" data-testid="studio-validation-rms">{px(fit.validation_rms)}</td><td class="pr-3">{fit.validation_max === null ? '' : px(fit.validation_max)}</td><td>{fit.validation_points ?? ''}</td></tr>
        {/if}
      </tbody>
    </table>
    {#if fit.validation_plane_rms}<div>On the plane, the validation points lie {fit.validation_plane_rms} (root mean square) from where they should.</div>{/if}
    {#if fit.validation_problem}<div class="text-destructive" data-testid="studio-validation-problem">{fit.validation_problem.message} [{fit.validation_problem.code}]</div>
    {:else if !kept}<div class="text-warning" data-testid="studio-not-validated">Fitted, not validated: keep pictures apart that the fit does not use.</div>{/if}
    {#if against.length > 0}
      <div class="rounded-lg bg-warning/10 px-3 py-2" data-testid="studio-warnings">
        <p class="pb-1 font-semibold text-warning">What speaks against it</p>
        <ul class="flex flex-col gap-1">
          {#each against as w, i (i)}<li>{w}</li>{/each}
        </ul>
      </div>
    {/if}
    <p class="text-muted-foreground">These errors say how well the model describes the pictures. They are not the uncertainty of a measurement.</p>
  </div>

  <div class="ov-section">Save the calibration</div>
  <div class="grid grid-cols-[5rem_1fr] items-center gap-1 p-2">
    <label class="contents"><span class="text-muted-foreground">Name</span><input class="ov-select w-full" bind:value={about.name} data-testid="studio-about-name" /></label>
    <label class="contents"><span class="text-muted-foreground">Made by</span><input class="ov-select w-full" bind:value={about.author} /></label>
    <label class="contents"><span class="text-muted-foreground">Date</span><input class="ov-select w-full" type="date" bind:value={about.created} /></label>
    <label class="contents"><span class="text-muted-foreground">Notes</span><input class="ov-select w-full" bind:value={about.notes} /></label>
    <label class="contents" title="When the measured surface is the top of a part on the table: how much nearer to the camera it is than the target was. Needs a plane calibrated with a camera."><span class="text-muted-foreground">Part height</span><input class="ov-select w-full" placeholder="on the target's plane, or 5 mm" bind:value={about.height} data-testid="studio-about-height" /></label>
    {#if about.height.trim() !== ''}
      <label class="contents" title="The standard uncertainty of the height: it makes every length uncertain. 0 mm only if it is exact."><span class="text-muted-foreground">known to ±</span><input class="ov-select w-full" placeholder="0.05 mm" bind:value={about.height_uncertainty} data-testid="studio-about-height-uncertainty" /></label>
    {/if}
    <div class="col-span-2 flex flex-wrap gap-1">
      <Button size="xs" disabled={fit.stale} onclick={save} data-testid="studio-save-calibration">Save calibration…</Button>
      {#if studio.saved}
        <Button variant="outline" size="xs" onclick={() => studio.useInWorkflow(studio.saved!.path)} data-testid="studio-use">Use {studio.saved.reference} in the workflow</Button>
      {/if}
    </div>
  </div>

  <div class="ov-section">Plots</div>
  <div class="flex flex-col gap-3 p-2" data-testid="studio-plots">
    {#each studio.plots as plot, i (i)}
      <PlotView {plot} onpoint={plot.series.some((x) => viewOf(plot, x.id)) ? (at) => { const name = viewOf(plot, at.series); if (name) studio.select(name); } : undefined} />
    {/each}
  </div>
  <div class="ov-section">Everything in it</div>
  <div class="p-2"><ResourceSummaryView summary={fit.summary} testid="studio-fit-summary" /></div>
{/if}
