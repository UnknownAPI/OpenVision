// A small authoring helper for the showcase: writes ordinary OpenVision
// workflow files (format 5) and their layout sidecars from concise JS.
// The generated .ovflow.json files are the artifacts; nothing at run time
// depends on this helper. `requires` is filled from the catalog
// (`ov nodes --json`), so a node id that does not exist fails here.
import { readFileSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";

// ---- bindings ----
export const c = (ref) => { const [node, port] = ref.split("."); return { connection: { node, port } }; };
export const inp = (name) => ({ input: name });
export const k = (value) => ({ const: value });
export const e = (text) => ({ expression: text });
export const v = (name) => ({ variable: name });

// ---- types ----
export const list = (t) => ({ type: "core.list", args: [t] });
export const opt = (t) => ({ type: "core.optional", args: [t] });

let catalogCache = null;
export function catalog(ov) {
  if (!catalogCache) catalogCache = JSON.parse(execFileSync(ov, ["nodes", "--json"], { maxBuffer: 1 << 28 }).toString());
  return catalogCache;
}

class Graph {
  constructor() {
    this.inputs = {};
    this.outputs = {};
    this.nodes = {};
    this.layout = { nodes: {}, groups: {}, comments: {} };
    this.col = 0;
    this.row = 0;
  }
  input(id, type, description, def) {
    this.inputs[id] = { type, description, ...(def === undefined ? {} : { default: def }) };
    return this;
  }
  output(id, type, source, description) {
    const [node, port] = source.split(".");
    this.outputs[id] = { type, description, source: { node, port } };
    return this;
  }
  // Places the next nodes in a new column of the canvas.
  column(x) { this.col = x ?? this.col + 1; this.row = 0; return this; }
  at(id, x, y) { this.layout.nodes[id] = { x, y }; }
  node(id, type, inputs = {}, extra = {}) {
    if (this.nodes[id]) throw new Error(`duplicate node ${id}`);
    this.nodes[id] = { type, type_version: 1, inputs, ...extra };
    this.layout.nodes[id] = { x: this.col * 320, y: this.row * 170 };
    this.row++;
    return id;
  }
  // Structured operations: call, if, match, for_each, repeat
  op(id, operation, inputs = {}) {
    if (this.nodes[id]) throw new Error(`duplicate node ${id}`);
    this.nodes[id] = { ...operation, inputs };
    this.layout.nodes[id] = { x: this.col * 320, y: this.row * 170 };
    this.row++;
    return id;
  }
  group(id, label, nodes, color) { this.layout.groups[id] = { label, nodes, ...(color ? { color } : {}) }; return this; }
  note(id, text, x, y, width = 300, color = "#fde68a") { this.layout.comments[id] = { text, x, y, width, color }; return this; }
}

export class Workflow extends Graph {
  constructor(name, description) {
    super();
    this.name = name;
    this.description = description;
    this.subgraphs = {};
    this.variables = {};
  }
  variable(id, name, type, value, description, scope = "configuration") {
    this.variables[id] = { name, type, scope, value, description };
    return this;
  }
  subgraph(id, name, description, build) {
    const g = new Graph();
    build(g);
    this.subgraphs[id] = { g, name, description };
    return this;
  }
  toJSON(ov) {
    const cat = catalog(ov);
    const byId = new Map(cat.nodes.map((n) => [n.id, n]));
    const requires = {};
    const visit = (nodes) => {
      for (const n of Object.values(nodes)) {
        if (!n.type) continue;
        const def = byId.get(n.type);
        if (!def) throw new Error(`unknown node type ${n.type}`);
        const ext = cat.extensions.find((x) => x.id === def.extension);
        const version = `${ext.version.major}.${ext.version.minor}.${ext.version.patch}`;
        requires[def.extension] ??= { version, node_types: [] };
        if (!requires[def.extension].node_types.includes(n.type)) requires[def.extension].node_types.push(n.type);
      }
    };
    visit(this.nodes);
    for (const s of Object.values(this.subgraphs)) visit(s.g.nodes);
    for (const r of Object.values(requires)) r.node_types.sort();
    const sortKeys = (o) => Object.fromEntries(Object.entries(o).sort(([a], [b]) => (a < b ? -1 : 1)));
    const out = {
      format: "openvision.workflow",
      format_version: 5,
      name: this.name,
      description: this.description,
      inputs: sortKeys(this.inputs),
      outputs: sortKeys(this.outputs),
    };
    if (Object.keys(this.variables).length) out.variables = sortKeys(this.variables);
    if (Object.keys(this.subgraphs).length) {
      out.subgraphs = sortKeys(Object.fromEntries(Object.entries(this.subgraphs).map(([id, s]) => [id, {
        name: s.name, description: s.description, inputs: sortKeys(s.g.inputs), outputs: sortKeys(s.g.outputs), nodes: sortKeys(s.g.nodes),
      }])));
    }
    out.nodes = sortKeys(this.nodes);
    out.requires = sortKeys(requires);
    return out;
  }
  layoutJSON(runInputs) {
    const part = (g) => {
      const o = { nodes: g.layout.nodes };
      if (Object.keys(g.layout.groups).length) o.groups = g.layout.groups;
      if (Object.keys(g.layout.comments).length) o.comments = g.layout.comments;
      return o;
    };
    const subgraphs = Object.fromEntries(Object.entries(this.subgraphs).map(([id, s]) => [id, { viewport: { x: 40, y: 40, zoom: 0.8 }, ...part(s.g) }]));
    return {
      format: "openvision.layout",
      format_version: 4,
      viewport: { x: 40, y: 40, zoom: 0.6 },
      ...part(this),
      ...(runInputs ? { run_inputs: runInputs } : {}),
      ...(Object.keys(subgraphs).length ? { subgraphs } : {}),
    };
  }
  write(path, ov, runInputs) {
    writeFileSync(path, JSON.stringify(this.toJSON(ov), null, 2) + "\n");
    writeFileSync(path.replace(/\.ovflow\.json$/, ".ovflow.layout.json"), JSON.stringify(this.layoutJSON(runInputs), null, 2) + "\n");
    return path;
  }
}

export function readJSON(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}
