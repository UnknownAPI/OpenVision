// What a difference of a document is called and how its two sides are written.
// What differs, and what takes it back, comes from the session.
import type { ChangedPart } from './bindings/ChangedPart';
import type { DocumentChange } from './bindings/DocumentChange';
import type { DocumentChanges } from './bindings/DocumentChanges';
import type { Literal } from './bindings/Literal';
import { formatLiteral } from './format';

const PARTS: Record<ChangedPart, string> = {
  node: 'Node',
  connection: 'Connection',
  parameter: 'Value',
  expression: 'Expression',
  resource: 'File',
  operation: 'What it runs',
  node_type: 'Kind of node',
  order: 'Order',
  variable: 'Variable',
  input: 'Input',
  output: 'Output',
  function: 'Function',
  description: 'Name and description',
};
export const partName = (part: ChangedPart): string => PARTS[part];

const entries = (value: unknown): Record<string, unknown> => (typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {});
const short = (text: string) => (text.length > 60 ? `${text.slice(0, 59)}…` : text);

function written(value: unknown): string {
  if (value === undefined || value === null) return 'nothing';
  const { const: constant, connection, input, variable, expression } = entries(value);
  if (constant !== undefined) return short(formatLiteral(constant as Literal));
  if (connection !== undefined) return `${entries(connection).node}.${entries(connection).port}`;
  if (typeof input === 'string') return `input ${input}`;
  if (typeof variable === 'string') return `@${variable}`;
  if (typeof expression === 'string') return `= ${short(expression)}`;
  return short(typeof value === 'object' ? JSON.stringify(value) : formatLiteral(value as Literal));
}

const OF_A_NODE: ChangedPart[] = ['node', 'connection', 'parameter', 'expression', 'resource', 'operation', 'node_type', 'order'];

/** The nodes of one graph that differ, how, and at which inputs. */
export function differing(found: DocumentChanges | null, graph: string | null): Map<string, { how: 'new' | 'changed'; at: string[] }> {
  const nodes = new Map<string, { how: 'new' | 'changed'; at: string[] }>();
  for (const change of found?.changes ?? []) {
    if ((change.function ?? null) !== graph || !OF_A_NODE.includes(change.part)) continue;
    const node = nodes.get(change.id) ?? { how: change.part === 'node' && change.kind === 'added' ? 'new' : 'changed', at: [] };
    if (change.port) node.at.push(change.port);
    nodes.set(change.id, node);
  }
  return nodes;
}

/** The two sides of one change, for each thing in it that is not the same. */
export function sides(change: DocumentChange): { name: string; before: string; after: string }[] {
  const [before, after] = [change.before, change.after];
  if (change.port !== undefined) return [{ name: '', before: written(before), after: written(after) }];
  if (change.kind !== 'changed') return [];
  if (Array.isArray(before) && Array.isArray(after)) {
    if (change.part !== 'description') return [{ name: '', before: before.join(', ') || 'nothing', after: after.join(', ') || 'nothing' }];
    const names = ['name', 'description', 'category'];
    return names.flatMap((name, i) => (before[i] === after[i] ? [] : [{ name, before: written(before[i]), after: written(after[i]) }]));
  }
  const [a, b] = [entries(before), entries(after)];
  return [...new Set([...Object.keys(a), ...Object.keys(b)])]
    .filter((key) => JSON.stringify(a[key]) !== JSON.stringify(b[key]))
    .map((name) => ({ name: name.replaceAll('_', ' '), before: written(a[name]), after: written(b[name]) }));
}
