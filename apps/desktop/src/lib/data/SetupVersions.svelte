<script lang="ts">
  // Frozen versions: what is in them, what changed, whether the files are
  // still what they were.
  import { Select } from '$lib/components/ui/select';
  import type { IntegrityReport } from '$lib/bindings/data/IntegrityReport';
  import { Button } from '$lib/components/ui/button';
  import { Section } from '$lib/components/ui/section';
  import type { DataModel } from '$lib/state/data.svelte';
  import Facts from './Facts.svelte';
  import Empty from './Empty.svelte';

  let { data }: { data: DataModel } = $props();
  const overview = $derived(data.overview!);
  let from = $state('');
  let to = $state('');
  // Kept by the model: it stays while one looks at the samples behind it.
  const found = $derived(data.reports.compare?.found ?? null);
  let integrity = $state.raw<IntegrityReport | null>(null);

  async function compare(): Promise<void> {
    data.report('compare', await data.answer({ op: 'compare_versions', ...(from ? { from } : {}), ...(to ? { to } : {}) }));
  }
  async function verify(version: string): Promise<void> {
    integrity = await data.long(`Checking the files of ${version}`, { op: 'verify' }, version);
  }
  async function restart(version: string): Promise<void> {
    const lost = overview.changed;
    if (lost && !(await data.app.backend.confirm(`Discard the changes of the draft and restart from ${version}? No version contains these changes.`, { action: 'Discard changes', danger: true }))) return;
    if (await data.answer({ op: 'restart', version, discard: lost }, null)) await data.show(null);
  }
  function look(samples: string[]): void {
    void data.lead(samples);
  }
  const shown = (v: string) => v || 'Draft';
</script>

<div class="flex max-w-3xl flex-col gap-3" data-testid="setup-versions-view">
  {#if overview.versions.length === 0}<Empty title="No frozen versions yet" action={data.draft ? 'Freeze a version…' : undefined} onact={() => (data.freezing = true)} testid="versions-none">Frozen versions are read-only, so training and evaluation can be reproduced exactly.</Empty>{/if}
  {#if overview.versions.length > 0}
  <Section title="Frozen versions" summary={String(overview.versions.length)}>
  <ul>
    {#each [...overview.versions].reverse() as v (v.id)}
      <li class="flex items-center gap-2 border-b py-1.5 last:border-b-0" data-testid="version-{v.id}">
        <span class="w-14 font-mono">{v.id}</span>
        <span class="min-w-0 flex-1"><span class="block truncate">{v.message}</span><span class="text-muted-foreground" title="Manifest {v.manifest}">{v.samples} samples, {v.annotations} annotations · {v.author}, {v.created.slice(0, 10)}{v.linked ? ` · ${v.linked} linked images` : ''}</span></span>
        <Button size="xs" variant="ghost" disabled={data.busy !== null} onclick={() => verify(v.id)} data-testid="version-verify-{v.id}">Check files</Button>
        <Button size="xs" variant="ghost" onclick={() => restart(v.id)}>Restore into draft</Button>
      </li>
    {/each}
  </ul>
  </Section>
  {/if}
  {#if integrity}
    <div class="ov-part" data-testid="integrity" data-problems={integrity.problem_count}>
      {integrity.problem_count === 0 ? `All ${integrity.images} images of ${integrity.version ?? 'the draft'} are unchanged.` : `${integrity.problem_count} of ${integrity.images} images are missing or changed:`}
      {#each integrity.problems as p, i (i)}<p class="ov-text text-destructive"><span class="font-mono">{p.place}</span> {p.message}</p>{/each}
    </div>
  {/if}
  {#if overview.versions.length > 0}
    <Section title="Compare versions">
    <div class="flex flex-wrap items-center gap-2">
      <Select bind:value={from} aria-label="From" data-testid="compare-from"><option value="">Draft</option>{#each overview.versions as v (v.id)}<option value={v.id}>{v.id}</option>{/each}</Select>
      →
      <Select bind:value={to} aria-label="To" data-testid="compare-to"><option value="">Draft</option>{#each overview.versions as v (v.id)}<option value={v.id}>{v.id}</option>{/each}</Select>
      <Button size="xs" variant="outline" disabled={from === to} onclick={compare} data-testid="compare-do">Compare</Button>
    </div>
    </Section>
  {/if}
  {#if found}
    <div class="flex flex-col gap-2 ov-part" data-testid="comparison">
      <p><span class="font-semibold">{shown(found.from ?? '')} → {shown(found.to ?? '')}</span> · {found.unchanged} samples unchanged</p>
      <p>
        <button class="underline" disabled={found.added_count === 0} onclick={() => look(found!.added)}>{found.added_count} added</button>, {found.removed_count} removed,
        <button class="underline" disabled={found.changed_count === 0} onclick={() => look(found!.changed.map((c) => c.sample))}>{found.changed_count} changed</button>.
        {found.header.length ? `Also changed: ${found.header.join(', ')}.` : ''}
      </p>
      {#if Object.keys(found.classes).length > 0}<Facts title="Confirmed annotations" columns={['Class', 'Before', 'After']} rows={Object.entries(found.classes).map(([c, [a, b]]) => [data.className(c), a, b])} />{/if}
      {#if Object.keys(found.partitions).length > 0}<Facts title="Samples" columns={['Partition', 'Before', 'After']} rows={Object.entries(found.partitions).map(([p, [a, b]]) => [p || 'Unassigned', a, b])} />{/if}
      {#if found.changed.length > 0}
        <ul class="max-h-60 overflow-y-auto border rounded-md">
          {#each found.changed as c (c.sample)}<li class="px-2"><span class="font-mono">{c.sample}</span> {c.name}: {[...c.changed, c.annotations_added.length ? `${c.annotations_added.length} annotations added` : '', c.annotations_removed.length ? `${c.annotations_removed.length} removed` : '', c.annotations_changed.length ? `${c.annotations_changed.length} changed` : ''].filter(Boolean).join(', ')}</li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>
