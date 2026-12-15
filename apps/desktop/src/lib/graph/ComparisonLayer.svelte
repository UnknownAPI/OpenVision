<script lang="ts">
  // The version the open graph is compared with, drawn under it: the nodes
  // and connections only that version has, faint and dashed, where they were.
  // What is new or different in the open graph is marked on it (its nodes by
  // the generic renderer, its connections by the class `ov-edge-added`).
  import { ViewportPortal, type Node, type useSvelteFlow } from '@xyflow/svelte';
  import type { ComparedGraph } from '$lib/bindings/ComparedGraph';
  import { GHOST, bend, ghostsOf, removedWires, type Locate } from './comparison';

  type Flow = Pick<ReturnType<typeof useSvelteFlow>, 'getInternalNode'>;
  let { compared, nodes, flow }: { compared: ComparedGraph | null; nodes: Node[]; flow: Flow } = $props();

  const ghosts = $derived(ghostsOf(compared));
  const wires = $derived.by(() => {
    void nodes;
    const locate: Locate = (id, port, side) => {
      const node = flow.getInternalNode(id);
      if (!node) return null;
      const at = node.internals.positionAbsolute;
      const handle = (node.internals.handleBounds?.[side === 'in' ? 'target' : 'source'] ?? []).find((h) => h.id === port);
      if (handle) return { x: at.x + handle.x + handle.width / 2, y: at.y + handle.y + handle.height / 2 };
      // A port the open version no longer has: the middle of the node's side.
      return { x: at.x + (side === 'in' ? 0 : (node.measured.width ?? GHOST.width)), y: at.y + (node.measured.height ?? 80) / 2 };
    };
    return removedWires(compared, ghosts, locate);
  });
</script>

{#if compared && (ghosts.length > 0 || wires.length > 0)}
  <ViewportPortal target="back">
    <svg class="over" width="1" height="1" aria-hidden="true" data-testid="compared-layer">
      {#each wires as wire (wire.id)}<path d={bend(wire.from, wire.to)} class="removed" data-testid="removed-wire-{wire.id}" />{/each}
    </svg>
    {#each ghosts as ghost (ghost.id)}
      <div
        class="ghost"
        style:left="{ghost.x}px"
        style:top="{ghost.y}px"
        style:width="{GHOST.width}px"
        style:height="{ghost.height}px"
        role="img"
        aria-label="Removed node {ghost.id} ({ghost.title})"
        title="Only in the compared version: {ghost.id}"
        data-testid="removed-node-{ghost.id}"
      >
        <div class="head" style:height="{GHOST.head}px">
          <span class="title">{ghost.title}</span>
          <span class="id">{ghost.id} · removed</span>
        </div>
        {#each ghost.inputs as port (port)}<div class="row" style:height="{GHOST.row}px">{port}</div>{/each}
        {#each ghost.outputs as port (port)}<div class="row out" style:height="{GHOST.row}px">{port}</div>{/each}
      </div>
    {/each}
  </ViewportPortal>
{/if}

<style>
  .over {
    position: absolute;
    left: 0;
    top: 0;
    overflow: visible;
    pointer-events: none;
  }
  .removed {
    fill: none;
    stroke: var(--destructive);
    stroke-width: 2;
    stroke-dasharray: 6 5;
    opacity: 0.75;
    vector-effect: non-scaling-stroke;
  }
  .ghost {
    position: absolute;
    box-sizing: border-box;
    border: 1.5px dashed var(--destructive);
    border-radius: var(--radius-lg);
    background: color-mix(in oklch, var(--destructive) 6%, transparent);
    color: var(--muted-foreground);
    font-size: var(--text-2xs);
    pointer-events: none;
  }
  .head {
    display: flex;
    flex-direction: column;
    justify-content: center;
    padding: 0 12px;
  }
  .title {
    overflow: hidden;
    font-size: var(--text-xs);
    font-weight: 600;
    text-decoration: line-through;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .id {
    font-family: var(--font-mono, ui-monospace, monospace);
  }
  .row {
    display: flex;
    align-items: center;
    padding: 0 12px;
  }
  .row.out {
    justify-content: flex-end;
  }
  /* A connection the compared version has not: drawn in the colour of what was added. */
  :global(.svelte-flow .svelte-flow__edge.ov-edge-added .svelte-flow__edge-path) {
    stroke: var(--success);
    stroke-width: 2.5;
  }
</style>
