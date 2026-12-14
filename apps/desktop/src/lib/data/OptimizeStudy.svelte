<script lang="ts">
  // What a search tried and what came of it. It shows the trade-off and
  // decides nothing: a person chooses a trial and says why.
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Achieved } from '$lib/bindings/optimization/Achieved';
  import type { Plot } from '$lib/bindings/Plot';
  import type { Trial } from '$lib/bindings/optimization/Trial';
  import { Button } from '$lib/components/ui/button';
  import type { PlotPoint } from '$lib/viewer/plot';
  import PlotView from '$lib/panels/PlotView.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import { placeKey, setting } from '$lib/state/optimize.svelte';
  import Facts from './Facts.svelte';
  import { interval, metric, metricTitle, number, words } from './show';

  let { data, evaluated }: { data: DataModel; evaluated: (study: string) => void } = $props();
  const optimize = $derived(data.optimize);
  const view = $derived(optimize.view!);
  const record = $derived(view.record);
  const definition = $derived(record.definition);
  const analysis = $derived(optimize.analysis);
  const front = $derived(new Set(analysis?.front.map((c) => c.trial) ?? []));
  const first = $derived(definition.objectives[0]!);

  let second = $state('');
  let reason = $state('');
  let final = $state('');
  let more = $state(20);

  const achieved = (a: Achieved | undefined): string => (a === undefined ? '' : a.value === undefined ? '—' : `${number(a.value)}${a.unit ? ` ${a.unit}` : ''}`);
  const title = (a: Achieved | undefined): string =>
    [a?.undefined ?? '', a?.interval ? interval(a.interval) : '', ...(a?.conditions ?? []).map(([name, v]) => `${name}: ${v === null ? '—' : number(v)}`)].filter(Boolean).join('\n');
  const usable = (t: Trial): boolean => t.status === 'completed' && t.violation === 0;

  /** The first objective over the trials; two objectives against each other. */
  const plots = $derived.by<{ plot: Plot; trials: Record<string, number[]> }[]>(() => {
    const done = optimize.trials.filter((t) => t.status === 'completed');
    if (done.length < 2) return [];
    const value = (t: Trial, i: number) => t.objectives[i]?.value ?? null;
    const label = (i: number) => metricTitle(definition.objectives[i]?.metric ?? '');
    const trials: Record<string, number[]> = {};
    const points = (id: string, name: string, of: Trial[], x: (t: Trial) => number | null, y: (t: Trial) => number | null) => {
      const both = of.filter((t) => x(t) !== null && y(t) !== null);
      trials[id] = both.map((t) => t.number);
      return { id, label: name, kind: 'points' as const, side: 'left' as const, x: both.map((t) => x(t)!), y: both.map((t) => y(t)) };
    };
    const over: Plot = {
      title: 'Progress',
      x_axis: { label: 'Trial' },
      y_axis: { label: label(0) },
      series: [points('usable', 'Constraints met', done.filter(usable), (t) => t.number, (t) => value(t, 0)), points('not', 'Constraints violated', done.filter((t) => !usable(t)), (t) => t.number, (t) => value(t, 0))].filter((s) => s.x.length > 0),
    };
    if (definition.objectives.length < 2) return [{ plot: over, trials }];
    const on = done.filter((t) => front.has(t.number));
    const trade: Plot = {
      title: 'Trade-off',
      x_axis: { label: label(0) },
      y_axis: { label: label(1) },
      series: [points('others', 'Other trials', done.filter((t) => !front.has(t.number)), (t) => value(t, 0), (t) => value(t, 1)), points('front', 'Pareto-optimal', on, (t) => value(t, 0), (t) => value(t, 1))].filter((s) => s.x.length > 0),
    };
    return [over, trade].map((plot) => ({ plot, trials }));
  });

  /** The dot of the trial that is looked at. */
  function dotOf(plot: Plot, trials: Record<string, number[]>): PlotPoint | null {
    for (const series of plot.series) {
      const index = trials[series.id]?.indexOf(optimize.trial?.trial.number ?? -1) ?? -1;
      if (index >= 0) return { series: series.id, index };
    }
    return null;
  }

  async function choose(): Promise<void> {
    if (optimize.trial && (await optimize.select(optimize.trial.trial.number, reason.trim()))) reason = '';
  }
  async function judge(): Promise<void> {
    const study = optimize.trial && final ? await optimize.evaluate(optimize.trial.trial.number, final) : null;
    if (study !== null) evaluated(study);
  }
