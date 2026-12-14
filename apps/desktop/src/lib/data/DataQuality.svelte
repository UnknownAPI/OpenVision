<script lang="ts">
  // Looks for what is wrong with the data: rules of the annotations,
  // images that are there twice, how values are spread, what a label
  // could be guessed from, where annotators differ. It shows evidence and
  // decides nothing.
  import type { AgreementReport } from '$lib/bindings/data/AgreementReport';
  import type { Analysis } from '$lib/bindings/data/Analysis';
  import type { AssociationReport } from '$lib/bindings/data/AssociationReport';
  import type { CheckReport } from '$lib/bindings/data/CheckReport';
  import type { DuplicateReport } from '$lib/bindings/data/DuplicateReport';
  import type { ExploreReport } from '$lib/bindings/data/ExploreReport';
  import type { FieldValue } from '$lib/bindings/data/FieldValue';
  import type { QualityReport } from '$lib/bindings/data/QualityReport';
  import type { Query } from '$lib/bindings/data/Query';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import PlotView from '$lib/panels/PlotView.svelte';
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
    { id: 'quality', title: 'How it is spread' },
    { id: 'duplicates', title: 'Images twice' },
    { id: 'associations', title: 'What gives labels away' },
    { id: 'agreement', title: 'Annotators' },
    { id: 'explore', title: 'Alike and unusual' },
    { id: 'analyze', title: 'More analyses' },
  ] as const;
  let part = $state<(typeof PARTS)[number]['id']>('check');

  let check = $state.raw<CheckReport | null>(null);
  let quality = $state.raw<QualityReport | null>(null);
  let by = $state('');
  let duplicates = $state.raw<DuplicateReport | null>(null);
  let near = $state(true);
  let associations = $state.raw<AssociationReport | null>(null);
  let target = $state('label');
  let agreement = $state.raw<AgreementReport | null>(null);
  let first = $state('');
  let second = $state('');
  let explored = $state.raw<ExploreReport | null>(null);
  let vectors = $state<'picture' | 'image_values'>('picture');
  let similar = $state('');
  let analyzer = $state('');
  let parameters = $state.raw<Record<string, FieldValue>>({});
  let analysis = $state.raw<Analysis | null>(null);
  const chosen = $derived(analyzers.find((a) => a.id === analyzer));

  async function run(): Promise<void> {
    if (part === 'check') check = await data.long('Checking', { op: 'check', query });
    else if (part === 'quality') quality = await data.long('Looking at the images', { op: 'quality', query, variables: [], ...(by ? { by } : {}) });
    else if (part === 'duplicates') duplicates = await data.long('Comparing images', { op: 'duplicates', query, ...(near ? { near: {} } : {}) });
    else if (part === 'associations') associations = await data.long('Looking for associations', { op: 'associations', query, target });
    else if (part === 'agreement') agreement = await data.answer({ op: 'agreement', query, first: { author: first.trim() }, second: { author: second.trim() } });
    else if (part === 'explore') {
      explored = await data.long('Comparing images', { op: 'explore', request: { query, vectors: { kind: vectors }, distance: 'euclidean', ...(similar.trim() ? { similar_to: similar.trim() } : {}), diverse: 10 } });
    } else if (analyzer) analysis = await data.long('Analysing', { op: 'analyze', analyzer, parameters, query });
  }
  const ready = $derived(part === 'agreement' ? first.trim() !== '' && second.trim() !== '' : part !== 'analyze' || analyzer !== '');

  function look(samples: string[]): void {
    void data.filter([{ is: 'listed', samples }]);
    data.tab = 'samples';
  }
</script>

