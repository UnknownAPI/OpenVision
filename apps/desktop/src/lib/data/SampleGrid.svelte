<script lang="ts">
  // The samples a filter finds, in rows of cards or one under the other. Only
  // what is on screen exists in the page, whatever the size of the dataset.
  // What a card looks like is the caller's.
  import { tick, type Snippet } from 'svelte';
  import type { Row } from '$lib/bindings/data/Row';
  import type { DataModel } from '$lib/state/data.svelte';

  export interface Box {
    left: number;
    top: number;
    width: number;
    height: number;
  }
  let {
    data,
    table = false,
    size,
    under = 40,
    top = $bindable(0),
    columns = $bindable(1),
    label = 'Samples',
    many = false,
    onkeydown,
    card,
    none,
  }: {
    data: DataModel;
    /** One line per sample. */
    table?: boolean;
    /** The width of a card. */
    size: number;
    /** What stands under the picture, in pixels. */
    under?: number;
    /** How far down it is scrolled. */
    top?: number;
    /** How many lie side by side. */
    columns?: number;
    label?: string;
    many?: boolean;
    onkeydown?: (event: KeyboardEvent) => void;
    card: Snippet<[index: number, row: Row | undefined, box: Box]>;
    none?: Snippet;
  } = $props();

  const LINE = 24;
  let width = $state(600);
  let height = $state(400);
  let scroller = $state<HTMLDivElement | null>(null);
  // Where one was: the list is as it was left, also after a sample was worked on.
  $effect(() => {
    const [box, to] = [scroller, top];
    if (box && Math.abs(box.scrollTop - to) > 1) box.scrollTop = to;
  });

  const across = $derived(table ? 1 : Math.max(1, Math.floor(width / (size + 8))));
  $effect(() => {
    columns = across;
  });
  const rowHeight = $derived(table ? LINE : size + under);
  const lines = $derived(Math.ceil(data.total / across));
  // Some lines around the visible ones, so that scrolling shows no gaps.
  const first = $derived(Math.max(0, Math.floor(top / rowHeight) - 2) * across);
  const last = $derived(Math.min(data.total, (Math.ceil((top + height) / rowHeight) + 2) * across));
  $effect(() => {
    void data.pages;
    if (last > first) data.need(first, last - 1);
  });
  // A card that leaves at one end is the one that comes in at the other: as
  // many elements as fit, each for one place in turn.
  const places = $derived((Math.ceil(height / rowHeight) + 5) * across);
  const at = $derived((n: number) => first + ((((n - first) % places) + places) % places));
  const box = (index: number): Box => (table ? { left: 0, top: index * LINE, width, height: LINE } : { left: (index % across) * (size + 8) + 4, top: Math.floor(index / across) * rowHeight + 4, width: size, height: rowHeight - 6 });

  /** Brings a sample into sight, if it is not. */
  export function show(index: number): void {
    const y = Math.floor(index / across) * rowHeight;
    if (scroller && (y < top || y + rowHeight > top + height)) scroller.scrollTop = Math.max(0, y - height / 2);
  }
  /** Changes what decides how many lie side by side; the sample at the top stays there. */
  export function keep(change: () => void): void {
    const line = Math.floor(top / rowHeight) * across;
    change();
    void tick().then(() => {
      if (scroller) scroller.scrollTop = Math.floor(line / across) * rowHeight;
    });
  }
  export function focus(): void {
    scroller?.focus({ preventScroll: true });
  }
</script>

<!-- The ground is opaque on purpose: without one the browser paints the
     whole list again for every turn of the wheel, one frame each. -->
<div
  bind:this={scroller}
  bind:clientWidth={width}
  bind:clientHeight={height}
  class="min-h-0 flex-1 overflow-y-auto bg-background -outline-offset-2!"
  onscroll={(e) => (top = e.currentTarget.scrollTop)}
  {onkeydown}
  role="listbox"
  aria-multiselectable={many}
  aria-label={label}
  tabindex="0"
  data-testid="data-samples"
>
  <div class="relative" data-exact style:height="{lines * rowHeight}px">
    {#each { length: places }, n (n)}
      {@const index = at(n)}
      {#if index < last}{@render card(index, data.row(index), box(index))}{/if}
    {/each}
  </div>
  {#if data.total === 0}{@render none?.()}{/if}
</div>