</script>

<div class="flex flex-col gap-3 p-4" data-testid="optimization" data-optimization={record.id} data-status={view.status}>
  <header>
    <h2 class="text-sm font-semibold">{definition.name}</h2>
    <p class="text-muted-foreground">{record.id} · {record.samples} samples of {definition.evaluation.version} · {record.strategy.name} · {record.by.name}, {record.created.slice(0, 16).replace('T', ' ')} · {number(view.state.seconds, 3)} s</p>
    {#each [...record.warnings, ...view.state.notes] as w, i (i)}<p class="text-warning">{w}</p>{/each}
    <div class="mt-1 flex items-center gap-2">
      <progress class="w-48" max={view.of} value={view.done}></progress>
      <span data-testid="optimize-done">{view.done} of {view.of} trials</span>
      {#if view.status === 'running'}<Button size="xs" variant="outline" onclick={() => optimize.halt()} data-testid="optimize-stop">Stop</Button>
      {:else if view.status === 'stopping'}<span class="text-muted-foreground">Stopping after this trial…</span>
      {:else if view.status !== 'ended'}<Button size="xs" disabled={data.busy !== null} onclick={() => optimize.run()} data-testid="optimize-continue">Resume</Button>
      {:else}
        <span class="text-muted-foreground">{view.state.ended === 'exhausted' ? 'All combinations evaluated' : ''}</span>
        <NumberField min={1} class="w-16" bind:value={more} label="Additional trials" /><Button size="xs" variant="outline" disabled={data.busy !== null} onclick={() => optimize.extend(more)}>Add trials</Button>
      {/if}
    </div>
  </header>

  {#if analysis}
    {#each analysis.findings as f, i (i)}<p class={f.level === 'info' ? 'text-muted-foreground' : 'text-warning'}>{f.message}</p>{/each}
  {/if}
  <div class="grid gap-4 xl:grid-cols-2">{#each plots as { plot, trials } (plot.title)}
      <PlotView {plot} chosen={dotOf(plot, trials)} onpoint={(p) => { const trial = trials[p.series]?.[p.index]; if (trial !== undefined) void optimize.look(trial); }} />
    {/each}</div>

  <div class="max-h-96 overflow-auto rounded-lg border">
    <table class="ov-text w-full text-left tabular-nums" data-testid="trials">
      <thead class="sticky top-0 bg-background text-muted-foreground">
        <tr><th class="px-2 font-normal">Trial</th>{#each definition.parameters as p (p.id)}<th class="px-2 font-normal" title={placeKey(p.at)}>{p.id}</th>{/each}{#each definition.objectives as o, i (i)}<th class="px-2 font-normal" title={o.metric}>{metricTitle(o.metric)}</th>{/each}<th></th></tr>
      </thead>
      <tbody>
        {#each optimize.trials as t (t.number)}
          <tr class="cursor-pointer border-t hover:bg-accent {optimize.trial?.trial.number === t.number ? 'bg-chosen' : ''}" {@attach (row) => { if (optimize.trial?.trial.number === t.number) row.scrollIntoView?.({ block: 'nearest' }); }} onclick={() => optimize.look(t.number)} data-testid="trial-{t.number}" data-status={t.status}>
            <td class="px-2"><button class="underline">{t.number}</button>{t.baseline ? ' (baseline)' : ''}</td>
            {#each definition.parameters as p (p.id)}<td class="px-2">{setting(t.settings[p.id])}</td>{/each}
            {#each definition.objectives as _, i (i)}<td class="px-2" title={title(t.objectives[i])}>{achieved(t.objectives[i])}</td>{/each}
            <td class="px-2 text-muted-foreground">{front.has(t.number) ? 'Pareto-optimal' : t.status !== 'completed' ? `${words(t.status)}${t.reason ? `: ${t.reason.message}` : ''}` : t.violation > 0 ? 'Constraint violated' : ''}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if optimize.trials.length < optimize.total}<Button size="xs" variant="ghost" onclick={() => optimize.more()}>More ({optimize.total - optimize.trials.length})</Button>{/if}
  </div>

  {#if optimize.trial}
    {@const t = optimize.trial.trial}
    <section class="flex flex-col gap-2 ov-part" data-testid="trial">
      <h3 class="font-semibold">Trial {t.number}{t.baseline ? ' (baseline)' : ''}</h3>
      <ul>{#each t.requirements as r, i (i)}<li class={r.verdict === 'pass' ? '' : 'text-destructive'}>{r.reason}</li>{/each}</ul>
      {#if optimize.trial.summary}
        <details><summary class="cursor-pointer">All metrics</summary><Facts columns={['Metric', 'Value', 'Interval']} rows={(optimize.trial.summary.levels[0]?.metrics ?? []).map((m) => [m.name, metric(m.value, m.unit), interval(m.interval)])} /></details>
      {/if}
      <div class="flex items-center gap-2">
        Compare per sample with <Select bind:value={second} aria-label="Trial to compare with" data-testid="trial-against"><option value="">Select a trial</option>{#each optimize.trials.filter((o) => o.number !== t.number && o.status === 'completed') as o (o.number)}<option value={String(o.number)}>{o.number}{o.baseline ? ' (baseline)' : ''}</option>{/each}</Select>
        <Button size="xs" variant="outline" disabled={second === ''} onclick={() => optimize.compare(Number(second), t.number)} data-testid="trial-compare">Compare</Button>
      </div>
      {#if optimize.comparison}
        {@const c = optimize.comparison}
        <div data-testid="trial-comparison">
          {#each c.warnings as w, i (i)}<p class="text-warning">{w}</p>{/each}
          <Facts columns={['Metric', c.first_name, c.second_name, 'Difference', 'Interval', '']} rows={c.metrics.map((m) => [m.name, metric(m.first, m.unit), metric(m.second, m.unit), metric(m.difference, m.unit), interval(m.interval), m.verdict === 'not_shown' ? 'No difference shown' : words(m.verdict)])} />
        </div>
      {/if}
      {#if t.status === 'completed' && !t.baseline}
        <form
          class="flex items-center gap-2"
          onsubmit={(e) => {
            e.preventDefault();
            void choose();
          }}
        >
          <input class="ov-field flex-1" bind:value={reason} placeholder="Reason (required)" aria-label="Reason" data-testid="trial-reason" />
          <Button size="xs" type="submit" disabled={reason.trim() === ''} data-testid="trial-choose">Select this configuration</Button>
        </form>
      {/if}
      {#if optimize.chosen?.selection.trial === t.number}
        <div class="flex flex-wrap items-center gap-2" data-testid="trial-chosen">
          {#each optimize.chosen.selection.warnings as w, i (i)}<p class="w-full text-warning">{w}</p>{/each}
          <span>Recorded. The workflow file is unchanged.</span>
          <Button size="xs" variant="outline" onclick={() => optimize.openChosen()} data-testid="trial-open">Open workflow with this configuration…</Button>
        </div>
      {/if}
      <div class="flex items-center gap-2">
        Evaluate on other samples <Select bind:value={final} aria-label="Partition"><option value="">Select a partition</option>{#each data.overview!.header.partitions as p (p.id)}<option value={p.id}>{p.name}{p.locked ? ' (locked)' : ''}</option>{/each}</Select>
        <Button size="xs" variant="outline" disabled={final === '' || data.busy !== null} onclick={judge} data-testid="trial-judge">Evaluate</Button>
      </div>
    </section>
  {/if}

  {#each view.state.selections as s, i (i)}<p>Trial {s.trial}: {s.reason} <span class="text-muted-foreground">{s.by.name}, {s.at.slice(0, 16).replace('T', ' ')}</span></p>{/each}
  {#each view.state.finals as f, i (i)}<p>Trial {f.trial} on {Object.entries(f.partitions).map(([p, n]) => `${n} ${p}`).join(', ')}: study {f.study}{f.seen_before > 0 ? `; ${f.seen_before} were already used in the search` : ''}</p>{/each}
  {#if analysis && analysis.associations.length > 0}
    <details class="ov-part"><summary>Parameter correlation</summary><p class="text-muted-foreground">A search samples promising regions more densely, so correlation here is not evidence of an effect.</p><Facts columns={['Setting', 'Metric', 'Rank correlation', 'Trials']} rows={analysis.associations.map((a) => [a.parameter, a.metric, number(a.correlation, 2), String(a.trials)])} /></details>
  {/if}
  <p class="text-muted-foreground">Ranked by {metricTitle(first.metric)}{definition.objectives.length > 1 ? ' and further objectives' : ''}. Workflows are not changed.</p>
</div>
