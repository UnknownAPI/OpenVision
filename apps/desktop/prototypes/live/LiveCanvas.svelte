<script lang="ts">
  import { Background, BackgroundVariant, Position, SvelteFlow, ViewportPortal, getBezierPath, useSvelteFlow, type Edge, type Node, type Viewport } from '@xyflow/svelte';
  import { onMount, untrack } from 'svelte';
  import { carry } from './carry.svelte';
  import Fits from './Fits.svelte';
  import Held from './Held.svelte';
  import LiveNode from './LiveNode.svelte';
  import Offer from './Offer.svelte';
  import type { Doc } from './engine';
  import { WIDTH, live, type Point, type Wire } from './live.svelte';

  const REST_MS = 150;
  /** A node that rests in a wire stays there while the hand keeps this near. */
  const NEAR = 44;
  const nodeTypes = { live: LiveNode };
  const flow = useSvelteFlow();
  let nodes = $state.raw<Node[]>([]);
  let edges = $state.raw<Edge[]>([]);
  let viewport = $state<Viewport>({ x: 40, y: 120, zoom: 0.7 });
  let pane = $state<HTMLDivElement>();
  /** The node of the workflow that is dragged: the graph does not put it anywhere meanwhile. */
  let dragged = $state<string | null>(null);

  const wires = (doc: Doc): Wire[] => doc.flatMap((n) => Object.entries(n.inputs).flatMap(([port, b]): Wire[] => ('from' in b ? [{ from: b.from, out: b.out, to: n.id, port }] : [])));
  const idOf = (w: Wire) => `${w.from}.${w.out}>${w.to}.${w.port}`;
  const kept = $derived(new Map(wires(live.doc).map((w) => [idOf(w), w])));
  /** The wires that take what is carried. None, and no wire says anything. */
  const taking = $derived(new Set(live.carry ? [...kept].filter(([, w]) => live.takes(w)).map(([id]) => id) : []));

  $effect(() => {
    const { places, selected } = live;
    const ids = live.drawn.map((n) => n.id);
    const held = dragged;
    untrack(() => {
      const before = new Map(nodes.map((n) => [n.id, n]));
      nodes = ids.map((id): Node => {
        const old = before.get(id);
        if (old && id === held) return old;
        const p = places[id] ?? { x: 0, y: 0 };
        if (old && old.position.x === p.x && old.position.y === p.y && (old.selected ?? false) === (selected === id)) return old;
        return { ...old, id, type: 'live', position: { ...p }, data: {}, selected: selected === id, width: WIDTH };
      });
    });
  });
  // A wire says what its source says: waiting, different in the hand, different since the last change.
  // With something in the hand, the wires it would add are drawn as coming and those it would take away as going.
  $effect(() => {
    const hand = live.before ? null : live.hand;
    const now = wires(live.drawn);
    const has = new Set(now.map(idOf));
    // A wire that is dragged is drawn by the drag itself.
    const all: [Wire, string][] = [
      ...now.filter((w) => kept.has(idOf(w)) || hand?.kind !== 'wire').map((w): [Wire, string] => [w, hand && !kept.has(idOf(w)) ? 'coming' : '']),
      ...(hand ? [...kept.values()].filter((w) => !has.has(idOf(w))).map((w): [Wire, string] => [w, 'going']) : []),
    ];
    edges = all.map(([w, how]): Edge => ({
      id: idOf(w), source: w.from, sourceHandle: w.out, target: w.to, targetHandle: w.port, selectable: false,
      class: `${live.lookOf(w.from, w.out)} ${how} ${taking.size ? (taking.has(idOf(w)) ? 'takes' : 'refuses') : ''}`,
    }));
  });
  $effect(() => { live.zoom = viewport.zoom; });
  onMount(() => {
    const first = requestAnimationFrame(() => setTimeout(() => { void flow.fitView({ padding: 0.06, maxZoom: 1, minZoom: 0.5 }); live.selected ??= 'dark'; }, 30));
    // The library is in the sidebar, outside the graph: it carries and presses through these.
    live.tray = { pick, press };
    carry.flow = flow;
    carry.canvas = pane ?? null;
    carry.kept = () => kept;
    return () => { cancelAnimationFrame(first); clearTimeout(timer); live.tray = null; carry.cancel(); if (carry.flow === flow) carry.flow = null; };
  });

  const point = (e: MouseEvent | TouchEvent): Point => { const p = 'changedTouches' in e ? e.changedTouches[0]! : e; return { x: p.clientX, y: p.clientY }; };

  // ---- a node carried over the wires ----

  let timer = 0;
  let resting = '';
  let offered: Point | null = null;
  /** The wire of the workflow under a point, whatever lies above it. */
  function wireAt(p: Point): string {
    for (const el of document.elementsFromPoint(p.x, p.y)) {
      const id = el.closest<HTMLElement>('.svelte-flow__edge')?.dataset.id;
      if (id && kept.has(id)) return id;
    }
    return '';
  }
  /** What is carried is at this point: after a moment on a wire that takes it, the graph shows it in the wire. */
  function carried(p: Point) {
    if (live.hand?.kind === 'insert' && offered && Math.hypot(p.x - offered.x, p.y - offered.y) < NEAR) return;
    const id = wireAt(p);
    const on = id && taking.has(id) ? id : '';
    if (on === resting && (on || live.hand?.kind !== 'insert')) return;
    clearTimeout(timer);
    resting = on;
    offered = null;
    live.drop('insert');
    if (on) timer = window.setTimeout(() => { offered = p; live.into(kept.get(on)!, flow.screenToFlowPosition(p)); }, REST_MS);
  }
  /** Let go of on a wire that takes it: it goes in, also before the graph showed it. */
  function letGo(p: Point): boolean {
    if (live.hand?.kind !== 'insert' && resting) { clearTimeout(timer); live.into(kept.get(resting)!, flow.screenToFlowPosition(p)); }
    if (live.hand?.kind !== 'insert') return false;
    live.keep();
    return true;
  }
  function settled() {
    clearTimeout(timer);
    resting = '';
    offered = null;
    live.setDown();
  }
  const inside = (p: Point) => { const r = pane!.getBoundingClientRect(); return p.x > r.left && p.x < r.right && p.y > r.top && p.y < r.bottom; };

  /** A row of the library taken with the pointer: the node is carried as the workbench carries one. */
  const pick = (e: PointerEvent & { currentTarget: HTMLElement }, kind: string) => carry.press(e, kind);
  const bend = (w: (typeof carry.ghosts)[number]) => getBezierPath({ sourceX: w.from.x, sourceY: w.from.y, sourcePosition: Position.Right, targetX: w.to.x, targetY: w.to.y, targetPosition: Position.Left })[0];
  /** A press on a kind of the library: after the selected node where it can follow, else in the middle. */
  function press(kind: string) {
    if (carry.took) { carry.took = false; return; }
    if (live.addAfter(kind)) return;
    const r = pane!.getBoundingClientRect();
    const by = (live.doc.length % 5) * 26;
    live.place(kind, flow.screenToFlowPosition({ x: r.left + r.width / 2 + by, y: r.top + r.height / 2 + by }));
  }
