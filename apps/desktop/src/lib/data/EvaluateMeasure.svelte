<script lang="ts">
  // How well something is measured: errors against references, variation
  // of the measurement apart from that of the parts, dependence on size
  // and time. Where the data do not allow an analysis, why.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Evaluated } from '$lib/bindings/data/Evaluated';
  import type { GaugeFactor } from '$lib/bindings/data/GaugeFactor';
  import type { GaugeLayout } from '$lib/bindings/data/GaugeLayout';
  import type { MeasurementAnalysis } from '$lib/bindings/data/MeasurementAnalysis';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import PlotView from '$lib/panels/PlotView.svelte';
  import Facts from './Facts.svelte';
  import { measurementPlots, metric, number, titled, words } from './show';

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

<div class="flex flex-col gap-3 [&>section]:max-w-3xl" data-testid="measure">
  {#if table}
    <p class="text-muted-foreground">Import a table with the columns part and measured, and optionally operator, trial, reference, uncertainty and time.</p>
    <textarea class="ov-field h-40 font-mono" bind:value={csv} placeholder={'part,operator,trial,measured\n1,A,1,10.02'} aria-label="Readings" data-testid="measure-csv"></textarea>
  {/if}
  <Section title="Readings">
    {#if !table}
      <div class="ov-row">
        <span>Measurement class</span>
        {#if measured.length > 0}<Select bind:value={cls} aria-label="Measurement class" data-testid="measure-class"><option value="">Select a class</option>{#each measured as c (c.id)}<option value={c.id}>{c.name}</option>{/each}</Select>
        {:else}<span class="text-warning">No class of this dataset stores measurements. Add one under Set up › Classes.</span>{/if}
      </div>
    {/if}
    <label class="ov-row"><span>Quantity</span><input class="ov-field max-w-48" bind:value={quantity} data-testid="measure-quantity" /></label>
    {#if table}<label class="ov-row"><span>Unit</span><input class="ov-field max-w-24" bind:value={unit} /></label>
    {:else}
      <div class="ov-row" title="Repeated readings of one part are compared with each other"><span>Part ID from</span><Select bind:value={part} aria-label="Part ID from"><option value="">Sample group</option>{#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</Select></div>
      <div class="ov-row"><span>{titled(factor)} from</span><Select bind:value={who} aria-label="{titled(factor)} from"><option value="">Not recorded</option>{#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</Select></div>
      <div class="ov-row"><span>Time from</span><Select bind:value={time} aria-label="Time from"><option value="">Not recorded</option>{#each header.fields.filter((f) => f.kind === 'timestamp') as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</Select></div>
    {/if}
  </Section>
  <Section title="Analyses">
    <label class="flex items-center gap-1.5 py-1"><input type="checkbox" bind:checked={gauge} />Repeatability and reproducibility (gauge R&amp;R)</label>
    {#if gauge}
      <div class="ml-5 flex flex-col gap-1">
        <div class="ov-row"><span>Compared</span><Select bind:value={factor} aria-label="Between"><option value="operator">Operators</option><option value="camera">Cameras</option><option value="station">Stations</option></Select></div>
        <div class="ov-row"><span>Study design</span><Select bind:value={layout} aria-label="Layout" data-testid="measure-layout"><option value="crossed" title="Each {factor} measured every part">Crossed: every part</option><option value="nested" title="Each {factor} measured different parts">Nested: different parts</option><option value="single">Single {factor}</option></Select></div>
        <label class="ov-row"><span>Tolerance width</span><input class="ov-field max-w-28" bind:value={tolerance} placeholder="From data" /></label>
      </div>
    {/if}
    <label class="flex items-center gap-1.5 py-1" title="Whether the bias depends on the size"><input type="checkbox" bind:checked={linearity} />Linearity</label>
    <label class="flex items-center gap-1.5 py-1" title="Whether the readings drift over time"><input type="checkbox" bind:checked={stability} />Stability</label>
    <div class="ov-row"><span>Confidence level</span><NumberField min={50} max={99.9} unit="%" class="w-28" label="Confidence level" bind:value={confidence} /></div>
    <Button class="mt-1 self-start" size="xs" disabled={table ? csv.trim() === '' : cls === ''} onclick={run} data-testid="measure-run">Analyze</Button>
  </Section>

  {#if report}
    <div class="flex flex-col gap-3" data-testid="measure-report">
      <p>{report.readings} readings of {report.parts} parts{report.missing ? `; ${report.missing} runs gave no reading and are excluded` : ''}.{report.references.length ? ` References: ${report.references.map(words).join(', ')}.` : ''}</p>
      {#each report.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
      {#if errors}
        <Facts
          title="Deviation from reference [{report.unit}]"
          columns={['', 'Readings', 'Bias', 'Confidence interval of bias', 'Standard deviation', 'Mean absolute error', 'Maximum absolute error']}
          rows={([['All', errors.all], ...Object.entries(errors.groups)] as [string, typeof errors.all][]).map(([g, e]) => [g, e.signed.count, metric(e.bias.mean), `${metric(e.bias.lower)} to ${metric(e.bias.upper)}`, metric(e.signed.standard_deviation), metric(e.mean_absolute), metric(e.largest_absolute)])}
        />
      {:else if refused(report.errors)}<p>Errors: {refused(report.errors)}</p>{/if}
      {#if study}
        <Facts
          testid="gauge-components"
          title="Sources of variation: {study.parts} parts, {study.operators} {factor}s, {study.repeats} repeats, {words(study.design)}"
          columns={['', `standard deviation [${report.unit}]`, '% of variance', '% of study variation', '% of tolerance']}
          rows={study.components.map((c) => [words(c.source), `${number(c.standard_deviation)}${c.truncated ? ' (estimate was below zero)' : ''}`, metric(c.percent_contribution), metric(c.percent_study_variation), metric(c.percent_tolerance)])}
        />
        <p>Number of distinct categories: {study.distinct_categories ?? metric(study.category_ratio)}.</p>
        <Facts title="Analysis of variance" columns={['', 'Degrees of freedom', 'Sum of squares', 'F', 'p-value']} rows={study.anova.map((r) => [words(r.source), r.degrees_of_freedom, number(r.sum_of_squares), metric(r.f), metric(r.p_value)])} />
      {:else if refused(report.gauge)}<p data-testid="gauge-refused">Variation: {refused(report.gauge)}</p>{/if}
      {#if line}
        <p>Linearity: the bias changes by {number(line.fit.slope)} per {report.unit} (p = {metric(line.fit.slope_p_value)}), R² {metric(line.fit.r_squared)}.</p>
      {:else if refused(report.linearity)}<p>Linearity: {refused(report.linearity)}</p>{/if}
      {#each Object.entries(report.stability) as [of, s] (of)}
        {@const held = finished(s)}
        <p>Stability of {of}: {held ? `${number(held.trend.slope)} ${report.unit} per day (p = ${metric(held.trend.slope_p_value)}); ${held.chart.outside.length} readings outside the control limits ${number(held.chart.lower)} to ${number(held.chart.upper)}` : refused(s)}.</p>
      {/each}
      {#if report.uncertainty}<p>Expanded uncertainty {metric(report.uncertainty.stated)}, repeatability observed {metric(report.uncertainty.repeatability)} {report.unit}. The two are not directly comparable.</p>{/if}
      {#if report.conformity}
        {@const c = report.conformity}
        <p>False acceptance {metric(c.false_acceptance.metric)}, false rejection {metric(c.false_rejection.metric)}, indeterminate {metric(c.indeterminate.metric)}.</p>
      {/if}
      {#if look}<p class="text-muted-foreground">Click a point to open its sample.</p>{/if}
      <div class="grid gap-4 xl:grid-cols-2">{#each measurementPlots(report) as { plot, samples } (plot.title)}
        <PlotView {plot} onpoint={look && Object.values(samples).flat().some((s) => s !== undefined) ? (p) => { const sample = samples[p.series]?.[p.index]; if (sample !== undefined) look(sample); } : undefined} />
      {/each}</div>
    </div>
  {/if}
</div>
