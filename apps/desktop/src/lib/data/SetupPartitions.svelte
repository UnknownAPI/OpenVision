<script lang="ts">
  // Which samples serve what. Samples of one part stay together, and a
  // locked partition only ever evaluates.
  import type { Partition } from '$lib/bindings/data/Partition';
  import type { PartitionRole } from '$lib/bindings/data/PartitionRole';
  import type { SplitMethod } from '$lib/bindings/data/SplitMethod';
  import type { SplitReport } from '$lib/bindings/data/SplitReport';
  import type { SplitRequest } from '$lib/bindings/data/SplitRequest';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import Facts from './Facts.svelte';
  import Findings from './Findings.svelte';
  import { identifier, words } from './show';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);
  const open = $derived(header.partitions.filter((p) => !p.locked));
  const ROLES: PartitionRole[] = ['training', 'validation', 'test', 'reference', 'calibration', 'development', 'custom'];
  const fields = $derived(header.fields.map((f) => ({ id: `field:${f.id}`, name: f.name })));

  let name = $state('');
  let role = $state<PartitionRole>('custom');
  let asked = $state<Partition | null>(null);
  let reason = $state('');
  async function lock(): Promise<void> {
    if (!asked) return;
    if (await data.edit({ edit: 'lock_partition', partition: asked.id, locked: !asked.locked, reason: reason.trim() })) {
      asked = null;
      reason = '';
    }
  }

  let method = $state<SplitMethod['method']>('stratified');
  let seed = $state(1);
  let by = $state('class');
  let time = $state('added');
  let shares = $state<Record<string, number>>({ train: 70, validation: 15, test: 15 });
  let together = $state<string[]>([]);
  let reassign = $state(false);
  let split = $state.raw<{ report: SplitReport; done: boolean; of: string } | null>(null);
  /** Only what was shown may be done: a changed setting asks to look again. */
  const current = $derived(split !== null && !split.done && split.of === JSON.stringify(request()));
  function request(): Loose<SplitRequest> {
    return {
      query: data.query as Loose<typeof data.query>,
      shares: open.filter((p) => (shares[p.id] ?? 0) > 0).map((p) => ({ partition: p.id, share: shares[p.id]! })),
      method: method === 'stratified' ? { method, seed, by: [by] } : method === 'temporal' ? { method, by: time } : { method: 'random', seed },
      together,
      reassign,
    };
  }
  async function divide(apply: boolean): Promise<void> {
    const of = JSON.stringify(request());
    if (apply) {
      const made = await data.long('Dividing', { op: 'split', ...request() });
      if (made) split = { report: made.report, done: true, of };
      if (made) await data.refresh();
    } else {
      const made = await data.answer({ op: 'preview_split', ...request() });
      if (made) split = { report: made.report, done: false, of };
    }
  }

  async function remove(p: Partition): Promise<void> {
    if (await data.app.backend.confirm(`Remove the partition “${p.name}”? Its samples stay, in no partition. Undo brings it back.`)) await data.edit({ edit: 'remove_partition', partition: p.id });
  }

  let near = $state(true);
  // Kept by the model: it stays while one looks at the samples behind it.
  const leakage = $derived(data.reports.leakage?.found ?? null);
  async function look(): Promise<void> {
    data.report('leakage', await data.long('Looking for leakage', { op: 'leakage', ...(near ? { near: {} } : {}), apart: together, analyzers: {} }));
  }
</script>

