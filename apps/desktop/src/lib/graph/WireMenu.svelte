<script lang="ts">
  // Beside the end of a connection that was let go of where it cannot end: the
  // nodes that could go on from there, those that would make it fit, or the
  // ports of the node it was let go of over.
  import { Position, ViewportPortal, getBezierPath } from '@xyflow/svelte';
  import { onMount } from 'svelte';
  import { toBackendError } from '$lib/backend/api';
  import { typeColor } from '$lib/format';
  import { best } from '$lib/shell/find';
  import type { AppModel } from '$lib/state/app.svelte';
  import { spotsOf, type Surface } from './carry.svelte';
  import { choices, circle, type Choice, type Open } from './wire';

  let { model, surface, open, zoom, onclose }: { model: AppModel; surface: Surface; open: Open; zoom: number; onclose: () => void } = $props();

  let all = $state.raw<Choice[] | null>(null);
  let refused = $state<string | null>(null);
  let round = $state(false);
  let query = $state('');
  let at = $state(0);
  let box: HTMLElement | undefined = $state();
  let field: HTMLInputElement | undefined = $state();
  let list: HTMLElement | undefined = $state();
  const found = $derived(all === null ? [] : best(query.trim(), all, 60));

  const nameOf = (node: string, port: string) => {
    const data = model.graph.nodes.find((n) => n.id === node)?.data;
    const ports = [...(data?.outputs ?? []), ...(data?.inputs ?? [])];
    return ports.find((p) => p.id === port)?.name ?? port;
  };
  const start = $derived(`${open.from.node}.${nameOf(open.from.node, open.from.port)}`);
  const title = $derived(
    open.to ? `${start} does not fit ${open.to.node}.${nameOf(open.to.node, open.to.port)}. Between them:` : open.ports.length > 0 ? `${start} with ${open.ports[0]!.node}` : open.direction === 'output' ? `Goes on from ${start}` : `Gives ${start}`,
  );
  /** The connection as it was let go of, until it is decided. */
  const line = $derived.by(() => {
    const spot = spotsOf(model, surface.flow).find((n) => n.id === open.from.node);
    const port = (open.direction === 'output' ? spot?.outs : spot?.ins)?.get(open.from.port);
    if (!spot || !port) return null;
    const out = open.direction === 'output';
    return getBezierPath({ sourceX: spot.x + port.x, sourceY: spot.y + port.y, sourcePosition: out ? Position.Right : Position.Left, targetX: open.at.x, targetY: open.at.y, targetPosition: out ? Position.Left : Position.Right })[0];
  });

  onMount(() => {
    field?.focus({ preventScroll: true });
    let gone = false;
    void circle(model, open).then((is) => !gone && (round = is), () => undefined);
    choices(model, surface, open).then(
      (answer) => !gone && (all = answer),
      (error: unknown) => !gone && (refused = toBackendError(error).message),
    );
    return () => void (gone = true);
  });
  /** All of it is to be seen, wherever the hand let go. */
  const place = $derived.by(() => {
    void all;
    const around = surface.element.getBoundingClientRect();
    const hand = surface.flow.flowToScreenPosition(open.at);
    const [w, h] = [264, Math.min(300, box?.offsetHeight ?? 300)];
    return { x: Math.max(8, Math.min(hand.x - around.left + 8, around.width - w - 8)), y: Math.max(8, Math.min(hand.y - around.top - 18, around.height - h - 8)) };
  });

  async function choose(choice: Choice | undefined) {
    if (!choice) return;
    onclose();
    surface.element.focus({ preventScroll: true });
    await choice.run();
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      onclose();
      surface.element.focus({ preventScroll: true });
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      at = (at + (event.key === 'ArrowDown' ? 1 : -1) + found.length) % Math.max(1, found.length);
      list?.children[at]?.scrollIntoView({ block: 'nearest' });
    } else if (event.key === 'Enter') void choose(found[at]);
    else {
      // Delete and the other keys of the graph are letters of a word here.
      event.stopPropagation();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<svelte:window onpointerdowncapture={(event) => !box?.contains(event.target as Node) && onclose()} />

{#if line}
  <ViewportPortal target="front">
    <svg class="over" width="1" height="1"><path d={line} /><circle cx={open.at.x} cy={open.at.y} r={4 / zoom} /></svg>
  </ViewportPortal>
{/if}
<div class="ov-float menu nowheel" style:left="{place.x}px" style:top="{place.y}px" role="dialog" aria-label={title} bind:this={box} data-testid="wire-menu">
  <p class="ov-text px-3 pt-2 pb-1 text-[11px] text-muted-foreground" data-testid="wire-title">{title}</p>
  <input
    class="field"
    placeholder={open.ports.length > 0 ? 'Which port' : 'Find a node'}
    aria-label={title}
    role="combobox"
    aria-expanded="true"
    aria-controls="wire-list"
    aria-activedescendant="wire-{at}"
    spellcheck="false"
    bind:this={field}
    bind:value={query}
    oninput={() => (at = 0)}
    onkeydown={key}
    data-testid="wire-query"
  />
  <div class="max-h-52 overflow-y-auto px-1.5 pb-1.5" id="wire-list" role="listbox" aria-label="Found" bind:this={list}>
    {#each found as choice, i (choice.id)}
      <button class="row" class:at={i === at} id="wire-{i}" role="option" aria-selected={i === at} tabindex="-1" title={choice.about} onpointermove={() => (at = i)} onclick={() => choose(choice)} data-testid="wire-{choice.id}">
        <span class="size-2 shrink-0 rounded-full" style:background={typeColor(choice.type)}></span>
        <span class="min-w-0 flex-1 truncate">{choice.name}</span>
        <span class="max-w-[45%] truncate text-[11px] text-muted-foreground">{choice.hint}</span>
      </button>
    {:else}
      <p class="ov-text px-1.5 py-2 text-muted-foreground" role="status" data-testid="wire-nothing">
        {#if refused}{refused}{:else if all === null}Looking…{:else if all.length > 0}Nothing is called that.{:else if round}{open.from.node} and {open.to?.node} depend on each other already: this would go round in a circle.{:else if open.to}No single node makes one of the other.{:else}Nothing fits here.{/if}
      </p>
    {/each}
  </div>
</div>

<style>
  .menu {
    position: absolute;
    z-index: 20;
    width: 264px;
    overflow: hidden;
    font-size: 12px;
    animation: in var(--motion-menu) var(--ease);
  }
  .field {
    display: block;
    width: calc(100% - 16px);
    height: calc(var(--spacing) * 7);
    margin: 2px 8px 6px;
    padding: 0 8px;
    border-radius: var(--radius-md);
    background: var(--field);
    outline: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: calc(var(--spacing) * 7);
    padding: 0 8px;
    border-radius: var(--radius-md);
    text-align: left;
  }
  .row.at {
    background: var(--chosen);
  }
  .over {
    position: absolute;
    overflow: visible;
    pointer-events: none;
  }
  .over path {
    fill: none;
    stroke: var(--primary);
    stroke-width: 1.5;
    stroke-dasharray: 5 4;
    vector-effect: non-scaling-stroke;
  }
  .over circle {
    fill: var(--primary);
  }
  @keyframes in {
    from {
      opacity: 0;
    }
  }
</style>
