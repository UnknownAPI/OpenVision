<script lang="ts">
  // Where the time and the memory of a workflow go (docs/performance.md),
  // from runs made for this. Every number is the engine's.
  import type { MemoryUse } from '$lib/bindings/MemoryUse';
  import type { ProfileView } from '$lib/bindings/workbench/ProfileView';
  import { Button } from '$lib/components/ui/button';
  import { formatBytes, formatDuration } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
  let measured = $state.raw<{ view: ProfileView; revision: number } | null>(null);
  let busy = $state(false);

  const p = $derived(measured?.view.profile ?? null);
  const parts = $derived(
    ([['images', p?.memory?.images], ['tensors', p?.memory?.tensors], ['lists and structures', p?.memory?.structures], ['other', p?.memory?.extensions]] as [string, MemoryUse | undefined][]).filter(([, use]) => use !== undefined && use.backing_bytes > 0),
  );

  async function measure(): Promise<void> {
    const revision = model.doc?.revision ?? 0;
    busy = true;
    await model.attempt(async () => {
      measured = { view: await model.backend.profileWorkflow(), revision };
    });
    busy = false;
  }
</script>

<div class="flex flex-wrap items-center gap-2 px-2 pb-1 text-xs">
  <Button size="xs" variant="outline" disabled={busy || !model.doc?.valid || model.running} title="Runs the workflow a few times and shows what makes it slow" onclick={measure} data-testid="profile-measure">{busy ? 'Measuring…' : 'Where does the time go?'}</Button>
  <label class="flex items-center gap-1" title="A run computes only what changed since an earlier one. Nodes with effects always run."><input type="checkbox" class="accent-primary" bind:checked={model.reuse} data-testid="reuse" />runs use unchanged results again</label>
  {#if measured && p}
    <span data-testid="profile-total">{formatDuration(p.total_ns)}, of which {formatDuration(p.engine_ns)} between the nodes</span>
    {#if measured.revision !== model.doc?.revision}<span class="text-warning">of an earlier revision</span>{/if}
    {#if !measured.view.optimized_build}<span class="text-warning" title="Times say nothing about production">not an optimized build</span>{/if}
  {/if}
</div>
{#if measured && p}
  <details class="mx-2 mb-2 ov-part text-xs" open data-testid="profile">
    <summary class="font-semibold">What it showed</summary>
    <div class="mt-2 grid gap-6 md:grid-cols-2">
      <div>
        <p class="text-muted-foreground">Most work of its own</p>
        {#each measured.view.most_work as s (s.path)}
          <button class="flex h-6 w-full items-center gap-2 rounded-md px-1 text-left hover:bg-accent" title="Show it in the graph" onclick={() => model.focusNode(s.path.split(/[/[]/)[0] ?? s.path)} data-testid="profile-work-{s.path}">
            <span class="min-w-0 flex-1 truncate font-mono">{s.path}</span><span class="h-1.5 w-24 shrink-0 rounded-full bg-field"><span class="block h-1.5 rounded-full {s.on_critical_path ? 'bg-primary' : 'bg-muted-foreground/50'}" style="width:{s.share * 100}%"></span></span><span class="w-9 text-right tabular-nums">{Math.round(s.share * 100)} %</span>
            <span class="w-40 text-[11px] text-muted-foreground">{s.on_critical_path ? 'makes the run longer' : 'others take longer meanwhile'}</span>
          </button>
        {/each}
      </div>
      <div>
        <p class="text-muted-foreground">The longest way through: {formatDuration(p.longest_path_ns)}; on more threads at most {p.speedup_limit.toFixed(1)}× faster than one after the other</p>
        <p class="font-mono">{#each p.critical_path as s, i (i)}{i > 0 ? ' → ' : ''}<button class="hover:text-primary hover:underline" title="Show it in the graph" onclick={() => model.focusNode(s.node)}>{s.node}</button> {formatDuration(s.duration_ns)}{/each}</p>
        <p>{p.parallelism.toFixed(1)} nodes at the same time on average, on {p.threads} thread{p.threads === 1 ? '' : 's'}</p>
        {#if p.memory}
          <p data-testid="profile-memory">Values hold {formatBytes(p.memory.total.backing_bytes)}{p.memory.total.logical_bytes > p.memory.total.backing_bytes ? ` (${formatBytes(p.memory.total.logical_bytes)} if nothing were shared)` : ''}{parts.length > 0 ? `: ${parts.map(([name, use]) => `${name} ${formatBytes(use!.backing_bytes)}`).join(', ')}` : ''}</p>
          {#if p.memory.unmeasured > 0}<p class="text-muted-foreground">{p.memory.unmeasured} values do not say what they hold.</p>{/if}
        {/if}
        {#each Object.entries(p.copies) as [what, bytes] (what)}<p class="text-muted-foreground">copied {what.replaceAll('_', ' ')}: {formatBytes(bytes ?? 0)}</p>{/each}
        {#each p.not_measured as m (m.what)}<p class="text-muted-foreground">Not measured: {m.what}, {m.reason}</p>{/each}
      </div>
    </div>
  </details>
{/if}
