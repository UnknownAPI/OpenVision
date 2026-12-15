<script lang="ts">
  // Looks for what is wrong with the data: rules of the annotations,
  // images that are there twice, how values are spread, what a label
  // could be guessed from, where annotators differ. It shows evidence and
  // decides nothing. Built as the samples are: the filter above says what is
  // analysed, the list at the left the analyses with what each found, the
  // middle what the chosen one found, the side its settings.
  import { Select } from '$lib/components/ui/select';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { Query } from '$lib/bindings/data/Query';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import PlotView from '$lib/panels/PlotView.svelte';
  import { Input } from '$lib/components/ui/input';
  import DataFilter from './DataFilter.svelte';
  import Facts from './Facts.svelte';
  import Findings from './Findings.svelte';
  import Parameters from './Parameters.svelte';
  import SampleMap from './SampleMap.svelte';
  import { distributionPlot, metric, number, percent, withValue, words } from './show';

  let { data }: { data: DataModel } = $props();
  const overview = $derived(data.overview!);
  const query = $derived(data.query as Loose<Query>);
  const variables = $derived(overview.variables);
  const analyzers = $derived(data.contributions.filter((c) => c.kind === 'analyzer'));

  const PARTS = [
    { id: 'check', title: 'Checks' },
    { id: 'quality', title: 'Distribution' },
    { id: 'duplicates', title: 'Duplicate images' },
    { id: 'associations', title: 'Confounding' },
    { id: 'agreement', title: 'Annotators' },
    { id: 'explore', title: 'Similarity and outliers' },
    { id: 'analyze', title: 'More analyses' },
  ] as const;
  type Part = (typeof PARTS)[number]['id'];
  const part = $derived(data.qualityPart as Part);

  // Kept by the model: they stay while one looks at the samples behind them.
  const said = $derived(data.reports);
  const check = $derived(said.check?.found ?? null);
  const quality = $derived(said.quality?.found ?? null);
  const duplicates = $derived(said.duplicates?.found ?? null);
  const associations = $derived(said.associations?.found ?? null);
  const agreement = $derived(said.agreement?.found ?? null);
  const explored = $derived(said.explore?.found.report ?? null);
  const analysis = $derived(said.analyze?.found ?? null);

  let by = $state('');
  let near = $state(true);
  let target = $state('label');
  let first = $state('');
  let second = $state('');
  let vectors = $state<'picture' | 'image_values'>('picture');
  let similar = $state('');
  let analyzer = $state('');
  let parameters = $state.raw<Record<string, FieldValue>>({});
  const chosen = $derived(analyzers.find((a) => a.id === analyzer));

  async function run(): Promise<void> {
    if (part === 'check') data.report('check', await data.long('Checking', { op: 'check', query }));
    else if (part === 'quality') data.report('quality', await data.long('Looking at the images', { op: 'quality', query, variables: [], ...(by ? { by } : {}) }));
    else if (part === 'duplicates') data.report('duplicates', await data.long('Comparing images', { op: 'duplicates', query, ...(near ? { near: {} } : {}) }));
    else if (part === 'associations') data.report('associations', await data.long('Looking for associations', { op: 'associations', query, target }));
    else if (part === 'agreement') data.report('agreement', await data.answer({ op: 'agreement', query, first: { author: first.trim() }, second: { author: second.trim() } }));
    else if (part === 'explore') {
      const like = similar.trim();
      const report = await data.long('Comparing images', { op: 'explore', request: { query, vectors: { kind: vectors }, distance: 'euclidean', ...(like ? { similar_to: like } : {}), diverse: 10 } });
      if (report) data.report('explore', { report, like });
    } else if (analyzer) data.report('analyze', await data.long('Analysing', { op: 'analyze', analyzer, parameters, query }));
  }
  const ready = $derived(part === 'agreement' ? first.trim() !== '' && second.trim() !== '' : part !== 'analyze' || analyzer !== '');

  /** What an analysis found, in a few words, for the list. */
  function status(id: Part): string {
    const report = said[id];
    if (!report) return 'Not run';
    if (report.of !== overview.revision) return 'Out of date';
    if (id === 'check' && check) return check.errors + check.warnings === 0 ? 'No findings' : `${check.errors} errors, ${check.warnings} warnings`;
    if (id === 'quality' && quality) return `${quality.findings.length} findings`;
    if (id === 'duplicates' && duplicates) return duplicates.group_count === 0 ? 'None found' : `${duplicates.group_count} groups`;
    if (id === 'associations' && associations) return `${associations.findings.length} findings`;
    if (id === 'agreement' && agreement) return `${agreement.samples} samples compared`;
    if (id === 'explore' && explored) return `${explored.unusual.length} outliers`;
    if (id === 'analyze' && analysis) return analysis.summary;
    return 'Done';
  }
  const hasSettings = $derived(part !== 'check');

  function look(samples: string[]): void {
    void data.lead(samples);
  }
