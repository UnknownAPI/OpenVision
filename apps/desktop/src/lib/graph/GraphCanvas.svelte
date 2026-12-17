<script lang="ts">
  // The node graph. Svelte Flow holds only transient interaction state
  // (dragging, selection rectangles). Every change that matters is sent to
  // the backend as a command, and the graph is redrawn from the snapshot
  // that comes back.
  import {
    Background,
    MiniMap,
    SvelteFlow,
    ViewportPortal,
    useSvelteFlow,
    type Connection,
    type Edge,
    type Node,
    type Viewport,
  } from '@xyflow/svelte';
  import { untrack } from 'svelte';
  import { FAR } from './projection';
  import { carry } from '$lib/graph/carry.svelte';
  import { apart, connection, mayConnect, setOwner } from '$lib/graph/connection.svelte';
  import { glide as ms, still } from '$lib/shell/motion';
  import { parseEdgeId } from '$lib/graph/projection';
  import type { DebugCommand } from '$lib/bindings/DebugCommand';
  import type { AppModel } from '$lib/state/app.svelte';
  import NodeHost from './NodeHost.svelte';
  import GroupFrameView from './GroupFrame.svelte';
  import CommentNote from './CommentNote.svelte';
  import { DRAW_ALL_UP_TO, selectNodes, showEdges, showNodes } from './flow';
  import { groupFrames } from './groups';
  import ProposalLayer from './ProposalLayer.svelte';
  import WireMenu from './WireMenu.svelte';
  import { inOrder, letGo, onlyOne, type Open } from './wire';
  import type { Surface } from './carry.svelte';
  import { chosenBox, uncoverShift } from './uncover';
  import ComparisonLayer from './ComparisonLayer.svelte';
  import { addedEdges, comparedGraph } from './comparison';

  let { model, pane = 0 }: { model: AppModel; pane?: number } = $props();

  const nodeTypes = { ov: NodeHost };
  const flow = useSvelteFlow();
  setOwner(() => model);
  // Nodes can be put here from the library, and by the keyboard.
  let surface = $state.raw<Surface | null>(null);
  $effect(() => {
    const here: Surface = { model, flow, element: canvas, tidy, enter: () => { if (model.bench.panes.length > pane) model.bench.focus = pane as 0 | 1; } };
    surface = here;
    return carry.register(here);
  });

  let nodes = $state.raw<Node[]>([]);
  let edges = $state.raw<Edge[]>([]);
  let viewport = $state<Viewport>({ x: 0, y: 0, zoom: 1 });

  // Group frames follow the nodes as Svelte Flow moves them, also while a
  // node is dragged; the groups themselves come from the layout.
  const frames = $derived(groupFrames(model.current?.groups ?? {}, nodes));
  const comments = $derived(Object.entries(model.current?.comments ?? {}).flatMap(([id, c]) => (c ? [{ id, comment: c }] : [])));
  const GROUP_COLOURS = ['#0ea5e9', '#f59e0b', '#22c55e', '#ef4444', '#a855f7'];

  /** Aligns or distributes the selected nodes (one layout step). */
  // Redraw from backend state, keeping what Svelte Flow measured and the
  // current selection.
  function redraw(graph: typeof model.graph) {
    nodes = showNodes(nodes, graph.nodes);
    const added = addedEdges(compared);
    const marked = (edge: (typeof graph.edges)[number]) => (added.has(edge.id) ? { ...edge, class: `${edge.class ?? ''} ov-edge-added` } : edge);
    edges = showEdges(edges, graph.edges.map((edge) => marked(apart(model, edge.source, edge.target) ? { ...edge, class: `${edge.class ?? ''} ov-apart` } : edge)));
  }
  /** What differs from the version the graph is compared with, while somebody looks at that. */
  const compared = $derived(comparedGraph(model.differences, model.scope));
  $effect(() => {
    const graph = model.graph;
    void model.reach;
    void compared;
    untrack(() => redraw(graph));
  });

  /** Moves nodes to where they will be, for the eye; then the document has them there. */
  async function glide(to: Record<string, { x: number; y: number }>): Promise<void> {
    const from = new Map(nodes.map((node) => [node.id, node.position]));
    const began = performance.now();
    await new Promise<void>((done) => {
      const step = (now: number) => {
        const t = still() ? 1 : Math.min(1, (now - began) / 220);
        const s = 1 - (1 - t) ** 3;
        nodes = nodes.map((node) => {
          const [a, b] = [from.get(node.id), to[node.id]];
          return a && b ? { ...node, position: { x: a.x + (b.x - a.x) * s, y: a.y + (b.y - a.y) * s } } : node;
        });
        if (t < 1) requestAnimationFrame(step);
        else done();
      };
      step(began);
    });
  }
  async function tidy(): Promise<void> {
    const sizes = Object.fromEntries(nodes.map((node) => [node.id, { w: node.measured?.width ?? 224, h: node.measured?.height ?? 100 }]));
    let to: Record<string, { x: number; y: number }> = {};
    if (!(await model.attempt(async () => void (to = await model.backend.arrangement(model.scope, sizes))))) return;
    await glide(to);
    await model.updateLayout({ op: 'move_nodes', positions: to });
    redraw(model.graph);
    void flow.fitView({ duration: ms(220), maxZoom: flow.getZoom(), padding: '6%' });
  }

  // What was seen before and is gone back to, in a graph that is shown already.
  $effect(() => {
    const seen = model.returned;
    if (!seen) return;
    untrack(() => {
      model.returned = null;
      if (seen.epoch !== model.documentEpoch || seen.scope !== model.scope) return;
      const now = canvas.getBoundingClientRect();
      void flow.setViewport({ ...seen.viewport, x: seen.viewport.x + seen.left - now.left, y: seen.viewport.y + seen.top - now.top }, { duration: ms(220) });
    });
  });

  // A connection that was let go of where it cannot end.
  let open = $state.raw<Open | null>(null);
  let drawnFrom = { x: 0, y: 0 };
  const point = (event: MouseEvent | TouchEvent) => {
    const at = 'changedTouches' in event ? event.changedTouches[0]! : event;
    return { x: at.clientX, y: at.clientY };
  };
  $effect(() => {
    void model.scope;
    void model.documentEpoch;
    open = null;
  });

  // Nodes make room for one that is put between them: they move there while it
  // is in the hand, and back when the hand goes on. When it is let go the
  // document says where they are.
  const here = $derived(carry.over?.model === model);
  const wanted = $derived(here && carry.proposal ? carry.proposal.room.by : 0);
  let given = 0;
  let giving: ReadonlySet<string> = new Set();
  $effect(() => {
    const to = wanted;
    const settling = carry.phase === 'settling';
    if (to === given) return;
    if (to > 0) giving = untrack(() => carry.proposal!.room.ids);
    const from = given;
    const began = performance.now();
    const stored = untrack(() => new Map(model.graph.nodes.map((node) => [node.id, node.position])));
    let frame = 0;
    const step = (now: number) => {
      const t = still() || settling ? 1 : Math.min(1, (now - began) / 130);
      given = from + (to - from) * (1 - (1 - t) ** 3);
      nodes = nodes.map((node) => (giving.has(node.id) && stored.has(node.id) ? { ...node, position: { x: stored.get(node.id)!.x + given, y: stored.get(node.id)!.y } } : node));
      if (t < 1) frame = requestAnimationFrame(step);
      else if (to === 0) redraw(model.graph);
    };
    untrack(() => step(began));
    return () => cancelAnimationFrame(frame);
  });
  // The connection that opens gives way to what it would become.
  const opens = $derived(here && carry.proposal ? carry.proposal.edge : null);
  $effect(() => {
    const id = opens;
    if (id === null) return;
    untrack(() => (edges = edges.map((edge) => (edge.id === id ? { ...edge, class: `${edge.class ?? ''} ov-edge-opens` } : edge))));
    return () => untrack(() => (edges = edges.map((edge) => (edge.id === id ? { ...edge, class: String(edge.class ?? '').replace(' ov-edge-opens', '') } : edge))));
  });

  // A different document or a different graph of it: take its stored viewport.
  $effect(() => {
    void model.documentEpoch;
    void model.scope;
    const seen = untrack(() => model.seen);
    const stored = untrack(() => model.current?.viewport);
    if (seen && seen.epoch === model.documentEpoch && seen.scope === model.scope && (seen.pane === pane || seen.pane === null)) {
      // Shown again in the same place: what was seen stands where it stood in
      // the window, whatever lies around it now.
      const now = canvas.getBoundingClientRect();
      viewport = { ...seen.viewport, x: seen.viewport.x + seen.left - now.left, y: seen.viewport.y + seen.top - now.top };
    } else if (stored) viewport = { ...stored };
    untrack(saw);
  });
  /** Where the graph stands in the window: found again when it is shown again, and in the next window. */
  function saw(at = canvas.getBoundingClientRect()) {
    model.look({ epoch: model.documentEpoch, scope: model.scope, pane, viewport: { ...viewport }, left: at.left, top: at.top });
  }

  // A panel beside the graph (or the tabs above it) that opens, closes or grows
  // moves the place the graph is drawn from. What is seen stays where it is in the window.
  $effect(() => {
    if (typeof ResizeObserver === 'undefined') return;
    let was: DOMRect | null = null;
    const watch = new ResizeObserver(() => {
      const now = canvas.getBoundingClientRect();
      const before = was;
      const [x, y] = before === null ? [0, 0] : [now.left - before.left, now.top - before.top];
      was = now;
      if (Math.abs(x) > 0.5 || Math.abs(y) > 0.5) {
        viewport = { ...viewport, x: viewport.x - x, y: viewport.y - y };
        // Stored once the panel has stopped, not at every frame of it.
        if (following !== null) clearTimeout(following);
        following = setTimeout(() => {
          following = null;
          viewportMoved(untrack(() => viewport));
        }, FOLLOWED_MS);
      }
      if (before !== null) uncover(before, now);
      saw(now);
    });
    watch.observe(canvas);
    return () => {
      if (following !== null) clearTimeout(following);
      following = null;
      watch.disconnect();
      const at = was ?? canvas.getBoundingClientRect();
      untrack(() => saw(at));
    };
  });

  /**
   * A panel that came (the properties with a choice, the panel below) covers
   * what is chosen: the graph moves just far enough for it to be seen, once,
   * on the side that was taken. Never while the hand is at work on the graph,
   * never back when the panel goes, and nothing for what was not chosen.
   */
  function uncover(before: DOMRect, now: DOMRect) {
    if (pressing || carry.phase !== 'idle') return;
    const chosen = untrack(() => nodes.filter((n) => n.selected));
    if (chosen.length === 0) return;
    const { dx, dy } = uncoverShift(chosenBox(chosen, viewport), before, now);
    if (dx !== 0 || dy !== 0) viewport = { ...viewport, x: viewport.x + dx, y: viewport.y + dy };
  }
  /** While a panel beside the graph moves, the graph is kept still and stored only when it stops. */
  let following: ReturnType<typeof setTimeout> | null = null;
  const FOLLOWED_MS = 250;
  /** Whether a button is held on the graph: a drag, a wire, a frame or a pan in progress. */
  let pressing = false;

  // Selection made elsewhere (problems list, timings table).
  $effect(() => {
    void model.selectionEpoch;
    const selected = new Set(untrack(() => model.selection));
    nodes = selectNodes(untrack(() => nodes), selected);
  });

  // What was asked for elsewhere comes into sight, if it is not: as large as
  // everything is, and only as far as the hand has not taken the graph.
  $effect(() => {
    const id = model.sought;
    if (id === null || !nodes.some((n) => n.id === id)) return;
    untrack(() => {
      model.sought = null;
      // A frame later: a graph that has just been opened for it (a problem in
      // a subgraph, a failed run) has its viewport and its sizes by then.
      requestAnimationFrame(() => bringIntoView(id));
    });
  });
  function bringIntoView(id: string) {
    const node = nodes.find((n) => n.id === id);
    if (!node || !canvas) return;
    const box = canvas.getBoundingClientRect();
    const size = { w: node.measured?.width ?? 200, h: node.measured?.height ?? 80 };
    const from = flow.flowToScreenPosition(node.position);
    const to = flow.flowToScreenPosition({ x: node.position.x + size.w, y: node.position.y + size.h });
    if (from.x >= box.left && from.y >= box.top && to.x <= box.right && to.y <= box.bottom) return;
    // Larger than the graph at this size: as large as it fits.
    if (to.x - from.x > box.width || to.y - from.y > box.height) return void flow.fitView({ nodes: [{ id }], duration: ms(220), maxZoom: flow.getZoom(), padding: '8%' });
    void flow.setCenter(node.position.x + size.w / 2, node.position.y + size.h / 2, { zoom: flow.getZoom(), duration: ms(220) });
  }

  // Svelte Flow calls this from inside one of its effects. Without `untrack`
  // that effect would also depend on `model.selection` and would overwrite a
  // selection made elsewhere with the canvas's previous one.
  function selectionChanged(selected: Node[]) {
    untrack(() => model.select(selected.map((node) => node.id)));
  }

  function connect(connection: Connection): false {
    if (connection.sourceHandle && connection.targetHandle) {
      void model.edit({
        op: 'connect',
        from_node: connection.source,
        from_port: connection.sourceHandle,
        to_node: connection.target,
        to_port: connection.targetHandle,
      });
    }
    // The edge appears when the backend's snapshot contains it.
    return false;
  }

  /**
   * The library hears Delete wherever the focus is. Pressed on a button or in
   * the picture it is not meant for the graph. After a selection elsewhere
   * (the problems, the list of nodes) nothing or that list has the focus.
   */
  let canvas: HTMLElement;
  function meant(): boolean {
    const at = document.activeElement;
    return at === null || at === document.body || canvas.contains(at) || at.closest('[data-testid="image-viewer"], [data-testid="inspector"], [data-testid="toolbar"], [role="dialog"]') === null;
  }

  async function remove(selection: { nodes: Node[]; edges: Edge[] }): Promise<boolean> {
    if (!meant()) return false;
    const removed = new Set(selection.nodes.map((node) => node.id));
    // Removing a node removes its connections; only disconnect the rest.
    for (const edge of selection.edges) {
      const target = parseEdgeId(edge.id);
      if (target && !removed.has(edge.source) && !removed.has(edge.target)) {
        await model.edit({ op: 'disconnect', node: target.node, port: target.port });
      }
    }
    if (removed.size > 0) {
      await model.edit({ op: 'remove_nodes', nodes: [...removed] });
      model.select([]);
    }
    return false;
  }

  async function moved(dragged: Node[]) {
    // A drag begins at the press (nodeDragThreshold 0), so a click ends one
    // too: what did not move is not sent, and a click is no change.
    const stored = new Map(model.graph.nodes.map((node) => [node.id, node.position]));
    const away = dragged.filter((node) => {
      const at = stored.get(node.id);
      return !at || Math.abs(node.position.x - at.x) > 0.01 || Math.abs(node.position.y - at.y) > 0.01;
    });
    if (away.length === 0) return;
    const positions = Object.fromEntries(away.map((node) => [node.id, { ...node.position }]));
    await model.updateLayout({ op: 'move_nodes', positions });
    // Where the document has them, also when it did not change: a movement
    // that was refused, or one that rounds to the place it came from.
    redraw(model.graph);
  }

  /** The arrow keys move the selected nodes on the canvas: stored when they are let go. */
  function keyup(event: KeyboardEvent) {
    if (!event.key.startsWith('Arrow')) return;
    const stored = new Map(model.graph.nodes.map((node) => [node.id, node.position]));
    const away = nodes.filter((node) => {
      const at = stored.get(node.id);
      return node.selected && at && (Math.round(node.position.x) !== Math.round(at.x) || Math.round(node.position.y) !== Math.round(at.y));
    });
    if (away.length > 0) void moved(away);
  }

  function viewportMoved(next: Viewport) {
    // The end of a movement is told a moment later: the graph may have gone.
    if (!canvas) return;
    // The graph kept still while a panel beside it moves: stored when it stops.
    if (following !== null) return void saw();
    saw();
    const stored = model.current?.viewport;
    const same =
      stored &&
      Math.round(next.x) === stored.x &&
      Math.round(next.y) === stored.y &&
      Math.round(next.zoom * 1000) / 1000 === stored.zoom;
    if (!same) void model.updateLayout({ op: 'set_viewport', viewport: next });
  }

  // A node that runs a subgraph offers to open it. The node renderer only
  // marks the control; where it leads is decided here.
  function opened(event: MouseEvent) {
    const clicked = event.target as Element | null;
    const mark = clicked?.closest('[data-break]')?.getAttribute('data-break');
    if (mark) return void model.debug.mark([mark]);
    const step = clicked?.closest('[data-debug]')?.getAttribute('data-debug');
    if (step) return void model.debug.command(step as DebugCommand);
    const fold = clicked?.closest('[data-fold]')?.getAttribute('data-fold');
    if (fold) return void model.updateLayout({ op: 'set_collapsed', node: fold, collapsed: !(model.current?.positions[fold]?.collapsed ?? false) });
    const control = clicked?.closest('[data-open-subgraph]');
    const subgraph = control?.getAttribute('data-open-subgraph');
    // Opened from the node that runs it, the canvas shows that node's run.
    const node = control?.closest('[data-id]')?.getAttribute('data-id') ?? null;
    if (subgraph) model.enterSubgraph(subgraph, node);
  }
