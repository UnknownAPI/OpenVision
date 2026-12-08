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
  import { NODE_MIME } from '$lib/graph/dnd';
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

  // A different document: take its stored viewport.
  $effect(() => {
    void model.documentEpoch;
    const stored = untrack(() => model.doc?.layout.viewport);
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
    const stored = model.doc?.layout.viewport;
    const same =
      stored &&
      Math.round(next.x) === stored.x &&
      Math.round(next.y) === stored.y &&
      Math.round(next.zoom * 1000) / 1000 === stored.zoom;
    if (!same) void model.updateLayout({ op: 'set_viewport', viewport: next });
  }

  function drop(event: DragEvent) {
    const nodeType = event.dataTransfer?.getData(NODE_MIME);
    if (!nodeType) return;
    event.preventDefault();
    const position = flow.screenToFlowPosition({ x: event.clientX, y: event.clientY });
    void model.addNode(nodeType, position);
  }
</script>

<div
  class="h-full w-full"
  role="application"
  aria-label="Workflow graph"
  ondragover={(event) => {
    if (event.dataTransfer?.types.includes(NODE_MIME)) event.preventDefault();
  }}
  ondrop={drop}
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