<div class="flex max-w-4xl flex-col gap-4" data-testid="setup-partitions-view">
  <table class="text-left">
    <thead class="text-muted-foreground"><tr><th class="px-2 font-normal">partition</th><th class="px-2 font-normal">for</th><th class="px-2 font-normal">state</th><th class="px-2 font-normal">used for</th><th></th></tr></thead>
    <tbody>
      {#each header.partitions as p (p.id)}
        <tr class="border-t" data-testid="partition-{p.id}" data-locked={p.locked ?? false}>
          <td class="px-2" title={p.id}>{p.name}</td><td class="px-2">{p.role}</td>
          <td class="px-2" title={(p.locks ?? []).map((l) => `${l.at.slice(0, 16)} ${l.by}: ${l.locked ? 'locked' : 'unlocked'}, ${l.reason}`).join('\n')}>{p.locked ? 'locked' : 'open'}{p.locks?.length && !p.locked ? ' (was locked)' : ''}</td>
          <td class="px-2">{[...new Set((p.uses ?? []).map((u) => words(u.purpose)))].join(', ') || '—'}</td>
          <td class="px-2">
            <Button size="xs" variant="ghost" onclick={() => data.leadTo([{ is: 'partition', partition: p.id }])} data-testid="partition-samples-{p.id}">Show its samples</Button>
            {#if data.draft}
              <Button size="xs" variant="ghost" onclick={() => (asked = p)} data-testid="partition-lock-{p.id}">{p.locked ? 'Unlock…' : 'Lock…'}</Button>
              {#if !p.locked}<Button size="xs" variant="ghost" onclick={() => remove(p)}>Remove</Button>{/if}
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
  {#if asked}
    <form
      class="flex items-center gap-2 border bg-panel p-2 rounded-md"
      onsubmit={(e) => {
        e.preventDefault();
        void lock();
      }}
    >
      <span>{asked.locked ? 'Unlocking means it is no longer unseen: this is recorded for good.' : `Samples of ${asked.name} cannot change any more and only evaluate.`}</span>
      <input class="ov-select flex-1" bind:value={reason} placeholder="why" aria-label="Reason" data-testid="partition-reason" />
      <Button size="xs" type="submit" disabled={reason.trim() === ''} data-testid="partition-lock-do">{asked.locked ? 'Unlock' : 'Lock'}</Button>
      <Button size="xs" variant="ghost" onclick={() => (asked = null)}>Cancel</Button>
    </form>
  {/if}
  {#if data.draft}
    <form
      class="flex items-center gap-2"
      onsubmit={async (e) => {
        e.preventDefault();
        if (await data.edit({ edit: 'define_partition', partition: { id: identifier(name), name: name.trim(), role } })) name = '';
      }}
    >
      <input class="ov-select w-40" bind:value={name} placeholder="new partition" aria-label="Name of the new partition" data-testid="partition-new" />
      <select class="ov-select" bind:value={role} aria-label="What it is for">{#each ROLES as r (r)}<option value={r}>{r}</option>{/each}</select>
      <Button size="xs" type="submit" disabled={identifier(name) === ''} data-testid="partition-add">Add</Button>
    </form>

    <section class="flex flex-col gap-2 ov-part">
      <h2 class="font-semibold">Divide the {data.total} samples the filter finds</h2>
      <p class="text-muted-foreground">Samples of one group, one source image or with the same image always stay together.</p>
      <div class="flex flex-wrap items-center gap-2">
        <select class="ov-select" bind:value={method} aria-label="How" data-testid="split-method"><option value="random">at random</option><option value="stratified">evenly by</option><option value="temporal">by time</option></select>
        {#if method === 'stratified'}<select class="ov-select" bind:value={by} aria-label="Evenly by"><option value="class">class</option>{#each fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</select>{/if}
        {#if method === 'temporal'}<select class="ov-select" bind:value={time} aria-label="By the time of"><option value="added">import</option>{#each header.fields.filter((f) => f.kind === 'timestamp') as f (f.id)}<option value="field:{f.id}">{f.name}</option>{/each}</select>
        {:else}<label>seed <input type="number" class="ov-select w-16" bind:value={seed} data-testid="split-seed" /></label>{/if}
        {#each open as p (p.id)}<label class="flex items-center gap-1">{p.name} <input type="number" min="0" class="ov-select w-14" value={shares[p.id] ?? 0} onchange={(e) => (shares[p.id] = Math.max(0, Number(e.currentTarget.value) || 0))} data-testid="share-{p.id}" /></label>{/each}
      </div>
      {#if fields.length > 0}
        <div class="flex flex-wrap gap-x-3">Never apart:{#each fields as f (f.id)}<label class="flex items-center gap-1"><input type="checkbox" checked={together.includes(f.id)} onchange={(e) => (together = e.currentTarget.checked ? [...together, f.id] : together.filter((x) => x !== f.id))} />{f.name}</label>{/each}</div>
      {/if}
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={reassign} />also samples that have a partition</label>
      <div class="flex gap-2">
        <Button size="xs" variant="outline" onclick={() => divide(false)} data-testid="split-preview">See the result</Button>
        <Button size="xs" disabled={!current || data.busy !== null} onclick={() => divide(true)} data-testid="split-do">Divide</Button>
      </div>
      {#if split}
        {@const r = split.report}
        {@const names = Object.keys(r.counts)}
        <div data-testid="split-report" data-done={split.done} data-current={split.done || current}>
          {#if !split.done && !current}<p class="text-warning">The settings were changed since: see the result again.</p>{/if}
          <Facts title={split.done ? 'Divided' : 'It would give'} columns={['', ...names]} rows={[['samples', ...names.map((n) => r.counts[n] ?? 0)], ['wanted', ...names.map((n) => r.wanted[n] ?? '—')], ...Object.entries(r.strata).map(([s, c]) => [s, ...names.map((n) => c[n] ?? 0)])]} />
          <p>{r.units} sets that stay together, the largest of {r.largest_unit}.</p>
          {#each [...r.notes, ...Object.entries(r.left_out).map(([why, n]) => `${n} left out: ${words(why)}`)] as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
        </div>
      {/if}
    </section>
  {/if}

  <section class="flex flex-col gap-2 ov-part">
    <h2 class="font-semibold">Is something in two partitions?</h2>
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={near} />compare how the images look, too</label>
    <Button class="self-start" size="xs" disabled={data.busy !== null} onclick={look} data-testid="leakage-do">Look</Button>
    {#if leakage}
      {#if data.reports.leakage!.of !== data.overview!.revision}<p class="text-warning" data-testid="leakage-earlier">The dataset was changed since: look again.</p>{/if}
      <Findings {data} findings={leakage.findings} empty="Nothing was found by what was looked at." />
      <p>Looked at: {leakage.looked_at.join('; ')}.</p>
      <p class="text-muted-foreground" data-testid="leakage-not">Not looked at: {leakage.not_looked_at.join('; ')}.</p>
    {/if}
  </section>
</div>
