<script lang="ts">
  // The samples a filter finds, as pictures or a table. Only what is on
  // screen exists in the page, whatever the size of the dataset.
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import LayoutGrid from '@lucide/svelte/icons/layout-grid';
  import Rows3 from '@lucide/svelte/icons/rows-3';
  import { onMount, tick } from 'svelte';
  import type { Row } from '$lib/bindings/data/Row';
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import { carry } from '$lib/graph/carry.svelte';
  import { sampleItem } from '$lib/shell/sample';
  import type { DataModel } from '$lib/state/data.svelte';
  import DataFilter from './DataFilter.svelte';
  import DataSelection from './DataSelection.svelte';
  import DataThumb from './DataThumb.svelte';
  import { field, words } from './show';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);

  const table = $derived(data.look.table);
  const size = $derived(data.look.size);
  let width = $state(600);
  let height = $state(400);
  const top = $derived(data.look.top);
  let scroller = $state<HTMLDivElement | null>(null);
  // Where one was: the list is as it was left, also after a sample was worked on.
  $effect(() => {
    const [box, to] = [scroller, data.look.top];
    if (box && Math.abs(box.scrollTop - to) > 1) box.scrollTop = to;
  });
  onMount(() => {
    const on = data.annotate.index;
    if (on !== null && data.annotate.id !== null && data.row(on)?.id === data.annotate.id) void tick().then(() => show(on));
  });
  /** Brings a sample into sight, if it is not. */
  function show(index: number): void {
    const y = Math.floor(index / columns) * rowHeight;
    if (scroller && (y < top || y + rowHeight > top + height)) scroller.scrollTop = Math.max(0, y - height / 2);
  }
  /** Larger or smaller, and the sample at the top stays there. */
  function resize(to: number): void {
    const line = Math.floor(top / rowHeight) * columns;
    data.look.size = to;
    void tick().then(() => {
      if (scroller) scroller.scrollTop = Math.floor(line / columns) * rowHeight;
    });
  }

  const ROW = 24;
  const columns = $derived(table ? 1 : Math.max(1, Math.floor(width / (size + 8))));
  const rowHeight = $derived(table ? ROW : size + 40);
  const lines = $derived(Math.ceil(data.total / columns));
  // Some lines around the visible ones, so that scrolling shows no gaps.
  const first = $derived(Math.max(0, Math.floor(top / rowHeight) - 2) * columns);
  const last = $derived(Math.min(data.total, (Math.ceil((top + height) / rowHeight) + 2) * columns));
  $effect(() => {
    void data.pages;
    if (last > first) data.need(first, last - 1);
  });
  // A card that leaves at one end is the one that comes in at the other: as
  // many elements as fit, each for one place in turn.
  const places = $derived((Math.ceil(height / rowHeight) + 5) * columns);
  const at = $derived((card: number) => first + ((((card - first) % places) + places) % places));

  const isSelected = (row: Row | undefined) => row !== undefined && (data.allSelected || data.selected.has(row.id));
  function take(e: PointerEvent, row: Row | undefined): void {
    if (row) carry.press(e, sampleItem(data.app.bench, row), data.app);
  }
  function pick(e: MouseEvent, index: number): void {
    if (e.detail > 0 && carry.moved) return;
    data.pick(index, e.shiftKey ? 'range' : e.ctrlKey || e.metaKey ? 'toggle' : 'one');
  }
  function annotate(index: number): void {
    const row = data.row(index);
    if (!row) return;
    void data.annotate.open(row.id, index);
    data.go('annotate');
  }
  function key(e: KeyboardEvent): void {
    const at = data.anchor ?? -1;
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: columns, ArrowUp: -columns }[e.key];
    if (by !== undefined) {
      const next = Math.min(data.total - 1, Math.max(0, at + by));
      data.pick(next, 'one');
      show(next);
    } else if (e.key === 'Enter' && at >= 0) annotate(at);
    else if (e.key.toLowerCase() === 'a' && (e.ctrlKey || e.metaKey)) data.selectAll();
    else if (e.key === 'Escape') data.clearSelection();
    else return;
    e.preventDefault();
  }
  const colours = (row: Row) => [...new Set((row.annotations ?? []).flatMap((a) => data.classes.get(a.class)?.color ?? []))].slice(0, 4);
  const labels = (row: Row) => [...new Set((row.annotations ?? []).map((a) => a.class))].map((c) => data.className(c));
  /** Upwards, downwards, as added. */
  function turn(by: string): void {
    const now = data.sort[0]?.by === by ? data.sort[0] : null;
    void data.order(now === null ? [{ by, descending: false }] : now.descending ? [] : [{ by, descending: true }]);
  }
