<script lang="ts">
  // Which samples serve what. Samples of one part stay together, and a
  // locked partition only ever evaluates.
  import Lock from '@lucide/svelte/icons/lock';
  import { NumberField } from '$lib/components/ui/number';
  import { Select } from '$lib/components/ui/select';
  import type { Partition } from '$lib/bindings/data/Partition';
  import type { PartitionRole } from '$lib/bindings/data/PartitionRole';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import Facts from './Facts.svelte';
  import Findings from './Findings.svelte';
  import { identifier, titled, words } from './show';

  let { data, part }: { data: DataModel; part: 'partitions' | 'split' | 'leakage' } = $props();
  const header = $derived(data.overview!.header);
  const form = $derived(data.forms.split);
  const now = $derived(form.set.now);
  const split = $derived(form.found);
  const current = $derived(form.current(data.query));
  const leakage = $derived(data.reports.leakage?.found ?? null);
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

  async function remove(p: Partition): Promise<void> {
    if (await data.app.backend.confirm(`Delete the partition “${p.name}”? Its samples stay in the dataset, unassigned. You can undo this.`, { action: 'Delete partition', danger: true })) await data.edit({ edit: 'remove_partition', partition: p.id });
  }

</script>

<div class="flex max-w-3xl flex-col gap-3" data-testid="setup-partitions-view">
  {#if part === 'partitions'}
  <Section title="Partitions" summary="{header.partitions.length} partitions">
    <table class="w-full text-left">
      <thead class="text-2xs text-muted-foreground"><tr><th class="py-1 font-normal">Name</th><th class="px-2 font-normal">Purpose</th><th class="px-2 font-normal">Used for</th><th></th></tr></thead>
      <tbody>
        {#each header.partitions as p (p.id)}
          <tr class="group border-t" data-testid="partition-{p.id}" data-locked={p.locked ?? false}>
            <td class="py-1" title={p.id}>
              <span class="flex items-center gap-1.5">{p.name}
                {#if p.locks?.length || p.locked}
                  <span class="flex items-center gap-1 rounded-md bg-muted px-1.5 text-2xs {p.locked ? '' : 'text-warning'}" title={(p.locks ?? []).map((l) => `${l.at.slice(0, 16)} ${l.by}: ${l.locked ? 'locked' : 'unlocked'}, ${l.reason}`).join('\n')}><Lock class="size-3" />{p.locked ? 'Locked' : 'Was locked'}</span>
                {/if}
              </span>
            </td>
            <td class="px-2">{titled(p.role)}</td>
            <td class="px-2 text-muted-foreground">{[...new Set((p.uses ?? []).map((u) => words(u.purpose)))].join(', ') || '—'}</td>
            <td class="text-right whitespace-nowrap">
              <button type="button" class="ov-quiet" onclick={() => data.leadTo([{ is: 'partition', partition: p.id }])} data-testid="partition-samples-{p.id}">Show samples</button>
              {#if data.draft}
                <button type="button" class="ov-quiet" onclick={() => (asked = p)} data-testid="partition-lock-{p.id}">{p.locked ? 'Unlock…' : 'Lock…'}</button>
                <button type="button" class="ov-quiet hover:text-destructive" disabled={p.locked} title={p.locked ? 'A locked partition cannot be deleted' : 'Delete the partition; its samples stay'} onclick={() => remove(p)}>Delete</button>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {#if asked}
    <form
      class="my-1 flex flex-wrap items-center gap-2 rounded-md bg-muted p-2"
      onsubmit={(e) => {
        e.preventDefault();
        void lock();
      }}
    >
      <span class="w-full">{asked.locked ? `After unlocking, ${asked.name} no longer counts as unseen data. This is recorded permanently.` : `Samples of ${asked.name} can no longer be changed and are used for evaluation only.`}</span>
      <input class="ov-field flex-1" bind:value={reason} placeholder="Reason (required)" aria-label="Reason" data-testid="partition-reason" />
      <Button size="xs" type="submit" disabled={reason.trim() === ''} data-testid="partition-lock-do">{asked.locked ? 'Unlock' : 'Lock'}</Button>
      <Button size="xs" variant="ghost" onclick={() => (asked = null)}>Cancel</Button>
    </form>
  {/if}
  {#if data.draft}
    <form
      class="flex items-center gap-2 pt-2"
      onsubmit={async (e) => {
        e.preventDefault();
        if (await data.edit({ edit: 'define_partition', partition: { id: identifier(name), name: name.trim(), role } })) name = '';
      }}
    >
      <input class="ov-field w-40" bind:value={name} placeholder="New partition" aria-label="Name of the new partition" data-testid="partition-new" />
      <Select bind:value={role} aria-label="Purpose">{#each ROLES as r (r)}<option value={r}>{titled(r)}</option>{/each}</Select>
      <Button size="xs" variant="outline" type="submit" disabled={identifier(name) === ''} data-testid="partition-add">Add partition</Button>
    </form>
  {/if}
  </Section>
  {:else if part === 'split'}
    <Section title="Split samples" summary="{data.total} samples match the current filter" note="Samples of one group, derived samples and duplicate images always stay in the same partition.">
      <div class="ov-row">
        <span>Method</span>
        <div class="flex flex-wrap items-center gap-2">
          <div class="ov-pick" role="group" aria-label="Method" data-testid="split-method">
            {#each [['random', 'Random', ''], ['stratified', 'Stratified', 'Keeps the distribution of a variable similar in every partition'], ['temporal', 'By time', 'Older samples first, newer samples last']] as const as [m, title, about] (m)}
              <button type="button" aria-pressed={now.method === m} title={about} onclick={() => (now.method = m)} data-testid="split-method-{m}">{title}</button>
            {/each}
          </div>
          {#if now.method === 'stratified'}<Select bind:value={now.by} aria-label="Stratified by"><option value="class">By class</option>{#each fields as f (f.id)}<option value={f.id}>By {f.name}</option>{/each}</Select>{/if}
          {#if now.method === 'temporal'}<Select bind:value={now.time} aria-label="Time field"><option value="added">Import time</option>{#each header.fields.filter((f) => f.kind === 'timestamp') as f (f.id)}<option value="field:{f.id}">{f.name}</option>{/each}</Select>{/if}
        </div>
      </div>
      {#each form.open as p (p.id)}
        <div class="ov-row">
          <span>{p.name}</span>
          <div class="flex items-center gap-3">
            <NumberField min={0} class="w-20" label="Share of {p.name}" value={now.shares[p.id] ?? 0} onchange={(n) => (now.shares[p.id] = n)} testid="share-{p.id}" />
            <span class="h-1 min-w-0 flex-1 rounded-full bg-muted" aria-hidden="true"><span class="block h-full rounded-full bg-primary" style:width="{form.part(p.id)}%"></span></span>
            <span class="w-10 text-right text-muted-foreground tabular-nums">{Math.round(form.part(p.id))} %</span>
          </div>
        </div>
      {/each}
      {#if fields.length > 0}
        <div class="ov-row" title="Samples with the same value stay in one partition"><span>Keep together</span><div class="flex flex-wrap gap-1">{#each fields as f (f.id)}<button type="button" class="ov-chip" aria-pressed={now.together.includes(f.id)} onclick={() => (now.together = now.together.includes(f.id) ? now.together.filter((x) => x !== f.id) : [...now.together, f.id])}>{f.name}</button>{/each}</div></div>
      {/if}
      {#if now.method !== 'temporal'}<div class="ov-row" title="The same seed repeats the same split"><span>Random seed</span><NumberField whole class="w-20" label="Random seed" bind:value={now.seed} testid="split-seed" /></div>{/if}
      <label class="flex items-center gap-1.5 py-1"><input type="checkbox" bind:checked={now.reassign} />Reassign samples that already have a partition</label>
      <div class="flex gap-2">
        <Button size="xs" variant="outline" onclick={() => form.preview(data.query)} data-testid="split-preview">Preview split</Button>
        <Button size="xs" disabled={!current || data.busy !== null || !data.draft} title={current ? '' : 'Preview the split first'} onclick={() => form.divide(data.query)} data-testid="split-do">Apply split</Button>
      </div>
      {#if form.refused}<p class="text-destructive" role="alert">{form.refused}</p>{/if}
      {#if split}
        {@const r = split.report}
        {@const names = Object.keys(r.counts)}
        <div data-testid="split-report" data-done={split.done} data-current={split.done || current}>
          {#if !split.done && !current}<p class="text-warning">Settings have changed. Preview again.</p>{/if}
          <Facts title={split.done ? 'Split applied' : 'Preview: nothing has changed'} columns={['', ...names]} rows={[['Samples', ...names.map((n) => r.counts[n] ?? 0)], ['Requested', ...names.map((n) => r.wanted[n] ?? '—')], ...Object.entries(r.strata).map(([s, c]) => [s, ...names.map((n) => c[n] ?? 0)])]} />
          <p>{r.units} groups are kept together; the largest has {r.largest_unit} samples.</p>
          {#each [...r.notes, ...Object.entries(r.left_out).map(([why, n]) => `${n} excluded: ${words(why)}`)] as n, i (i)}<p class="text-muted-foreground">{n}</p>{/each}
        </div>
      {/if}
    </Section>
  {:else}
  <Section title="Data leakage" note="Finds images, groups and near-duplicates that occur in more than one partition and would make evaluation results too good.">
    <label class="flex items-center gap-1.5"><input type="checkbox" bind:checked={now.near} />Include near-duplicates</label>
    <Button class="self-start" size="xs" disabled={data.busy !== null} onclick={() => form.leakage()} data-testid="leakage-do">Check for leakage</Button>
    {#if leakage}
      {#if data.reports.leakage!.of !== data.overview!.revision}<p class="text-warning" data-testid="leakage-earlier">Out of date: the dataset has changed. Check again.</p>{/if}
      <Findings {data} findings={leakage.findings} empty="No leakage found by these checks." />
      <p>Checked: {leakage.looked_at.join('; ')}.</p>
      <p class="text-muted-foreground" data-testid="leakage-not">Not checked: {leakage.not_looked_at.join('; ')}.</p>
    {/if}
  </Section>
  {/if}
</div>
