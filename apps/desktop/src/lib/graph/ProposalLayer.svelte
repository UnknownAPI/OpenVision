<script lang="ts">
  // What letting go here would do, drawn on the graph: the lines the node stands
  // on, the connections it would get, and its place when that is not under the hand.
  import { Position, ViewportPortal, getBezierPath } from '@xyflow/svelte';
  import { typeColor } from '$lib/format';
  import type { AppModel } from '$lib/state/app.svelte';
  import { carry, WIDTH } from './carry.svelte';
  import type { Wire } from './propose';

  let { model }: { model: AppModel } = $props();
  const proposal = $derived(carry.over?.model === model && carry.phase === 'held' ? carry.proposal : null);
  const bend = ({ from, to }: Wire) => getBezierPath({ sourceX: from.x, sourceY: from.y, sourcePosition: Position.Right, targetX: to.x, targetY: to.y, targetPosition: Position.Left })[0];
  /** Of a generic output the type is known by what it is put into. */
  function colour({ source }: Wire): string {
    const there = model.graph.nodes.find((n) => n.id === source.node)?.data.outputs.find((port) => port.id === source.port)?.type;
    return typeColor(there ?? carry.offer?.definition.outputs.find((port) => port.id === source.port)?.type ?? null);
  }
  const high = $derived(proposal?.kind === 'wire' ? (carry.inner?.offsetHeight ?? 60) : 0);
</script>

{#if proposal}
  <ViewportPortal target="front">
    <svg class="over" width="1" height="1" data-testid="proposal">
      {#each proposal.guides as g (g.axis)}
        {#if g.axis === 'x'}<line x1={g.at} x2={g.at} y1={g.from} y2={g.to} class="guide" />{:else}<line y1={g.at} y2={g.at} x1={g.from} x2={g.to} class="guide" />{/if}
      {/each}
      {#each proposal.wires as wire, i (i)}<path d={bend(wire)} class="ghost" style:stroke={colour(wire)} />{/each}
      {#if proposal.kind === 'wire'}<rect class="landing" x={proposal.place.x} y={proposal.place.y} width={WIDTH} height={high} rx="10" />{/if}
    </svg>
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
  .guide {
    stroke: var(--primary);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .ghost {
    fill: none;
    stroke-width: 2;
    vector-effect: non-scaling-stroke;
  }
  .landing {
    fill: color-mix(in oklch, var(--primary) 7%, transparent);
    stroke: var(--primary);
    stroke-width: 1.2;
    stroke-dasharray: 5 4;
    vector-effect: non-scaling-stroke;
  }
</style>