</script>

{#snippet column(by: string, title: string, width: string, says = '')}
  {@const now = data.sort[0]?.by === by ? data.sort[0] : null}
  <button class="flex shrink-0 items-center gap-0.5 text-left hover:text-foreground {width}" class:text-foreground={now !== null} aria-label="Order by {title}{now ? (now.descending ? ', downwards now' : ', upwards now') : ''}" title={says} onclick={() => turn(by)} data-testid="data-column-{by}">
    <span class="truncate">{title}</span>{#if now}{#if now.descending}<ChevronDown class="size-3 shrink-0" />{:else}<ChevronUp class="size-3 shrink-0" />{/if}{/if}
  </button>
{/snippet}

<div class="flex h-full min-h-0 flex-col">
  <div class="flex min-h-9 shrink-0 items-center gap-1.5 px-3 pb-1.5">
    <DataFilter {data} />
    {#if !table}<input class="w-20 accent-primary" type="range" min="80" max="280" step="20" value={size} oninput={(e) => resize(e.currentTarget.valueAsNumber)} aria-label="Size of the pictures" title="Size of the pictures" />{/if}
    <div class="ov-pick shrink-0" role="group" aria-label="Pictures or a table">
      <button aria-pressed={!table} title="Pictures" aria-label="Pictures" onclick={() => (data.look.table = false)}><LayoutGrid class="size-3.5" /></button>
      <button aria-pressed={table} title="Table" aria-label="Table" onclick={() => (data.look.table = true)} data-testid="data-table"><Rows3 class="size-3.5" /></button>
    </div>
  </div>
  <Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1 border-t">
    {#if data.groupBy}
      <Resizable.Pane defaultSize={14} minSize={8} order={1}>
        <div class="h-full overflow-y-auto" data-testid="data-groups">
          <button class="flex w-full justify-between px-2 py-1 hover:bg-accent" class:bg-accent={data.inGroup === null} onclick={() => data.group(data.groupBy)}>everything</button>
          {#each data.groups as g (g.value)}
            <button
              class="flex w-full justify-between gap-2 px-2 py-1 text-left hover:bg-accent"
              class:bg-accent={data.inGroup !== null && data.inGroup.value === g.value}
              onclick={() => data.group(data.groupBy, g)}
            >
              <span class="truncate">{g.value === null ? 'none' : data.groupBy === 'class' ? data.className(g.value) : words(g.value)}</span>
              <span class="text-muted-foreground">{g.samples}</span>
            </button>
          {/each}
        </div>
      </Resizable.Pane>
      <Resizable.Handle />
    {/if}
    <Resizable.Pane defaultSize={74} minSize={30} order={2}>
      <div class="flex h-full min-h-0 flex-col">
        <div class="flex h-7 shrink-0 items-center gap-2 px-3 text-muted-foreground">
          {#if data.before}<Button variant="outline" size="xs" title="With the filter there was" onclick={() => data.back()} data-testid="data-back">Back</Button><span class="text-foreground">Only those that were meant:</span>{/if}
          <span data-testid="data-total">{data.total} of {data.overview!.samples} samples</span>
          {#if data.selectedCount > 0}<span class="font-medium text-foreground" data-testid="data-selected">{data.selectedCount} selected</span>{/if}
          <Button variant="ghost" size="xs" disabled={data.total === 0} title="Every sample that is found, whether it is loaded or not (Ctrl+A)" onclick={() => data.selectAll()} data-testid="data-select-all">Select all</Button>
          {#if data.selectedCount > 0}<Button variant="ghost" size="xs" title="Escape" onclick={() => data.clearSelection()}>Select none</Button>{/if}
        </div>
        {#if table}
          <div class="flex h-6 shrink-0 items-center gap-2 border-b px-2 text-[11px] text-muted-foreground" data-testid="data-columns">
            {@render column('id', 'id', 'w-16')}
            {@render column('name', 'name', 'w-40')}
            {@render column('partition', 'partition', 'w-20')}
            {@render column('annotations', 'classes', 'w-40', 'Ordered by how many annotations there are')}
            {#each header.fields.slice(0, 6) as f (f.id)}{@render column(`field:${f.id}`, f.unit ? `${f.name} (${f.unit})` : f.name, 'w-24')}{/each}
            <span>tags</span>
          </div>
        {/if}
        <!-- The ground is opaque on purpose: without one the browser paints the
             whole list again for every turn of the wheel, one frame each. -->
        <div
          bind:this={scroller}
          bind:clientWidth={width}
          bind:clientHeight={height}
          class="min-h-0 flex-1 overflow-y-auto bg-background outline-none focus-visible:ring-1 focus-visible:ring-ring"
          onscroll={(e) => (data.look.top = e.currentTarget.scrollTop)}
          onkeydown={key}
          role="listbox"
          aria-multiselectable="true"
          aria-label="Samples"
          tabindex="0"
          data-testid="data-samples"
        >
          <div class="relative" data-exact style:height="{lines * rowHeight}px">
            {#each { length: places }, card (card)}
              {@const index = at(card)}
              {@const row = data.row(index)}
              {#if index >= last}<!-- nothing lies there -->
              {:else if table}
                <button
                  class="absolute flex w-full items-center gap-2 border-b px-2 text-left hover:bg-accent {isSelected(row) ? 'bg-primary/20' : ''}"
                  style:top="{index * ROW}px"
                  style:height="{ROW}px"
                  role="option"
                  tabindex="-1"
                  onpointerdown={(e) => take(e, row)}
                  onpointerup={() => scroller?.focus({ preventScroll: true })}
                  aria-selected={isSelected(row)}
                  onclick={(e) => pick(e, index)}
                  ondblclick={() => annotate(index)}
                  data-testid="data-sample"
                  data-sample={row?.id}
                >
                  {#if row}
                    <span class="w-16 shrink-0 truncate font-mono text-[11px] text-muted-foreground">{row.id}</span>
                    <span class="w-40 shrink-0 truncate">{row.name}</span>
                    <span class="w-20 shrink-0 truncate">{row.partition ?? '—'}</span>
                    <span class="w-40 shrink-0 truncate">{labels(row).join(', ') || '—'}</span>
                    {#each header.fields.slice(0, 6) as f (f.id)}<span class="w-24 shrink-0 truncate" title={f.name}>{field(row.metadata?.[f.id]) || '—'}</span>{/each}
                    <span class="truncate text-muted-foreground">{(row.tags ?? []).join(', ')}</span>
                  {/if}
                </button>
              {:else}
                <button
                  class="absolute flex flex-col gap-0.5 rounded-lg p-1 text-left {isSelected(row) ? 'bg-chosen ring-[1.5px] ring-primary' : 'hover:bg-accent'}"
                  style:left="{(index % columns) * (size + 8) + 4}px"
                  style:top="{Math.floor(index / columns) * rowHeight + 4}px"
                  style:width="{size}px"
                  style:height="{rowHeight - 6}px"
                  role="option"
                  tabindex="-1"
                  onpointerdown={(e) => take(e, row)}
                  onpointerup={() => scroller?.focus({ preventScroll: true })}
                  aria-selected={isSelected(row)}
                  onclick={(e) => pick(e, index)}
                  ondblclick={() => annotate(index)}
                  data-testid="data-sample"
                  data-sample={row?.id}
                >
                  {#if row}
                    <div class="min-h-0 w-full flex-1 overflow-hidden rounded-md"><DataThumb {data} {row} /></div>
                    <span class="w-full shrink-0 truncate px-0.5 text-[11px] leading-4" title="{row.name} ({row.id})">{row.name}</span>
                    <span class="flex w-full shrink-0 items-center gap-1 px-0.5 text-[11px] leading-4 text-muted-foreground">
                      {#each colours(row) as c (c)}<i class="size-1.5 shrink-0 rounded-full" style:background={c}></i>{/each}
                      <span class="truncate">{[row.partition, ...labels(row)].filter(Boolean).join(' · ') || 'not annotated'}</span>
                    </span>
                  {/if}
                </button>
              {/if}
            {/each}
          </div>
          {#if data.total === 0}
            <p class="p-6 text-center text-muted-foreground" data-testid="data-none">
              {data.overview!.samples === 0 ? 'There are no samples yet.' : 'No sample is like that.'}
              {#if data.overview!.samples === 0}<Button class="ml-1" size="xs" variant="outline" onclick={() => data.follow('setup', () => (data.setup = 'import'))}>Import images…</Button>
              {:else}<Button class="ml-1" size="xs" variant="outline" onclick={async () => { data.search = ''; await data.filter([]); }}>Show all again</Button>{/if}
            </p>
          {/if}
        </div>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={26} minSize={14} order={3}><DataSelection {data} {annotate} /></Resizable.Pane>
  </Resizable.PaneGroup>
</div>
