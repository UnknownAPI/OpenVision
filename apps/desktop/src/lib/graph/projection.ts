// Turns a document snapshot into what the graph editor draws.
//
// Pure functions: given the workflow, the layout, the backend's node
// definitions, diagnostics and the last run, they produce plain node and edge
// descriptions. Everything shown for a node comes from its *definition* —
// there is no per-node-type code here or anywhere else in the frontend.

import type { Binding } from '$lib/bindings/Binding';
import type { BreakWhen } from '$lib/bindings/BreakWhen';
import type { CanvasComment } from '$lib/bindings/CanvasComment';
import type { CatalogNode } from '$lib/bindings/CatalogNode';
import type { DiagnosticLevel } from '$lib/bindings/DiagnosticLevel';
import type { Diagnostic } from '$lib/bindings/Diagnostic';
import type { MissingRequirement } from '$lib/bindings/MissingRequirement';
import type { NumberRange } from '$lib/bindings/NumberRange';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { NodeDefinition } from '$lib/bindings/NodeDefinition';
import type { NodeError } from '$lib/bindings/NodeError';
import type { NodeInstance } from '$lib/bindings/NodeInstance';
import type { NodeGroup } from '$lib/bindings/NodeGroup';
import type { NodeLayout } from '$lib/bindings/NodeLayout';
import type { NestedRun } from '$lib/bindings/NestedRun';
import type { NodeReport } from '$lib/bindings/NodeReport';
import type { Interface } from '$lib/bindings/Interface';
import type { InterfaceSection } from '$lib/bindings/InterfaceSection';
import type { Change } from '$lib/bindings/Change';
import type { NodeTypes } from '$lib/bindings/NodeTypes';
import type { BodyChoices } from '$lib/bindings/BodyChoices';
import type { OperationBody } from '$lib/bindings/OperationBody';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { Variable } from '$lib/bindings/Variable';
import type { Viewport } from '$lib/bindings/Viewport';
import type { WorkflowInput } from '$lib/bindings/WorkflowInput';
import type { WorkflowOutput } from '$lib/bindings/WorkflowOutput';
import type { NodeId } from '$lib/bindings/NodeId';
import type { PauseView } from '$lib/bindings/PauseView';
import type { NodeStatus } from '$lib/bindings/NodeStatus';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { PortId } from '$lib/bindings/PortId';
import type { RunView } from '$lib/bindings/RunView';
import type { Capability } from '$lib/bindings/Capability';
import type { Type } from '$lib/bindings/Type';
import type { TypeVarId } from '$lib/bindings/TypeVarId';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { sides } from '$lib/changes';
import { formatConstant, formatValue } from '$lib/format';
import { formatType, shapeOf, type TypeMap } from '$lib/types';
import { notRunBecause, type NodeMark } from './marks';


/**
 * Whether a run's results no longer describe the document: it was computed
 * before the last change that can have changed them, or with other run inputs, run
 * variables or resources.
 */
export function outOfDate(run: RunView, doc: DocumentState): boolean {
  return run.revision < doc.results_revision || run.inputs_revision !== doc.inputs_revision;
}

export type BindingKind = 'default' | 'unbound' | 'const' | 'connection' | 'input' | 'variable' | 'expression';

export interface InputRow {
  id: PortId;
  name: string;
  /**
   * The port's type in this workflow as the backend resolved it; the
   * declared (possibly generic) type while unresolved; null when the node
   * type is not registered.
   */
  type: Type | null;
  /** Readable name of `type`. */
  typeText: string;
  /** False while a generic port's type is not determined yet. */
  resolved: boolean;
  description: string;
  kind: BindingKind;
  /** Text shown next to the port: the constant, the default, the input id. */
  detail: string;
  /** The identifier behind `detail` when the source is a variable. */
  variable: string | null;
  hasError: boolean;
  /** An advanced setting: the inspector folds it away with the others. */
  advanced: boolean;
  /** The heading it stands under; empty: none of its own. */
  group: string;
  /**
   * False while the input does not matter: its definition says it applies
   * only while another input has certain constant values, and that input
   * has none of them. Editors then leave it out, unless it is set or wrong.
   */
  applies: boolean;
  /** For a number: the values the input accepts, as the definition declares. */
  range: NumberRange | null;
}

