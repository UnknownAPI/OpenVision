<script lang="ts">
  // One condition more that samples must fulfil. It is the service's own; this
  // only fills one in.
  import { Select } from '$lib/components/ui/select';
  import type { Condition } from '$lib/bindings/data/Condition';
  import type { ReviewState } from '$lib/bindings/data/ReviewState';
  import type { Source } from '$lib/bindings/data/Source';
  import type { Status } from '$lib/bindings/data/Status';
  import type { ValueTest } from '$lib/bindings/data/ValueTest';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { parseField, titled } from './show';

  let { data, onadd, class: more = '' }: { data: DataModel; onadd?: () => void; class?: string } = $props();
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
    onadd?.();
    await data.filter([...data.conditions, negate ? { is: 'not', of: condition } : condition]);
    text = '';
    low = '';
    high = '';
    negate = false;
  }
</script>

<form
  class="flex w-72 flex-col gap-1.5 {more} [&_select]:w-full [&_input:not([type=checkbox])]:w-full"
  onsubmit={(e) => {
    e.preventDefault();
    void add();
  }}
>
<Select bind:value={kind} onchange={() => (text = '')} aria-label="Filter by" data-testid="data-filter-kind">
  <option value="text">Text</option>
  <option value="annotations">Annotation</option>
  <option value="status">Status</option>
  <option value="partition">Partition</option>
  <option value="tag">Tag</option>
  <option value="group">Group</option>
  <option value="measurement">Measurement</option>
  <option value="derived">Derived sample</option>
  {#each header.fields as f (f.id)}<option value="field:{f.id}">{f.name}</option>{/each}
</Select>
{#if kind === 'annotations'}
  <Select bind:value={text} aria-label="Class" data-testid="data-filter-class">
    <option value="">any class</option>
    {#each header.schema.classes as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
  </Select>
  <Select bind:value={review} aria-label="Review state">
    <option value="">any state</option>
    {#each STATES as s (s)}<option value={s}>{titled(s)}</option>{/each}
  </Select>
  <Select bind:value={source} aria-label="Source">
    <option value="">any source</option>
    {#each SOURCES as s (s)}<option value={s}>{s}</option>{/each}
  </Select>
{:else if kind === 'status'}
  <Select bind:value={text} aria-label="Status">
    <option value="">unannotated</option>
    {#each STATUS.slice(1) as s (s)}<option value={s}>{titled(s)}</option>{/each}
  </Select>
{:else if kind === 'partition'}
  <Select bind:value={text} aria-label="Partition" data-testid="data-filter-partition">
    <option value="">none</option>
    {#each header.partitions as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
  </Select>
{:else if chosen}
  <Select bind:value={test} aria-label="Test">
    <option value="contains">{numeric ? 'between' : chosen.kind === 'timestamp' ? 'during' : chosen.kind === 'text' ? 'contains' : 'is'}</option>
    {#if chosen.kind === 'text'}<option value="one_of">is</option>{/if}
    <option value="known">has a value</option>
    <option value="unknown">is marked unknown</option>
    <option value="missing">has no value</option>
  </Select>
  {#if test === 'contains' || test === 'one_of'}
    {#if chosen.kind === 'choice'}
      <Select bind:value={text} aria-label="Value">
        {#each chosen.allowed ?? [] as a (a)}<option value={a}>{a}</option>{/each}
      </Select>
    {:else if chosen.kind === 'boolean'}
      <Select bind:value={text} aria-label="Value"><option value="yes">yes</option><option value="no">no</option></Select>
    {:else if chosen.kind === 'text'}
      <input class="ov-field w-32" bind:value={text} aria-label="Value" data-testid="data-filter-value" />
    {/if}
  {/if}
{:else if kind !== 'derived'}
  <input class="ov-field w-36" bind:value={text} aria-label="Value" data-testid="data-filter-value" />
{/if}
<div class="flex gap-1.5 empty:hidden">
{#if kind === 'annotations' || kind === 'measurement' || ((numeric || chosen?.kind === 'timestamp') && test === 'contains')}
  <input class="ov-field w-0 flex-1" bind:value={low} placeholder={kind === 'annotations' ? 'Minimum score' : 'from'} aria-label="From" data-testid="data-filter-from" />
  <input class="ov-field w-0 flex-1" bind:value={high} placeholder="to" aria-label="To" data-testid="data-filter-to" />
{/if}
</div>
<div class="flex items-center justify-between pt-1">
  <label class="flex items-center gap-1.5" title="Samples that do not match the condition"><input type="checkbox" bind:checked={negate} />not</label>
  <Button size="xs" type="submit" disabled={!ready} title={ready ? '' : 'Enter a value first'} data-testid="data-filter-add">Add</Button>
</div>
</form>
