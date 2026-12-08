<script lang="ts">
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import Info from '@lucide/svelte/icons/info';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import type { Diagnostic } from '$lib/bindings/Diagnostic';
  import { panels } from '$lib/extensibility/registry';
  import { formatDuration } from '$lib/format';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const report = $derived(model.run?.report ?? null);
  const contributed = panels.entries().filter(([, panel]) => panel.area === 'bottom');
  const tabs = $derived([
    { id: 'problems', title: 'Problems' },
    { id: 'results', title: 'Results' },
    { id: 'timings', title: 'Timings' },
    ...contributed.map(([id, panel]) => ({ id, title: panel.title })),
  ]);

  interface Problem {
    source: 'validation' | 'run' | 'operation';
    diagnostic: Diagnostic;
  }

  /** Validation problems, then those of the last run, then of the last failed operation. */
  const problems = $derived.by<Problem[]>(() => {
    const list: Problem[] = model.diagnostics.map((diagnostic) => ({ source: 'validation', diagnostic }));
    for (const diagnostic of report?.diagnostics ?? []) list.push({ source: 'run', diagnostic });
    for (const node of report?.nodes ?? []) {
      if (node.error) {
        list.push({
          source: 'run',
          diagnostic: {
            severity: 'error',
            code: `node-${node.error.kind}`.replaceAll('_', '-'),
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

  const slowest = $derived(Math.max(1, ...(report?.nodes ?? []).map((node) => node.duration_ns)));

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
    if (output?.image) model.imageSelection = { node: source.node, port: source.port };
  }
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="bottom-panel">
  <div class="flex h-7 shrink-0 items-stretch border-b bg-muted" role="tablist">
    {#each tabs as tab (tab.id)}
      <button
        class={[
          'border-b-2 px-3 text-xs hover:text-foreground',
          model.bottomTab === tab.id ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground',
        ]}
        role="tab"
        aria-selected={model.bottomTab === tab.id}
        data-testid="tab-{tab.id}"
        onclick={() => (model.bottomTab = tab.id)}
      >
        {tab.title}{tab.id === 'problems' && problems.length > 0 ? ` (${problems.length})` : ''}
      </button>
    {/each}
    {#if model.runIsStale}
      <span class="ml-auto self-center px-2 text-[10px] text-warning">Results are from an earlier revision — run again</span>
    {/if}
  </div>

  {#if model.bottomTab === 'problems'}
  <div class="ov-text min-h-0 flex-1 overflow-auto" role="tabpanel" data-testid="problems">
    {#each problems as problem, index (index)}
      {@const d = problem.diagnostic}
      <button
        class="flex w-full items-start gap-2 border-b px-2 py-1 text-left hover:bg-accent"
        data-testid="problem"
        onclick={() => {
          if (d.location.node || d.location.subgraph) model.focusIn(d.location.subgraph ?? null, d.location.node);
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
        <span class="shrink-0 font-mono text-[10px] text-muted-foreground">{locate(d)}</span>
        <span class="shrink-0 font-mono text-[10px] text-muted-foreground">{d.code}</span>
        <span class="w-14 shrink-0 text-right text-[10px] text-muted-foreground">{problem.source}</span>
      </button>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">No problems. The workflow is valid.</div>
    {/each}
  </div>

  {:else if model.bottomTab === 'results'}
  <div class="ov-text min-h-0 flex-1 overflow-auto" role="tabpanel" data-testid="results">
    {#if report}
      <div class="flex items-center gap-2 border-b px-2 py-1 text-xs">
        <span>Run</span>
        <span class="font-semibold" class:text-success={report.status === 'completed'} class:text-destructive={report.status !== 'completed'}>
          {report.status}
        </span>
        <span class="text-muted-foreground">in {formatDuration(report.total_duration_ns)}</span>
      </div>
      <table class="w-full text-xs">
        <thead class="text-left text-[10px] text-muted-foreground">
          <tr class="border-b">
            <th class="px-2 py-1 font-medium">Output</th>
            <th class="px-2 py-1 font-medium">Value</th>
            <th class="px-2 py-1 font-medium">Unit</th>
            <th class="px-2 py-1 font-medium">Validity</th>
          </tr>
        </thead>
        <tbody>
          {#each Object.entries(report.outputs) as [id, published] (id)}
            {#if published}
              <tr class="cursor-pointer border-b hover:bg-accent" data-testid="result-{id}" onclick={() => showOutput(id)}>
                <td class="px-2 py-1 font-mono">{id}</td>
                <td class="px-2 py-1 font-mono">
                  {#if published.value === null}—{:else}<ValueView value={published.value} types={model.types} />{/if}
                </td>
                <td class="px-2 py-1 text-muted-foreground">{published.unit ?? ''}</td>
                <td class="px-2 py-1">
                  {#if published.validity.state === 'valid'}
                    <span class="text-success">valid</span>
                  {:else}
                    <span class="text-destructive" title="No trustworthy value: the inspection itself failed">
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
  <div class="ov-text min-h-0 flex-1 overflow-auto" role="tabpanel" data-testid="timings">
    {#if report}
      <table class="w-full text-xs">
        <thead class="text-left text-[10px] text-muted-foreground">
          <tr class="border-b">
            <th class="px-2 py-1 font-medium">#</th>
            <th class="px-2 py-1 font-medium">Node</th>
            <th class="px-2 py-1 font-medium">Type</th>
            <th class="px-2 py-1 font-medium">Status</th>
            <th class="px-2 py-1 text-right font-medium">Time</th>
            <th class="w-1/3 px-2 py-1 font-medium"></th>
          </tr>
        </thead>
        <tbody>
          {#each report.nodes as node, index (node.node)}
            <tr class="cursor-pointer border-b hover:bg-accent" data-testid="timing-{node.node}" onclick={() => model.focusIn(null, node.node)}>
              <td class="px-2 py-1 text-muted-foreground">{index + 1}</td>
              <td class="px-2 py-1 font-mono">{node.node}</td>
              <td class="px-2 py-1 font-mono text-muted-foreground">{node.node_type}</td>
              <td class="px-2 py-1" class:text-success={node.status === 'ok'} class:text-destructive={node.status === 'failed'}>{node.status}</td>
              <td class="px-2 py-1 text-right font-mono">{node.status === 'skipped' ? '—' : formatDuration(node.duration_ns)}</td>
              <td class="px-2 py-1">
                <div class="h-1.5 bg-primary/70" style="width:{(node.duration_ns / slowest) * 100}%"></div>
              </td>
            </tr>
          {/each}
          <tr>
            <td></td>
            <td class="px-2 py-1 text-muted-foreground" colspan="3">Total, including engine overhead</td>
            <td class="px-2 py-1 text-right font-mono">{formatDuration(report.total_duration_ns)}</td>
            <td></td>
          </tr>
        </tbody>
      </table>
    {:else}
      <div class="p-3 text-xs text-muted-foreground">Run the workflow (F5) to see per-node execution times.</div>
    {/if}
  </div>

  {:else}
    {#each contributed as [id, panel] (id)}
      {@const Panel = panel.component}
      {#if model.bottomTab === id}
        <div class="min-h-0 flex-1 overflow-auto" role="tabpanel"><Panel /></div>
      {/if}
    {/each}
  {/if}
</section>