</script>

{#snippet samples(list: string[])}
  <button class="font-mono underline" onclick={() => look(list)}>{list.slice(0, 6).join(', ')}{list.length > 6 ? ` and ${list.length - 6} more` : ''}</button>
{/snippet}

<div class="flex h-full min-h-0 flex-col" data-testid="data-quality">
  <!-- What is analysed: the filter of the samples; and the one thing to do. -->
  <div class="flex min-h-9 shrink-0 items-center gap-1.5 px-3 pb-1.5" data-testid="quality-filter">
    <DataFilter {data} />
    <Button size="xs" disabled={data.busy !== null || data.total === 0 || !ready} onclick={run} data-testid="quality-run">Analyze {data.total} samples</Button>
  </div>
  <div class="flex min-h-0 flex-1 border-t">
    <nav class="ov-side w-52 pt-2" aria-label="Quality">
      <ul>
        {#each PARTS as p (p.id)}
          <li data-chosen={part === p.id}>
            <button class="flex min-w-0 flex-1 flex-col px-2.5 py-1.5 text-left" aria-current={part === p.id} onclick={() => (data.qualityPart = p.id)} data-testid="quality-{p.id}">
              <span class:font-medium={part === p.id}>{p.title}</span>
              <span class="truncate text-[11px] {said[p.id] && said[p.id]!.of !== overview.revision ? 'text-warning' : 'text-muted-foreground'}" data-testid="quality-status-{p.id}">{status(p.id)}</span>
            </button>
          </li>
        {/each}
      </ul>
    </nav>
    <div class="flex min-w-0 flex-1 flex-col gap-3 overflow-y-auto p-4" data-testid="quality-found">
    {#if said[part] && said[part].of !== overview.revision}<p class="text-warning" data-testid="quality-earlier">Out of date: the dataset has changed since this analysis.</p>{/if}
    {#if !said[part]}<p class="ov-text max-w-md text-muted-foreground" data-testid="quality-empty">Not run yet. {hasSettings ? 'Choose its settings at the right, then' : 'Choose which samples above, then'} analyze. It shows evidence and decides nothing.</p>{/if}
    {#if part === 'check' && check}
      <p data-testid="check-counts">{check.errors} errors and {check.warnings} warnings in {check.annotations} annotations of {check.samples} samples.</p>
      {#if check.counts.length > 0}<Facts columns={['Finding', 'Severity', 'Count']} rows={check.counts.map((c) => [words(c.code), c.level, c.count])} />{/if}
      <Findings {data} findings={check.findings} empty="No rule violations." />
    {:else if part === 'quality' && quality}
      <p>{quality.samples} samples of {quality.units} parts{quality.unannotated ? `, ${quality.unannotated} without a confirmed annotation` : ''}{quality.unreadable ? `, ${quality.unreadable} unreadable` : ''}.</p>
      <Findings {data} findings={quality.findings} />
      <Facts
        title="Classes"
        columns={['Class', 'Samples', 'Annotations', ...Object.keys(quality.partitions).map((p) => p || 'Unassigned')]}
        rows={quality.classes.map((c) => [data.className(c.class), c.samples, c.annotations, ...Object.keys(quality!.partitions).map((p) => c.partitions[p] ?? 0)])}
      />
      <div class="grid gap-4 xl:grid-cols-2">
        {#each quality.variables as v (v.variable.id)}
          {#if v.edges.length > 1}
            <div><PlotView plot={distributionPlot(v)} /></div>
          {:else if v.values.length > 0}
            <Facts title={v.variable.name} columns={['Value', ...v.groups.map((g) => g.group ?? 'All')]} rows={[...v.values, ...(v.groups.some((g) => g.counts.length > v.values.length) ? ['Other'] : [])].map((value, i) => [value, ...v.groups.map((g) => g.counts[i] ?? 0)])} />
          {/if}
        {/each}
      </div>
    {:else if part === 'duplicates' && duplicates}
      <p data-testid="duplicate-count">{duplicates.group_count} groups among {duplicates.samples} samples. Nothing is removed automatically.</p>
      {#each duplicates.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
      <ul class="border rounded-md">
        {#each duplicates.groups as g, i (i)}
          <li class="flex gap-2 border-b px-2 py-1 last:border-b-0">
            <span class="w-24 shrink-0">{words(g.tie)}</span>{@render samples(g.samples)}
            <span class="ml-auto text-muted-foreground">{g.partitions.length > 1 ? `in ${g.partitions.map((p) => p || 'unassigned').join(' and ')}` : ''} {g.intended ? `intended: ${words(g.intended)}` : ''}</span>
            {#if data.draft && !g.intended}<Button size="xs" variant="ghost" onclick={() => data.edit({ edit: 'mark_repeats', samples: g.samples })}>Mark as intended duplicates</Button>{/if}
          </li>
        {/each}
      </ul>
    {:else if part === 'associations' && associations}
      <p class="text-muted-foreground">If the label can be predicted from the camera or the lighting, a model may learn that instead of the defect. Correlation does not imply causation.</p>
      <Findings {data} findings={associations.findings} />
      <Facts
        columns={['Variable', 'Effect size', 'Measure', 'p-value', 'Balanced accuracy of this variable alone', 'Samples']}
        rows={associations.associations.map((a) => [a.variable.name, metric(a.effect), a.measure, metric(a.p_value), a.predicted ? `${metric(a.predicted.balanced_accuracy.estimate)} (chance ${number(a.predicted.chance, 3)})` : '—', a.count])}
      />
      {#if associations.undecided > 0}<p>{associations.undecided} samples were excluded because their label is unknown.</p>{/if}
      {#each associations.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
    {:else if part === 'agreement' && agreement}
      <p>{agreement.samples} samples were annotated by both, {agreement.only_first} only by the first annotator, {agreement.only_second} only by the second. Agreement does not show which annotator is correct.</p>
      <Facts
        columns={['', 'Observed agreement', 'Expected by chance', 'Cohen’s kappa']}
        rows={[
          ['Sample labels', metric(agreement.labels.kappa.observed_agreement.metric), metric(agreement.labels.kappa.chance_agreement), metric(agreement.labels.kappa.kappa)],
          ['Classes of matched annotations', metric(agreement.objects.classes.observed_agreement.metric), metric(agreement.objects.classes.chance_agreement), metric(agreement.objects.classes.kappa)],
        ]}
      />
      <p>{agreement.objects.both} matched annotations (median overlap {metric(agreement.objects.overlap.median)}), {agreement.objects.only_first} only by the first annotator, {agreement.objects.only_second} only by the second.</p>
      {#if agreement.disagreements.length > 0}
        <ul class="max-h-80 overflow-y-auto border rounded-md">{#each agreement.disagreements as d, i (i)}<li class="px-2">{@render samples([d.sample])} {d.about.join('; ')}</li>{/each}</ul>
      {/if}
    {:else if part === 'explore' && explored}
      <div class="grid gap-4 xl:grid-cols-2">
        <div>
          <SampleMap points={explored.points} look={(s) => look([s])} />
          <p class="text-muted-foreground">Projection of {explored.dimensions} dimensions ({explored.projection}), showing {percent(explored.shown_variance, 1)} of the variance. Distances on this map are approximate.</p>
        </div>
        <div class="flex flex-col gap-2">
          {#if explored.similar.length > 0}<div><h3 class="font-medium">Most similar {said.explore?.found.like}</h3>{@render samples(explored.similar.map((s) => s.sample))}</div>{/if}
          <div><h3 class="font-medium">Outliers</h3>{@render samples(explored.unusual.map((s) => s.sample))}</div>
          {#if explored.diverse.length > 0}<div><h3 class="font-medium">Ten most representative</h3>{@render samples(explored.diverse)}</div>{/if}
          {#if explored.doubtful.length > 0}<Facts title="Label differs from similar samples" columns={['Sample', 'Label', 'Neighbours', 'Share']} rows={explored.doubtful.map((d) => [d.sample, d.label, d.neighbours, number(d.share, 2)])} />{/if}
          {#each explored.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
        </div>
      </div>
    {:else if part === 'analyze'}
      {#if analysis}
        <p>{analysis.summary}</p>
        {#each analysis.tables as t, i (i)}<Facts title={t.title} columns={t.columns} rows={t.rows} />{/each}
        <Findings {data} findings={analysis.findings} />
      {/if}
    {/if}
    </div>
    {#if hasSettings}
      <!-- The settings of the analysis chosen. -->
      <aside class="flex w-72 shrink-0 flex-col gap-1 overflow-y-auto border-l p-3" aria-label="Settings" data-testid="quality-settings">
        <h3 class="pb-1 font-semibold">Settings</h3>
        {#if part === 'quality'}
          <label class="ov-row"><span>Group by</span><Select bind:value={by} aria-label="Group by"><option value="">None</option>{#each variables as v (v.id)}<option value={v.id}>{v.name}</option>{/each}</Select></label>
        {:else if part === 'duplicates'}
          <label class="flex items-center gap-1.5"><input type="checkbox" bind:checked={near} />Include near-duplicates</label>
        {:else if part === 'associations'}
          <label class="ov-row"><span>Predicted variable</span>
            <Select bind:value={target} aria-label="Predicted variable">
              <option value="label">Label</option><option value="acceptance">Inspection outcome</option><option value="partition">Partition</option>
              {#each overview.header.schema.classes as c (c.id)}<option value="class:{c.id}">Presence of {c.name}</option>{/each}
            </Select>
          </label>
        {:else if part === 'agreement'}
          <label class="ov-row"><span>First annotator</span><Input class="h-6 w-full" bind:value={first} placeholder="Name" aria-label="First annotator" data-testid="agreement-first" /></label>
          <label class="ov-row"><span>Second annotator</span><Input class="h-6 w-full" bind:value={second} placeholder="Name" aria-label="Second annotator" data-testid="agreement-second" /></label>
        {:else if part === 'explore'}
          <label class="ov-row"><span>Compare by</span><Select bind:value={vectors} aria-label="Compare by"><option value="picture">Image thumbnail</option><option value="image_values">Brightness, contrast, sharpness</option></Select></label>
          <label class="ov-row"><span>Similar to</span><Input class="h-6 w-full font-mono" bind:value={similar} placeholder="Sample ID (optional)" aria-label="Similar to" /></label>
        {:else if part === 'analyze'}
          <Select class="w-full" bind:value={analyzer} onchange={() => (parameters = {})} aria-label="Analysis"><option value="">Select an analysis</option>{#each analyzers as a (a.id)}<option value={a.id}>{a.title}</option>{/each}</Select>
          {#if chosen}
            <p class="ov-text text-muted-foreground">{chosen.description} <span class="font-mono">{chosen.extension}</span></p>
            <Parameters fields={chosen.parameters} values={parameters} onchange={(id, v) => (parameters = withValue(parameters, id, v))} />
          {/if}
        {/if}
      </aside>
    {/if}
  </div>
</div>
