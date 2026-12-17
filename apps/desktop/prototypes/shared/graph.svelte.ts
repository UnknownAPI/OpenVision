// The graph the prototypes work on: the example workflow of the repository with
// the node definitions of the catalogue. It lives in the page. In the
// application the backend holds the workflow, says what fits and answers one
// command per gesture; here `commit` stands for that command and `steps` counts
// them, so that a gesture that would send more than one can be seen.
import catalog from '../../src/test/fixtures/catalog.json';
import workflow from '../../../../examples/industrial-inspection/industrial_inspection.ovflow.json';

export type TypeRef = string | { type: string; args: TypeRef[] } | { var: string };
export interface PortDef {
  id: string;
  display_name: string;
  description: string;
  type: TypeRef;
  default?: unknown;
  advanced?: boolean;
  range?: { min: number | null; max: number | null };
}
export interface NodeDef {
  id: string;
  display_name: string;
  category: string;
  description: string;
  inputs: PortDef[];
  outputs: PortDef[];
}
type Binding = { const: unknown } | { connection: { node: string; port: string } } | { expression: string } | { input: string } | { variable: string };
export interface GNode {
  id: string;
  def: NodeDef;
  inputs: Record<string, Binding>;
  x: number;
  y: number;
}
export interface GEdge {
  id: string;
  from: string;
  out: string;
  to: string;
  in: string;
  /** Read inside an expression, not a wire that was drawn. */
  told: boolean;
}

export const defs = new Map<string, NodeDef>((catalog as unknown as { nodes: { definition: NodeDef }[] }).nodes.map((n) => [n.definition.id, n.definition]));
// An extension the catalogue of the tests was made without.
defs.set('codes.read', {
  id: 'codes.read', display_name: 'Read Codes', category: 'Inspection', description: 'Reads bar codes and matrix codes in an image.',
  inputs: [{ id: 'image', display_name: 'Image', description: '', type: 'core.image', default: null }, { id: 'symbology', display_name: 'Symbology', description: '', type: 'core.string', default: 'any' }],
  outputs: [{ id: 'codes', display_name: 'Codes', description: '', type: 'core.list' }, { id: 'found', display_name: 'Found', description: '', type: 'core.bool' }],
});

export const typeName = (t: TypeRef): string => (typeof t === 'string' ? t : 'var' in t ? t.var : `${t.type}<${t.args.map(typeName).join(', ')}>`);
export const typeHue = (t: TypeRef): string => {
  if (typeof t === 'object' && 'args' in t && t.args[0]) return typeHue(t.args[0]);
  const name = typeName(t);
  if (name === 'core.image') return 'oklch(0.66 0.11 250)';
  if (['core.float', 'core.int'].includes(name) || name.includes('length') || name.includes('angle')) return 'oklch(0.68 0.09 160)';
  if (name === 'core.bool') return 'oklch(0.7 0.1 75)';
  if (name.startsWith('std.')) return 'oklch(0.66 0.09 310)';
  return 'oklch(0.65 0.015 255)';
};
/** Stands for the backend's answer to "what can be connected here". */
export function fits(out: TypeRef, into: TypeRef): boolean {
  if (typeof into === 'object' && 'var' in into) return true;
  if (typeof into === 'object' && 'type' in into && into.type === 'core.optional') return fits(out, into.args[0]!);
  if (typeof out === 'object' && 'var' in out) return true;
  return typeName(out) === typeName(into);
}

export const WIDTH = 208;
export const HEAD = 30;
export const ROW = 20;
const PAD = 5;

export interface Rows { ins: PortDef[]; outs: PortDef[]; folded: number }

class Graph {
  nodes = $state.raw<GNode[]>([]);
  edges = $state.raw<GEdge[]>([]);
  selected = $state.raw<ReadonlySet<string>>(new Set());
  unfolded = $state.raw<ReadonlySet<string>>(new Set());
  /** Commands that would have gone to the backend. */
  steps = $state(0);
  past = $state.raw<{ nodes: GNode[]; edges: GEdge[]; what: string }[]>([]);
  future = $state.raw<{ nodes: GNode[]; edges: GEdge[]; what: string }[]>([]);
  said = $state('');

  constructor() {
    const nodes = Object.entries(workflow.nodes as unknown as Record<string, { type: string; inputs?: Record<string, Binding> }>).map(([id, n]) => ({ id, def: defs.get(n.type)!, inputs: n.inputs ?? {}, x: 0, y: 0 }));
    this.nodes = nodes;
    this.edges = nodes.flatMap((n) =>
      Object.entries(n.inputs).flatMap(([port, b]): GEdge[] => {
        if ('connection' in b) return [{ id: `${n.id}.${port}`, from: b.connection.node, out: b.connection.port, to: n.id, in: port, told: false }];
        if (!('expression' in b)) return [];
        const read = new Map([...b.expression.matchAll(/\$(\w+)\.(\w+)/g)].map((m) => [`${m[1]}.${m[2]}`, m] as const));
        return [...read.values()].map((m) => ({ id: `${n.id}.${port}<${m[1]}.${m[2]}`, from: m[1]!, out: m[2]!, to: n.id, in: port, told: true }));
      }),
    );
    this.#arrange();
  }

