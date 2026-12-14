<script lang="ts">
  // The node graph. Svelte Flow holds only transient interaction state
  // (dragging, selection rectangles). Every change that matters is sent to
  // the backend as a command, and the graph is redrawn from the snapshot
  // that comes back.
  import {
    Background,
    Controls,
    MiniMap,
    Panel,
    SvelteFlow,
    ViewportPortal,
    useSvelteFlow,
    type Connection,
    type Edge,
    type Node,
    type Viewport,
  } from '@xyflow/svelte';
  import { untrack } from 'svelte';
  import { connection, mayConnect } from '$lib/graph/connection.svelte';
  import { accepts, carry, dropped, letGo, tray } from '$lib/graph/dnd.svelte';
  import { parseEdgeId } from '$lib/graph/projection';
  import type { AppModel } from '$lib/state/app.svelte';
  import NodeHost from './NodeHost.svelte';
  import GroupFrameView from './GroupFrame.svelte';
  import CommentNote from './CommentNote.svelte';
  import { arrange, type Arrangement } from './arrange';
  import { DRAW_ALL_UP_TO, selectNodes, showEdges, showNodes } from './flow';
  import { groupFrames } from './groups';

  let { model, pane = 0 }: { model: AppModel; pane?: number } = $props();

  const nodeTypes = { ov: NodeHost };
  const flow = useSvelteFlow();

  let nodes = $state.raw<Node[]>([]);
  let edges = $state.raw<Edge[]>([]);
  let viewport = $state<Viewport>({ x: 0, y: 0, zoom: 1 });

  // Group frames follow the nodes as Svelte Flow moves them, also while a
  // node is dragged; the groups themselves come from the layout.
  const frames = $derived(groupFrames(model.current?.groups ?? {}, nodes));
  let groupLabel = $state('');

  async function group() {
    if (await model.groupSelection(groupLabel)) groupLabel = '';
  }

  const comments = $derived(Object.entries(model.current?.comments ?? {}).flatMap(([id, c]) => (c ? [{ id, comment: c }] : [])));
  const GROUP_COLOURS = ['#0ea5e9', '#f59e0b', '#22c55e', '#ef4444', '#a855f7'];

  /** A note in the middle of the visible part of the canvas. */
  function addComment() {
    const bounds = document.querySelector('[aria-label="Workflow graph"]')?.getBoundingClientRect();
    const centre = bounds ? { x: bounds.left + bounds.width / 2 - 110, y: bounds.top + bounds.height / 2 - 40 } : { x: 0, y: 0 };
    void model.addComment(flow.screenToFlowPosition(centre));
  }

  /** Aligns or distributes the selected nodes (one layout step). */
  function arrangeSelection(how: Arrangement) {
    const selected = new Set(model.selection);
    const positions = arrange(nodes.filter((n) => selected.has(n.id)), how);
    if (Object.keys(positions).length > 0) void model.updateLayout({ op: 'move_nodes', positions });
  }

  function fitSelection() {
    void flow.fitView({ nodes: model.selection.map((id) => ({ id })), duration: 200, maxZoom: 1.5, padding: 0.3 });
  }

  // Finding a node by id or title: it is selected and shown.
  let query = $state('');
  const found = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return [];
    return nodes.filter((n) => `${n.id} ${(n.data as { title?: string } | undefined)?.title ?? ''}`.toLowerCase().includes(needle)).map((n) => n.id);
  });
  let foundIndex = $state(0);
  function findNext() {
    if (found.length === 0) return;
    const id = found[foundIndex % found.length]!;
    foundIndex += 1;
    model.focusNode(id);
    void flow.fitView({ nodes: [{ id }], duration: 200, maxZoom: 1.2, padding: 0.5 });
  }

  // Redraw from backend state, keeping what Svelte Flow measured and the
  // current selection.
  function redraw(graph: typeof model.graph) {
    nodes = showNodes(nodes, graph.nodes);
    edges = showEdges(edges, graph.edges);
  }
  $effect(() => {
    const graph = model.graph;
    untrack(() => redraw(graph));
  });

  // A different document or a different graph of it: take its stored viewport.
  $effect(() => {
    void model.documentEpoch;
    void model.scope;
    const seen = untrack(() => model.seen);
    const stored = untrack(() => model.current?.viewport);
    if (seen && seen.epoch === model.documentEpoch && seen.scope === model.scope && seen.pane === pane) {
      // Shown again in the same place: what was seen stands where it stood in
      // the window, whatever lies around it now.
      const now = canvas.getBoundingClientRect();
      viewport = { ...seen.viewport, x: seen.viewport.x + seen.left - now.left, y: seen.viewport.y + seen.top - now.top };
    } else if (stored) viewport = { ...stored };
  });

  // A panel beside the graph (or the tabs above it) that opens, closes or grows
  // moves the place the graph is drawn from. What is seen stays where it is in the window.
  $effect(() => {
    if (typeof ResizeObserver === 'undefined') return;
    let was: DOMRect | null = null;
    const watch = new ResizeObserver(() => {
      const now = canvas.getBoundingClientRect();
      const [x, y] = was === null ? [0, 0] : [now.left - was.left, now.top - was.top];
      was = now;
      if (Math.abs(x) > 0.5 || Math.abs(y) > 0.5) viewport = { ...viewport, x: viewport.x - x, y: viewport.y - y };
    });
    watch.observe(canvas);
    return () => {
      watch.disconnect();
      const at = was ?? canvas.getBoundingClientRect();
      untrack(() => (model.seen = { epoch: model.documentEpoch, scope: model.scope, pane, viewport: { ...viewport }, left: at.left, top: at.top }));
    };
  });

  // Selection made elsewhere (problems list, timings table).
  $effect(() => {
    void model.selectionEpoch;
    const selected = new Set(untrack(() => model.selection));
    nodes = selectNodes(untrack(() => nodes), selected);
  });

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
    const positions = Object.fromEntries(dragged.map((node) => [node.id, { ...node.position }]));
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
    const stored = model.current?.viewport;
    const same =
      stored &&
      Math.round(next.x) === stored.x &&
      Math.round(next.y) === stored.y &&
      Math.round(next.zoom * 1000) / 1000 === stored.zoom;
    if (!same) void model.updateLayout({ op: 'set_viewport', viewport: next });
  }

  function drop(event: DragEvent) {
    const brought = dropped(event);
    letGo();
    if (!brought) return;
    event.preventDefault();
    const position = flow.screenToFlowPosition({ x: event.clientX, y: event.clientY });
    if (brought.kind === 'node') void model.addNode(brought.id, position);
    else void model.addCall(brought.id, position);
  }

  // A node that runs a subgraph offers to open it. The node renderer only
  // marks the control; where it leads is decided here.
  function opened(event: MouseEvent) {
    const control = (event.target as Element | null)?.closest('[data-open-subgraph]');
    const subgraph = control?.getAttribute('data-open-subgraph');
    // Opened from the node that runs it, the canvas shows that node's run.
    const node = control?.closest('[data-id]')?.getAttribute('data-id') ?? null;
    if (subgraph) model.enterSubgraph(subgraph, node);
  }
