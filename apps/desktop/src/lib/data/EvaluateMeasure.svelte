<script lang="ts">
  // How well something is measured: errors against references, variation
  // of the measurement apart from that of the parts, dependence on size
  // and time. Where the data do not allow an analysis, why.
  import type { Evaluated } from '$lib/bindings/data/Evaluated';
  import type { GaugeFactor } from '$lib/bindings/data/GaugeFactor';
  import type { GaugeLayout } from '$lib/bindings/data/GaugeLayout';
  import type { MeasurementAnalysis } from '$lib/bindings/data/MeasurementAnalysis';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import PlotView from '$lib/panels/PlotView.svelte';
  import Facts from './Facts.svelte';
  import { measurementPlots, metric, number, words } from './show';

  let { data, table = false, look }: { data: DataModel; table?: boolean; /** Shows the result a reading is from. */ look?: (sample: string) => void } = $props();
  const evaluate = $derived(data.evaluate);
  const header = $derived(data.overview!.header);
  const measured = $derived(header.schema.classes.filter((c) => c.measurement));

  let csv = $state('');
  let cls = $state('');
  let quantity = $state('width');
  let unit = $state('mm');
  let part = $state('');
  let who = $state('');
  let time = $state('');
  let gauge = $state(true);
  let factor = $state<GaugeFactor>('operator');
  let layout = $state<GaugeLayout>('crossed');
  let tolerance = $state('');
  let linearity = $state(false);
  let stability = $state(false);
  let confidence = $state(95);

  const analysis = $derived<Loose<MeasurementAnalysis>>({
    ...(gauge ? { gauge: { factor, layout, options: tolerance.trim() === '' || !Number.isFinite(Number(tolerance)) ? {} : { tolerance: Number(tolerance) } } } : {}),
    linearity,
    stability,
    confidence: confidence / 100,
  });
  async function run(): Promise<void> {
    if (table) await evaluate.measureTable(csv, quantity.trim(), unit.trim(), analysis);
    else {
      const fields = { ...(part ? { part } : {}), ...(who ? { [factor]: who } : {}), ...(time ? { time } : {}) };
      await evaluate.measure({ class: cls, quantity: quantity.trim(), fields, analysis });
    }
  }
  const report = $derived(evaluate.measurement);
  const refused = (e: Evaluated<unknown> | undefined) => (e && 'refused' in e ? e.refused.message : null);
  function finished<T>(e: Evaluated<T> | undefined): T | null {
    return e && 'done' in e ? e.done : null;
  }
  const errors = $derived(finished(report?.errors));
  const study = $derived(finished(report?.gauge));
  const line = $derived(finished(report?.linearity));
</script>