export interface OutputRow {
  id: PortId;
  name: string;
  type: Type | null;
  typeText: string;
  resolved: boolean;
  description: string;
  /** Value from the last run, if the node executed. */
  value: ValueSummary | null;
  valueText: string;
  hasImage: boolean;
  published: boolean;
  /** The least diagnostic level at which the node fills this output (ADR
   * 0045); null for a result. */
  diagnostic: DiagnosticLevel | null;
  /** The last run did not fill this diagnostic output at its level: the
   * value shown is an empty form, not a result. */
  omitted: boolean;
  /** Another node of the graph reads it, or the workflow publishes it. */
  connected: boolean;
}

/** A type parameter of a generic node and what it stands for here. */
export interface TypeParamRow {
  id: TypeVarId;
  name: string;
  description: string;
  constraints: Capability[];
  /** Chosen explicitly in the workflow; null when left to inference. */
  explicit: Type | null;
  /** What the backend resolved it to; null while undetermined. */
  resolved: Type | null;
  resolvedText: string;
}

export interface NodeView extends Record<string, unknown> {
  nodeId: NodeId;
  /**
   * The registered node type, or for a structured operation the name the
   * backend gives the kind of operation (`core.call`).
   */
  typeId: NodeTypeId;
  /**
   * The subgraphs a structured operation can run, each with the role it has
   * for the node (`then`, `else`, `case 0`, …), as the backend reports
   * them. Empty for a registered node.
   */
  bodies: OperationBody[];
  /**
   * What can be changed about those subgraphs (roles to add or leave
   * empty, the type of case values), as the backend reports it. Null for a
   * registered node.
   */
  bodyChoices: BodyChoices | null;
  /** The roles of the bodies the last run ran, in order (`then`, `case 1`, …). */
  ran: string[];
  /**
   * How many iterations the last run ran in this node, including those the
   * report does not list. Null when the node did not iterate.
   */
  iterations: number | null;
  title: string;
  category: string;
  description: string;
  extension: string | null;
  /**
   * False when the backend has no definition for the node: its type is not
   * registered, or a subgraph it runs does not exist.
   */
  known: boolean;
  /**
   * For a node the backend cannot run here: what it needs (the extension,
   * the capability) as the diagnostic says. The node is drawn as a
   * placeholder with everything the workflow says about it.
   */
  missing: MissingRequirement | null;
  /** The message of the diagnostic that says what is missing. */
  missingText: string | null;
  collapsed: boolean;
  typeParams: TypeParamRow[];
  inputs: InputRow[];
  outputs: OutputRow[];
  errors: Diagnostic[];
  warnings: Diagnostic[];
  status: NodeStatus | null;
  durationNs: number | null;
  runError: NodeError | null;
  /** What is shown is from before a change that can reach the node. */
  stale: boolean;
  /** What its values are, seen from a change; null: up to date, or what they were. */
  mark?: NodeMark | null;
  /** Why it did not run, if it did not. */
  notRun: string | null;
  /** It is not as in what the document is compared with, while somebody looks at that; and at which inputs. */
  differs?: { how: 'new' | 'changed'; at: string[] } | null;
  /** Where breakpoints of the editor hold on this node. */
  breakpoints?: BreakWhen[];
  /** Where a debug run waits at this node, if it does. */
  paused?: BreakWhen | null;
}

export interface FlowNode {
  id: NodeId;
  type: 'ov';
  position: { x: number; y: number };
  data: NodeView;
}

export interface FlowEdge {
  /** `<target node>:<target port>` — an input has at most one connection. */
  id: string;
  source: NodeId;
  sourceHandle: PortId;
  target: NodeId;
  targetHandle: PortId;
  class?: string;
}

export interface Graph {
  nodes: FlowNode[];
  edges: FlowEdge[];
}

export function edgeId(node: NodeId, port: PortId): string {
  return `${node}:${port}`;
}