</script>

<div class="canvas" data-testid="live-canvas" bind:this={pane}>
  <SvelteFlow
    bind:nodes bind:edges bind:viewport {nodeTypes} minZoom={0.15} maxZoom={2.5} deleteKey={null} connectionRadius={22} proOptions={{ hideAttribution: false }} attributionPosition="bottom-right"
    onselectionchange={({ nodes: now }) => untrack(() => { const id = now[0]?.id ?? null; if (id !== live.selected) live.selected = id; })}
    onnodedragstart={({ targetNode, nodes: moving }) => { if (!targetNode || moving.length !== 1 || !live.doc.some((n) => n.id === targetNode.id)) return; dragged = targetNode.id; live.lift(live.node(targetNode.id)!.kind, targetNode.id); }}
    onnodedrag={({ event }) => { if (live.carry) carried(point(event)); }}
    onnodedragstop={({ event, nodes: moved }) => {
      live.move(new Map(moved.map((n) => [n.id, { x: Math.round(n.position.x), y: Math.round(n.position.y) }])));
      if (live.carry) letGo(point(event));
      dragged = null;
      settled();
    }}
    isValidConnection={(c) => live.fits(c.source, c.sourceHandle, c.target, c.targetHandle)}
    onbeforeconnect={(c) => { if (c.sourceHandle && c.targetHandle) { if (live.hand?.kind === 'wire' && live.hand.wire?.to === c.target && live.hand.wire.port === c.targetHandle) live.keep(); else live.connect(c.source, c.sourceHandle, c.target, c.targetHandle); } return false; }}
    onconnectstart={() => live.closeMenu()}
    onconnectend={(event, c) => {
      // Let go of over nothing: the nodes that take what the wire carries.
      const p = point(event);
      const on = document.elementFromPoint(p.x, p.y);
      if (c.isValid || c.toHandle || c.fromHandle?.type !== 'source' || !c.fromHandle.id || !on?.closest('.svelte-flow') || on.closest('.svelte-flow__node')) return;
      live.openFits(c.fromHandle.nodeId, c.fromHandle.id, p, flow.screenToFlowPosition(p));
    }}
    onedgeclick={({ edge, event }) => { const w = kept.get(edge.id); if (w && event.detail === 2) { const p = point(event); live.openBetween(w, p, flow.screenToFlowPosition(p)); } }}
    onedgepointerenter={({ edge, event }) => { if (!live.hand && !live.carry && edge.sourceHandle) live.rest(edge.source, edge.sourceHandle, event.target as Element); }}
    onedgepointerleave={() => live.leave()}
  >
    <Background variant={BackgroundVariant.Dots} gap={24} size={1.4} />
    <ViewportPortal target="front">
      <svg class="over" width="1" height="1">
        {#each carry.guides as g (g.axis)}
          {#if g.axis === 'x'}<line x1={g.at} x2={g.at} y1={g.from} y2={g.to} class="guide" />{:else}<line y1={g.at} y2={g.at} x1={g.from} x2={g.to} class="guide" />{/if}
        {/each}
        {#each carry.ghosts as w, i (i)}<path d={bend(w)} class="ghost" style:stroke={w.hue} />{/each}
      </svg>
    </ViewportPortal>
    <Offer />
  </SvelteFlow>
  {#if live.menu && pane}<Fits bounds={pane.getBoundingClientRect()} zoom={viewport.zoom} />{/if}
</div>
<Held />

<style>
  .canvas { position: relative; width: 100%; height: 100%; }
  .canvas :global(.svelte-flow__edge .svelte-flow__edge-path) { transition: opacity var(--m-place) var(--ease-out), stroke var(--m-place) var(--ease-out); }
  .canvas :global(.svelte-flow__edge.waiting .svelte-flow__edge-path) { opacity: 0.35; }
  .canvas :global(.svelte-flow__edge.preview .svelte-flow__edge-path), .canvas :global(.svelte-flow__edge.coming .svelte-flow__edge-path) { stroke: var(--accent); stroke-dasharray: 5 4; animation: arrive var(--m-view) var(--ease-out); }
  .canvas :global(.svelte-flow__edge.changed .svelte-flow__edge-path) { stroke: var(--accent); animation: arrive var(--m-view) var(--ease-out); }
  .canvas :global(.svelte-flow__edge.going .svelte-flow__edge-path) { opacity: 0.18; }
  /* While a node is carried: the wires it may go into, and the others. */
  .canvas :global(.svelte-flow__edge.takes .svelte-flow__edge-path) { stroke: var(--accent); stroke-width: 2.5; }
  .canvas :global(.svelte-flow__edge.refuses .svelte-flow__edge-path) { opacity: 0.3; }
  /* Nodes that make room move there; the one in the hand follows the hand. */
  .canvas :global(.svelte-flow__node:not(.dragging)) { transition: transform var(--m-panel) var(--ease-out); }
  .canvas :global(.svelte-flow__attribution) { bottom: 58px; }
  @keyframes -global-arrive { from { stroke-width: 4; } to { stroke-width: 1.5; } }
  .over { position: absolute; left: 0; top: 0; overflow: visible; pointer-events: none; }
  .guide { stroke: var(--accent); stroke-width: 1; vector-effect: non-scaling-stroke; }
  .ghost { fill: none; stroke-width: 2; vector-effect: non-scaling-stroke; }
</style>
