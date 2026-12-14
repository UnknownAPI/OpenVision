<script lang="ts">
  // What is shown: conditions all of which hold, the order and groups. A
  // condition is the service's own; this only fills one in.
  import ArrowUpDown from '@lucide/svelte/icons/arrow-up-down';
  import ListFilter from '@lucide/svelte/icons/list-filter';
  import Search from '@lucide/svelte/icons/search';
  import X from '@lucide/svelte/icons/x';
  import type { Condition } from '$lib/bindings/data/Condition';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { SavedView } from '$lib/bindings/data/SavedView';
  import type { Source } from '$lib/bindings/data/Source';
  import type { Status } from '$lib/bindings/data/Status';
  import type { ValueTest } from '$lib/bindings/data/ValueTest';
  import type { Loose } from '$lib/backend/data';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { describeCondition, identifier, parseField, words } from './show';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);

  const STATES: ReviewState[] = ['proposed', 'in_progress', 'awaiting_review', 'accepted', 'rejected', 'needs_correction'];
  const STATUS: Status[] = ['unannotated', ...STATES];
  const SOURCES: Source[] = ['human', 'import', 'classical', 'model', 'propagation', 'reference'];

  let kind = $state('annotations');
  let negate = $state(false);
  let text = $state('');
  let review = $state('');
  let source = $state('');
  let test = $state<ValueTest['test']>('contains');
  let low = $state('');
  let high = $state('');
  const chosen = $derived(kind.startsWith('field:') ? header.fields.find((f) => `field:${f.id}` === kind) : undefined);
  const numeric = $derived(chosen?.kind === 'number' || chosen?.kind === 'integer');

  const limit = (t: string) => (t.trim() === '' || !Number.isFinite(Number(t)) ? undefined : Number(t));

  /** `null`: not enough was filled in. */
  function made(): Condition | null {
    const [minimum, maximum] = [limit(low), limit(high)];
    if (kind === 'text') return text.trim() ? { is: 'text', contains: text.trim() } : null;
    if (kind === 'tag') return text.trim() ? { is: 'tag', tag: text.trim() } : null;
    if (kind === 'partition') return text ? { is: 'partition', partition: text } : { is: 'partition' };
    if (kind === 'group') return text.trim() ? { is: 'group', group: text.trim() } : { is: 'group' };
    if (kind === 'status') return { is: 'status', status: (text || 'unannotated') as Status };
    if (kind === 'derived') return { is: 'derived' };
    if (kind === 'annotations') {
      return {
        is: 'annotations',
        filter: {
          ...(text ? { class: text } : {}),
          ...(review ? { state: review as ReviewState } : {}),
          ...(source ? { source: source as Source } : {}),
          ...(minimum === undefined ? {} : { minimum_score: minimum }),
          ...(maximum === undefined ? {} : { maximum_score: maximum }),
        },
      };
    }
    if (kind === 'measurement') {
      return {
        is: 'annotations',
        filter: {
          ...(text.trim() ? { quantity: text.trim() } : {}),
          ...(minimum === undefined ? {} : { minimum_value: minimum }),
          ...(maximum === undefined ? {} : { maximum_value: maximum }),
        },
      };
    }
    if (!chosen) return null;
    const on = (value: ValueTest): Condition => ({ is: 'field', field: chosen.id, value });
    if (test === 'missing' || test === 'unknown' || test === 'known') return on({ test });
    if (chosen.kind === 'timestamp') return on({ test: 'during', ...(low.trim() ? { from: low.trim() } : {}), ...(high.trim() ? { to: high.trim() } : {}) });
    if (numeric) return on({ test: 'between', ...(minimum === undefined ? {} : { minimum }), ...(maximum === undefined ? {} : { maximum }) });
    if (chosen.kind === 'text' && test === 'contains') return text.trim() ? on({ test: 'contains', text: text.trim() }) : null;
    const value = parseField(chosen.kind, text);
    return value === null || value === undefined ? null : on({ test: 'one_of', values: [value] });
  }
  /** What is still missing for a condition, in words. */
  const ready = $derived(made() !== null);
  async function add(): Promise<void> {
    const condition = made();
    if (!condition) return;
    open = null;
    await data.filter([...data.conditions, negate ? { is: 'not', of: condition } : condition]);
    text = '';
    low = '';
    high = '';
    negate = false;
  }

  let viewName = $state('');
  async function save(): Promise<void> {
    const name = viewName.trim();
    const view: SavedView = { id: identifier(name), name, query: data.query, sort: data.sort, ...(data.groupBy ? { group_by: data.groupBy } : {}) };
    if (view.id && (await data.edit({ edit: 'save_view', view }))) viewName = '';
  }

  /** It keeps its identifier: what refers to it still finds it. */
  function rename(view: SavedView, field: HTMLInputElement): void {
    const name = field.value.trim();
    if (name === '') field.value = view.name;
    else if (name !== view.name) void data.edit({ edit: 'save_view', view: { ...view, name } as Loose<SavedView> });
  }

  const SORTS = ['id', 'name', 'added', 'partition', 'group', 'status', 'annotations', 'width', 'height', 'score'];
  const GROUPS = ['partition', 'class', 'status', 'group', 'tag', 'origin'];

  /** One sheet at a time; a press elsewhere or Escape puts it away. */
  let open = $state<'filter' | 'order' | null>(null);
  let around = $state<HTMLElement>();
  const turn = (what: 'filter' | 'order') => (open = open === what ? null : what);
  function away(event: PointerEvent): void {
    if (open !== null && event.target instanceof Node && !around?.contains(event.target)) open = null;
  }

  // What is typed is looked for when the hand rests.
  const WAITS = 200;
  let waits: ReturnType<typeof setTimeout> | undefined;
  function typed(words: string, now = false): void {
    clearTimeout(waits);
    if (now) void data.find(words);
    else waits = setTimeout(() => void data.find(words), WAITS);
  }
  const ordered = $derived(data.sort[0] !== undefined || data.groupBy !== null);