{#snippet samples(list: string[])}
  <button class="font-mono underline" onclick={() => look(list)}>{list.slice(0, 6).join(', ')}{list.length > 6 ? ` and ${list.length - 6} more` : ''}</button>
{/snippet}

<div class="flex h-full min-h-0" data-testid="data-quality">
  <nav class="w-44 shrink-0 border-r bg-panel" aria-label="Quality">
    {#each PARTS as p (p.id)}
      <button class="block w-full px-3 py-1.5 text-left hover:bg-accent {part === p.id ? 'bg-accent font-medium' : ''}" aria-current={part === p.id} onclick={() => (part = p.id)} data-testid="quality-{p.id}">{p.title}</button>
    {/each}
  </nav>
  <div class="flex min-w-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
    <div class="flex flex-wrap items-center gap-2">
      {#if part === 'quality'}
        <label>separately by <select class="ov-select" bind:value={by}><option value="">nothing</option>{#each variables as v (v.id)}<option value={v.id}>{v.name}</option>{/each}</select></label>
      {:else if part === 'duplicates'}
        <label class="flex items-center gap-1"><input type="checkbox" bind:checked={near} />also images that look nearly the same</label>
      {:else if part === 'associations'}
        <label>what is told
          <select class="ov-select" bind:value={target}>
            <option value="label">the label</option><option value="acceptance">good or defective</option><option value="partition">the partition</option>
            {#each overview.header.schema.classes as c (c.id)}<option value="class:{c.id}">has {c.name}</option>{/each}
          </select>
        </label>
      {:else if part === 'agreement'}
        <input class="ov-select" bind:value={first} placeholder="first person" aria-label="First annotator" data-testid="agreement-first" />
        <input class="ov-select" bind:value={second} placeholder="second person" aria-label="Second annotator" data-testid="agreement-second" />
      {:else if part === 'explore'}
        <label>by <select class="ov-select" bind:value={vectors}><option value="picture">a small picture of the image</option><option value="image_values">brightness, contrast, sharpness …</option></select></label>
        <label>like <input class="ov-select w-28 font-mono" bind:value={similar} placeholder="sample id" /></label>
      {:else if part === 'analyze'}
        <select class="ov-select" bind:value={analyzer} onchange={() => (parameters = {})} aria-label="Analysis"><option value="">…</option>{#each analyzers as a (a.id)}<option value={a.id}>{a.title}</option>{/each}</select>
      {/if}
      <Button size="xs" disabled={data.busy !== null || data.total === 0 || !ready} onclick={run} data-testid="quality-run">Look at {data.total} samples</Button>
    </div>

    {#if part === 'check' && check}
      <p data-testid="check-counts">{check.errors} errors and {check.warnings} warnings in {check.annotations} annotations of {check.samples} samples.</p>
      {#if check.counts.length > 0}<Facts columns={['what', 'how bad', 'how often']} rows={check.counts.map((c) => [words(c.code), c.level, c.count])} />{/if}
      <Findings {data} findings={check.findings} empty="No rule is broken." />
    {:else if part === 'quality' && quality}
      <p>{quality.samples} samples of {quality.units} parts{quality.unannotated ? `, ${quality.unannotated} without a confirmed annotation` : ''}{quality.unreadable ? `, ${quality.unreadable} that cannot be read` : ''}.</p>
      <Findings {data} findings={quality.findings} />
      <Facts
        title="Classes"
        columns={['class', 'samples', 'annotations', ...Object.keys(quality.partitions).map((p) => p || 'no partition')]}
        rows={quality.classes.map((c) => [data.className(c.class), c.samples, c.annotations, ...Object.keys(quality!.partitions).map((p) => c.partitions[p] ?? 0)])}
      />
      <div class="grid gap-4 xl:grid-cols-2">
        {#each quality.variables as v (v.variable.id)}
          {#if v.edges.length > 1}
            <div><PlotView plot={distributionPlot(v)} /></div>
          {:else if v.values.length > 0}
            <Facts title={v.variable.name} columns={['value', ...v.groups.map((g) => g.group ?? 'all')]} rows={[...v.values, ...(v.groups.some((g) => g.counts.length > v.values.length) ? ['others'] : [])].map((value, i) => [value, ...v.groups.map((g) => g.counts[i] ?? 0)])} />
          {/if}
        {/each}
      </div>
    {:else if part === 'duplicates' && duplicates}
      <p data-testid="duplicate-count">{duplicates.group_count} groups among {duplicates.samples} samples. Nothing is removed: look at them and decide.</p>
      {#each duplicates.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
      <ul class="border rounded-md">
        {#each duplicates.groups as g, i (i)}
          <li class="flex gap-2 border-b px-2 py-1 last:border-b-0">
            <span class="w-24 shrink-0">{words(g.tie)}</span>{@render samples(g.samples)}
            <span class="ml-auto text-muted-foreground">{g.partitions.length > 1 ? `in ${g.partitions.map((p) => p || 'none').join(' and ')}` : ''} {g.intended ? `meant: ${words(g.intended)}` : ''}</span>
            {#if data.draft && !g.intended}<Button size="xs" variant="ghost" onclick={() => data.edit({ edit: 'mark_repeats', samples: g.samples })}>They are meant to look alike</Button>{/if}
          </li>
        {/each}
      </ul>
    {:else if part === 'associations' && associations}
      <p class="text-muted-foreground">A label that can be told from the camera or the lighting may teach a model the wrong thing. That two things go together does not say that one causes the other.</p>
      <Findings {data} findings={associations.findings} />
      <Facts
        columns={['variable', 'how strongly', 'measure', 'p', 'told right by it alone', 'known of']}
        rows={associations.associations.map((a) => [a.variable.name, metric(a.effect), a.measure, metric(a.p_value), a.predicted ? `${metric(a.predicted.balanced_accuracy.estimate)} (chance ${number(a.predicted.chance, 3)})` : '—', a.count])}
      />
      {#if associations.undecided > 0}<p>{associations.undecided} samples were left out: what they are is not known.</p>{/if}
      {#each associations.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
    {:else if part === 'agreement' && agreement}
      <p>{agreement.samples} samples were annotated by both, {agreement.only_first} only by the first, {agreement.only_second} only by the second. Who is right is not decided here.</p>
      <Facts
        columns={['', 'agree', 'expected by chance', 'kappa']}
        rows={[
          ['labels', metric(agreement.labels.kappa.observed_agreement.metric), metric(agreement.labels.kappa.chance_agreement), metric(agreement.labels.kappa.kappa)],
          ['classes of things both found', metric(agreement.objects.classes.observed_agreement.metric), metric(agreement.objects.classes.chance_agreement), metric(agreement.objects.classes.kappa)],
        ]}
      />
      <p>{agreement.objects.both} things were found by both (overlap {metric(agreement.objects.overlap.median)} in the middle), {agreement.objects.only_first} only by the first, {agreement.objects.only_second} only by the second.</p>
      {#if agreement.disagreements.length > 0}
        <ul class="max-h-80 overflow-y-auto border rounded-md">{#each agreement.disagreements as d, i (i)}<li class="px-2">{@render samples([d.sample])} {d.about.join('; ')}</li>{/each}</ul>
      {/if}
    {:else if part === 'explore' && explored}
      <div class="grid gap-4 xl:grid-cols-2">
        <div>
          <SampleMap points={explored.points} look={(s) => look([s])} />
          <p class="text-muted-foreground">Two of {explored.dimensions} dimensions ({explored.projection}), which show {percent(explored.shown_variance, 1)} of the differences. Distances on this map are not the distances between the images.</p>
        </div>
        <div class="flex flex-col gap-2">
          {#if explored.similar.length > 0}<div><h3 class="font-medium">Most like {similar}</h3>{@render samples(explored.similar.map((s) => s.sample))}</div>{/if}
          <div><h3 class="font-medium">Least like any other</h3>{@render samples(explored.unusual.map((s) => s.sample))}</div>
          {#if explored.diverse.length > 0}<div><h3 class="font-medium">Ten that cover the most</h3>{@render samples(explored.diverse)}</div>{/if}
          {#if explored.doubtful.length > 0}<Facts title="Labelled otherwise than their neighbours" columns={['sample', 'label', 'neighbours', 'share']} rows={explored.doubtful.map((d) => [d.sample, d.label, d.neighbours, number(d.share, 2)])} />{/if}
          {#each explored.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
        </div>
      </div>
    {:else if part === 'analyze'}
      {#if chosen}
        <p class="text-muted-foreground">{chosen.description} <span class="font-mono">{chosen.extension}</span></p>
        <div class="max-w-md"><Parameters fields={chosen.parameters} values={parameters} onchange={(id, v) => (parameters = withValue(parameters, id, v))} /></div>
      {/if}
      {#if analysis}
        <p>{analysis.summary}</p>
        {#each analysis.tables as t, i (i)}<Facts title={t.title} columns={t.columns} rows={t.rows} />{/each}
        <Findings {data} findings={analysis.findings} />
      {/if}
    {/if}
  </div>
</div>
