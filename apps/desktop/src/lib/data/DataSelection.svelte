<script lang="ts">
  // What is known of the selected samples, one line each, as in the properties
  // of a node. What is changed is changed for all of them: one edit, all of it
  // or nothing, one step to undo. Without a draft it can only be read.
  import { Select } from '$lib/components/ui/select';
  import HelpCircle from '@lucide/svelte/icons/circle-question-mark';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Play from '@lucide/svelte/icons/play';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import X from '@lucide/svelte/icons/x';
  import type { MetadataField } from '$lib/bindings/data/MetadataField';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { SampleChange } from '$lib/bindings/data/SampleChange';
  import { Button } from '$lib/components/ui/button';
  import { look, sampleItem } from '$lib/shell/sample';
  import type { DataModel } from '$lib/state/data.svelte';
  import { chosenRows, common, held, hint } from './common';
  import DataThumb from './DataThumb.svelte';
  import { field, number, parseField, titled, words } from './show';

  let { data, annotate }: { data: DataModel; annotate: (index: number) => void } = $props();
  const header = $derived(data.overview!.header);
  const chosen = $derived(chosenRows(data));
  const row = $derived(data.selectedCount === 1 && chosen.rows.length === 1 ? chosen.rows[0]! : null);
  const place = $derived(row ? data.placeOf(row.id) : null);
  const many = $derived(data.selectedCount);

  const STATES: ReviewState[] = ['awaiting_review', 'accepted', 'needs_correction', 'rejected'];
  const isLabel = $derived(new Set(header.schema.classes.filter((c) => c.role === 'label').map((c) => c.id)));
  const offered = $derived(header.schema.classes.filter((c) => c.role === 'label' && !c.retired));
  const labels = $derived(held(chosen, (r) => (r.annotations ?? []).map((a) => a.class).filter((c) => isLabel.has(c))));
  const tags = $derived(held(chosen, (r) => r.tags ?? []));
  const partition = $derived(common(chosen, (r) => r.partition));
  const group = $derived(common(chosen, (r) => r.group));
  const reviewed = $derived(common(chosen, (r) => r.state));

  const list = (t: string) => t.split(',').map((x) => x.trim()).filter(Boolean);
  const edit = (change: Parameters<DataModel['edit']>[0]) => void data.edit(change);

  function addTags(input: HTMLInputElement): void {
    const add = list(input.value);
    if (add.length === 0) return;
    edit({ edit: 'tag', samples: data.selection, add });
    input.value = '';
  }

  /** Why what was typed is no value of the field. */
  let refused = $state<Record<string, string>>({});
  const NEEDS: Record<string, string> = { number: 'a number', integer: 'a whole number', boolean: 'yes or no' };
  function set(of: MetadataField, text: string, before: string): void {
    const { [of.id]: _, ...others } = refused;
    refused = others;
    if (text.trim() === before.trim()) return;
    const value = parseField(of.kind, text);
    if (value === undefined) refused = { ...others, [of.id]: `“${text.trim()}” is not ${NEEDS[of.kind] ?? 'a value'}` };
    else edit({ edit: 'set_field', samples: data.selection, field: of.id, value });
  }
  function unknown(of: MetadataField, input: HTMLInputElement | null): void {
    const reason = input?.value.trim();
    edit({ edit: 'set_field', samples: data.selection, field: of.id, value: { unknown: reason || 'not recorded' } });
    if (input) input.value = '';
    const { [of.id]: _, ...others } = refused;
    refused = others;
  }
  /** Enter is done, Escape is as it was. */
  function key(event: KeyboardEvent): void {
    const at = event.currentTarget as HTMLInputElement;
    if (event.key === 'Escape') at.value = at.dataset.now ?? '';
    else if (event.key !== 'Enter') return;
    event.preventDefault();
    at.blur();
  }

  async function remove(): Promise<void> {
    if (!(await data.app.backend.confirm(`Remove ${many} samples from the draft? Frozen versions keep them. You can undo this.`, { action: 'Remove', danger: true }))) return;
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

{#snippet chips(of: { id: string; count: number }[], name: (id: string) => string, away: (id: string) => void)}
  {#each of as { id, count } (id)}
    {@const some = count < chosen.rows.length}
    <span class="chip" class:some title={some ? `${count} of the ${chosen.rows.length} that are loaded` : undefined}>
      <span class="truncate">{name(id)}</span>
      {#if data.draft}<button aria-label="Take {name(id)} away" onclick={() => away(id)}><X class="size-3" /></button>{/if}
    </span>
  {/each}
{/snippet}

<div class="h-full overflow-y-auto pb-4" data-testid="data-selection">
  {#if many === 0}
    <div class="ov-text p-4 text-muted-foreground">
      <p>Select samples to view and edit their properties.</p>
      <p class="mt-2">Shift-click selects a range, Ctrl-click adds to the selection, Ctrl+A selects all. Double-click or press Enter to annotate.</p>
    </div>
  {:else}
    {#if row}
      <div class="mx-3 mt-3 h-44 overflow-hidden rounded-lg"><DataThumb {data} {row} /></div>
    {/if}
    <div class="flex items-center gap-1 px-3 pt-3 pb-1">
      <div class="min-w-0 flex-1">
        <div class="truncate text-sm font-semibold" title={row?.name}>{row ? row.name : `${many} samples`}</div>
        {#if row}<div class="truncate text-[11px] text-muted-foreground"><span class="font-mono">{row.id}</span> · {row.width} × {row.height}{row.images > 1 ? `, ${row.images} images` : ''}{row.linked ? ', linked file' : ''}</div>
        {:else if data.draft}<div class="text-[11px] text-muted-foreground">Changes apply to all selected samples and are undone in one step.</div>{/if}
      </div>
      {#if row}<Button size="xs" variant="ghost" title="Run the workflow with this image" onclick={() => void look(data.app.bench, sampleItem(data.app.bench, row).picture!, 'run', data.app)} data-testid="data-run"><Play />Run</Button>{/if}
      {#if row && place !== null}<Button size="xs" variant="outline" onclick={() => annotate(place)} data-testid="data-annotate"><Pencil />Annotate</Button>{/if}
    </div>

    <div class="flex flex-col" data-testid="data-facts">
      {#if offered.length > 0 || labels.length > 0}
        <div class="line">
          <span class="name">Label</span>
          <div class="value flex flex-wrap items-center gap-1">
            {@render chips(labels, (id) => data.className(id), (id) => edit({ edit: 'label', samples: data.selection, class: id, present: false }))}
            {#if data.draft}
              <Select class="min-w-0 flex-1" aria-label="Add a classification" value="" onchange={(e) => { const c = e.currentTarget.value; e.currentTarget.value = ''; if (c) edit({ edit: 'label', samples: data.selection, class: c, present: true }); }} data-testid="data-bulk-label">
                <option value="">{labels.length > 0 && !header.schema.single_label ? 'and…' : 'Select…'}</option>
                {#each offered as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
              </Select>
            {:else if labels.length === 0}<span class="text-muted-foreground">none</span>{/if}
          </div>
        </div>
      {/if}
      <div class="line">
        <span class="name">Tags</span>
        <div class="value flex flex-wrap items-center gap-1">
          {@render chips(tags, (id) => id, (id) => edit({ edit: 'tag', samples: data.selection, remove: [id] }))}
          {#if data.draft}
            <input class="ov-field w-0 min-w-20 flex-1" placeholder="add…" aria-label="Add tags, separated by commas" onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addTags(e.currentTarget); } else if (e.key === 'Escape') e.currentTarget.value = ''; }} onblur={(e) => addTags(e.currentTarget)} data-testid="data-bulk-tags" />
          {:else if tags.length === 0}<span class="text-muted-foreground">none</span>{/if}
        </div>
      </div>
      <label class="line">
        <span class="name">Partition</span>
        {#if data.draft}
          <Select class="value ov-field" value={partition.kind === 'same' ? (partition.value ?? '') : '…'} onchange={(e) => edit({ edit: 'set_partition', samples: data.selection, partition: e.currentTarget.value || null })} data-testid="data-bulk-partition">
            {#if partition.kind !== 'same'}<option value="…" disabled>{partition.kind === 'mixed' ? 'various' : 'not all are loaded'}</option>{/if}
            <option value="">none</option>
            {#each header.partitions as p (p.id)}<option value={p.id} disabled={p.locked ?? false}>{p.name}{p.locked ? ' (locked)' : ''}</option>{/each}
          </Select>
        {:else}<span class="value">{partition.kind === 'same' ? (partition.value ?? 'none') : hint(partition)}</span>{/if}
      </label>
      <label class="line" title="Physical part shown. Samples of one group stay in the same partition.">
        <span class="name">Group</span>
        {#if data.draft}
          {@const now = group.kind === 'same' ? (group.value ?? '') : ''}
          <input class="value ov-field" value={now} data-now={now} placeholder={group.kind === 'same' ? 'none' : hint(group)} onkeydown={key} onblur={(e) => { const g = e.currentTarget.value.trim(); if (g !== now) edit({ edit: 'set_group', samples: data.selection, group: g || null }); }} data-testid="data-bulk-group" />
        {:else}<span class="value">{group.kind === 'same' ? (group.value ?? 'none') : hint(group)}</span>{/if}
      </label>
      {#if row?.derived_from}<div class="line"><span class="name">Derived from</span><span class="value font-mono">{row.derived_from}</span></div>{/if}

      {#each header.fields as f (f.id)}
        {@const of = common(chosen, (r) => r.metadata?.[f.id])}
        {@const allowed = f.kind === 'boolean' ? ['yes', 'no'] : (f.allowed ?? [])}
        {@const now = of.kind === 'same' && of.value !== undefined && typeof of.value !== 'object' ? field(of.value) : ''}
        <div class="line" title={f.description}>
          <span class="name"><span class="truncate">{f.name}</span></span>
          {#if !data.draft}
            <span class="value" class:text-muted-foreground={now === ''}>{now ? `${now}${f.unit ? ` ${f.unit}` : ''}` : hint(of)}</span>
          {:else}
            <div class="value flex items-center gap-1">
              {#if f.kind === 'choice' || f.kind === 'boolean'}
                <Select class="min-w-0 flex-1" aria-label={f.name} value={now === '' ? '…' : now} onchange={(e) => set(f, e.currentTarget.value, now)} data-testid="data-bulk-{f.id}">
                  {#if now === ''}<option value="…" disabled>{hint(of)}</option>{/if}
                  {#each allowed as a (a)}<option value={a}>{a}</option>{/each}
                  <option value="">no value</option>
                </Select>
              {:else}
                <input class="ov-field min-w-0 flex-1" class:wrong={refused[f.id] !== undefined} aria-label={f.name} aria-invalid={refused[f.id] !== undefined} value={now} data-now={now} placeholder={f.kind === 'timestamp' && of.kind === 'same' ? '2026-12-12T08:00:00Z' : hint(of, f.unit)} onkeydown={key} onblur={(e) => set(f, e.currentTarget.value, now)} data-testid="data-bulk-{f.id}" />
              {/if}
              <button class="quiet" title="Marks the value as unknown, which is distinct from missing. The text in the field is recorded as the reason." aria-label="{f.name} is marked unknown" onpointerdown={(e) => e.preventDefault()} onclick={(e) => unknown(f, e.currentTarget.parentElement?.querySelector('input') ?? null)} data-testid="data-unknown-{f.id}"><HelpCircle class="size-3.5" /></button>
            </div>
          {/if}
          {#if refused[f.id]}<p class="col-span-2 text-destructive" role="alert">{refused[f.id]}</p>{/if}
        </div>
      {/each}

      <div class="line">
        <span class="name">Review</span>
        {#if data.draft}
          <Select class="value ov-field" aria-label="Review" value={reviewed.kind === 'same' && reviewed.value && STATES.includes(reviewed.value) ? reviewed.value : '…'} onchange={(e) => edit({ edit: 'set_state', samples: data.selection, state: e.currentTarget.value as ReviewState })} data-testid="data-bulk-state">
            <option value="…" disabled>{reviewed.kind === 'same' ? (reviewed.value ? words(reviewed.value) : 'not begun') : hint(reviewed)}</option>
            {#each STATES as s (s)}<option value={s}>{titled(s)}</option>{/each}
          </Select>
        {:else}<span class="value">{reviewed.kind === 'same' ? (reviewed.value ? words(reviewed.value) : 'not begun') : hint(reviewed)}</span>{/if}
      </div>
    </div>

    {#if row?.annotations?.some((a) => !isLabel.has(a.class))}
      <h3 class="ov-section">Annotations</h3>
      <ul class="px-3">
        {#each row.annotations.filter((a) => !isLabel.has(a.class)) as a, i (i)}
          <li class="flex items-center gap-1.5 truncate py-0.5">
            <span class="size-2 shrink-0 rounded-full" style:background={data.classes.get(a.class)?.color ?? 'var(--muted-foreground)'}></span>
            <span class="truncate">{data.className(a.class)}</span>
            <span class="ml-auto shrink-0 text-muted-foreground">{words(a.state)}, {a.source}{a.score === undefined ? '' : `, ${number(a.score)}`}{a.text ? `, “${a.text}”` : ''}</span>
          </li>
        {/each}
      </ul>
    {/if}

    <div class="mt-3 flex flex-wrap items-center gap-1 px-3" data-testid={data.draft ? 'data-bulk' : undefined}>
      {#if row}<Button variant="ghost" size="xs" aria-expanded={history !== null} onclick={async () => (history = history ? null : await data.answer({ op: 'history', sample: row.id }))} data-testid="data-history-show">History</Button>{/if}
      {#if data.draft}
        <Button variant="ghost" size="xs" title="Calibration of the images, identified by its checksum" onclick={calibrate} data-testid="data-bulk-calibration">Calibration…</Button>
        <Button variant="ghost" size="xs" title="Removes the calibration from the selected samples" onclick={() => edit({ edit: 'set_calibration', samples: data.selection, calibration: null })}>No calibration</Button>
        <Button class="ml-auto text-destructive" size="icon-xs" variant="ghost" title="Remove from the draft" aria-label="Remove from the draft" onclick={remove} data-testid="data-remove"><Trash2 /></Button>
      {/if}
    </div>
    {#if history}
      <ul class="mt-1 max-h-48 overflow-y-auto px-3" data-testid="data-history">
        {#each history as h, i (i)}
          <li class="truncate py-0.5" title={h.at}><span class="text-muted-foreground">{h.at.slice(0, 16).replace('T', ' ')} {h.by.name}{h.by.agent ? ' (agent)' : ''}</span> {h.summary}</li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .line {
    display: grid;
    grid-template-columns: minmax(4.5rem, 34%) minmax(0, 1fr);
    align-items: start;
    column-gap: 0.5rem;
    padding: 0.125rem 0.75rem;
  }
  .name {
    display: flex;
    align-items: center;
    min-width: 0;
    height: 1.5rem;
    color: var(--muted-foreground);
  }
  .value {
    min-width: 0;
    min-height: 1.5rem;
    line-height: 1.5rem;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    max-width: 100%;
    height: 1.375rem;
    padding: 0 0.4375rem;
    border-radius: 999px;
    background: var(--chosen);
  }
  /* Only some of them have it. */
  .chip.some {
    background: none;
    box-shadow: inset 0 0 0 1px var(--border);
    color: var(--muted-foreground);
  }
  .chip button {
    border-radius: 999px;
    color: var(--muted-foreground);
  }
  .chip button:hover {
    color: var(--foreground);
  }
  .wrong {
    box-shadow: inset 0 0 0 1px var(--destructive);
  }
  .quiet {
    flex: none;
    padding: 3px;
    border-radius: var(--radius-sm);
    color: var(--muted-foreground);
    opacity: 0.6;
  }
  .quiet:hover,
  .quiet:focus-visible {
    opacity: 1;
    background: var(--accent);
  }
</style>
