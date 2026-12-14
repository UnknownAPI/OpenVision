<script lang="ts">
  // The samples a filter finds, as pictures or a table. Only what is on
  // screen exists in the page, whatever the size of the dataset.
  import type { Row } from '$lib/bindings/data/Row';
  import { Button } from '$lib/components/ui/button';
  import * as Resizable from '$lib/components/ui/resizable';
  import type { DataModel } from '$lib/state/data.svelte';
  import DataFilter from './DataFilter.svelte';
  import DataSelection from './DataSelection.svelte';
  import DataThumb from './DataThumb.svelte';
  import { field, words } from './show';

  let { data }: { data: DataModel } = $props();
  const header = $derived(data.overview!.header);

  let table = $state(false);
  let size = $state(140);
  let width = $state(600);
  let height = $state(400);
  let top = $state(0);
  let scroller = $state<HTMLDivElement | null>(null);

  const ROW = 24;
  const columns = $derived(table ? 1 : Math.max(1, Math.floor(width / (size + 8))));
  const rowHeight = $derived(table ? ROW : size + 34);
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
  function pick(e: MouseEvent, index: number): void {
    data.pick(index, e.shiftKey ? 'range' : e.ctrlKey || e.metaKey ? 'toggle' : 'one');
  }
  function annotate(index: number): void {
    const row = data.row(index);
    if (!row) return;
    data.tab = 'annotate';
    void data.annotate.open(row.id, index);
  }
  function key(e: KeyboardEvent): void {
    const at = data.anchor ?? -1;
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: columns, ArrowUp: -columns }[e.key];
    if (by !== undefined) {
      const next = Math.min(data.total - 1, Math.max(0, at + by));
      data.pick(next, 'one');
      const y = Math.floor(next / columns) * rowHeight;
      if (scroller && (y < top || y + rowHeight > top + height)) scroller.scrollTop = Math.max(0, y - height / 2);
    } else if (e.key === 'Enter' && at >= 0) annotate(at);
    else if (e.key.toLowerCase() === 'a' && (e.ctrlKey || e.metaKey)) data.selectAll();
    else if (e.key === 'Escape') data.clearSelection();
    else return;
    e.preventDefault();
  }
  const labels = (row: Row) => [...new Set((row.annotations ?? []).map((a) => a.class))].map((c) => data.className(c));
</script>

<div class="flex h-full min-h-0 flex-col">
  <DataFilter {data} />
  <Resizable.PaneGroup direction="horizontal" class="min-h-0 flex-1">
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
        <div class="flex shrink-0 items-center gap-2 border-b px-2 py-1">
          <span data-testid="data-total">{data.total} of {data.overview!.samples} samples</span>
          {#if data.selectedCount > 0}<span class="font-medium" data-testid="data-selected">{data.selectedCount} selected</span>{/if}
          <Button variant="ghost" size="xs" disabled={data.total === 0} onclick={() => data.selectAll()} data-testid="data-select-all">Select all</Button>
          <label class="ml-auto flex items-center gap-1"><input type="checkbox" bind:checked={table} data-testid="data-table" />table</label>
          {#if !table}<input type="range" min="80" max="280" step="20" bind:value={size} aria-label="Size of the pictures" />{/if}
        </div>
        <!-- The ground is opaque on purpose: without one the browser paints the
             whole list again for every turn of the wheel, one frame each. -->
        <div
          bind:this={scroller}
          bind:clientWidth={width}
          bind:clientHeight={height}
          class="min-h-0 flex-1 overflow-y-auto bg-background outline-none focus-visible:ring-1 focus-visible:ring-ring"
          onscroll={(e) => (top = e.currentTarget.scrollTop)}
          onkeydown={key}
          role="listbox"
          aria-multiselectable="true"
          aria-label="Samples"
          tabindex="0"
          data-testid="data-samples"
        >
          <div class="relative" style:height="{lines * rowHeight}px">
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
                  onpointerup={() => scroller?.focus({ preventScroll: true })}
                  aria-selected={isSelected(row)}
                  onclick={(e) => pick(e, index)}
                  ondblclick={() => annotate(index)}
                  data-testid="data-sample"
                  data-sample={row?.id}
                >
                  {#if row}
                    <span class="w-16 shrink-0 font-mono text-[10px] text-muted-foreground">{row.id}</span>
                    <span class="w-40 shrink-0 truncate">{row.name}</span>
                    <span class="w-20 shrink-0 truncate">{row.partition ?? '—'}</span>
                    <span class="w-40 shrink-0 truncate">{labels(row).join(', ') || '—'}</span>
                    {#each header.fields.slice(0, 6) as f (f.id)}<span class="w-24 shrink-0 truncate" title={f.name}>{field(row.metadata?.[f.id]) || '—'}</span>{/each}
                    <span class="truncate text-muted-foreground">{(row.tags ?? []).join(', ')}</span>
                  {/if}
                </button>
              {:else}
                <button
                  class="absolute flex flex-col border p-0.5 text-left {isSelected(row) ? 'border-primary bg-primary/20' : 'border-transparent hover:bg-accent'}"
                  style:left="{(index % columns) * (size + 8) + 4}px"
                  style:top="{Math.floor(index / columns) * rowHeight + 4}px"
                  style:width="{size}px"
                  style:height="{rowHeight - 6}px"
                  role="option"
                  tabindex="-1"
                  onpointerup={() => scroller?.focus({ preventScroll: true })}
                  aria-selected={isSelected(row)}
                  onclick={(e) => pick(e, index)}
                  ondblclick={() => annotate(index)}
                  data-testid="data-sample"
                  data-sample={row?.id}
                >
                  {#if row}
                    <div class="min-h-0 w-full flex-1"><DataThumb {data} {row} /></div>
                    <span class="w-full truncate" title="{row.name} ({row.id})">{row.name}</span>
                    <span class="w-full truncate text-[10px] text-muted-foreground">{[row.partition, ...labels(row)].filter(Boolean).join(' · ') || 'not annotated'}</span>
                  {/if}
                </button>
              {/if}
            {/each}
          </div>
          {#if data.total === 0}
            <p class="p-6 text-center text-muted-foreground" data-testid="data-none">
              {data.overview!.samples === 0 ? 'There are no samples yet. Import images under “Classes, partitions, files”.' : 'Nothing fulfils these conditions.'}
            </p>
          {/if}
        </div>
      </div>
    </Resizable.Pane>
    <Resizable.Handle />
    <Resizable.Pane defaultSize={26} minSize={14} order={3}><DataSelection {data} {annotate} /></Resizable.Pane>
  </Resizable.PaneGroup>
</div>
