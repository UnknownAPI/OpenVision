<script lang="ts">
  // The node graph. Svelte Flow holds only transient interaction state
  // (dragging, selection rectangles). Every change that matters is sent to
  // the backend as a command, and the graph is redrawn from the snapshot
  // that comes back.
  import {
    Background,
    Controls,
    MiniMap,
    SvelteFlow,
    useSvelteFlow,
    type Connection,
    type Edge,
    type Node,
    type Viewport,
  } from '@xyflow/svelte';
  import { untrack } from 'svelte';
  import { connection, mayConnect } from '$lib/graph/connection.svelte';
  import { NODE_MIME, SUBGRAPH_MIME } from '$lib/graph/dnd';
  import { parseEdgeId } from '$lib/graph/projection';
  import type { AppModel } from '$lib/state/app.svelte';
  import NodeHost from './NodeHost.svelte';

  let { model }: { model: AppModel } = $props();

  const nodeTypes = { ov: NodeHost };
  const flow = useSvelteFlow();

  let nodes = $state.raw<Node[]>([]);
  let edges = $state.raw<Edge[]>([]);
  let viewport = $state<Viewport>({ x: 0, y: 0, zoom: 1 });

  // Redraw from backend state, keeping what Svelte Flow measured and the
  // current selection.
  $effect(() => {
    const graph = model.graph;
    const previous = new Map(untrack(() => nodes).map((node) => [node.id, node]));
    nodes = graph.nodes.map((node) => {
      const old = previous.get(node.id);
      return { ...old, ...node, selected: old?.selected ?? false };
    });
    edges = graph.edges.map((edge) => ({ ...edge }));
  });

  // A different document or a different graph of it: take its stored viewport.
  $effect(() => {
    void model.documentEpoch;
    void model.scope;
    const stored = untrack(() => model.current?.viewport);
    if (stored) viewport = { ...stored };
  });

  // Selection made elsewhere (problems list, timings table).
  $effect(() => {
    void model.selectionEpoch;
    const selected = new Set(untrack(() => model.selection));
    nodes = untrack(() => nodes).map((node) => ({ ...node, selected: selected.has(node.id) }));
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

  async function remove(selection: { nodes: Node[]; edges: Edge[] }): Promise<boolean> {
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

  function moved(dragged: Node[]) {
    const positions = Object.fromEntries(dragged.map((node) => [node.id, { ...node.position }]));
    void model.updateLayout({ op: 'move_nodes', positions });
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
    const nodeType = event.dataTransfer?.getData(NODE_MIME);
    const subgraph = event.dataTransfer?.getData(SUBGRAPH_MIME);
    if (!nodeType && !subgraph) return;
    event.preventDefault();
    const position = flow.screenToFlowPosition({ x: event.clientX, y: event.clientY });
    if (nodeType) void model.addNode(nodeType, position);
    else if (subgraph) void model.addCall(subgraph, position);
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
  role="application"
  aria-label="Workflow graph"
  ondragover={(event) => {
    const types = event.dataTransfer?.types;
    if (types?.includes(NODE_MIME) || types?.includes(SUBGRAPH_MIME)) event.preventDefault();
  }}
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
    onnodedragstop={({ nodes: dragged }) => moved(dragged)}
    onselectionchange={({ nodes: selected }) => selectionChanged(selected)}
    onmoveend={(_event, next) => viewportMoved(next)}
  >
    <Background />
    <Controls showLock={false} />
    <MiniMap pannable zoomable />
  </SvelteFlow>
</div>