  node = (id: string) => this.nodes.find((n) => n.id === id);
  title = (n: GNode) => (n.def.id === 'std.value.identity' ? n.id.replaceAll('_', ' ').replace(/^./, (c) => c.toUpperCase()) : n.def.display_name);

  /** What a node shows: what is connected and what still has to be. The rest is one line. */
  rows(n: Pick<GNode, 'id' | 'def' | 'inputs'>): Rows {
    const all = this.unfolded.has(n.id);
    const ins = n.def.inputs.filter((p) => all || (n.inputs[p.id] && !('const' in n.inputs[p.id]!)) || (n.inputs[p.id] === undefined && needed(p)));
    const used = new Set(this.edges.filter((e) => e.from === n.id).map((e) => e.out));
    let outs = n.def.outputs.filter((p) => all || used.has(p.id));
    if (outs.length === 0) outs = n.def.outputs.slice(0, 1);
    return { ins, outs, folded: n.def.inputs.length - ins.length + n.def.outputs.length - outs.length };
  }
  height(n: Pick<GNode, 'id' | 'def' | 'inputs'>): number {
    const r = this.rows(n);
    return HEAD + PAD * 2 + (r.ins.length + r.outs.length) * ROW + (r.folded > 0 ? ROW : 0);
  }
  /** Where a port is, from the corner of its node. */
  port(n: Pick<GNode, 'id' | 'def' | 'inputs'>, side: 'in' | 'out', id: string): { x: number; y: number } {
    const r = this.rows(n);
    const at = side === 'in' ? r.ins.findIndex((p) => p.id === id) : r.ins.length + r.outs.findIndex((p) => p.id === id);
    return { x: side === 'in' ? 0 : WIDTH, y: HEAD + PAD + at * ROW + ROW / 2 };
  }

  /** One gesture, one command, one step back. */
  commit(what: string, next: { nodes?: GNode[]; edges?: GEdge[] }) {
    this.past = [...this.past, { nodes: this.nodes, edges: this.edges, what }];
    this.future = [];
    if (next.nodes) this.nodes = next.nodes;
    if (next.edges) this.edges = next.edges;
    this.steps += 1;
    this.said = what;
  }
  undo = () => {
    const last = this.past.at(-1);
    if (!last) return;
    this.future = [...this.future, { nodes: this.nodes, edges: this.edges, what: last.what }];
    this.past = this.past.slice(0, -1);
    ({ nodes: this.nodes, edges: this.edges } = last);
    this.said = `Undone: ${last.what}`;
  };
  redo = () => {
    const next = this.future.at(-1);
    if (!next) return;
    this.past = [...this.past, { nodes: this.nodes, edges: this.edges, what: next.what }];
    this.future = this.future.slice(0, -1);
    ({ nodes: this.nodes, edges: this.edges } = next);
    this.said = `Again: ${next.what}`;
  };

