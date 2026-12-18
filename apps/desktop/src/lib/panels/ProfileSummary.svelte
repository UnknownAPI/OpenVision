<script lang="ts">
  // Where the time and the memory of a workflow go (docs/performance.md),
  // from runs made for this. Every number is the engine's.
  import type { MemoryUse } from '$lib/bindings/MemoryUse';
  import type { ProfileView } from '$lib/bindings/workbench/ProfileView';
  import { Button } from '$lib/components/ui/button';
  import { formatBytes, formatDuration } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import { stopWork, wasStopped } from '$lib/state/stoppable';

  let { model }: { model: AppModel } = $props();
  let measured = $state.raw<{ view: ProfileView; revision: number } | null>(null);
  let busy = $state(false);
  /** Stop was asked for, and the profile has not ended yet. */
  let stopping = $state(false);
  /** The last profile was stopped: nothing was measured. */
  let stopped = $state(false);

  const p = $derived(measured?.view.profile ?? null);
  const parts = $derived(
    ([['images', p?.memory?.images], ['tensors', p?.memory?.tensors], ['lists and structures', p?.memory?.structures], ['other', p?.memory?.extensions]] as [string, MemoryUse | undefined][]).filter(([, use]) => use !== undefined && use.backing_bytes > 0),
  );

  async function measure(): Promise<void> {
    const revision = model.doc?.revision ?? 0;
    busy = true;
    stopped = false;
    await model.attempt(async () => {
      try {
        measured = { view: await model.backend.profileWorkflow(), revision };
      } catch (error) {
        if (!wasStopped(error)) throw error;
        stopped = true;
      }
    });
    [busy, stopping] = [false, false];
  }
  async function stop(): Promise<void> {
    stopping = true;
    if (!(await model.attempt(async () => void (await stopWork(model, 'workflow.profile'))))) stopping = false;
  }
</script>

<div class="flex flex-wrap items-center gap-2 px-2 pb-1 text-xs">
  <Button size="xs" variant="outline" disabled={busy || !model.doc?.valid || model.running} title="Profiles several runs to identify the slowest nodes" onclick={measure} data-testid="profile-measure">{busy ? 'Measuring…' : 'Profile workflow'}</Button>
  {#if busy}<Button size="xs" variant="ghost" disabled={stopping} title="Stops the profile; nothing is measured" onclick={stop} data-testid="profile-stop">{stopping ? 'Stopping…' : 'Stop'}</Button>{/if}
  {#if stopped && !busy}<span class="text-muted-foreground" data-testid="profile-stopped">Profile stopped. Nothing was measured.</span>{/if}
  <label class="flex items-center gap-1" title="Only changed nodes are computed again. Nodes with side effects always run."><input type="checkbox" bind:checked={model.reuse} data-testid="reuse" />Incremental execution: reuse unchanged results</label>
  {#if measured && p}
    <span data-testid="profile-total">{formatDuration(p.total_ns)}, of which {formatDuration(p.engine_ns)} between the nodes</span>
    {#if measured.revision !== model.doc?.revision}<span class="text-warning">From an earlier revision</span>{/if}
    {#if !measured.view.optimized_build}<span class="text-warning" title="Timings are not representative of production">Not an optimized build</span>{/if}
  {/if}
</div>
{#if measured && p}
  <details class="mx-2 mb-2 ov-part text-xs" open data-testid="profile">
    <summary class="font-semibold">Findings</summary>
    <div class="mt-2 grid gap-6 md:grid-cols-2">
      <div>
        <p class="flex items-center gap-2 text-muted-foreground">
          Highest own time
          {#if measured.view.most_work[0]}
            {@const top = measured.view.most_work[0]}
            <Button
              size="xs"
              variant="ghost"
              class="h-5 px-1 text-2xs"
              title="Ask the assistant why this takes the time it does, and what could make it faster with the same results"
              onclick={() =>
                void model.bench.assistant.explainBottleneck(
                  `A profile of this workflow (revision ${measured!.revision}) measured ${top.path} with ${Math.round(top.share * 100)} % of the own time of the nodes${top.on_critical_path ? ', on the critical path' : ''}; the run took ${formatDuration(p!.total_ns)}.`,
                )}
              data-testid="profile-ask">Ask about the slowest part</Button
            >
          {/if}
        </p>
        {#each measured.view.most_work as s (s.path)}
          <button class="flex h-6 w-full items-center gap-2 rounded-md px-1 text-left hover:bg-accent" title="Show in graph" onclick={() => model.focusNode(s.path.split(/[/[]/)[0] ?? s.path)} data-testid="profile-work-{s.path}">
            <span class="min-w-0 flex-1 truncate font-mono">{s.path}</span><span class="h-1.5 w-24 shrink-0 rounded-full bg-field"><span class="block h-1.5 rounded-full {s.on_critical_path ? 'bg-primary' : 'bg-muted-foreground/50'}" style="width:{s.share * 100}%"></span></span><span class="w-9 text-right tabular-nums">{Math.round(s.share * 100)} %</span>
            <span class="w-40 text-2xs text-muted-foreground">{s.on_critical_path ? 'Extends the run' : 'Slows concurrent nodes'}</span>
          </button>
        {/each}
      </div>
      <div>
        <p class="text-muted-foreground">Critical path: {formatDuration(p.longest_path_ns)}; on more threads at most {p.speedup_limit.toFixed(1)}× faster than one after the other</p>
        <p class="font-mono">{#each p.critical_path as s, i (i)}{i > 0 ? ' → ' : ''}<button class="hover:text-primary hover:underline" title="Show in graph" onclick={() => model.focusNode(s.node)}>{s.node}</button> {formatDuration(s.duration_ns)}{/each}</p>
        <p>{p.parallelism.toFixed(1)} nodes at the same time on average, on {p.threads} thread{p.threads === 1 ? '' : 's'}</p>
        {#if p.memory}
          <p data-testid="profile-memory">Values in memory {formatBytes(p.memory.total.backing_bytes)}{p.memory.total.logical_bytes > p.memory.total.backing_bytes ? ` (${formatBytes(p.memory.total.logical_bytes)} if nothing were shared)` : ''}{parts.length > 0 ? `: ${parts.map(([name, use]) => `${name} ${formatBytes(use!.backing_bytes)}`).join(', ')}` : ''}</p>
          {#if p.memory.unmeasured > 0}<p class="text-muted-foreground">{p.memory.unmeasured} values do not say what they hold.</p>{/if}
        {/if}
        {#each Object.entries(p.copies) as [what, bytes] (what)}<p class="text-muted-foreground">copied {what.replaceAll('_', ' ')}: {formatBytes(bytes ?? 0)}</p>{/each}
        {#each p.not_measured as m (m.what)}<p class="text-muted-foreground">Not measured: {m.what}, {m.reason}</p>{/each}
      </div>
    </div>
  </details>
{/if}
