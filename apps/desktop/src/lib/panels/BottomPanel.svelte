<script lang="ts">
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import Info from '@lucide/svelte/icons/info';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import type { Diagnostic } from '$lib/bindings/Diagnostic';
  import { panels } from '$lib/extensibility/registry';
  import { formatDuration } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import DatasetPanel from './DatasetPanel.svelte';
  import DebugPanel from './DebugPanel.svelte';
  import ExperimentPanel from './ExperimentPanel.svelte';
  import ProfileSummary from './ProfileSummary.svelte';
  import ResourcesPanel from './ResourcesPanel.svelte';
  import type { NodeId } from '$lib/bindings/NodeId';
  import type { NodeReport } from '$lib/bindings/NodeReport';
  import { allPaths, runTitle, traceRows, type RunStep, type TraceRow } from '$lib/graph/trace';
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const report = $derived(model.run?.report ?? null);
  const contributed = panels.entries().filter(([, panel]) => panel.area === 'bottom');
  const tabs = $derived([
    { id: 'problems', title: 'Problems' },
    { id: 'results', title: 'Results' },
    { id: 'timings', title: 'Timings' },
    { id: 'debug', title: 'Debug' },
    { id: 'dataset', title: 'Dataset' },
    { id: 'resources', title: 'Resources' },
    // There while one is looked at.
    ...(model.experiment.view || model.experiment.older ? [{ id: 'experiment', title: model.experiment.older ? 'Experiments' : 'Experiment' }] : []),
    ...contributed.map(([id, panel]) => ({ id, title: panel.title })),
  ]);

  interface Problem {
    source: 'validation' | 'run' | 'operation';
    diagnostic: Diagnostic;
    /** For a node that failed inside a subgraph: where, in the run. */
    failed?: { steps: RunStep[]; node: NodeId; where: string } | null;
  }

  /**
   * Follows a failed node down to the innermost node that failed: the
   * runs to go through and the node there. `null` if it failed itself.
   */
  function failedSteps(top: NodeReport): { steps: RunStep[]; node: NodeId; where: string } | null {
    const steps: RunStep[] = [];
    let node = top;
    let where = top.node;
    for (;;) {
      const index = (node.nested ?? []).findIndex((run) => run.status !== 'completed' && run.nodes.some((inner) => inner.status === 'failed'));
      if (index < 0) break;
      const run = node.nested[index]!;
      const inner = run.nodes.find((candidate) => candidate.status === 'failed')!;
      steps.push({ node: node.node, index });
      where += ` › ${runTitle(run)} › ${inner.node}`;
      node = inner;
    }
    return steps.length === 0 ? null : { steps, node: node.node, where };
  }

  /** Validation problems, then those of the last run, then of the last failed operation. */
  const problems = $derived.by<Problem[]>(() => {
    const list: Problem[] = model.diagnostics.map((diagnostic) => ({ source: 'validation', diagnostic }));
    for (const diagnostic of report?.diagnostics ?? []) list.push({ source: 'run', diagnostic });
    for (const node of report?.nodes ?? []) {
      if (node.error) {
        list.push({
          source: 'run',
          failed: failedSteps(node),
          diagnostic: {
            severity: 'error',
            code: node.error.code ?? `node-${node.error.kind}`.replaceAll('_', '-'),
            message: node.error.message,
            location: { subgraph: null, node: node.node, port: null, interface: null, variable: null, span: null },
          },
        });
      }
    }
    if (model.error && model.error.diagnostics.length === 0) {
      list.push({
        source: 'operation',
        diagnostic: {
          severity: 'error',
          code: model.error.kind.replaceAll('_', '-'),
          message: model.error.message,
          location: { subgraph: null, node: null, port: null, interface: null, variable: null, span: null },
        },
      });
    }
    return list;
  });

  /** The rows of the trace that are open. */
  let expanded = $state.raw<ReadonlySet<string>>(new Set());
  const rows = $derived(traceRows(report, expanded));
  // The time that is looked at: all of the run, or what one row took.
  let near = $state<string | null>(null);
  const nearRow = $derived(rows.find((row) => row.path === near) ?? null);
  const from = $derived(nearRow?.startedNs ?? 0);
  const long = $derived(Math.max(1, nearRow?.inclusiveNs ?? report?.total_duration_ns ?? 1));
  /** Where a time lies in the part of the run that is looked at, as a share of it. */
  const at = (ns: number) => Math.min(1, Math.max(0, (ns - from) / long));
  const slowest = $derived(rows.reduce((most, row) => (row.kind === 'node' ? Math.max(most, row.exclusiveNs) : most), 1));
  /** The row of the run the canvas shows. */
  const shownPath = $derived.by(() => {
    if (!model.nestedRun) return null;
    const steps = model.shownRun;
    return rows.find((row) => row.kind === 'run' && row.steps.length === steps.length && row.steps.every((s, i) => s.node === steps[i]?.node && s.index === steps[i]?.index))?.path ?? null;
  });

  /** What the types of the nodes are called. */
  const names = $derived(new Map([...(model.catalog?.nodes ?? []).map((n) => n.definition), ...(model.catalog?.operations ?? []).map((o) => ({ id: o.id, display_name: o.display_name }))].map((d) => [d.id, d.display_name])));

  function toggle(path: string) {
    const next = new Set(expanded);
    if (!next.delete(path)) next.add(path);
    expanded = next;
  }

  /** Shows on the canvas what a row is about: the run, or the node in its run. */
  function showRow(row: TraceRow) {
    model.showRun(row.steps, row.node);
  }

  function locate(diagnostic: Diagnostic): string {
    const { subgraph, node, port, interface: iface, variable } = diagnostic.location;
    const where = node ? (port ? `${node}.${port}` : node) : variable ? `variable ${variable}` : (iface ?? '');
    if (!subgraph) return where;
    return where ? `${subgraph} › ${where}` : subgraph;
  }

  function showOutput(id: string) {
    const source = model.doc?.workflow.outputs[id]?.source;
    if (!source) return;
    model.focusIn(null, source.node);
    const output = model.run?.node_outputs[source.node]?.find((o) => o.port === source.port);
    if (output?.image) model.showImage({ node: source.node, port: source.port });
  }
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="bottom-panel">
  <div class="flex shrink-0 items-center gap-2 p-2">
    <div class="ov-pick min-w-0 overflow-x-auto" role="tablist">
    {#each tabs as tab (tab.id)}
      <button
        role="tab"
        aria-selected={model.bottomTab === tab.id}
        data-testid="tab-{tab.id}"
        onclick={() => (model.bottomTab = tab.id)}
      >
        {tab.title}{tab.id === 'problems' && problems.length > 0 ? ` (${problems.length})` : ''}
      </button>
    {/each}
    </div>
    {#if model.runIsStale}
      <span class="min-w-0 truncate text-2xs text-warning">Results are out of date. Run again.</span>
    {/if}
    <Button class="ml-auto" variant="ghost" size="icon-sm" title="Close panel" aria-label="Close panel" onclick={() => (model.shell.lower = false)}><X /></Button>
  </div>

  {#if model.bottomTab === 'experiment'}
  <div class="min-h-0 flex-1" role="tabpanel"><ExperimentPanel {model} /></div>
  {:else if model.bottomTab === 'problems'}
  <div class="ov-text min-h-0 flex-1 overflow-auto" role="tabpanel" use:scrolled={[model.memory, 'problems']} data-testid="problems">
    {#each problems as problem, index (index)}
      {@const d = problem.diagnostic}
      {@const explained = model.bench.learn.explains(d.code)}
      <div class="flex items-start border-b hover:bg-accent">
      <button
        class="flex min-w-0 flex-1 items-start gap-2 py-1 pl-3 text-left"
        data-testid="problem"
        onclick={() => {
          if (problem.failed) model.showRun(problem.failed.steps, problem.failed.node);
          else if (d.location.node || d.location.subgraph) model.focusIn(d.location.subgraph ?? null, d.location.node);
        }}
      >
        {#if d.severity === 'error'}
          <CircleAlert class="mt-px size-3.5 shrink-0 text-destructive" />
        {:else if d.severity === 'warning'}
          <TriangleAlert class="mt-px size-3.5 shrink-0 text-warning" />
        {:else}
          <Info class="mt-px size-3.5 shrink-0 text-muted-foreground" />
        {/if}
        <span class="min-w-0 flex-1 text-xs">{d.message}</span>
        <span class="shrink-0 font-mono text-2xs text-muted-foreground" data-testid="problem-location">{problem.failed?.where ?? locate(d)}</span>
        <span class="w-14 shrink-0 text-right text-2xs text-muted-foreground">{problem.source}</span>
        {#if !explained}<span class="shrink-0 pr-3 font-mono text-2xs text-muted-foreground">{d.code}</span>{/if}
      </button>
      {#if explained}<button class="shrink-0 py-1 pr-3 pl-2 font-mono text-2xs text-primary hover:underline" title="{explained.title}. Click for causes and solutions." onclick={() => model.bench.learn.open(explained.id)} data-testid="explain-{d.code}">{d.code}</button>{/if}
      </div>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">No problems. The workflow is valid.</div>
    {/each}
  </div>

  {:else if model.bottomTab === 'results'}
  <div class="ov-text min-h-0 flex-1 overflow-auto" role="tabpanel" use:scrolled={[model.memory, 'results']} data-testid="results">
    {#if report}
      <div class="flex items-center gap-2 border-b px-3 py-1 text-xs">
        <span>Run</span>
        <span class="font-semibold" class:text-success={report.status === 'completed'} class:text-destructive={report.status !== 'completed'}>
          {report.status}
        </span>
        <span class="text-muted-foreground">in {formatDuration(report.total_duration_ns)}</span>
      </div>
      {#if report.status !== 'completed'}
        {@const why = problems.find((problem) => problem.source === 'run')}
        {#if why}
          <button class="block w-full px-3 py-1.5 text-left text-xs text-destructive hover:bg-accent" title="Show in Problems" onclick={() => (model.bottomTab = 'problems')} data-testid="run-why">
            {why.diagnostic.message} <span class="font-mono text-2xs opacity-70">[{why.diagnostic.code}]</span>
          </button>
        {/if}
      {/if}
      <table class="w-full text-xs">
        <thead class="text-left text-2xs text-muted-foreground">
          <tr class="border-b">
            <th class="px-3 py-1 font-medium">Output</th>
            <th class="px-3 py-1 font-medium">Value</th>
            <th class="px-3 py-1 font-medium">Unit</th>
            <th class="px-3 py-1 font-medium">Validity</th>
          </tr>
        </thead>
        <tbody>
          {#each Object.entries(report.outputs) as [id, published] (id)}
            {#if published}
              <tr class="cursor-pointer border-b hover:bg-accent" data-testid="result-{id}" onclick={() => showOutput(id)}>
                <td class="px-3 py-1 font-mono">{id}</td>
                <td class="px-3 py-1 font-mono">
                  {#if published.value === null}—{:else}<ValueView value={published.value} types={model.types} />{/if}
                </td>
                <td class="px-3 py-1 text-muted-foreground">{published.unit ?? ''}</td>
                <td class="px-3 py-1">
                  {#if published.validity.state === 'valid'}
                    <span class="text-success">valid</span>
                  {:else}
                    <span class="text-destructive" title="No valid value: the inspection failed">
                      invalid — {published.validity.reason}
                    </span>
                  {/if}
                </td>
              </tr>
            {/if}
          {:else}
            <tr><td colspan="4" class="p-3 text-muted-foreground">The workflow publishes no outputs.</td></tr>
          {/each}
        </tbody>
      </table>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">Run the workflow (F5) to see its published outputs.</div>
    {/if}
  </div>

  {:else if model.bottomTab === 'timings'}
  <div class="ov-text min-h-0 flex-1 overflow-auto" role="tabpanel" use:scrolled={[model.memory, 'timings']} data-testid="timings">
    <ProfileSummary {model} />
    {#if report}
      <div class="flex items-center gap-2 px-2 py-1 text-2xs text-muted-foreground">
        <Button variant="ghost" size="xs" data-testid="trace-expand" onclick={() => (expanded = allPaths(report))}>Expand all</Button>
        <Button variant="ghost" size="xs" data-testid="trace-collapse" onclick={() => (expanded = new Set())}>Collapse all</Button>
        <span>
          <span title="Solid bars: the node is at work. Thin bars: it waits for a thread or for its turn.">Time includes subgraphs, Own does not.</span>
          {#if report.trace_truncated}<span class="text-warning" data-testid="trace-truncated">Trace truncated: some subgraph runs are only counted.</span>{/if}
        </span>
      </div>
      <table class="w-full table-fixed text-xs">
        <thead class="text-left text-2xs text-muted-foreground">
          <tr class="border-b">
            <th class="w-[16%] px-3 py-1 font-medium">Node or run</th>
            <th class="w-[14%] px-3 py-1 font-medium">Type</th>
            <th class="px-3 py-1 font-medium">Status</th>
            <th class="px-3 py-1 w-20 text-right font-medium">Time</th>
            <th class="px-3 py-1 w-20 text-right font-medium">Own</th>
            <th class="w-[36%] px-3 py-1 font-medium">
              <span class="flex justify-between font-normal tabular-nums" data-testid="timeline-axis">
                <span>{nearRow ? formatDuration(from) : '0'}</span>
                {#if nearRow}<button class="rounded-md bg-chosen px-1.5 text-foreground" onclick={() => (near = null)} data-testid="timeline-all">{nearRow.title} only: show the whole run</button>{/if}
                <span>{formatDuration(from + long)}</span>
              </span>
            </th>
          </tr>
        </thead>
        <tbody>
          {#each rows as row (row.path)}
            <tr
              class="cursor-pointer hover:bg-accent"
              class:bg-chosen={row.kind === 'run' && shownPath === row.path}
              data-testid="{row.depth === 0 ? 'timing' : 'trace'}-{row.path}"
              onclick={() => showRow(row)}
            >
              <td class="truncate px-3 py-1 font-mono" title={row.title} style="padding-left:{0.5 + row.depth * 0.9}rem">
                {#if row.expandable}
                  <button
                    class="mr-1 inline-block w-3 text-muted-foreground hover:text-foreground"
                    title={row.expanded ? 'Collapse subgraph runs' : 'Expand subgraph runs'}
                    data-testid="toggle-{row.path}"
                    onclick={(event) => {
                      event.stopPropagation();
                      toggle(row.path);
                    }}>{row.expanded ? '▾' : '▸'}</button>
                {:else}<span class="mr-1 inline-block w-3"></span>{/if}
                <span class:italic={row.kind === 'run'}>{row.title}</span>
                {#if row.omitted > 0}
                  <span class="text-2xs text-muted-foreground" title="Completed subgraph runs omitted from the report">+{row.omitted} not listed</span>
                {/if}
              </td>
              <td class="truncate px-3 py-1 text-muted-foreground {names.has(row.detail) ? '' : 'font-mono'}" title={row.detail}>{names.get(row.detail) ?? row.detail}</td>
              <td class="truncate px-3 py-1" title={row.outputs.map(([port, text]) => `${port} = ${text}`).join('\n') || undefined} class:text-success={row.status === 'ok' || row.status === 'completed'} class:text-destructive={row.status === 'failed' || row.status === 'cancelled'}>
                {row.status}
                {#if row.reuse}<span class="ml-1 text-2xs text-muted-foreground" title={row.reuse.why} data-testid="reuse-{row.path}" data-again={row.reuse.again}>{row.reuse.again ? 'used again' : `computed: ${row.reuse.why}`}</span>{/if}
                {#if row.error}<span class="ml-1 text-destructive" title={row.error.message}>[{row.error.kind}]</span>{/if}
                {#if row.outputs.length > 0}
                  <span class="ml-1 font-mono text-2xs text-muted-foreground">{row.outputs.map(([port, text]) => `${port} = ${text}`).join(', ')}</span>
                {/if}
              </td>
              <td class="px-3 py-1 text-right font-mono whitespace-nowrap">{row.status === 'skipped' ? '—' : formatDuration(row.inclusiveNs)}</td>
              <td class="px-3 py-1 text-right font-mono whitespace-nowrap text-muted-foreground">{row.status === 'skipped' ? '' : formatDuration(row.exclusiveNs)}</td>
              <td class="px-3 py-1">
                {#if row.status !== 'skipped'}
                  {@const [ready, start, end] = [at(row.readyNs), at(row.startedNs), at(row.startedNs + row.inclusiveNs)]}
                  <button
                    class="relative block h-4 w-full overflow-hidden rounded-md bg-field hover:bg-accent"
                    title={[
                      `from ${formatDuration(row.startedNs)} to ${formatDuration(row.startedNs + row.inclusiveNs)}`,
                      ...(row.startedNs > row.readyNs ? [`waited ${formatDuration(row.startedNs - row.readyNs)} for a thread or for its turn`] : []),
                      ...(row.thread === null ? [] : [`thread ${row.thread}`]),
                      near === row.path ? 'Click to see the whole run' : 'Click to show this period only',
                    ].join('\n')}
                    aria-label="When {row.title} ran"
                    aria-pressed={near === row.path}
                    onclick={(event) => {
                      event.stopPropagation();
                      near = near === row.path ? null : row.path;
                    }}
                    data-testid="when-{row.path}"
                  >
                    <span class="absolute top-1.5 h-1 bg-muted-foreground/35" style="left:{ready * 100}%;width:{Math.max(0, start - ready) * 100}%"></span>
                    <!-- Never too thin to be seen; the numbers beside it are exact. -->
                    <span class="absolute inset-y-0.5 min-w-0.5 rounded-sm {row.status === 'failed' ? 'bg-destructive' : 'bg-primary'}" style="left:{Math.min(99.5, start * 100)}%;width:{Math.max(0, end - start) * 100}%;opacity:{row.kind === 'run' ? 0.3 : 0.4 + 0.6 * (row.exclusiveNs / slowest)}"></span>
                  </button>
                {/if}
              </td>
            </tr>
          {/each}
          <tr>
            <td class="px-3 py-1 text-muted-foreground" colspan="3">Total, including engine overhead</td>
            <td class="px-3 py-1 text-right font-mono whitespace-nowrap">{formatDuration(report.total_duration_ns)}</td>
            <td></td>
            <td></td>
          </tr>
        </tbody>
      </table>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">Run the workflow (F5) to see per-node execution times.</div>
    {/if}
  </div>

  {:else if model.bottomTab === 'debug'}
  <div class="min-h-0 flex-1 overflow-hidden" role="tabpanel"><DebugPanel {model} /></div>

  {:else if model.bottomTab === 'dataset'}
  <div class="min-h-0 flex-1 overflow-hidden" role="tabpanel"><DatasetPanel {model} /></div>
  {:else if model.bottomTab === 'resources'}
  <div class="min-h-0 flex-1 overflow-hidden" role="tabpanel"><ResourcesPanel {model} /></div>

  {:else}
    {#each contributed as [id, panel] (id)}
      {@const Panel = panel.component}
      {#if model.bottomTab === id}
        <div class="min-h-0 flex-1 overflow-auto" role="tabpanel"><Panel /></div>
      {/if}
    {/each}
  {/if}
</section>
