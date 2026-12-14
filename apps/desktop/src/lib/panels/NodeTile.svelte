<script lang="ts">
  // One thing of the library: one line. It is taken with the pointer and put on
  // a graph, or added with its button, a double click or Enter.
  import Plus from '@lucide/svelte/icons/plus';
  import Star from '@lucide/svelte/icons/star';
  import type { Snippet } from 'svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import type { Item } from '$lib/graph/item';
  import type { AppModel } from '$lib/state/app.svelte';
  import { typeColor } from '$lib/types';

  let {
    model,
    item,
    testid,
    chosen = false,
    favourite = null,
    addLabel,
    onfavour,
    onopen,
    ontell,
    children,
  }: {
    model: AppModel;
    item: Item;
    testid: string;
    /** By the arrow keys, from the search. */
    chosen?: boolean;
    /** `null`: it cannot be one. */
    favourite?: boolean | null;
    addLabel?: string;
    onfavour?: () => void;
    /** What a double click does, when that is not adding it. */
    onopen?: () => void;
    ontell?: (row: HTMLElement | null) => void;
    /** More buttons of its own. */
    children?: Snippet;
  } = $props();

  const taken = $derived(carry.item !== null && carry.item.kind === item.kind && carry.item.id === item.id);
  const colour = $derived(typeColor(item.definition?.outputs[0]?.type ?? item.definition?.inputs[0]?.type ?? 'core.any', model.types));
</script>

<!-- What the pointer does here the button "Add" does for the keyboard, and Enter in the search. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="tile mx-1.5"
  class:pressed={taken && carry.phase === 'pressed'}
  class:taken={taken && carry.phase !== 'pressed'}
  class:chosen
  role="listitem"
  aria-current={chosen || undefined}
  data-testid={testid}
  data-tile
  onpointerdown={(event) => {
    if ((event.target as Element).closest('button')) return;
    ontell?.(null);
    carry.press(event, item, model);
  }}
  onpointerenter={(event) => carry.phase === 'idle' && ontell?.(event.currentTarget)}
  onpointerleave={() => ontell?.(null)}
  ondblclick={(event) => {
    if ((event.target as Element).closest('button')) return;
    if (onopen) onopen();
    else void carry.add(item, model);
  }}
>
  <i class="size-[7px] shrink-0 {item.kind === 'node' ? 'rounded-full' : 'rounded-[2px]'}" style:background={item.kind === 'node' ? colour : 'var(--muted-foreground)'}></i>
  <span class="min-w-0 flex-1 truncate">{item.name}</span>
  {@render children?.()}
  {#if favourite !== null}
    <button class="more" class:on={favourite} title={favourite ? 'No favourite any more' : 'Keep among the favourites'} aria-label="Favourite {item.name}" aria-pressed={favourite} onclick={onfavour}><Star class="size-3" fill={favourite ? 'currentColor' : 'none'} /></button>
  {/if}
  <button class="more" title="Add to the graph shown, after the node that is chosen" aria-label={addLabel ?? `Add ${item.name}`} onclick={() => void carry.add(item, model)}><Plus class="size-3.5" /></button>
</div>

<style>
  .tile {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 4px 0 12px;
    border-radius: 8px;
    font-size: 12px;
    cursor: grab;
    touch-action: pan-y;
    user-select: none;
    content-visibility: auto;
    contain-intrinsic-size: auto 28px;
    transition:
      background var(--motion-press) var(--ease),
      opacity var(--motion-press) var(--ease);
  }
  .tile:hover,
  .tile:focus-within {
    background: var(--accent);
  }
  .tile.chosen {
    background: color-mix(in oklch, var(--primary) 14%, transparent);
  }
  .tile.pressed {
    background: var(--field);
    box-shadow: inset 0 0 0 1px var(--border);
  }
  .tile.taken {
    opacity: 0.4;
  }
  .more,
  .tile :global(.more) {
    display: flex;
    flex: none;
    padding: 4px;
    color: var(--muted-foreground);
    opacity: 0;
  }
  .tile:hover .more,
  .tile:hover :global(.more),
  .more:focus-visible,
  .tile :global(.more:focus-visible),
  .tile.chosen .more {
    opacity: 1;
  }
  .more:hover,
  .tile :global(.more:hover) {
    color: var(--foreground);
  }
  .more.on {
    color: var(--warning);
  }
</style>
