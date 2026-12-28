// Frontend extension points.
//
// Everything the editor renders by default is generic: nodes are drawn from
// backend definitions, values are edited according to their type id. These
// registries are where *optional* specialisations plug in, keyed by the same
// stable identifiers the backend uses. The built-in editors for the core
// scalar types are registered through this very interface (see builtins.ts).
//
// Loading contributions from extension packages at run time is future work;
// the registries are the contract those contributions will target.

import type { Component } from 'svelte';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { Literal } from '$lib/bindings/Literal';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { Type } from '$lib/bindings/Type';
import type { TypeId } from '$lib/bindings/TypeId';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import type { NodeView } from '$lib/graph/projection';
import type { Workbench } from '$lib/shell/workbench.svelte';
import type { KnownTask } from '$lib/state/tasks.svelte';
import type { NumberRange } from '$lib/bindings/NumberRange';
import type { TypeMap } from '$lib/types';

/** Draws a node on the canvas in place of the generic renderer. */
export type NodeRenderer = Component<{ data: NodeView; selected: boolean }>;

/**
 * Edits a constant of one data type. Registered under the type's identifier;
 * for a parameterized type that is the constructor (`core.list`), and `type`
 * carries the full type expression.
 */
export type ValueEditor = Component<{
  value: Literal | null;
  type: Type;
  types: TypeMap;
  onchange: (value: Literal) => void;
  /** Told the value while it changes, so that what depends on it can be seen; null: nothing became of it. */
  onlive?: (value: Literal | null, by: 'hand' | 'typed') => void;
  /** The values a number may take. */
  range?: NumberRange | null;
  disabled?: boolean;
  placeholder?: string;
  label?: string;
}>;

/** Displays a run-time value of one data type in detail. */
export type TypeInspector = Component<{ value: ValueSummary; image: ImageInfo | null; types?: TypeMap }>;

/**
 * Displays a list whose items are of one data type (detections, class
 * scores …) in place of the generic list view. Registered under the item
 * type's identifier. `source` names the run value (node path and port) when
 * the list is an output, so that a row can be linked to its overlay
 * (`state/emphasis.svelte.ts`, ADR 0059).
 */
export type ListInspector = Component<{
  items: ValueSummary[];
  len: number;
  types: TypeMap;
  source: string | null;
}>;

/** An additional panel offered in one of the editor's panel areas. */
export interface PanelContribution {
  id: string;
  title: string;
  area: 'left' | 'right' | 'bottom';
  /** Its sign in the row of the panel on the left. */
  icon?: Component<{ size?: number; strokeWidth?: number }>;
  component: Component;
}

/**
 * A place of its own beside the workflow, the datasets, calibration and the
 * Learning Center: it is in the place switch at the top of the window and in
 * the list of everything, and the others keep what they show while it is open.
 */
export interface PlaceContribution {
  id: string;
  name: string;
  /** What one does there, in one line. */
  hint?: string;
  icon?: Component<{ size?: number; strokeWidth?: number }>;
  /** Keys that go there, as the list of keys writes them (`Alt+5`). */
  keys?: string[];
  /** Fills the window below the top bar; it is given `model`, the document of the window. */
  component: Component<{ model: never }>;
}

/**
 * Something a person can do in the window. It is in the list of everything
 * (Ctrl K), and its keys work, as soon as it is registered.
 */
export interface Command {
  id: string;
  name: string;
  group: string;
  /** Other words it is found by. */
  also?: string;
  /** `Ctrl+Shift+S`; the first is shown. */
  keys?: string[];
  /** The keys work inside a text field too. */
  typing?: boolean;
  /** Also in the studios; otherwise only where the workflow is. */
  anywhere?: boolean;
  /** Whether it can be done now. */
  ready?: (bench: Workbench) => boolean;
  /** For something that is on or off. */
  on?: (bench: Workbench) => boolean;
  run: (bench: Workbench) => unknown;
  /** Lasts as long as its key is held: what letting go does. */
  end?: (bench: Workbench) => unknown;
}

class Registry<Key, Item> {
  readonly #items = new Map<Key, Item>();

  /** Registers `item`; returns a function that removes it again. */
  register(key: Key, item: Item): () => void {
    this.#items.set(key, item);
    return () => {
      if (this.#items.get(key) === item) this.#items.delete(key);
    };
  }

  get(key: Key): Item | undefined {
    return this.#items.get(key);
  }

  entries(): [Key, Item][] {
    return [...this.#items.entries()];
  }
}

export const nodeRenderers = new Registry<NodeTypeId, NodeRenderer>();
export const valueEditors = new Registry<TypeId, ValueEditor>();
export const typeInspectors = new Registry<TypeId, TypeInspector>();
export const listInspectors = new Registry<TypeId, ListInspector>();
export const commands = new Registry<string, Command>();

/**
 * Where what a task made is looked at. Registered under the key its result
 * names it by (`{"study": "e0001"}`: `study`), so that a task of any kind that
 * leaves such a reference leads there from the Task Center.
 */
export interface TaskResult {
  /** What the button says: “Open the study”. */
  name: string;
  /** There is something to see also when it failed, stopped or still works. */
  partial?: boolean;
  open: (bench: Workbench, value: string, task: KnownTask) => unknown;
}
export const taskResults = new Registry<string, TaskResult>();
export const panels = new Registry<string, PanelContribution>();
export const places = new Registry<string, PlaceContribution>();
