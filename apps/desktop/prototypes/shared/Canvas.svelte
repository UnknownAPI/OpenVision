<script lang="ts">
  import { Background, BackgroundVariant, SvelteFlow, ViewportPortal, getBezierPath, Position, useSvelteFlow, type Edge, type Node, type Viewport } from '@xyflow/svelte';
  import { onMount, untrack, type Snippet } from 'svelte';
  import { carry } from './carry.svelte';
  import { fits, graph, HEAD, typeHue, WIDTH } from './graph.svelte';
  import ProtoNode from './ProtoNode.svelte';
  import { wiring } from './wiring.svelte';
  import { view } from './view.svelte';

  let { children, start }: { children?: Snippet; start: 'fit' | 'end' } = $props();
  const nodeTypes = { ov: ProtoNode };
  const flow = useSvelteFlow();
  let host: HTMLDivElement;
  let nodes = $state.raw<Node[]>([]);
  let edges = $state.raw<Edge[]>([]);
  let viewport = $state<Viewport>({ x: 40, y: 320, zoom: 0.7 });

  // Nodes that make room move there, and back when the hand goes on.
  let shown = $state(0);
  let ids = $state.raw<ReadonlySet<string>>(new Set());
  $effect(() => {
    const { by, ids: wanted } = carry.room;
    let frame = 0;
    untrack(() => {
      if (carry.phase !== 'held') { shown = 0; ids = wanted; return; }
      if (by > 0) ids = wanted;
      const from = shown;
      const began = performance.now();
      const long = document.documentElement.classList.contains('still') ? 0 : 130;
      const step = (now: number) => {
        const t = long === 0 ? 1 : Math.min(1, (now - began) / long);
        shown = from + (by - from) * (1 - (1 - t) ** 3);
        if (t < 1) frame = requestAnimationFrame(step);
      };
      if (from !== by) frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  });

  $effect(() => {
    const { nodes: from, selected } = graph;
    const by = shown;
    untrack(() => {
      const before = new Map(nodes.map((n) => [n.id, n]));
      nodes = from.map((n): Node => {
        const old = before.get(n.id);
        const x = n.x + (ids.has(n.id) ? by : 0);
        if (old && old.data.node === n && old.position.x === x && old.position.y === n.y && (old.selected ?? false) === selected.has(n.id)) return old;
        return { ...old, id: n.id, type: 'ov', position: { x, y: n.y }, data: { node: n }, selected: selected.has(n.id), width: WIDTH };
      });
    });
  });
  $effect(() => {
    const split = carry.target?.kind === 'wire' ? carry.target.edge : null;
    void graph.unfolded;
    edges = graph.edges.map((e) => ({ id: e.id, source: e.from, target: e.to, sourceHandle: visible(e.from, 'out', e.out), targetHandle: visible(e.to, 'in', e.in), class: `${e.told ? 'told' : ''} ${e.id === split ? 'split' : ''}`, selectable: !e.told }));
  });
  function visible(id: string, side: 'in' | 'out', port: string): string {
    const n = graph.node(id);
    const rows = n && graph.rows(n);
    const list = side === 'in' ? rows?.ins : rows?.outs;
    return list?.some((p) => p.id === port) ? port : (list?.[0]?.id ?? port);
  }

  onMount(() => {
    carry.flow = flow;
    carry.canvas = host;
    view.flow = flow;
    const first = requestAnimationFrame(() => setTimeout(() => {
      if (start === 'fit') void flow.fitView({ padding: view.pad(0.08), maxZoom: 1 });
      else void flow.fitView({ nodes: ['find', 'screws', 'hole'].map((id) => ({ id })), padding: view.pad(0.06), maxZoom: 1, minZoom: 0.62 });
    }, 30));
    return () => { cancelAnimationFrame(first); if (carry.flow === flow) carry.flow = null; };
  });

  const bend = (w: (typeof carry.ghosts)[number]) => getBezierPath({ sourceX: w.from.x, sourceY: w.from.y, sourcePosition: Position.Right, targetX: w.to.x, targetY: w.to.y, targetPosition: Position.Left })[0];
  const typeAt = (id: string, side: 'in' | 'out', port: string) => (side === 'in' ? graph.node(id)?.def.inputs : graph.node(id)?.def.outputs)?.find((p) => p.id === port)?.type;
</script>

<div class="canvas" bind:this={host} data-testid="canvas">
  <SvelteFlow
    bind:nodes bind:edges bind:viewport {nodeTypes} minZoom={0.15} maxZoom={2.5} attributionPosition="bottom-left" proOptions={{ hideAttribution: false }}
    deleteKey={['Delete', 'Backspace']}
    onbeforedelete={async ({ nodes: gone }) => { graph.remove(new Set(gone.map((n) => n.id))); return false; }}
    onselectionchange={({ nodes: now }) => untrack(() => { const next = new Set(now.map((n) => n.id)); if (next.size !== graph.selected.size || [...next].some((i) => !graph.selected.has(i))) graph.selected = next; })}
    onnodedragstop={({ nodes: moved }) => graph.move(new Map(moved.map((n) => [n.id, { x: Math.round(n.position.x), y: Math.round(n.position.y) }])))}
    onconnectstart={(_e, { nodeId, handleId, handleType }) => {
      const side = handleType === 'source' ? 'out' : 'in';
      const type = nodeId && handleId ? typeAt(nodeId, side, handleId) : undefined;
      if (nodeId && handleId && type) wiring.from = { node: nodeId, port: handleId, side, type };
    }}
    onconnectend={() => (wiring.from = null)}
    isValidConnection={(c) => { const a = typeAt(c.source, 'out', c.sourceHandle ?? ''); const b = typeAt(c.target, 'in', c.targetHandle ?? ''); return c.source !== c.target && !!a && !!b && fits(a, b); }}
    onbeforeconnect={(c) => { if (c.sourceHandle && c.targetHandle) graph.connect(c.source, c.sourceHandle, c.target, c.targetHandle); return false; }}
    connectionRadius={28}
  >
    <Background variant={BackgroundVariant.Dots} gap={24} size={1.4} />
    <ViewportPortal target="front">
      <svg class="over" width="1" height="1">
        {#each carry.guides as g (g.axis)}
          {#if g.axis === 'x'}<line x1={g.at} x2={g.at} y1={g.from} y2={g.to} class="guide" />{:else}<line y1={g.at} y2={g.at} x1={g.from} x2={g.to} class="guide" />{/if}
        {/each}
        {#each carry.ghosts as w, i (i)}<path d={bend(w)} class="ghost" style:stroke={typeHue(w.hue.type)} />{/each}
        {#if carry.landing && carry.def}<rect class="landing" x={carry.landing.x} y={carry.landing.y} width={WIDTH} height={graph.height(carry.fake) || HEAD} rx="12" />{/if}
      </svg>
    </ViewportPortal>
    {@render children?.()}
  </SvelteFlow>
</div>

<style>
  .canvas { position: relative; width: 100%; height: 100%; }
  .over { position: absolute; left: 0; top: 0; overflow: visible; pointer-events: none; }
  .guide { stroke: var(--accent); stroke-width: 1; vector-effect: non-scaling-stroke; }
  .ghost { fill: none; stroke-width: 2; vector-effect: non-scaling-stroke; }
  .landing { fill: color-mix(in oklch, var(--accent) 7%, transparent); stroke: var(--accent); stroke-width: 1.2; stroke-dasharray: 5 4; vector-effect: non-scaling-stroke; }
</style>