</script>

<svelte:window onpointerupcapture={() => (pressing = false)} onpointercancelcapture={() => (pressing = false)} />

<!-- The click handler only routes clicks on buttons inside nodes; those buttons are reachable by keyboard themselves. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<div
  class="relative h-full w-full outline-none"
  tabindex="-1"
  bind:this={canvas}
  onpointerdowncapture={() => (pressing = true)}
  data-pane={pane}
  data-revision={model.doc?.revision}
  data-edges={edges.length}
  data-opens={opens}
  data-far={viewport.zoom < FAR}
  onkeyup={keyup}
  role="application"
  aria-label="Workflow graph"
  onclick={opened}
>
  <SvelteFlow
    bind:nodes
    bind:edges
    bind:viewport
    {nodeTypes}
    forceColorMode={model.theme}
    minZoom={0.1}
    maxZoom={3}
    onlyRenderVisibleElements={nodes.length > DRAW_ALL_UP_TO}
    edgesFocusable={false}
    deleteKey={['Delete', 'Backspace']}
    onbeforeconnect={connect}
    connectionRadius={Math.min(60, 24 / Math.max(0.2, viewport.zoom))}
    onconnectstart={(event, { nodeId, handleId, handleType }) => {
      drawnFrom = point(event);
      open = null;
      if (nodeId && handleId) void model.beginConnection(nodeId, handleId, handleType === 'source' ? 'output' : 'input');
    }}
    onconnectend={(event, { toHandle, isValid }) => {
      const over = toHandle?.id ? { node: toHandle.nodeId, port: toHandle.id } : null;
      const left = isValid || !surface ? null : letGo(model, surface, point(event), drawnFrom, over, toHandle?.type === 'source' ? 'output' : 'input');
      model.endConnection();
      const one = left && left.ports.length > 0 ? onlyOne(model, left) : null;
      if (!left || !one) return void (open = left);
      const [from, to] = inOrder(left, one);
      void model.edit({ op: 'connect', from_node: from.node, from_port: from.port, to_node: to.node, to_port: to.port });
    }}
    isValidConnection={(candidate) => {
      // Whichever end is not where the drag started must be a candidate.
      const pending = connection.pending;
      if (!pending || !candidate.sourceHandle || !candidate.targetHandle) return true;
      return pending.direction === 'output'
        ? mayConnect(candidate.target, candidate.targetHandle)
        : mayConnect(candidate.source, candidate.sourceHandle);
    }}
    onbeforedelete={remove}
    onnodedragstop={({ nodes: dragged }) => void moved(dragged)}
    nodeDragThreshold={0}
    onselectionchange={({ nodes: selected }) => selectionChanged(selected)}
    onmoveend={(_event, next) => viewportMoved(next)}
  >
    <ViewportPortal target="back">
      {#each frames as frame (frame.id)}
        {@const color = model.current?.groups[frame.id]?.color ?? null}
        <GroupFrameView
          {frame}
          {color}
          onselect={() => model.selectGroup(frame.id)}
          onremove={() => void model.ungroup(frame.id)}
          onrecolour={() => void model.setGroupColor(frame.id, GROUP_COLOURS[(GROUP_COLOURS.indexOf(color ?? GROUP_COLOURS[0]!) + 1) % GROUP_COLOURS.length]!)}
        />
      {/each}
    </ViewportPortal>
    <!-- Notes are drawn over the nodes, so that a new one is never hidden under a node. -->
    <ViewportPortal target="front">
      {#each comments as { id, comment } (id)}
        <CommentNote {id} {comment} zoom={viewport.zoom} onchange={(next) => void model.setComment(id, next)} onremove={() => void model.setComment(id, null)} />
      {/each}
    </ViewportPortal>
    <ComparisonLayer {compared} {nodes} {flow} />
    <ProposalLayer {model} />
    <Background />
    <!-- Zooming and fitting are in the bar below the graph; the map comes when asked for. -->
    {#if model.shell.minimap}<MiniMap pannable zoomable width={128} height={88} />{/if}
    {#if open && surface}
      {#key open}<WireMenu {model} {surface} {open} zoom={viewport.zoom} onclose={() => (open = null)} />{/key}
    {/if}
  </SvelteFlow>
</div>
