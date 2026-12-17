// A chain of additions as large as the window measures (interaction.mjs),
// made of what the session answered for a chain of four
// (fixtures/chain-document.json, chain-connected.json): every node after the
// first is the second one again, with the same types. Edits are answered as the
// session answers them: a connection replaces the binding of the input and
// raises the revision; undoing a document step raises it too, undoing a move
// does not (ov-session tests/large_graphs.rs checks the session at these sizes).
import type { DocumentState } from '../src/lib/bindings/DocumentState';
import type { FakeBackend } from '../src/test/fake-backend';
import before from '../src/test/fixtures/chain-document.json';
import asked from '../src/test/fixtures/chain-candidates.json';

/** Where a connection from a port of a chain of `n` may end: an output at the inputs of later nodes, an input at the outputs of earlier ones. */
function candidatesOf(n: number, node: string, port: string, direction: string): { node: string; port: string }[] {
  const at = Number(node.slice(1));
  const others = Array.from({ length: n }, (_, k) => k).filter((k) => (direction === 'output' ? k > at : k < at));
  return direction === 'output' ? others.flatMap((k) => ['a', 'b'].map((p) => ({ node: `n${k}`, port: p }))) : others.map((k) => ({ node: `n${k}`, port: 'result' }));
}
const sorted = (list: { node: string; port: string }[]) => list.map((c) => `${c.node}.${c.port}`).sort().join(' ');
// The rule says what the session said for a chain of four, or the page does not start.
for (const [key, said] of Object.entries(asked as Record<string, { node: string; port: string }[]>)) {
  const [at, direction] = key.split(' ') as [string, string];
  const [node, port] = at.split('.') as [string, string];
  if (sorted(candidatesOf(4, node, port, direction)) !== sorted(said)) throw new Error(`the chain's rule differs from the session for ${key}`);
}

type Step = { kind: 'document' | 'layout'; doc: DocumentState };

export function chain(backend: FakeBackend, n: number): void {
  const doc = structuredClone(before) as unknown as DocumentState;
  const template = doc.workflow.nodes['n1']!;
  const types = doc.node_types['n1']!;
  const nodes: DocumentState['workflow']['nodes'] = {};
  const nodeTypes: DocumentState['node_types'] = {};
  const places: DocumentState['layout']['nodes'] = {};
  for (let i = 0; i < n; i++) {
    const id = `n${i}`;
    nodes[id] = i === 0 ? doc.workflow.nodes['n0']! : { ...structuredClone(template), inputs: { ...structuredClone(template.inputs), a: { connection: { node: `n${i - 1}`, port: 'result' } } } };
    nodeTypes[id] = structuredClone(i === 0 ? doc.node_types['n0']! : types);
    places[id] = { ...doc.layout.nodes['n0']!, x: (i % 25) * 260, y: Math.floor(i / 25) * 160 };
  }
  doc.workflow = { ...doc.workflow, name: `${n} nodes`, nodes, outputs: { sum: { ...doc.workflow.outputs['sum']!, source: { node: `n${n - 1}`, port: 'result' } } } };
  doc.node_types = nodeTypes;
  doc.layout = { ...doc.layout, nodes: places, viewport: { x: 60, y: 60, zoom: 0.6 } };
  doc.path = `C:/work/chain${n}.ovflow.json`;
  doc.layout_dirty = false;
  backend.doc = doc;
  backend.connectionCandidates = async (_subgraph, node, port, direction) => candidatesOf(n, node, port, direction) as never;

  const undone: Step[] = [];
  const redone: Step[] = [];
  const raised = (next: DocumentState) => {
    next.revision += 1;
    next.results_revision = next.revision;
  };
  // What a command does to the workflow, as the session does it.
  backend.onEdit = (next, command) => {
    const c = command as { op: string; from_node?: string; from_port?: string; to_node?: string; to_port?: string; node?: string; port?: string };
    if (c.op === 'connect') next.workflow.nodes[c.to_node!]!.inputs[c.to_port!] = { connection: { node: c.from_node!, port: c.from_port! } };
    if (c.op === 'disconnect') delete next.workflow.nodes[c.node!]!.inputs[c.port!];
  };
  const edit = backend.applyEdit;
  backend.applyEdit = async (command, expected) => {
    const was = backend.doc;
    const next = await edit(command, expected);
    undone.push({ kind: 'document', doc: was });
    redone.length = 0;
    next.can_redo = false;
    return next;
  };
  const layout = backend.updateLayout;
  backend.updateLayout = async (update) => {
    const was = backend.doc;
    const answer = await layout(update);
    const u = update as { op: string; positions?: Record<string, { x: number; y: number }> };
    if (u.op === 'move_nodes' && u.positions) {
      const next = structuredClone(backend.doc);
      for (const [id, at] of Object.entries(u.positions)) next.layout.nodes[id] = { ...next.layout.nodes[id]!, ...at };
      next.can_undo = true;
      undone.push({ kind: 'layout', doc: was });
      redone.length = 0;
      backend.doc = next;
      return next as typeof answer;
    }
    return answer;
  };
  const swap = (from: Step[], to: Step[]) => {
    const step = from.pop();
    if (!step) throw { kind: 'nothing', message: 'nothing to undo', diagnostics: [] };
    const current = backend.doc;
    to.push({ kind: step.kind, doc: current });
    const next = structuredClone(step.kind === 'document' ? { ...step.doc, layout: current.layout } : { ...current, layout: step.doc.layout });
    if (step.kind === 'document') {
      next.revision = current.revision;
      raised(next);
    }
    next.can_undo = undone.length > 0;
    next.can_redo = redone.length > 0;
    backend.doc = next;
    return next;
  };
  backend.undo = async () => swap(undone, redone);
  backend.redo = async () => swap(redone, undone);
}