/** The inverse of `edgeId`; port ids cannot contain `:`. */
export function parseEdgeId(id: string): { node: NodeId; port: PortId } | null {
  const split = id.lastIndexOf(':');
  if (split <= 0) return null;
  return { node: id.slice(0, split), port: id.slice(split + 1) };
}

/**
 * One graph of the document with everything the backend reports about it:
 * the workflow's own graph or that of a subgraph.
 */
export interface GraphContent {
  /** `null` for the workflow's own graph. */
  subgraph: SubgraphId | null;
  name: string;
  description: string;
  /** Every input and output once, in the order and the groups they are shown in. */
  interface: Interface;
  /** In that order, whatever their group; so are the outputs. */
  inputs: { [id: string]: WorkflowInput | undefined };
  outputs: { [id: string]: WorkflowOutput | undefined };
  variables: { [id: string]: Variable | undefined };
  nodes: { [id: string]: NodeInstance | undefined };
  nodeTypes: { [id: string]: NodeTypes | undefined };
  /** The definitions of the structured operations among the nodes. */
  definitions: { [id: string]: NodeDefinition | undefined };
  /** The subgraphs each of those operations can run. */
  bodies: { [id: string]: OperationBody[] | undefined };
  bodyChoices: { [id: string]: BodyChoices | undefined };
  positions: { [id: string]: NodeLayout | undefined };
  /** Visual groups of the graph's nodes (layout only). */
  groups: { [id: string]: NodeGroup | undefined };
  /** Notes on the graph's canvas (layout only). */
  comments: { [id: string]: CanvasComment | undefined };
  viewport: Viewport;
}

/** The declarations as they are arranged; every list of them follows this. */
function inOrder<T>(declared: { [id: string]: T | undefined }, sections: InterfaceSection[] | undefined): { [id: string]: T | undefined } {
  const ids = [...new Set([...(sections ?? []).flatMap((s) => s.members), ...Object.keys(declared)])];
  return Object.fromEntries(ids.filter((id) => declared[id] !== undefined).map((id) => [id, declared[id]]));
}

/** The graph of `subgraph` (`null`: the workflow's own), or `null` if there is none. */
export function graphOf(doc: DocumentState, subgraph: SubgraphId | null): GraphContent | null {
  if (subgraph === null) {
    return {
      subgraph,
      name: doc.workflow.name,
      description: doc.workflow.description ?? '',
      interface: doc.interface,
      inputs: inOrder(doc.workflow.inputs, doc.interface.inputs),
      outputs: inOrder(doc.workflow.outputs, doc.interface.outputs),
      variables: doc.workflow.variables ?? {},
      nodes: doc.workflow.nodes,
      nodeTypes: doc.node_types,
      definitions: doc.definitions,
      bodies: doc.bodies,
      bodyChoices: doc.body_choices,
      positions: doc.layout.nodes,
      groups: doc.layout.groups ?? {},
      comments: doc.layout.comments ?? {},
      viewport: doc.layout.viewport,
    };
  }
  const graph = doc.workflow.subgraphs?.[subgraph];
  if (!graph) return null;
  const analysis = doc.subgraphs[subgraph];
  const layout = doc.layout.subgraphs?.[subgraph];
  return {
    subgraph,
    name: graph.name ?? '',
    description: graph.description ?? '',
    interface: analysis?.interface ?? {},
    inputs: inOrder(graph.inputs, analysis?.interface.inputs),
    outputs: inOrder(graph.outputs, analysis?.interface.outputs),
    variables: graph.variables ?? {},
    nodes: graph.nodes,
    nodeTypes: analysis?.node_types ?? {},
    definitions: analysis?.definitions ?? {},
    bodies: analysis?.bodies ?? {},
    bodyChoices: analysis?.body_choices ?? {},
    positions: layout?.nodes ?? {},
    groups: layout?.groups ?? {},
    comments: layout?.comments ?? {},
    viewport: layout?.viewport ?? { x: 0, y: 0, zoom: 1 },
  };
}

/**
 * What the editor draws for one graph of the document. The workflow's own
 * graph shows the results of the run; a subgraph shows those of `nested`,
 * one of the runs of that subgraph, or none if no run is chosen.
 */
