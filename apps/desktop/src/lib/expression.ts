// Helpers for writing expression text. Nothing here parses or types an
// expression: that is the backend's job (`check_expression`). These only
// spell names the way the language expects them and find the word being
// typed, for completion.

import type { Binding } from '$lib/bindings/Binding';
import type { Catalog } from '$lib/bindings/Catalog';
import type { Literal } from '$lib/bindings/Literal';
import type { GraphContent } from '$lib/graph/projection';

const KEYWORDS = new Set(['true', 'false', 'none', 'if', 'then', 'else', 'and', 'or', 'not']);
const PLAIN = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** A name as it is written in an expression: bare if it is a plain word. */
export function quoteName(name: string): string {
  return PLAIN.test(name) && !KEYWORDS.has(name) ? name : `\`${name}\``;
}

function literalText(value: Literal): string | null {
  if (typeof value === 'boolean') return String(value);
  if (typeof value === 'number') return Number.isFinite(value) ? String(value) : null;
  if (typeof value === 'string') return JSON.stringify(value);
  return null;
}

/** The expression that reads what `binding` reads, to start editing from. */
export function expressionFor(binding: Binding | null | undefined): string {
  if (!binding) return '';
  if ('expression' in binding) return binding.expression;
  if ('variable' in binding) return quoteName(binding.variable);
  if ('input' in binding) return `@${quoteName(binding.input)}`;
  if ('connection' in binding) return `$${quoteName(binding.connection.node)}.${quoteName(binding.connection.port)}`;
  return literalText(binding.const) ?? '';
}

export type Spelled = 'word' | 'number' | 'text' | 'name' | 'reference' | 'function' | 'comment' | 'plain';

const PARTS =
  /(\/\/[^\n]*)|("(?:\\.|[^"\\\n])*"?)|([@$](?:`[^`]*`?|[A-Za-z_][A-Za-z0-9_]*)?(?:\.(?:`[^`]*`?|[A-Za-z_][A-Za-z0-9_]*))?)|(\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?)|(`[^`]*`?|[A-Za-z_][A-Za-z0-9_.]*)(\s*\()?/g;

/**
 * The text cut into what is spelled alike, for colour only: the backend says
 * what it means, and whether it means anything.
 */
export function spelled(text: string): { text: string; as: Spelled }[] {
  const out: { text: string; as: Spelled }[] = [];
  const add = (part: string, as: Spelled) => {
    if (part !== '') out.push({ text: part, as });
  };
  let at = 0;
  for (const m of text.matchAll(PARTS)) {
    add(text.slice(at, m.index), 'plain');
    const [all, comment, string, reference, number, name, call] = m;
    if (name !== undefined) {
      add(name, KEYWORDS.has(name) ? 'word' : call !== undefined ? 'function' : 'name');
      add(call ?? '', 'plain');
    } else add(all, comment !== undefined ? 'comment' : string !== undefined ? 'text' : reference !== undefined ? 'reference' : number !== undefined ? 'number' : 'plain');
    at = m.index + all.length;
  }
  add(text.slice(at), 'plain');
  return out;
}

export interface Suggestion {
  /** The text inserted in place of the word being typed. */
  insert: string;
  /** What it is, shown next to it. */
  detail: string;
}

/** Everything an expression in this graph can name. */
export function namesIn(
  workflow: Pick<GraphContent, 'variables' | 'inputs' | 'nodes' | 'definitions'> | null,
  catalog: Catalog | null,
): Suggestion[] {
  const names: Suggestion[] = [];
  for (const [id, variable] of Object.entries(workflow?.variables ?? {})) {
    if (variable) names.push({ insert: quoteName(id), detail: `variable${variable.name ? ` · ${variable.name}` : ''}` });
  }
  for (const id of Object.keys(workflow?.inputs ?? {})) {
    names.push({ insert: `@${quoteName(id)}`, detail: 'workflow input' });
  }
  const outputs = new Map<string, string[]>();
  for (const node of catalog?.nodes ?? []) {
    outputs.set(
      node.definition.id,
      node.definition.outputs.map((output) => output.id),
    );
  }
  for (const [id, node] of Object.entries(workflow?.nodes ?? {})) {
    // A structured operation has the outputs the backend derived for it.
    const ports =
      node?.type === undefined
        ? workflow?.definitions[id]?.outputs.map((output) => output.id)
        : outputs.get(node.type);
    for (const port of ports ?? []) {
      names.push({ insert: `$${quoteName(id)}.${quoteName(port)}`, detail: 'node output' });
    }
  }
  const seen = new Set<string>();
  for (const fn of catalog?.functions ?? []) {
    if (seen.has(fn.definition.id)) continue;
    seen.add(fn.definition.id);
    names.push({ insert: `${fn.definition.id}(`, detail: fn.signature });
  }
  return names;
}

/** The start of the name that ends at `caret`, or `caret` if there is none. */
export function wordStart(text: string, caret: number): number {
  const match = /[@$]?[`A-Za-z0-9_.-]*$/.exec(text.slice(0, caret));
  return match ? caret - match[0].length : caret;
}

/** Names that continue what is typed before the caret, best matches first. */
export function suggest(names: Suggestion[], text: string, caret: number, limit = 8): Suggestion[] {
  const typed = text.slice(wordStart(text, caret), caret).toLowerCase();
  if (typed === '') return [];
  const bare = typed.replace(/`/g, '');
  const scored: { rank: number; suggestion: Suggestion }[] = [];
  for (const suggestion of names) {
    const candidate = suggestion.insert.toLowerCase().replace(/`/g, '');
    if (candidate === bare) continue;
    const at = candidate.indexOf(bare);
    if (at < 0) continue;
    // A sigil that was typed has to match: `@` only offers inputs.
    if ((bare.startsWith('@') || bare.startsWith('$')) && at !== 0) continue;
    scored.push({ rank: at, suggestion });
  }
  scored.sort((a, b) => a.rank - b.rank || a.suggestion.insert.localeCompare(b.suggestion.insert));
  return scored.slice(0, limit).map((entry) => entry.suggestion);
}

/** `text` with the word before the caret replaced; returns the new caret too. */
export function complete(text: string, caret: number, insert: string): { text: string; caret: number } {
  const start = wordStart(text, caret);
  return { text: text.slice(0, start) + insert + text.slice(caret), caret: start + insert.length };
}
