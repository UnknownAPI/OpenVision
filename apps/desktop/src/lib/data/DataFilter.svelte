<script lang="ts">
  // What is shown: conditions all of which hold, the order and groups. A
  // condition is the service's own; this only fills one in.
  import { Popup } from '$lib/components/ui/popup';
  import ArrowUpDown from '@lucide/svelte/icons/arrow-up-down';
  import ListFilter from '@lucide/svelte/icons/list-filter';
  import Search from '@lucide/svelte/icons/search';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import FilterForm from './FilterForm.svelte';
  import { describeCondition } from './show';
  import ViewForm from './ViewForm.svelte';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);

  /** One sheet at a time; a press elsewhere or Escape puts it away. */
  let open = $state<'filter' | 'order' | null>(null);
  let filterButton = $state<HTMLElement | null>(null);
  let orderButton = $state<HTMLElement | null>(null);
  const turn = (what: 'filter' | 'order') => (open = open === what ? null : what);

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

<div class="contents" data-testid="data-filter">
  <label class="relative w-52 shrink-0">
    <Search class="pointer-events-none absolute top-1.5 left-2 size-3.5 text-muted-foreground" />
    <input class="ov-field h-6.5 w-full !pl-7" type="search" placeholder="Find samples" aria-label="Search samples by name, tag or text" value={data.search} oninput={(e) => typed(e.currentTarget.value)} onkeydown={(e) => e.key === 'Enter' && typed(e.currentTarget.value, true)} spellcheck={false} data-testid="data-search" />
  </label>
  <div class="shrink-0">
    <Button bind:ref={filterButton} variant="ghost" size="xs" aria-expanded={open === 'filter'} title="Filter samples by a condition" onclick={() => turn('filter')} data-testid="data-filter-open"><ListFilter />Filter</Button>
    <Popup anchor={filterButton ?? undefined} open={open === 'filter'} opener="data-filter-open" label="Filter" role="dialog" onclose={() => (open = null)}>
      <FilterForm {data} class="p-3" onadd={() => (open = null)} />
    </Popup>
  </div>
  <div class="flex min-w-0 flex-1 flex-wrap items-center gap-1">
    {#each data.conditions as c, i (i)}
      <span class="flex h-5.5 items-center gap-1 rounded-full bg-chosen pr-1 pl-2.5" data-testid="data-condition">
        {describeCondition(c, header)}
        <button class="rounded-full p-0.5 hover:bg-accent" aria-label="Remove filter" onclick={() => data.filter(data.conditions.filter((_, j) => j !== i))}><X class="size-3" /></button>
      </span>
    {/each}
  </div>
  <div class="shrink-0">
    <Button bind:ref={orderButton} variant="ghost" size="xs" class={ordered ? 'text-primary' : ''} aria-expanded={open === 'order'} title="Sort, group and saved views" onclick={() => turn('order')} data-testid="data-order-open"><ArrowUpDown />View</Button>
    <Popup anchor={orderButton ?? undefined} open={open === 'order'} opener="data-order-open" align="end" label="View" role="dialog" onclose={() => (open = null)}><ViewForm {data} class="p-3" /></Popup>
  </div>
</div>