export function projectGraph(
  doc: DocumentState,
  definitions: ReadonlyMap<NodeTypeId, CatalogNode>,
  run: RunView | null,
  types: TypeMap = new Map(),
  subgraph: SubgraphId | null = null,
  nested: NestedRun | null = null,
): Graph {
  const content = graphOf(doc, subgraph);
  if (!content) return { nodes: [], edges: [] };
  const shown = subgraph === null ? run : null;
  const inside = subgraph !== null && nested?.subgraph === subgraph ? nested : null;
  const stale = run !== null && (shown !== null || inside !== null) && outOfDate(run, doc);
  const reports = new Map((shown?.report.nodes ?? inside?.nodes ?? []).map((report) => [report.node, report]));
  const published = new Set(Object.values(content.outputs).map((o) => edgeId(o!.source.node, o!.source.port)));
  const nodes: FlowNode[] = [];
  const edges: FlowEdge[] = [];
  const problems = new Map<NodeId, typeof doc.diagnostics>();
  for (const d of doc.diagnostics) {
    if (d.location.node == null || (d.location.subgraph ?? null) !== subgraph) continue;
    const known = problems.get(d.location.node);
    if (known) known.push(d);
    else problems.set(d.location.node, [d]);
  }

  for (const [nodeId, instance] of Object.entries(content.nodes)) {
    if (!instance) continue;
    // A registered node is described by the catalog, a structured operation
    // by the definition the backend derived for this very node. Both are
    // drawn by the same code.
    const entry = instance.type === undefined ? undefined : definitions.get(instance.type);
    const definition = entry?.definition ?? content.definitions[nodeId];
    const typeId = instance.type ?? definition?.id ?? 'operation';
    const diagnostics = problems.get(nodeId) ?? [];
    const portHasError = (port: PortId) =>
      diagnostics.some((d) => d.severity === 'error' && d.location.port === port);
    const bindings = instance.inputs ?? {};
    const resolved = content.nodeTypes[nodeId];

    // Ports come from the definition. For an unregistered type the only
    // thing known is which ports the workflow binds.
    const inputPorts = definition
      ? definition.inputs.map((p) => ({ ...p, type: p.type as Type | null }))
      : Object.keys(bindings).map((id) => ({
          id,
          display_name: id,
          description: '',
          type: null,
          default: null,
        }));

    // Whether a conditional input matters: the other input's constant, or
    // its default, is one of the values; a connected one may be any.
    const matters = (port: (typeof inputPorts)[number]): boolean => {
      const when = 'applies_when' in port ? port.applies_when : undefined;
      if (!when) return true;
      const other = bindings[when.input];
      const known = !other ? inputPorts.find((p) => p.id === when.input)?.default : 'const' in other ? other.const : undefined;
      if (known === undefined || known === null) return true;
      return when.is.some((value) => JSON.stringify(value) === JSON.stringify(known));
    };
    const inputs: InputRow[] = inputPorts.map((port) => {
      const binding = bindings[port.id];
      const type = resolved?.inputs[port.id] ?? port.type;
      let kind: BindingKind;
      let detail: string;
      if (!binding) {
        // An optional input left unbound is absent, not missing.
        const absent = port.default === null && type !== null && shapeOf(type, types) === 'optional';
        kind = port.default === null && !absent ? 'unbound' : 'default';
        detail = absent ? 'none' : port.default === null ? '' : formatConstant(port.default, type, types);
      } else if ('const' in binding) {
        kind = 'const';
        detail = formatConstant(binding.const, type, types);
      } else if ('input' in binding) {
        kind = 'input';
        detail = binding.input;
      } else if ('variable' in binding) {
        kind = 'variable';
        detail = content.variables[binding.variable]?.name || binding.variable;
      } else if ('expression' in binding) {
        kind = 'expression';
        detail = binding.expression.replace(/\s+/g, ' ').trim();
      } else {
        kind = 'connection';
        detail = `${binding.connection.node}.${binding.connection.port}`;
        edges.push({
          id: edgeId(nodeId, port.id),
          source: binding.connection.node,
          sourceHandle: binding.connection.port,
          target: nodeId,
          targetHandle: port.id,
          class: portHasError(port.id) ? 'ov-edge-error' : undefined,
        });
      }
      return {
        id: port.id,
        name: port.display_name,
        type,
        typeText: formatType(type, types),
        resolved: resolved?.inputs[port.id] !== undefined,
        description: port.description,
        kind,
        detail,
        variable: binding && 'variable' in binding ? binding.variable : null,
        hasError: portHasError(port.id),
        group: 'group' in port ? (port.group ?? '') : '',
        applies: matters(port),
        advanced: 'advanced' in port ? port.advanced === true : false,
        range: 'range' in port ? (port.range ?? null) : null,
      };
    });

    const results = shown?.node_outputs[nodeId] ?? [];
    // Inside a subgraph the report has a short text of each value.
    const texts = inside ? (reports.get(nodeId)?.outputs ?? {}) : {};
    // Without a definition, the outputs are the ports the workflow reads
    // from the node: connections of other nodes and published outputs.
    const outputPorts =
      definition?.outputs ??
      [...unregisteredOutputs(nodeId, content)].map((id) => ({
        id,
        display_name: id,
        description: '',
        type: null as Type | null,
      }));
    const omitted = new Set(reports.get(nodeId)?.omitted_diagnostics ?? []);
    const outputs: OutputRow[] = outputPorts.map((port) => {
      const result = results.find((r) => r.port === port.id);
      const type = resolved?.outputs[port.id] ?? port.type;
      return {
        id: port.id,
        name: port.display_name,
        type,
        typeText: formatType(type, types),
        resolved: resolved?.outputs[port.id] !== undefined,
        description: port.description,
        value: result?.value ?? null,
        valueText: result ? formatValue(result.value, types) : (texts[port.id] ?? ''),
        hasImage: Boolean(result?.image),
        published: published.has(edgeId(nodeId, port.id)),
        diagnostic: ('diagnostic' in port ? (port.diagnostic as DiagnosticLevel | undefined) : undefined) ?? null,
        omitted: omitted.has(port.id),
        connected: false,
      };
    });

    const report = reports.get(nodeId);
    const layout = content.positions[nodeId];
    const missingDiagnostic = definition
      ? undefined
      : diagnostics.find((d) => MISSING_CODES.has(d.code));
    nodes.push({
      id: nodeId,
      type: 'ov',
      position: { x: layout?.x ?? 0, y: layout?.y ?? 0 },
      data: {
        nodeId,
        typeId,
        bodies: content.bodies[nodeId] ?? [],
        bodyChoices: content.bodyChoices[nodeId] ?? null,
        ran: (report?.nested ?? []).map((nested) => nested.label ?? 'body'),
        iterations: iterationsOf(report),
        title: definition?.display_name ?? typeId,
        category: definition?.category ?? '',
        description: definition?.description ?? '',
        extension: entry?.extension ?? null,
        known: definition !== undefined,
        missing: missingDiagnostic?.missing ?? null,
        missingText: missingDiagnostic?.message ?? null,
        collapsed: layout?.collapsed ?? false,
        typeParams: (definition?.type_params ?? []).map((param) => {
          const value = resolved?.type_args[param.id] ?? null;
          return {
            id: param.id,
            name: param.display_name,
            description: param.description,
            constraints: param.constraints,
            explicit: instance.type_args?.[param.id] ?? null,
            resolved: value,
            resolvedText: value === null ? 'undetermined' : formatType(value, types),
          };
        }),
        inputs,
        outputs,
        errors: diagnostics.filter((d) => d.severity === 'error'),
        warnings: diagnostics.filter((d) => d.severity === 'warning'),
        status: report?.status ?? null,
        durationNs: report && report.status !== 'skipped' ? report.duration_ns : null,
        runError: report?.error ?? null,
        // Results a change cannot reach are what a run would give now.
        stale: stale && (subgraph !== null || (doc.waiting ?? []).includes(nodeId)),
        notRun: report?.status === 'skipped' ? notRunBecause(report.skipped) : null,
      },
    });
  }
  const read = new Set(edges.map((edge) => edgeId(edge.source, edge.sourceHandle)));
  for (const node of nodes) for (const port of node.data.outputs) port.connected = port.published || read.has(edgeId(node.id, port.id));
  return { nodes, edges };
}

