<script lang="ts">
  // A study: what it is of, what was found, every single result, what
  // thresholds would mean, and how it compares.
  import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
  import type { ResultOrder } from '$lib/bindings/data/ResultOrder';
  import type { ThresholdSubject } from '$lib/bindings/data/ThresholdSubject';
  import { Button } from '$lib/components/ui/button';
  import { RESULTS_A_PAGE } from '$lib/state/evaluate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import PlotView from '$lib/panels/PlotView.svelte';
  import EvaluateMeasure from './EvaluateMeasure.svelte';
  import Facts from './Facts.svelte';
  import ResultView from './ResultView.svelte';
  import { interval, levelPlot, metric, number, scorePlots, thresholdPlot, words } from './show';

  let { data, improve }: { data: DataModel; improve: () => void } = $props();
  const evaluate = $derived(data.evaluate);
  const record = $derived(evaluate.study!.record);
  const all = $derived(evaluate.study!.summary);
  const summary = $derived(evaluate.summary);

  const TABS = [
    { id: 'summary', title: 'What was found' },
    { id: 'results', title: 'Every result' },
    { id: 'thresholds', title: 'Thresholds' },
    { id: 'measure', title: 'Measuring' },
    { id: 'compare', title: 'Compare' },
    { id: 'report', title: 'Report' },
  ] as const;
  let tab = $state<(typeof TABS)[number]['id']>('summary');

  const verdict = { pass: 'text-emerald-600 dark:text-emerald-400', fail: 'text-destructive', insufficient_evidence: 'text-amber-600 dark:text-amber-400', not_applicable: 'text-muted-foreground' };

  // Results ---------------------------------------------------------------
  const KINDS: { is: ResultFilter['is']; text: string }[] = [
    { is: 'false_acceptance', text: 'defective, accepted' },
    { is: 'false_rejection', text: 'good, rejected' },
    { is: 'undecided', text: 'not decided' },
    { is: 'wrong_label', text: 'wrong label' },
    { is: 'missed', text: 'something missed' },
    { is: 'false_finding', text: 'something found that is not there' },
    { is: 'wrong_text', text: 'text read wrongly' },
    { is: 'not_measured', text: 'not measured' },
    { is: 'wrong_decision', text: 'wrong conformity' },
    { is: 'invalid', text: 'run not valid' },
  ];
  const ORDERS: ResultOrder[] = ['sample', 'score', 'duration', 'measurement_error', 'overlap'];
  function only(is: string): void {
    void evaluate.filter(is === '' ? [] : [{ is } as ResultFilter]);
  }
  function cell(expected: string | null, predicted: string | null): void {
    tab = 'results';
    void evaluate.filter([
      { is: 'expected', class: expected },
      { is: 'predicted', class: predicted },
    ]);
  }

  // Thresholds -------------------------------------------------------------
  let on = $state('score');
  let costs = $state(false);
  let acceptance = $state(10);
  let rejection = $state(1);
  let threshold = $state('');
  let reason = $state('');
  const subject = $derived<ThresholdSubject>(on === 'score' ? { on: 'score' } : { on: 'objects', class: on.slice(6) });
  const things = $derived(data.overview!.header.schema.classes.filter((c) => c.role === 'object' || c.role === 'region'));
  async function decide(): Promise<void> {
    const at = Number(threshold);
    if (threshold.trim() !== '' && Number.isFinite(at) && (await evaluate.decide(subject, at, reason.trim()))) reason = '';
  }

  let second = $state('');
  let format = $state('openvision.report.html');
  let conclusion = $state('');
  const EXTENSIONS: Record<string, string> = { 'openvision.report.html': 'html', 'openvision.report.markdown': 'md', 'openvision.report.csv': 'csv', 'openvision.report.json': 'json' };
  const reports = $derived(data.contributions.filter((c) => c.kind === 'report'));
  const names = (o: Record<string, number>) => Object.entries(o).map(([k, n]) => `${n} ${k ? words(k) : 'in no partition'}`).join(', ');
</script>