  fresh(def: NodeDef): string {
    const base = def.id.split('.').at(-1)!;
    let id = base;
    for (let i = 2; this.nodes.some((n) => n.id === id); i++) id = `${base}_${i}`;
    return id;
  }
  connect(from: string, out: string, to: string, port: string) {
    const target = this.node(to);
    if (!target) return;
    this.commit('Connect', { ...this.#wired(this.nodes, this.edges, [{ from, out, to, in: port }]) });
  }
  remove(ids: ReadonlySet<string>) {
    if (ids.size === 0) return;
    this.commit(ids.size === 1 ? `Delete ${[...ids][0]}` : `Delete ${ids.size} nodes`, { nodes: this.nodes.filter((n) => !ids.has(n.id)), edges: this.edges.filter((e) => !ids.has(e.from) && !ids.has(e.to)) });
    this.selected = new Set();
  }
  move(to: ReadonlyMap<string, { x: number; y: number }>) {
    this.commit(to.size === 1 ? `Move ${[...to.keys()][0]}` : `Move ${to.size} nodes`, { nodes: this.nodes.map((n) => (to.has(n.id) ? { ...n, ...to.get(n.id)! } : n)) });
  }
  /** A node from the tray with what its drop settles, in one step. */
  place(def: NodeDef, at: { x: number; y: number }, wires: (id: string) => Omit<GEdge, 'id' | 'told'>[] = () => []): string {
    const id = this.fresh(def);
    const node: GNode = { id, def, inputs: {}, x: Math.round(at.x), y: Math.round(at.y) };
    const made = wires(id);
    this.commit(made.length === 2 ? `Insert ${def.display_name} into a wire` : made.length ? `Add and connect ${def.display_name}` : `Add ${def.display_name}`, this.#wired([...this.nodes, node], this.edges, made));
    this.selected = new Set([id]);
    return id;
  }
  #wired(nodes: GNode[], edges: GEdge[], made: Omit<GEdge, 'id' | 'told'>[]) {
    let [n, e] = [nodes, edges];
    for (const w of made) {
      e = [...e.filter((x) => !(x.to === w.to && x.in === w.in)), { ...w, id: `${w.to}.${w.in}`, told: false }];
      n = n.map((x) => (x.id === w.to ? { ...x, inputs: { ...x.inputs, [w.in]: { connection: { node: w.from, port: w.out } } } } : x));
    }
    return { nodes: n, edges: e };
  }

  /** Columns by the longest way to a node, rows near what they read. */
  #arrange() {
    const depth = new Map<string, number>();
    const ins = (id: string) => this.edges.filter((e) => e.to === id && e.from !== id);
    const reach = (id: string): number => {
      const known = depth.get(id);
      if (known !== undefined) return known;
      depth.set(id, 0);
      const d = Math.max(-1, ...ins(id).map((e) => reach(e.from))) + 1;
      depth.set(id, d);
      return d;
    };
    for (const n of this.nodes) reach(n.id);
    const columns: GNode[][] = [];
    for (const n of this.nodes) (columns[depth.get(n.id)!] ??= []).push(n);
    const centre = new Map<string, number>();
    const placed = columns.flatMap((column, at) => {
      const wish = new Map(column.map((n) => [n.id, average(ins(n.id).map((e) => centre.get(e.from) ?? 0))]));
      column.sort((a, b) => wish.get(a.id)! - wish.get(b.id)! || a.id.localeCompare(b.id));
      const total = column.reduce((sum, n) => sum + this.height(n) + 28, -28);
      let y = -total / 2;
      return column.map((n) => {
        const here = { ...n, x: at * 290, y: Math.round(y) };
        centre.set(n.id, y + this.height(n) / 2);
        y += this.height(n) + 28;
        return here;
      });
    });
    this.nodes = placed;
  }
}
const average = (v: number[]) => (v.length ? v.reduce((a, b) => a + b, 0) / v.length : 0);
export const needed = (p: PortDef) => p.default === null && !(typeof p.type === 'object' && 'type' in p.type && p.type.type === 'core.optional');

export const graph = new Graph();

/** The entries of the tray: what inspects, measures and decides before what takes apart and puts together. */
export const GROUPS: { name: string; of: string[] }[] = [
  { name: 'Images', of: ['Image', 'Image/Geometry', 'Mapping'] },
  { name: 'Find and locate', of: ['Pattern', 'Find', 'Fixtures', 'Features', 'Calipers', 'Fitting'] },
  { name: 'Segment', of: ['Segmentation'] },
  { name: 'Inspect', of: ['Inspection'] },
  { name: 'Measure', of: ['Measurement', 'Geometry', 'Regions', 'Quantities'] },
  { name: 'Decide', of: ['Logic', 'Control flow', 'Math', 'Statistics', 'Value'] },
  { name: 'Data and tensors', of: ['Collections/List', 'Collections/Optional', 'Tensor', 'Matrix', 'Frames', 'Overlays'] },
];
/** `… Fields` and `Make …` take a value apart and build one: there for each type, wanted rarely. */
export const plumbing = (d: NodeDef) => d.id.endsWith('.fields') || d.id.endsWith('.make');
const SAYS: Record<string, string> = { 'std.image.threshold': 'binarize binary mask foreground', 'std.segment.blobs': 'connected components particle analysis', 'std.segment.label': 'connected components', 'std.pattern.find_shape': 'template matching locate pattmax', 'std.inspect.surface': 'scratch defect stain anomaly', 'std.find.circle': 'hole bore diameter', 'std.find.line': 'edge side', 'std.image.warp': 'rectify perspective' };
export function search(text: string, all = false): NodeDef[] {
  const words = text.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const list = [...defs.values()].filter((d) => !d.category.includes('Example') && (all || words.length > 0 || !plumbing(d)));
  if (words.length === 0) return list;
  const rank = (d: NodeDef) => {
    const name = d.display_name.toLowerCase();
    return (name.startsWith(words[0]!) ? 0 : name.includes(words[0]!) ? 1 : 2) + (plumbing(d) ? 3 : 0);
  };
  return list
    .filter((d) => words.every((w) => `${d.display_name} ${d.id} ${d.category} ${SAYS[d.id] ?? ''} ${d.description}`.toLowerCase().includes(w)))
    .sort((a, b) => rank(a) - rank(b) || a.display_name.localeCompare(b.display_name));
}
