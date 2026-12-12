<script lang="ts">
  // What is shown: conditions all of which hold, the order and groups. A
  // condition is the service's own; this only fills one in.
  import X from '@lucide/svelte/icons/x';
  import type { Condition } from '$lib/bindings/data/Condition';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { SavedView } from '$lib/bindings/data/SavedView';
  import type { Source } from '$lib/bindings/data/Source';
  import type { Status } from '$lib/bindings/data/Status';
  import type { ValueTest } from '$lib/bindings/data/ValueTest';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { describeCondition, identifier, parseField, words } from './show';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);

  const STATES: ReviewState[] = ['proposed', 'in_progress', 'awaiting_review', 'accepted', 'rejected', 'needs_correction'];
  const STATUS: Status[] = ['unannotated', ...STATES];
  const SOURCES: Source[] = ['human', 'import', 'classical', 'model', 'propagation', 'reference'];

  let kind = $state('text');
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
  async function add(): Promise<void> {
    const condition = made();
    if (!condition) return;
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

  const SORTS = ['id', 'name', 'added', 'partition', 'group', 'status', 'annotations', 'width', 'height', 'score'];
  const GROUPS = ['partition', 'class', 'status', 'group', 'tag', 'origin'];
</script>

<div class="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b bg-panel px-2 py-1" data-testid="data-filter">
  <form
    class="flex flex-wrap items-center gap-1"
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
    {#if kind === 'annotations' || kind === 'measurement' || ((numeric || chosen?.kind === 'timestamp') && test === 'contains')}
      <input class="ov-select w-20" bind:value={low} placeholder={kind === 'annotations' ? 'score from' : 'from'} aria-label="From" data-testid="data-filter-from" />
      <input class="ov-select w-20" bind:value={high} placeholder="to" aria-label="To" data-testid="data-filter-to" />
    {/if}
    <label class="flex items-center gap-1"><input type="checkbox" bind:checked={negate} />not</label>
    <Button size="xs" type="submit" data-testid="data-filter-add">Filter</Button>
  </form>
  {#each data.conditions as c, i (i)}
    <span class="flex items-center gap-1 border bg-background px-1.5 py-0.5" data-testid="data-condition">
      {describeCondition(c, header)}
      <button aria-label="Remove this condition" onclick={() => data.filter(data.conditions.filter((_, j) => j !== i))}><X class="size-3" /></button>
    </span>
  {/each}
  <span class="ml-auto flex flex-wrap items-center gap-1">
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
      <label class="flex items-center gap-1">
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
    {#if data.draft && (data.conditions.length > 0 || data.sort.length > 0 || data.groupBy)}
      <input class="ov-select w-28" bind:value={viewName} placeholder="save as…" aria-label="Name of the view" data-testid="data-view-name" />
      <Button variant="ghost" size="xs" disabled={viewName.trim() === ''} onclick={save} data-testid="data-view-save">Save</Button>
    {/if}
  </span>
</div>