<div class="flex flex-col gap-3 p-4" data-testid="study" data-study={record.id} data-status={record.status}>
  <header>
    <div class="flex items-center gap-2">
      <h2 class="text-sm font-semibold">{record.definition.name}</h2>
      {#if record.status === 'completed' && record.definition.predictions.from === 'workflow'}<Button class="ml-auto" size="xs" variant="outline" onclick={improve} data-testid="study-improve">Look for better settings…</Button>{/if}
    </div>
    {#if record.definition.objective}<p>{record.definition.objective}</p>{/if}
    <p class="text-muted-foreground">
      {record.id} · {record.samples} samples of {record.definition.version} ({names(record.partitions)}) · {record.by.name}, {record.created.slice(0, 16).replace('T', ' ')} · {number(record.seconds, 3)} s on {record.environment.processor}
    </p>
    {#each record.warnings as w, i (i)}<p class="text-amber-600 dark:text-amber-400">{w}</p>{/each}
    {#if record.status === 'incomplete'}
      <p class="mt-1 flex items-center gap-2">It was not finished; what is done is kept. <Button size="xs" disabled={data.busy !== null} onclick={() => evaluate.run()} data-testid="study-continue">Go on</Button></p>
    {/if}
  </header>

  {#if all && summary}
    <div class="flex items-center border-b" role="tablist" aria-label="Study">
      {#each TABS as t (t.id)}
        <button role="tab" aria-selected={tab === t.id} class="border-b-2 px-3 py-1 {tab === t.id ? 'border-primary' : 'border-transparent text-muted-foreground hover:text-foreground'}" onclick={() => (tab = t.id)} data-testid="study-tab-{t.id}">{t.title}</button>
      {/each}
      {#if all.levels.length > 1}
        <label class="ml-auto">under <select class="ov-select" value={evaluate.level} onchange={(e) => evaluate.choose(Number(e.currentTarget.value))} data-testid="study-level">{#each all.levels as l, i (i)}<option value={i}>{l.name}</option>{/each}</select></label>
      {/if}
    </div>

    {#if tab === 'summary'}
      {#if all.gates.length > 0}
        <ul class="border" data-testid="study-gates">
          {#each all.gates as g, i (i)}
            <li class="flex gap-3 border-b px-2 py-1 last:border-b-0"><span class="w-36 shrink-0 font-medium {verdict[g.verdict]}" data-verdict={g.verdict}>{words(g.verdict)}</span><span>{g.reason}</span></li>
          {/each}
        </ul>
      {/if}
      <p>{names(summary.states)} of {summary.samples} runs; {summary.independent} independent parts.</p>
      {#each Object.entries(summary.problems) as [code, n] (code)}<p class="text-destructive">{words(code)}: {n}</p>{/each}
      <table class="ov-text self-start text-left tabular-nums" data-testid="study-metrics-table">
        <thead class="text-muted-foreground"><tr><th class="px-2 font-normal">what</th><th class="px-2 font-normal">value</th><th class="px-2 font-normal">of</th><th class="px-2 font-normal">interval</th></tr></thead>
        <tbody>
          {#each summary.metrics as m (m.id)}
            <tr class="border-t" title={[m.id, ...(m.notes ?? [])].join('\n')} data-metric={m.id}>
              <td class="px-2">{m.name}</td><td class="px-2">{metric(m.value, m.unit)}</td><td class="px-2">{m.counts ? `${m.counts[0]} / ${m.counts[1]}` : ''}</td><td class="px-2 text-muted-foreground">{interval(m.interval)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {@const confusion = summary.details.confusion}
      {#if confusion}
        {@const columns = [...confusion.classes]}
        <table class="self-start text-left tabular-nums" data-testid="confusion">
          <caption class="text-left">Rows: what it is. Columns: what was said. A number shows its samples.</caption>
          <thead><tr><th></th>{#each columns as c (c)}<th class="px-2 font-normal text-muted-foreground">{data.className(c)}</th>{/each}<th class="px-2 font-normal text-muted-foreground">declined</th><th class="px-2 font-normal text-muted-foreground">not valid</th></tr></thead>
          <tbody>
            {#each confusion.classes as row (row)}
              <tr class="border-t">
                <th class="px-2 font-normal text-muted-foreground">{data.className(row)}</th>
                {#each columns as c (c)}
                  {@const n = confusion.counts[row]?.[c] ?? 0}
                  <td class="px-2"><button class="underline disabled:no-underline disabled:opacity-40" disabled={n === 0} onclick={() => cell(row, c)} data-testid="confusion-{row}-{c}">{n}</button></td>
                {/each}
                <td class="px-2">{confusion.abstained[row] ?? 0}</td><td class="px-2">{confusion.invalid[row] ?? 0}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
      <div class="grid gap-4 xl:grid-cols-2">
        {#if all.levels.length > 1}{#each levelPlot(all.levels) as plot (plot.title)}<PlotView {plot} />{/each}{/if}
        {#each summary.details.scores ? scorePlots(summary.details.scores) : [] as plot (plot.title)}<PlotView {plot} />{/each}
      </div>
      {#if Object.keys(summary.left_out ?? {}).length > 0}<p class="text-muted-foreground">Ground truth this condition made unusable: {names(summary.left_out!)}.</p>{/if}
      <details class="border p-2">
        <summary class="cursor-pointer">With what exactly</summary>
        <Facts columns={['', 'name', 'version', 'checksum']} rows={[record.dataset, ...record.resources].map((r) => [r.kind, r.name, r.version ?? '', r.checksum ?? ''])} />
        <Facts columns={['software', 'version']} rows={Object.entries(record.environment.software)} />
      </details>
    {:else if tab === 'results'}
      <div class="flex flex-wrap items-center gap-2">
        <select class="ov-select" value={evaluate.filters.length === 1 ? evaluate.filters[0]!.is : ''} onchange={(e) => only(e.currentTarget.value)} aria-label="Which results" data-testid="results-filter">
          <option value="">{evaluate.filters.length > 1 ? 'chosen in the table' : 'all results'}</option>
          {#each KINDS as k (k.is)}<option value={k.is}>{k.text}</option>{/each}
        </select>
        <select
          class="ov-select"
          value={evaluate.order}
          onchange={(e) => {
            evaluate.order = e.currentTarget.value as ResultOrder;
            void evaluate.turn(0);
          }}
          aria-label="Order">{#each ORDERS as o (o)}<option value={o}>by {words(o)}</option>{/each}</select
        >
        {#if evaluate.filters.length > 0}<Button size="xs" variant="ghost" onclick={() => evaluate.filter([])}>All</Button>{/if}
        {#if evaluate.page}
          <span data-testid="results-total">{evaluate.page.total} results</span>
          <Button size="xs" variant="ghost" disabled={evaluate.offset === 0} onclick={() => evaluate.turn(evaluate.offset - RESULTS_A_PAGE)}>Back</Button>
          <Button size="xs" variant="ghost" disabled={evaluate.offset + RESULTS_A_PAGE >= evaluate.page.total} onclick={() => evaluate.turn(evaluate.offset + RESULTS_A_PAGE)}>On</Button>
        {/if}
      </div>
      <ResultView {data} />
    {:else if tab === 'thresholds'}
      <div class="flex flex-wrap items-center gap-2">
        <select class="ov-select" bind:value={on} aria-label="Threshold on" data-testid="threshold-on"><option value="score">the score of the image</option>{#each things as c (c.id)}<option value="class:{c.id}">the score of {c.name}</option>{/each}</select>
        <label class="flex items-center gap-1"><input type="checkbox" bind:checked={costs} />with costs</label>
        {#if costs}<label>defective accepted <input type="number" min="0" step="any" class="ov-select w-16" bind:value={acceptance} /></label><label>good rejected <input type="number" min="0" step="any" class="ov-select w-16" bind:value={rejection} /></label>{/if}
        <Button size="xs" onclick={() => evaluate.sweep(subject, costs ? { acceptance, rejection } : null)} data-testid="threshold-sweep">Show</Button>
      </div>
      {#if evaluate.thresholds}
        {@const t = evaluate.thresholds}
        <PlotView plot={thresholdPlot(t)} />
        {#each t.notes as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
        {#if t.cheapest !== undefined}<p data-testid="threshold-cheapest">Cheapest here: <button class="underline" onclick={() => (threshold = String(t.points[t.cheapest!]!.threshold))}>{number(t.points[t.cheapest]!.threshold)}</button>, {metric(t.points[t.cheapest]!.cost)} per part.</p>{/if}
        <form
          class="flex flex-wrap items-center gap-2"
          onsubmit={(e) => {
            e.preventDefault();
            void decide();
          }}
        >
          <input class="ov-select w-24" bind:value={threshold} placeholder="threshold" aria-label="Threshold" data-testid="threshold-value" />
          <input class="ov-select flex-1" bind:value={reason} placeholder="why this one" aria-label="Reason" data-testid="threshold-reason" />
          <Button size="xs" type="submit" disabled={threshold.trim() === '' || reason.trim() === ''} data-testid="threshold-choose">Record the choice</Button>
        </form>
        <p class="text-muted-foreground">The choice is written down with what it was made on. The workflow stays as it is.</p>
      {/if}
      {#each evaluate.study!.choices as c, i (i)}
        <div class="border p-2" data-testid="threshold-choice">
          <p>{number(c.request.threshold)}: {c.request.reason} <span class="text-muted-foreground">{c.by.name}, {c.at.slice(0, 16).replace('T', ' ')}, on {names(c.partitions)}</span></p>
          <p>Defective accepted {metric(c.found.false_acceptance.metric)}, good rejected {metric(c.found.false_rejection.metric)}, recall {metric(c.found.recall.metric)}.</p>
          {#each c.warnings as w, j (j)}<p class="text-amber-600 dark:text-amber-400">{w}</p>{/each}
        </div>
      {/each}
    {:else if tab === 'measure'}
      <EvaluateMeasure {data} />
    {:else if tab === 'compare'}
      <div class="flex items-center gap-2">
        with <select class="ov-select" bind:value={second} aria-label="The other study" data-testid="compare-with"><option value="">…</option>{#each evaluate.list.studies.filter((s) => s.id !== record.id && s.status === 'completed') as s (s.id)}<option value={s.id}>{s.id} {s.definition.name}</option>{/each}</select>
        <Button size="xs" disabled={second === ''} onclick={() => evaluate.compare(second)} data-testid="compare-studies">Compare</Button>
      </div>
      {#if evaluate.comparison}
        {@const c = evaluate.comparison}
        <div class="flex flex-col gap-2" data-testid="study-comparison">
          <p>On the {c.common} samples both have with the same images and ground truth ({c.independent} independent parts). Different: {c.differs.join(', ') || 'nothing'}.</p>
          {#each c.warnings as w, i (i)}<p class="text-amber-600 dark:text-amber-400">{w}</p>{/each}
          <Facts columns={['what', c.first_name, c.second_name, 'difference', 'interval', '']} rows={c.metrics.map((m) => [m.name, metric(m.first, m.unit), metric(m.second, m.unit), metric(m.difference, m.unit), interval(m.interval), m.verdict === 'not_shown' ? 'no difference shown' : words(m.verdict)])} />
          {#if c.outcomes}
            <p>
              By {c.outcomes.of}: {c.outcomes.both_right} right in both, {c.outcomes.both_wrong} wrong in both, {c.outcomes.gained.length} only right in the second, {c.outcomes.lost.length} only in the first{c.outcomes.test
                ? ` (p = ${metric(c.outcomes.test.p_value)}, McNemar)`
                : ''}.
            </p>
            {#if c.outcomes.lost.length > 0}<p class="ov-text">No longer right: <span class="font-mono">{c.outcomes.lost.slice(0, 40).join(', ')}</span></p>{/if}
          {/if}
        </div>
      {/if}
    {:else}
      <label class="flex items-center gap-2"><span class="w-24">As</span><select class="ov-select" bind:value={format} data-testid="report-format">{#each reports as r (r.id)}<option value={r.id}>{r.title}</option>{/each}</select></label>
      <label class="flex items-start gap-2"><span class="w-24">Conclusion</span><textarea class="ov-select h-20 flex-1" bind:value={conclusion} placeholder="Yours: the report only says what was found."></textarea></label>
      <Button class="self-start" size="xs" onclick={() => evaluate.write(format, EXTENSIONS[format] ?? 'txt', conclusion)} data-testid="report-write">Write the report…</Button>
      <p class="text-muted-foreground">For a PDF, print the HTML report.</p>
    {/if}
  {/if}
</div>