<div class="flex flex-col gap-3" data-testid="measure">
  {#if table}
    <p class="text-muted-foreground">Readings as a table with the columns part and measured and, where known, operator, trial, reference, uncertainty and time. They can come from any instrument.</p>
    <textarea class="ov-select h-40 font-mono" bind:value={csv} placeholder={'part,operator,trial,measured\n1,A,1,10.02'} aria-label="Readings" data-testid="measure-csv"></textarea>
  {/if}
  <div class="flex flex-wrap items-center gap-2">
    {#if !table}<label>class <select class="ov-select" bind:value={cls} data-testid="measure-class"><option value="">…</option>{#each measured as c (c.id)}<option value={c.id}>{c.name}</option>{/each}</select></label>{/if}
    <label>quantity <input class="ov-select w-24" bind:value={quantity} data-testid="measure-quantity" /></label>
    {#if table}<label>unit <input class="ov-select w-14" bind:value={unit} /></label>
    {:else}
      <label>part <select class="ov-select" bind:value={part}><option value="">the group</option>{#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</select></label>
      <label>{factor} <select class="ov-select" bind:value={who}><option value="">not recorded</option>{#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</select></label>
      <label>time <select class="ov-select" bind:value={time}><option value="">not recorded</option>{#each header.fields.filter((f) => f.kind === 'timestamp') as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</select></label>
    {/if}
  </div>
  <div class="flex flex-wrap items-center gap-2">
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={gauge} />variation (gauge R&amp;R)</label>
    {#if gauge}
      <select class="ov-select" bind:value={factor} aria-label="Between"><option value="operator">between operators</option><option value="camera">between cameras</option><option value="station">between stations</option></select>
      <select class="ov-select" bind:value={layout} aria-label="Layout" data-testid="measure-layout"><option value="crossed">each measured every part</option><option value="nested">each measured other parts</option><option value="single">only one</option></select>
      <label>tolerance width <input class="ov-select w-16" bind:value={tolerance} placeholder="from data" /></label>
    {/if}
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={linearity} />linearity</label>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={stability} />stability</label>
    <label>intervals of <input type="number" min="50" max="99.9" step="any" class="ov-select w-16" bind:value={confidence} /> %</label>
    <Button size="xs" disabled={table ? csv.trim() === '' : cls === ''} onclick={run} data-testid="measure-run">Analyse</Button>
  </div>

  {#if report}
    <div class="flex flex-col gap-3" data-testid="measure-report">
      <p>{report.readings} readings of {report.parts} parts{report.missing ? `; ${report.missing} runs gave none and are in no number below` : ''}.{report.references.length ? ` References: ${report.references.map(words).join(', ')}.` : ''}</p>
      {#each report.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
      {#if errors}
        <Facts
          title="Against the references [{report.unit}]"
          columns={['', 'readings', 'bias', 'its interval', 'spread', 'mean absolute', 'largest']}
          rows={([['all', errors.all], ...Object.entries(errors.groups)] as [string, typeof errors.all][]).map(([g, e]) => [g, e.signed.count, metric(e.bias.mean), `${metric(e.bias.lower)} to ${metric(e.bias.upper)}`, metric(e.signed.standard_deviation), metric(e.mean_absolute), metric(e.largest_absolute)])}
        />
      {:else if refused(report.errors)}<p>Errors: {refused(report.errors)}</p>{/if}
      {#if study}
        <Facts
          testid="gauge-components"
          title="Where the variation is from: {study.parts} parts, {study.operators} {factor}s, {study.repeats} repeats, {words(study.design)}"
          columns={['', `standard deviation [${report.unit}]`, '% of the variance', '% of the study', '% of the tolerance']}
          rows={study.components.map((c) => [words(c.source), `${number(c.standard_deviation)}${c.truncated ? ' (estimate was below zero)' : ''}`, metric(c.percent_contribution), metric(c.percent_study_variation), metric(c.percent_tolerance)])}
        />
        <p>Categories that can be told apart: {study.distinct_categories ?? metric(study.category_ratio)}.</p>
        <Facts title="Analysis of variance" columns={['', 'degrees of freedom', 'sum of squares', 'F', 'p']} rows={study.anova.map((r) => [words(r.source), r.degrees_of_freedom, number(r.sum_of_squares), metric(r.f), metric(r.p_value)])} />
      {:else if refused(report.gauge)}<p data-testid="gauge-refused">Variation: {refused(report.gauge)}</p>{/if}
      {#if line}
        <p>Linearity: the bias changes by {number(line.fit.slope)} per {report.unit} (p = {metric(line.fit.slope_p_value)}), R² {metric(line.fit.r_squared)}.</p>
      {:else if refused(report.linearity)}<p>Linearity: {refused(report.linearity)}</p>{/if}
      {#each Object.entries(report.stability) as [of, s] (of)}
        {@const held = finished(s)}
        <p>Stability of {of}: {held ? `${number(held.trend.slope)} ${report.unit} per day (p = ${metric(held.trend.slope_p_value)}); ${held.chart.outside.length} readings outside the control limits ${number(held.chart.lower)} to ${number(held.chart.upper)}` : refused(s)}.</p>
      {/each}
      {#if report.uncertainty}<p>Uncertainty stated {metric(report.uncertainty.stated)}, repeatability observed {metric(report.uncertainty.repeatability)} {report.unit}: two different things.</p>{/if}
      {#if report.conformity}
        {@const c = report.conformity}
        <p>Of the parts out of tolerance {metric(c.false_acceptance.metric)} passed; of the conforming ones {metric(c.false_rejection.metric)} failed; {metric(c.indeterminate.metric)} could not be decided.</p>
      {/if}
      {#if look}<p class="text-muted-foreground">A click on a point shows the picture it was read from.</p>{/if}
      <div class="grid gap-4 xl:grid-cols-2">{#each measurementPlots(report) as { plot, samples } (plot.title)}
        <PlotView {plot} onpoint={look && Object.values(samples).flat().some((s) => s !== undefined) ? (p) => { const sample = samples[p.series]?.[p.index]; if (sample !== undefined) look(sample); } : undefined} />
      {/each}</div>
    </div>
  {/if}
</div>
