<script lang="ts">
  // A study: what it is of, what was found, every single result, what
  // thresholds would mean, and how it compares.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import { untrack } from 'svelte';
  import X from '@lucide/svelte/icons/x';
  import type { MetricValue } from '$lib/bindings/data/MetricValue';
  import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
  import type { ResultOrder } from '$lib/bindings/data/ResultOrder';
  import type { ThresholdSubject } from '$lib/bindings/data/ThresholdSubject';
  import { Button } from '$lib/components/ui/button';
  import { RESULTS_A_PAGE } from '$lib/state/evaluate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import type { PlotPoint } from '$lib/viewer/plot';
  import PlotView from '$lib/panels/PlotView.svelte';
  import EvaluateMeasure from './EvaluateMeasure.svelte';
  import Facts from './Facts.svelte';
  import ResultView from './ResultView.svelte';
  import { WRONG, WRONG_USUALLY } from '$lib/train/show';
  import { RESULT_KINDS, describeResults, interval, levelPlot, metric, number, scorePlots, thresholdPlots, words } from './show';

  let { data, improve }: { data: DataModel; improve: () => void } = $props();
  const evaluate = $derived(data.evaluate);
  const record = $derived(evaluate.study!.record);
  const all = $derived(evaluate.study!.summary);
  const summary = $derived(evaluate.summary);

  const TABS = [
    { id: 'summary', title: 'Summary' },
    { id: 'results', title: 'Results' },
    { id: 'thresholds', title: 'Thresholds' },
    { id: 'measure', title: 'Measurement' },
    { id: 'compare', title: 'Compare' },
    { id: 'report', title: 'Report' },
  ] as const;
  // Kept by the model: coming back from a sample finds the same side.
  const tab = $derived(evaluate.tab);

  const verdict = { pass: 'text-emerald-600 dark:text-emerald-400', fail: 'text-destructive', insufficient_evidence: 'text-warning', not_applicable: 'text-muted-foreground' };

  // Results ---------------------------------------------------------------
  const ORDERS: ResultOrder[] = ['sample', 'score', 'duration', 'measurement_error', 'overlap'];
  function only(is: string): void {
    void evaluate.filter(is === '' ? [] : [{ is } as ResultFilter]);
  }
  /** From a number to the results it is made of. */
  function results(...filters: ResultFilter[]): void {
    evaluate.tab = 'results';
    void evaluate.filter(filters);
  }
  /** What went wrong here says what to annotate next. */
  function choose(): void {
    const wrong = evaluate.filters.map((f) => f.is).filter((is) => WRONG.some(([w]) => w === is));
    data.train.wanted = { study: record.id, results: wrong.length > 0 ? wrong : WRONG_USUALLY };
    void data.follow('train', () => (data.train.view = 'select'));
  }
  const behind = (id: string): ResultFilter | undefined => evaluate.study!.behind[id];
  async function look(sample: string): Promise<void> {
    results({ is: 'samples', samples: [sample] });
    await evaluate.look(sample);
  }
  /** A bar of the scores is the results that have them. */
  function scored(p: PlotPoint): void {
    const h = summary?.details.scores?.histograms;
    const lower = h ? h.lower + p.index * h.bin_width : null;
    if (h && lower !== null) results({ is: 'score_between', lower, upper: lower + h.bin_width });
  }
  /** Nothing is behind it. */
  const perfect = (m: MetricValue) => 'value' in m.value && m.value.value === (m.better === 'higher' ? 1 : 0);
  const share = (m: MetricValue): number | null => ('value' in m.value && m.unit === undefined && m.value.value >= 0 && m.value.value <= 1 && m.counts ? m.value.value : null);

  // Thresholds -------------------------------------------------------------
  let on = $state('score');
  let costs = $state(false);
  let acceptance = $state(10);
  let rejection = $state(1);
  let threshold = $state('');
  let reason = $state('');
  const subject = $derived<ThresholdSubject>(on === 'score' ? { on: 'score' } : { on: 'objects', class: on.slice(6) });
  const things = $derived(data.overview!.header.schema.classes.filter((c) => c.role === 'object' || c.role === 'region'));
  // What each threshold would mean is asked for when it is looked at; it records nothing.
  const asked = $derived(JSON.stringify([subject, evaluate.level, costs ? [acceptance, rejection] : null]));
  $effect(() => {
    void asked;
    if (tab === 'thresholds') untrack(() => void evaluate.sweep(subject, costs ? { acceptance, rejection } : null));
  });
  /** Where the line stands: at one of the thresholds that were looked at, so that its numbers are exact. */
  const standing = $derived.by(() => {
    const [points, at] = [evaluate.thresholds?.points ?? [], threshold.trim() === '' ? NaN : Number(threshold)];
    if (points.length === 0) return null;
    if (!Number.isFinite(at)) return evaluate.thresholds!.cheapest ?? Math.floor(points.length / 2);
    // Between two of them nothing changes: the numbers are those of the one above.
    const above = points.findIndex((p) => p.threshold >= at);
    return above < 0 ? points.length - 1 : above;
  });
  function stand(index: number): void {
    const p = evaluate.thresholds?.points[index];
    if (p) threshold = String(p.threshold);
  }
  function nearest(x: number): number {
    const points = evaluate.thresholds?.points ?? [];
    return points.reduce((best, p, i) => (Math.abs(p.threshold - x) < Math.abs(points[best]!.threshold - x) ? i : best), 0);
  }
  async function decide(): Promise<void> {
    const at = Number(threshold);
    if (threshold.trim() !== '' && Number.isFinite(at) && (await evaluate.decide(subject, at, reason.trim()))) reason = '';
  }

  let second = $state('');
  let format = $state('openvision.report.html');
  let conclusion = $state('');
  const EXTENSIONS: Record<string, string> = { 'openvision.report.html': 'html', 'openvision.report.markdown': 'md', 'openvision.report.csv': 'csv', 'openvision.report.json': 'json' };
  const reports = $derived(data.contributions.filter((c) => c.kind === 'report'));
  const names = (o: Record<string, number>) => Object.entries(o).map(([k, n]) => `${n} ${k ? words(k) : 'unassigned'}`).join(', ');
