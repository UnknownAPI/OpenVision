<script lang="ts">
  // What is known of the selected samples, and changes of all of them at
  // once: each is one step to undo, and none is made by halves.
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { SampleChange } from '$lib/bindings/data/SampleChange';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import DataThumb from './DataThumb.svelte';
  import { field, number, parseField, words } from './show';

  let { data, annotate }: { data: DataModel; annotate: (index: number) => void } = $props();
  const header = $derived(data.overview!.header);
  const row = $derived.by(() => {
    if (data.allSelected || data.selected.size !== 1 || data.anchor === null) return null;
    const at = data.row(data.anchor);
    return at && data.selected.has(at.id) ? at : null;
  });

  let tags = $state('');
  let cls = $state('');
  let fieldId = $state('');
  let value = $state('');
  let partition = $state('');
  let group = $state('');
  const labels = $derived(header.schema.classes.filter((c) => c.role === 'label' && !c.retired));
  const chosen = $derived(header.fields.find((f) => f.id === fieldId));
  const parsed = $derived(chosen ? parseField(chosen.kind, value) : undefined);
  const list = (t: string) => t.split(',').map((x) => x.trim()).filter(Boolean);
  const STATES: ReviewState[] = ['awaiting_review', 'accepted', 'needs_correction', 'rejected'];

  async function remove(): Promise<void> {
    if (!(await data.app.backend.confirm(`Take ${data.selectedCount} samples out of the draft? Versions keep them, and undo brings them back.`))) return;
    if (await data.edit({ edit: 'remove_samples', samples: data.selection })) data.clearSelection();
  }
  async function calibrate(): Promise<void> {
    const samples = data.selection;
    const calibration = await data.pickCalibration();
    if (calibration) await data.edit({ edit: 'set_calibration', samples, calibration });
  }
  let history = $state.raw<SampleChange[] | null>(null);
  $effect(() => {
    void row?.id;
    history = null;
  });
</script>