</script>

<svelte:window onpointerdown={away} onkeydowncapture={(e) => { if (open !== null && e.key === 'Escape') { e.stopPropagation(); open = null; } }} />

<div class="contents" data-testid="data-filter" bind:this={around}>
  <label class="relative w-52 shrink-0">
    <Search class="pointer-events-none absolute top-1.5 left-2 size-3.5 text-muted-foreground" />
    <input class="ov-select h-6.5 w-full !pl-7" type="search" placeholder="Find samples" aria-label="Find samples by name, tag or text" value={data.search} oninput={(e) => typed(e.currentTarget.value)} onkeydown={(e) => e.key === 'Enter' && typed(e.currentTarget.value, true)} spellcheck={false} data-testid="data-search" />
  </label>
  <div class="relative shrink-0">
    <Button variant="ghost" size="xs" aria-expanded={open === 'filter'} title="Only samples that fulfil a condition" onclick={() => turn('filter')} data-testid="data-filter-open"><ListFilter />Filter</Button>
    <form
      class="ov-float absolute top-full left-0 z-30 mt-1 flex w-72 flex-col gap-1.5 p-3 [&_select]:w-full [&_input:not([type=checkbox])]:w-full"
      class:hidden={open !== 'filter'}
      data-opener="data-filter-open"
      onsubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
    <select class="ov-select" bind:value={kind} onchange={() => (text = '')} aria-label="Filter by" data-testid="data-filter-kind">
      <option value="text">Text</option>
      <option value="annotations">Annotation</option>
      <option value="status">Status</option>
      <option value="partition">Partition</option>
      <option value="tag">Tag</option>
      <option value="group">Group</option>
      <option value="measurement">Measurement</option>
      <option value="derived">Derived sample</option>
      {#each header.fields as f (f.id)}<option value="field:{f.id}">{f.name}</option>{/each}
    </select>
    {#if kind === 'annotations'}
      <select class="ov-select" bind:value={text} aria-label="Class" data-testid="data-filter-class">
        <option value="">any class</option>
        {#each header.schema.classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
      </select>
      <select class="ov-select" bind:value={review} aria-label="Review state">
        <option value="">any state</option>
        {#each STATES as s (s)}<option value={s}>{words(s)}</option>{/each}
      </select>
      <select class="ov-select" bind:value={source} aria-label="Source">
        <option value="">any source</option>
        {#each SOURCES as s (s)}<option value={s}>{s}</option>{/each}
      </select>
    {:else if kind === 'status'}
      <select class="ov-select" bind:value={text} aria-label="Status">
        <option value="">unannotated</option>
        {#each STATUS.slice(1) as s (s)}<option value={s}>{words(s)}</option>{/each}
      </select>
    {:else if kind === 'partition'}
      <select class="ov-select" bind:value={text} aria-label="Partition" data-testid="data-filter-partition">
        <option value="">none</option>
        {#each header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
    {:else if chosen}
      <select class="ov-select" bind:value={test} aria-label="Test">
        <option value="contains">{numeric ? 'between' : chosen.kind === 'timestamp' ? 'during' : chosen.kind === 'text' ? 'contains' : 'is'}</option>
        {#if chosen.kind === 'text'}<option value="one_of">is</option>{/if}
        <option value="known">is known</option>
        <option value="unknown">is unknown</option>
        <option value="missing">is missing</option>
      </select>
      {#if test === 'contains' || test === 'one_of'}
        {#if chosen.kind === 'choice'}
          <select class="ov-select" bind:value={text} aria-label="Value">
            {#each chosen.allowed ?? [] as a (a)}<option value={a}>{a}</option>{/each}
          </select>
        {:else if chosen.kind === 'boolean'}
          <select class="ov-select" bind:value={text} aria-label="Value"><option value="yes">yes</option><option value="no">no</option></select>
        {:else if chosen.kind === 'text'}
          <input class="ov-select w-32" bind:value={text} aria-label="Value" data-testid="data-filter-value" />
        {/if}
      {/if}
    {:else if kind !== 'derived'}
      <input class="ov-select w-36" bind:value={text} aria-label="Value" data-testid="data-filter-value" />
    {/if}
    <div class="flex gap-1.5 empty:hidden">
    {#if kind === 'annotations' || kind === 'measurement' || ((numeric || chosen?.kind === 'timestamp') && test === 'contains')}
      <input class="ov-select w-0 flex-1" bind:value={low} placeholder={kind === 'annotations' ? 'score from' : 'from'} aria-label="From" data-testid="data-filter-from" />
      <input class="ov-select w-0 flex-1" bind:value={high} placeholder="to" aria-label="To" data-testid="data-filter-to" />
    {/if}
    </div>
    <div class="flex items-center justify-between pt-1">
      <label class="flex items-center gap-1.5" title="Those for which it does not hold"><input type="checkbox" bind:checked={negate} />not</label>
      <Button size="xs" type="submit" disabled={!ready} title={ready ? '' : 'Say first what is looked for'} data-testid="data-filter-add">Add</Button>
    </div>
    </form>
  </div>
  <div class="flex min-w-0 flex-1 flex-wrap items-center gap-1">
    {#each data.conditions as c, i (i)}
      <span class="flex h-5.5 items-center gap-1 rounded-full bg-chosen pr-1 pl-2.5" data-testid="data-condition">
        {describeCondition(c, header)}
        <button class="rounded-full p-0.5 hover:bg-accent" aria-label="Remove this condition" onclick={() => data.filter(data.conditions.filter((_, j) => j !== i))}><X class="size-3" /></button>
      </span>
    {/each}
  </div>
  <div class="relative shrink-0">
    <Button variant="ghost" size="xs" class={ordered ? 'text-primary' : ''} aria-expanded={open === 'order'} title="Order, groups, and views that are kept" onclick={() => turn('order')} data-testid="data-order-open"><ArrowUpDown />View</Button>
    <div class="ov-float absolute top-full right-0 z-30 mt-1 flex w-60 flex-col gap-1.5 p-3 [&_select]:w-full" class:hidden={open !== 'order'} data-opener="data-order-open">
    <select
      class="ov-select"
      aria-label="Order"
      value={data.sort[0]?.by ?? ''}
      onchange={(e) => data.order(e.currentTarget.value ? [{ by: e.currentTarget.value, descending: data.sort[0]?.descending ?? false }] : [])}
      data-testid="data-sort"
    >
      <option value="">as added</option>
      {#each SORTS as s (s)}<option value={s}>by {s}</option>{/each}
      {#each header.fields as f (f.id)}<option value="field:{f.id}">by {f.name}</option>{/each}
    </select>
    {#if data.sort[0]}
      <label class="flex items-center gap-1.5">
        <input type="checkbox" checked={data.sort[0].descending ?? false} onchange={(e) => data.order([{ by: data.sort[0]!.by, descending: e.currentTarget.checked }])} />last first
      </label>
    {/if}
    <select class="ov-select" aria-label="Group" value={data.groupBy ?? ''} onchange={(e) => data.group(e.currentTarget.value || null)} data-testid="data-group">
      <option value="">no groups</option>
      {#each GROUPS as g (g)}<option value={g}>group by {g}</option>{/each}
      {#each header.fields as f (f.id)}<option value="field:{f.id}">group by {f.name}</option>{/each}
    </select>
    <select
      class="ov-select"
      aria-label="Saved views"
      value=""
      onchange={(e) => {
        const view = header.views.find((v) => v.id === e.currentTarget.value);
        if (view) void data.applyView(view);
        e.currentTarget.value = '';
      }}
      data-testid="data-views"
    >
      <option value="">saved views</option>
      {#each header.views as v (v.id)}<option value={v.id}>{v.name}</option>{/each}
    </select>
    {#if data.draft && header.views.length > 0}
      <details>
        <summary class="cursor-pointer text-[11px] text-muted-foreground" data-testid="data-views-manage">Rename or remove saved views</summary>
        {#each header.views as v (v.id)}
          <div class="mt-1 flex items-center gap-1">
            <input class="ov-select min-w-0 flex-1" value={v.name} aria-label="Name of the view {v.name}" onchange={(e) => rename(v, e.currentTarget)} data-testid="data-view-rename-{v.id}" />
            <button class="rounded-md p-1 text-muted-foreground hover:bg-accent hover:text-foreground" title="Remove this view; the samples stay" aria-label="Remove the view {v.name}" onclick={() => data.edit({ edit: 'remove_view', view: v.id })} data-testid="data-view-remove-{v.id}"><X class="size-3" /></button>
          </div>
        {/each}
      </details>
    {/if}
      <div class="flex gap-1">
    {#if data.draft && (data.asked.length > 0 || data.sort.length > 0 || data.groupBy)}
      <input class="ov-select min-w-0 flex-1" bind:value={viewName} placeholder="save as…" aria-label="Name of the view" data-testid="data-view-name" />
      <Button variant="ghost" size="xs" disabled={viewName.trim() === ''} onclick={save} data-testid="data-view-save">Save</Button>
    {/if}
      </div>
    </div>
  </div>
</div>