/**
 * A node that is in no graph yet, as it will stand there. Its inputs show
 * their types: that they have nothing yet goes without saying.
 */
export function heldView(id: NodeId, name: string, definition: NodeDefinition | null, types: TypeMap): NodeView {
  const known: NodeDefinition = definition ?? {
    id: 'held',
    version: 1,
    display_name: name,
    description: '',
    category: '',
    type_params: [],
    inputs: [],
    outputs: [],
    capabilities: { stateful: false, deterministic: true, side_effects: false, reads_files: false },
  };
  const alone = {
    workflow: { name: '', inputs: {}, outputs: {}, nodes: { [id]: {} } },
    node_types: {},
    definitions: { [id]: known },
    bodies: {},
    body_choices: {},
    subgraphs: {},
    layout: { nodes: {}, viewport: { x: 0, y: 0, zoom: 1 } },
    diagnostics: [],
    interface: {},
  } as unknown as DocumentState;
  const view = projectGraph(alone, new Map(), null, types).nodes[0]!.data;
  return { ...view, inputs: view.inputs.map((input) => (input.kind === 'unbound' ? { ...input, kind: 'connection' } : input)) };
}

/** Codes of the diagnostics that say a node type is not available here. */
const MISSING_CODES = new Set(['unknown-node-type', 'extension-missing', 'capability-unavailable']);