</script>

{#snippet criterion(g: NonNullable<typeof all>['gates'][number])}
  {@const value = g.found && 'value' in g.found.value && g.gate.basis !== 'interval' ? metric(g.found.value, g.found.unit) : null}
  {@const limits = [g.gate.minimum != null ? `≥ ${g.gate.minimum}` : '', g.gate.maximum != null ? `≤ ${g.gate.maximum}` : ''].filter(Boolean).join(' and ')}
  <span title={g.reason}>{g.found?.name ?? g.gate.metric}: {#if value !== null && g.verdict !== 'insufficient_evidence'}<span class="font-medium tabular-nums">{value}</span> <span class="text-muted-foreground">(required {limits})</span>{:else}{g.reason}{/if}</span>
{/snippet}

{#snippet count(n: number, all: number, right: boolean, filters: ResultFilter[], id: string)}
  <td class="p-0.5">
    <button
      class="cell h-8 min-w-14 rounded-md px-2 tabular-nums"
      class:right
      style:--share={all > 0 ? n / all : 0}
      disabled={n === 0}
      title={n === 0 ? undefined : `${n} of ${all}. Show these results`}
      onclick={() => results(...filters)}
      data-testid={id}>{n}</button
    >
  </td>
{/snippet}

<div class="flex min-h-full flex-col gap-3 p-4" class:h-full={tab === 'results'} data-testid="study" data-study={record.id} data-status={record.status}>
  <header>
    <div class="flex items-center gap-2">
      <h2 class="ov-title">{record.definition.name}</h2>
      {#if record.status === 'completed' && record.definition.predictions.from === 'workflow'}<Button class="ml-auto" size="xs" variant="outline" onclick={improve} data-testid="study-improve">Optimize parameters…</Button>{/if}
    </div>
    {#if record.definition.objective}<p>{record.definition.objective}</p>{/if}
    <p class="text-muted-foreground">
      {record.id} · {record.samples} samples of {record.definition.version} ({names(record.partitions)}) · {record.by.name}, {record.created.slice(0, 16).replace('T', ' ')} · {number(record.seconds, 3)} s on {record.environment.processor}
    </p>
    {#each record.warnings as w, i (i)}<p class="text-warning">{w}</p>{/each}
    {#if record.status === 'incomplete'}
      <p class="mt-1 flex items-center gap-2">Incomplete. Finished results are kept. <Button size="xs" disabled={data.busy !== null} onclick={() => evaluate.run()} data-testid="study-continue">Resume</Button></p>
    {/if}
  </header>

  {#if all && summary}
    <div class="flex items-center gap-3"><div class="ov-pick" role="tablist" aria-label="Study">
      {#each TABS as t (t.id)}
        <button role="tab" aria-selected={tab === t.id} onclick={() => (evaluate.tab = t.id)} data-testid="study-tab-{t.id}">{t.title}</button>
      {/each}
      </div>
      {#if all.levels.length > 1}
        <label class="ml-auto flex items-center gap-2">Condition <Select value={evaluate.level} onchange={(e) => evaluate.choose(Number(e.currentTarget.value))} data-testid="study-level">{#each all.levels as l, i (i)}<option value={i}>{l.name}</option>{/each}</Select></label>
      {/if}
    </div>

    {#if tab === 'summary'}
      {#if all.gates.length > 0}
        <ul class="rounded-lg bg-field px-1 py-1" data-testid="study-gates">
          {#each all.gates as g, i (i)}
            {@const of = behind(g.gate.metric)}
            <li class="flex items-baseline gap-3 px-2 py-1"><span class="w-36 shrink-0 font-medium {verdict[g.verdict]}" data-verdict={g.verdict}>{g.verdict === 'pass' ? 'Passed' : g.verdict === 'fail' ? 'Failed' : g.verdict === 'insufficient_evidence' ? 'Insufficient evidence' : 'Not applicable'}</span><span class="min-w-0 flex-1">{@render criterion(g)}</span>{#if of && !(g.found && perfect(g.found))}<button class="shrink-0 rounded-md px-1.5 text-primary hover:bg-accent" onclick={() => results(of)}>Show the results</button>{/if}</li>
          {/each}
        </ul>
      {/if}
      <p>{names(summary.states)} of {summary.samples} runs; {summary.independent} independent parts.</p>
      {#each Object.entries(summary.problems) as [code, n] (code)}<p class="text-destructive">{words(code)}: {n}</p>{/each}
      <table class="ov-text self-start text-left tabular-nums" data-testid="study-metrics-table">
        <thead class="text-muted-foreground"><tr><th class="px-2 font-normal">Metric</th><th class="px-2 font-normal">Value</th><th class="px-2 font-normal">Count</th><th class="px-2 font-normal">Confidence interval</th><th></th></tr></thead>
        <tbody>
          {#each summary.metrics as m (m.id)}
            {@const part = share(m)}
            {@const of = behind(m.id)}
            <tr class="border-t" title={[m.id, ...(m.notes ?? [])].join('\n')} data-metric={m.id}>
              <td class="px-2">{m.name}</td><td class="px-2">{metric(m.value, m.unit)}</td><td class="px-2">{m.counts ? `${m.counts[0]} / ${m.counts[1]}` : ''}</td><td class="px-2">
                {#if part !== null}
                  <svg width="104" height="12" class="inline-block align-middle" role="img" aria-label="{number(part)}{m.interval ? `, ${interval(m.interval)}` : ''}">
                    <line x1="2" x2="102" y1="6" y2="6" stroke="var(--color-border)" stroke-width="4" stroke-linecap="round" />
                    {#if m.interval}<line x1={2 + 100 * m.interval.lower} x2={2 + 100 * m.interval.upper} y1="6" y2="6" stroke="var(--primary)" stroke-opacity="0.45" stroke-width="4" stroke-linecap="round" />{/if}
                    <circle cx={2 + 100 * part} cy="6" r="3.5" fill="var(--primary)" stroke="var(--panel)" stroke-width="1" />
                  </svg>
                {/if}
                <span class="text-muted-foreground" title={m.interval ? `${words(m.interval.method)}, from ${m.interval.units} independent parts` : undefined}>{interval(m.interval)}</span>
              </td>
              <td class="px-1">{#if of && !perfect(m)}<button class="rounded-md px-1.5 text-primary hover:bg-accent" title="The results: {describeResults(of, (c) => data.className(c))}" onclick={() => results(of)} data-testid="metric-results-{m.id}">Show</button>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {@const confusion = summary.details.confusion}
      {#if confusion}
        {@const columns = [...confusion.classes]}
        <table class="self-start text-left tabular-nums" data-testid="confusion">
          <caption class="pb-1 text-left text-muted-foreground">Rows: ground truth. Columns: prediction. Select a number to list its results.</caption>
          <thead><tr><th></th>{#each columns as c (c)}<th class="px-2 font-normal text-muted-foreground">{data.className(c)}</th>{/each}<th class="px-2 font-normal text-muted-foreground">Abstained</th><th class="px-2 font-normal text-muted-foreground">Invalid</th></tr></thead>
          <tbody>
            {#each confusion.classes as row (row)}
              {@const all = columns.reduce((n, c) => n + (confusion.counts[row]?.[c] ?? 0), (confusion.abstained[row] ?? 0) + (confusion.invalid[row] ?? 0))}
              {@const known: ResultFilter = { is: 'expected', class: row }}
              <tr>
                <th class="px-2 text-left font-normal text-muted-foreground">{data.className(row)}</th>
                {#each columns as c (c)}
                  {@const n = confusion.counts[row]?.[c] ?? 0}
                  {@render count(n, all, row === c, [known, { is: 'predicted', class: c }], `confusion-${row}-${c}`)}
                {/each}
                {@render count(confusion.abstained[row] ?? 0, all, false, [known, { is: 'predicted', class: null }, { is: 'state', state: 'valid' }], `confusion-${row}-declined`)}
                {@render count(confusion.invalid[row] ?? 0, all, false, [known, { is: 'invalid' }], `confusion-${row}-invalid`)}
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
      <div class="grid gap-4 xl:grid-cols-2">
        {#if all.levels.length > 1}{#each levelPlot(all.levels) as plot (plot.title)}<PlotView {plot} />{/each}{/if}
        {#each summary.details.scores ? scorePlots(summary.details.scores) : [] as plot (plot.title)}<PlotView {plot} onpoint={plot.series.some((x) => x.kind === 'bars') ? scored : undefined} />{/each}
      </div>
      {#if Object.keys(summary.left_out ?? {}).length > 0}<p class="text-muted-foreground">Ground truth not applicable under this condition: {names(summary.left_out!)}.</p>{/if}
      <details class="rounded-lg bg-field p-2">
        <summary class="cursor-pointer">Configuration</summary>
        <Facts columns={['', 'Name', 'Version', 'Checksum']} rows={[record.dataset, ...record.resources].map((r) => [r.kind, r.name, r.version ?? '', r.checksum ?? ''])} />
        <Facts columns={['Software', 'Version']} rows={Object.entries(record.environment.software)} />
      </details>
    {:else if tab === 'results'}
      <div class="flex flex-wrap items-center gap-2">
        <Select value={evaluate.filters.length === 1 && RESULT_KINDS.some((k) => k.is === evaluate.filters[0]!.is) ? evaluate.filters[0]!.is : ''} onchange={(e) => only(e.currentTarget.value)} aria-label="Which results" data-testid="results-filter">
          <option value="">{evaluate.filters.length > 0 ? 'Custom filter' : 'All results'}</option>
          {#each RESULT_KINDS as k (k.is)}<option value={k.is}>{k.text}</option>{/each}
        </Select>
        <Select
          value={evaluate.order}
          onchange={(e) => {
            evaluate.order = e.currentTarget.value as ResultOrder;
            void evaluate.turn(0);
          }}
          aria-label="Order">{#each ORDERS as o (o)}<option value={o}>Sort by {words(o)}</option>{/each}</Select
        >
        {#each evaluate.filters as f, i (i)}
          <span class="flex h-5.5 items-center gap-1 rounded-full bg-chosen pr-1 pl-2.5" data-testid="results-only">
            {describeResults(f, (c) => data.className(c))}
            <button class="rounded-full p-0.5 hover:bg-accent" aria-label="Clear result filter" onclick={() => evaluate.filter(evaluate.filters.filter((_, j) => j !== i))}><X class="size-3" /></button>
          </span>
        {/each}
        {#if evaluate.page}
          <Button class="ml-auto" size="xs" variant="ghost" title="Selects samples similar to the failures to annotate and train on" onclick={choose} data-testid="results-choose">Select samples to annotate…</Button>
          {#if evaluate.filters.length > 0 && evaluate.page.total > 0}
            <Button
              size="xs"
              variant="ghost"
              title="Ask the assistant what these results have in common and what to do about them"
              onclick={() =>
                data.path &&
                void data.app.bench.assistant.analyseFailures(record.id, `the ${evaluate.page!.total} results shown (${evaluate.filters.map((f) => f.is.replaceAll('_', ' ')).join(', ')})`, { path: data.path, version: data.version })}
              data-testid="results-ask">Analyse these results</Button
            >
          {/if}
          <span class="text-muted-foreground" data-testid="results-total">{evaluate.page.total} results</span>
          {#if evaluate.page.total > RESULTS_A_PAGE}<Button size="xs" variant="ghost" disabled={evaluate.offset === 0} onclick={() => evaluate.turn(evaluate.offset - RESULTS_A_PAGE)}>Previous</Button>
          <Button size="xs" variant="ghost" disabled={evaluate.offset + RESULTS_A_PAGE >= evaluate.page.total} onclick={() => evaluate.turn(evaluate.offset + RESULTS_A_PAGE)}>Next</Button>{/if}
        {/if}
      </div>
      <ResultView {data} />
    {:else if tab === 'thresholds'}
      <div class="flex flex-wrap items-center gap-2">
        <Select bind:value={on} aria-label="Threshold on" data-testid="threshold-on"><option value="score">Image score</option>{#each things as c (c.id)}<option value="class:{c.id}">Score of {c.name}</option>{/each}</Select>
        <label class="flex items-center gap-1"><input type="checkbox" bind:checked={costs} />Include costs</label>
        {#if costs}<label class="flex items-center gap-2">Cost of a false accept <NumberField min={0} class="w-20" bind:value={acceptance} /></label><label class="flex items-center gap-2">Cost of a false reject <NumberField min={0} class="w-20" bind:value={rejection} /></label>{/if}
      </div>
      {#if evaluate.thresholds}
        {@const t = evaluate.thresholds}
        {@const here = standing === null ? undefined : t.points[standing]}
        <div class="grid gap-4 xl:grid-cols-2">{#each thresholdPlots(t) as plot (plot.title)}<PlotView {plot} cut={here ? { at: here.threshold, label: 'Threshold', move: (x) => stand(nearest(x)), step: (by) => stand(Math.min(t.points.length - 1, Math.max(0, standing! + by))) } : undefined} />{/each}</div>
        {#if here}
          <dl class="flex flex-wrap gap-x-6 gap-y-1 tabular-nums" data-testid="threshold-here">
            {#each [['Threshold', number(here.threshold)], ['False accept', metric(here.false_acceptance.metric)], ['False reject', metric(here.false_rejection.metric)], ['Precision', metric(here.precision.metric)], ['Recall', metric(here.recall.metric)], ...(here.cost ? [['Cost per part', metric(here.cost)]] : [])] as [what, value] (what)}
              <div><dt class="text-2xs text-muted-foreground">{what}</dt><dd class="text-sm font-medium">{value}</dd></div>
            {/each}
          </dl>
        {/if}
        {#each t.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
        {#if t.cheapest !== undefined}<p data-testid="threshold-cheapest">Lowest cost: <button class="text-primary hover:underline" onclick={() => stand(t.cheapest!)}>{number(t.points[t.cheapest]!.threshold)}</button>, {metric(t.points[t.cheapest]!.cost)} per part.</p>{/if}
        <form
          class="flex flex-wrap items-center gap-2"
          onsubmit={(e) => {
            e.preventDefault();
            void decide();
          }}
        >
          <input class="ov-field w-24" bind:value={threshold} placeholder="Threshold" aria-label="Threshold" data-testid="threshold-value" />
          <input class="ov-field flex-1" bind:value={reason} placeholder="Reason (required)" aria-label="Reason" data-testid="threshold-reason" />
          <Button size="xs" type="submit" disabled={threshold.trim() === '' || reason.trim() === ''} data-testid="threshold-choose">Record threshold</Button>
        </form>
        <p class="text-muted-foreground">The threshold is recorded with the data it was selected on. The workflow is not changed.</p>
      {/if}
      {#each evaluate.study!.choices as c, i (i)}
        <div class="rounded-lg bg-field p-2" data-testid="threshold-choice">
          <p>{number(c.request.threshold)}: {c.request.reason} <span class="text-muted-foreground">{c.by.name}, {c.at.slice(0, 16).replace('T', ' ')}, on {names(c.partitions)}</span></p>
          <p>False accepts {metric(c.found.false_acceptance.metric)}, false rejects {metric(c.found.false_rejection.metric)}, recall {metric(c.found.recall.metric)}.</p>
          {#each c.warnings as w, j (j)}<p class="text-warning">{w}</p>{/each}
        </div>
      {/each}
    {:else if tab === 'measure'}
      <EvaluateMeasure {data} {look} />
    {:else if tab === 'compare'}
      <div class="flex items-center gap-2">
        Compare with <Select bind:value={second} aria-label="Study to compare with" data-testid="compare-with"><option value="">Select a study</option>{#each evaluate.list.studies.filter((s) => s.id !== record.id && s.status === 'completed') as s (s.id)}<option value={s.id}>{s.id} {s.definition.name}</option>{/each}</Select>
        <Button size="xs" disabled={second === ''} onclick={() => evaluate.compare(second)} data-testid="compare-studies">Compare</Button>
      </div>
      {#if evaluate.comparison}
        {@const c = evaluate.comparison}
        <div class="flex flex-col gap-2" data-testid="study-comparison">
          <p>Based on {c.common} samples with identical images and ground truth in both studies ({c.independent} independent parts). Configuration differences: {c.differs.join(', ') || 'none'}.</p>
          {#each c.warnings as w, i (i)}<p class="text-warning">{w}</p>{/each}
          <Facts columns={['Metric', c.first_name, c.second_name, 'Difference', 'Interval', '']} rows={c.metrics.map((m) => [m.name, metric(m.first, m.unit), metric(m.second, m.unit), metric(m.difference, m.unit), interval(m.interval), m.verdict === 'not_shown' ? 'No difference shown' : words(m.verdict)])} />
          {#if c.outcomes}
            <p>
              By {c.outcomes.of}: {c.outcomes.both_right} correct in both, {c.outcomes.both_wrong} incorrect in both, {c.outcomes.gained.length} correct only in the second, {c.outcomes.lost.length} only in the first{c.outcomes.test
                ? ` (p = ${metric(c.outcomes.test.p_value)}, McNemar)`
                : ''}.
            </p>
            {#if c.outcomes.lost.length > 0}<p class="ov-text">Regressions: <span class="font-mono">{c.outcomes.lost.slice(0, 40).join(', ')}</span></p>{/if}
          {/if}
        </div>
      {/if}
    {:else}
      <label class="ov-row max-w-2xl"><span>Format</span><Select bind:value={format} data-testid="report-format">{#each reports as r (r.id)}<option value={r.id}>{r.title}</option>{/each}</Select></label>
      <label class="ov-row max-w-2xl"><span class="self-start pt-1">Conclusion</span><textarea class="ov-field h-20" bind:value={conclusion} placeholder="Your conclusion. The report itself contains only measured results."></textarea></label>
      <Button class="self-start" size="xs" onclick={() => evaluate.write(format, EXTENSIONS[format] ?? 'txt', conclusion)} data-testid="report-write">Export report…</Button>
      <p class="text-muted-foreground">To create a PDF, print the HTML report.</p>
    {/if}
  {/if}
</div>

<style>
  /* How much of its row a cell is; what is right and what is not are told
     apart by place (the diagonal), the number and the colour. */
  .cell {
    background: color-mix(in oklab, var(--destructive) calc(var(--share) * 45%), var(--field));
  }
  .cell.right {
    background: color-mix(in oklab, var(--success) calc(var(--share) * 35%), var(--field));
  }
  .cell:disabled {
    color: var(--muted-foreground);
  }
  .cell:not(:disabled):hover {
    box-shadow: inset 0 0 0 1.5px var(--foreground);
  }
</style>