<div class="h-full overflow-y-auto" data-testid="data-selection">
  {#if data.selectedCount === 0}
    <p class="p-3 text-muted-foreground">Select samples to see and change what is known of them. Double-click annotates one; Shift and Ctrl select several.</p>
  {:else}
    {#if row}
      <div class="h-40 border-b"><DataThumb {data} {row} /></div>
      <dl class="grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 p-2 [&>dt]:text-muted-foreground" data-testid="data-facts">
        <dt>name</dt>
        <dd class="truncate" title={row.name}>{row.name}</dd>
        <dt>id</dt>
        <dd class="font-mono">{row.id}</dd>
        <dt>image</dt>
        <dd>{row.width} × {row.height}{row.images > 1 ? `, ${row.images} images` : ''}{row.linked ? ', linked file' : ''}</dd>
        <dt>partition</dt>
        <dd>{row.partition ?? 'none'}</dd>
        {#if row.group}<dt>group</dt>
          <dd>{row.group}</dd>{/if}
        {#if row.state}<dt>review</dt>
          <dd>{words(row.state)}</dd>{/if}
        {#if row.derived_from}<dt>made from</dt>
          <dd class="font-mono">{row.derived_from}</dd>{/if}
        {#if row.tags?.length}<dt>tags</dt>
          <dd>{row.tags.join(', ')}</dd>{/if}
        {#each header.fields as f (f.id)}
          {@const v = row.metadata?.[f.id]}
          <dt title={f.description}>{f.name}</dt>
          <dd class:text-muted-foreground={v === undefined}>{v === undefined ? 'missing' : field(v)}{f.unit && v !== undefined ? ` ${f.unit}` : ''}</dd>
        {/each}
      </dl>
      {#if row.annotations?.length}
        <ul class="border-t p-2">
          {#each row.annotations as a, i (i)}
            <li class="truncate">
              {data.className(a.class)}
              <span class="text-muted-foreground">{words(a.state)}, {a.source}{a.score === undefined ? '' : `, ${number(a.score)}`}{a.text ? `, “${a.text}”` : ''}</span>
            </li>
          {/each}
        </ul>
      {/if}
      <div class="flex gap-1 border-t p-2">
        <Button size="xs" onclick={() => annotate(data.anchor!)} data-testid="data-annotate">Annotate</Button>
        <Button variant="ghost" size="xs" onclick={async () => (history = await data.answer({ op: 'history', sample: row.id }))} data-testid="data-history-show">History</Button>
      </div>
      {#if history}
        <ul class="max-h-40 overflow-y-auto border-t p-2" data-testid="data-history">
          {#each history as h, i (i)}
            <li class="truncate" title={h.at}><span class="text-muted-foreground">{h.at.slice(0, 16).replace('T', ' ')} {h.by.name}{h.by.agent ? ' (agent)' : ''}</span> {h.summary}</li>
          {/each}
        </ul>
      {/if}
    {/if}

    {#if data.draft}
      <h3 class="ov-section">Change {data.selectedCount} sample{data.selectedCount === 1 ? '' : 's'}</h3>
      <div class="flex flex-col gap-2 p-2" data-testid="data-bulk">
        {#if labels.length > 0}
          <div class="flex items-center gap-1">
            <select class="ov-select flex-1" bind:value={cls} aria-label="Label" data-testid="data-bulk-label">
              <option value="">label…</option>
              {#each labels as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
            </select>
            <Button size="xs" variant="outline" disabled={!cls} onclick={() => data.edit({ edit: 'label', samples: data.selection, class: cls, present: true })} data-testid="data-bulk-label-do">Set</Button>
            <Button size="xs" variant="ghost" disabled={!cls} onclick={() => data.edit({ edit: 'label', samples: data.selection, class: cls, present: false })}>Take away</Button>
          </div>
        {/if}
        <div class="flex items-center gap-1">
          <input class="ov-select flex-1" bind:value={tags} placeholder="tags, with commas" aria-label="Tags" data-testid="data-bulk-tags" />
          <Button size="xs" variant="outline" disabled={list(tags).length === 0} onclick={() => data.edit({ edit: 'tag', samples: data.selection, add: list(tags) })} data-testid="data-bulk-tag-do">Add</Button>
          <Button size="xs" variant="ghost" disabled={list(tags).length === 0} onclick={() => data.edit({ edit: 'tag', samples: data.selection, remove: list(tags) })}>Remove</Button>
        </div>
        {#if header.fields.length > 0}
          <div class="flex items-center gap-1">
            <select class="ov-select w-28" bind:value={fieldId} aria-label="Field" data-testid="data-bulk-field">
              <option value="">field…</option>
              {#each header.fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
            </select>
            {#if chosen?.kind === 'choice'}
              <select class="ov-select flex-1" bind:value aria-label="Value">
                <option value="">no value</option>
                {#each chosen.allowed ?? [] as a (a)}<option value={a}>{a}</option>{/each}
              </select>
            {:else}
              <input
                class="ov-select flex-1"
                bind:value
                placeholder={chosen?.kind === 'timestamp' ? '2026-12-12T08:00:00Z' : chosen?.kind === 'boolean' ? 'yes or no' : (chosen?.unit ?? 'empty: no value')}
                aria-label="Value"
                data-testid="data-bulk-value"
              />
            {/if}
            <Button
              size="xs"
              variant="outline"
              disabled={!chosen || parsed === undefined}
              onclick={() => data.edit({ edit: 'set_field', samples: data.selection, field: fieldId, value: parsed ?? null })}
              data-testid="data-bulk-field-do">Set</Button
            >
            <Button
              size="xs"
              variant="ghost"
              disabled={!chosen}
              title="Say that nobody knows it, which is not the same as missing"
              onclick={() => data.edit({ edit: 'set_field', samples: data.selection, field: fieldId, value: { unknown: value.trim() || 'not recorded' } })}>Unknown</Button
            >
          </div>
        {/if}
        <div class="flex items-center gap-1">
          <select class="ov-select flex-1" bind:value={partition} aria-label="Partition" data-testid="data-bulk-partition">
            <option value="">no partition</option>
            {#each header.partitions as p (p.id)}<option value={p.id} disabled={p.locked ?? false}>{p.name}{p.locked ? ' (locked)' : ''}</option>{/each}
          </select>
          <Button size="xs" variant="outline" onclick={() => data.edit({ edit: 'set_partition', samples: data.selection, partition: partition || null })} data-testid="data-bulk-partition-do">Assign</Button>
        </div>
        <div class="flex items-center gap-1">
          <input class="ov-select flex-1" bind:value={group} placeholder="group: the physical part seen" aria-label="Group" />
          <Button size="xs" variant="outline" onclick={() => data.edit({ edit: 'set_group', samples: data.selection, group: group.trim() || null })}>Set</Button>
        </div>
        <div class="flex items-center gap-1" title="Named by its checksum: another file with the same name is another calibration">
          <span class="flex-1">Calibration of the images</span>
          <Button size="xs" variant="outline" onclick={calibrate} data-testid="data-bulk-calibration">Choose…</Button>
          <Button size="xs" variant="ghost" onclick={() => data.edit({ edit: 'set_calibration', samples: data.selection, calibration: null })}>Take away</Button>
        </div>
        <div class="flex flex-wrap items-center gap-1">
          <span>Review</span>
          {#each STATES as s (s)}
            <Button size="xs" variant="ghost" onclick={() => data.edit({ edit: 'set_state', samples: data.selection, state: s })}>{words(s)}</Button>
          {/each}
        </div>
        <Button class="self-start" size="xs" variant="destructive" onclick={remove} data-testid="data-remove">Remove from the draft…</Button>
      </div>
    {/if}
  {/if}
</div>