/** Ports of `node` that other nodes or published outputs of its graph read. */
function unregisteredOutputs(
  node: NodeId,
  content: { nodes: Partial<Record<NodeId, { inputs?: Partial<Record<PortId, Binding>> } | undefined>>; outputs: Partial<Record<string, { source: { node: NodeId; port: PortId } } | undefined>> },
): Set<PortId> {
  const ports = new Set<PortId>();
  for (const other of Object.values(content.nodes)) {
    for (const binding of Object.values(other?.inputs ?? {})) {
      if (binding && 'connection' in binding && binding.connection.node === node) ports.add(binding.connection.port);
    }
  }
  for (const output of Object.values(content.outputs)) {
    if (output?.source.node === node) ports.add(output.source.port);
  }
  return new Set([...ports].sort());
}

/** Iterations a node ran: the nested runs that are numbered, and those omitted. */
export function iterationsOf(report: NodeReport | undefined): number | null {
  if (!report) return null;
  const listed = (report.nested ?? []).filter((nested) => nested.iteration != null).length;
  const omitted = report.nested_omitted ?? 0;
  return listed + omitted > 0 ? listed + omitted : null;
}

/**
 * While a debug run waits, a node shows what that run has made of it, not what
 * the run before did.
 */
export function soFar(node: NodeView, paused: PauseView, types: TypeMap): void {
  const values = paused.node_outputs[node.nodeId];
  const failed = paused.node === node.nodeId ? (paused.error ?? null) : null;
  node.status = failed ? 'failed' : values ? 'ok' : null;
  node.durationNs = null;
  node.iterations = null;
  node.runError = failed;
  node.stale = false;
  node.ran = [];
  node.outputs = node.outputs.map((port) => {
    const view = values?.find((value) => value.port === port.id);
    return { ...port, value: view?.value ?? null, valueText: view ? formatValue(view.value, types) : '', hasImage: Boolean(view?.image), omitted: false };
  });
}

/** Inputs the changes gave another value show the one they had. */
export function hadBefore(graph: Graph, changes: readonly Change[], scope: SubgraphId | null): void {
  for (const change of changes) {
    if (!change.port || (change.function ?? null) !== scope) continue;
    const port = graph.nodes.find((node) => node.id === change.id)?.data.inputs.find((input) => input.id === change.port);
    if (!port || (port.kind !== 'const' && port.kind !== 'default')) continue;
    port.detail = change.before === undefined ? 'default' : (sides(change)[0]?.before ?? port.detail);
  }
}

/** Further away than this nobody reads the ports: the nodes say their names instead, also the one in the hand. */
export const FAR = 0.45;