</script>

<!-- The click handler only routes clicks on buttons inside nodes; those buttons are reachable by keyboard themselves. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<div
  class="h-full w-full"
  bind:this={canvas}
  onkeyup={keyup}
  role="application"
  aria-label="Workflow graph"
  ondragover={(event) => {
    if (!accepts(event)) return;
    event.preventDefault();
    carry({ x: event.clientX, y: event.clientY });
  }}
  ondragleave={() => carry(null)}
  data-holding={tray.held?.over ? tray.held.id : undefined}
  ondrop={drop}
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
    deleteKey={['Delete', 'Backspace']}
    onbeforeconnect={connect}
    onconnectstart={(_event, { nodeId, handleId, handleType }) => {
      if (nodeId && handleId) void model.beginConnection(nodeId, handleId, handleType === 'source' ? 'output' : 'input');
    }}
    onconnectend={() => model.endConnection()}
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
    <Panel position="top-right">
      <form
        class="flex items-center gap-1 ov-float p-1 text-xs"
        onsubmit={(event) => {
          event.preventDefault();
          findNext();
        }}
      >
        <input
          class="h-6 w-36 rounded-md bg-field px-2"
          placeholder="Find node (Enter: next)"
          aria-label="Find node"
          data-testid="find-node"
          bind:value={query}
          oninput={() => (foundIndex = 0)}
        />
        {#if query.trim()}<span class="text-muted-foreground" data-testid="find-count">{found.length}</span>{/if}
        <button type="button" class="h-6 rounded-md px-2 hover:bg-accent" title="Add a note to the canvas (layout only)" data-testid="add-comment" onclick={addComment}>Note</button>
      </form>
    </Panel>
    {#if model.selection.length > 0}
      <Panel position="top-left">
        <form
          class="flex items-center gap-1 ov-float p-1 text-xs"
          onsubmit={(event) => {
            event.preventDefault();
            void group();
          }}
        >
          <input
            class="h-6 w-36 rounded-md bg-field px-2"
            placeholder="Group label"
            aria-label="Group label"
            bind:value={groupLabel}
          />
          <button
            type="submit"
            class="h-6 rounded-md px-2 hover:bg-accent"
            title="Frame the {model.selection.length} selected node(s) as a group (layout only: the workflow does not change)"
            data-testid="group-selection">Group</button
          >
          <button type="button" class="h-6 rounded-md px-1.5 hover:bg-accent" title="Show the selected nodes" data-testid="fit-selection" onclick={fitSelection}>Fit</button>
          {#if model.selection.length > 1}
            {#each [['left', 'Align left edges', '⇤'], ['top', 'Align top edges', '⤒'], ['center-x', 'Align centres vertically', '↔'], ['center-y', 'Align centres horizontally', '↕'], ['distribute-x', 'Distribute horizontally (equal gaps)', '⋯'], ['distribute-y', 'Distribute vertically (equal gaps)', '⋮']] as const as [how, title, label] (how)}
              <button type="button" class="h-6 w-6 rounded-md hover:bg-accent" {title} aria-label={title} data-testid="arrange-{how}" onclick={() => arrangeSelection(how)}>{label}</button>
            {/each}
          {/if}
        </form>
      </Panel>
    {/if}
    <Background />
    <Controls showLock={false} />
    <MiniMap pannable zoomable width={128} height={88} />
  </SvelteFlow>
</div>
