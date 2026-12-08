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
import type { TypeId } from '$lib/bindings/TypeId';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import type { NodeView } from '$lib/graph/projection';

/** Draws a node on the canvas in place of the generic renderer. */
export type NodeRenderer = Component<{ data: NodeView; selected: boolean }>;

/** Edits a constant of one data type. */
export type ValueEditor = Component<{
  value: Literal | null;
  type: TypeId;
  onchange: (value: Literal) => void;
  disabled?: boolean;
  placeholder?: string;
}>;

/** Displays a run-time value of one data type in detail. */
export type TypeInspector = Component<{ value: ValueSummary; image: ImageInfo | null }>;

/** An additional panel offered in one of the editor's panel areas. */
export interface PanelContribution {
  id: string;
  title: string;
  area: 'left' | 'right' | 'bottom';
  component: Component;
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
export const panels = new Registry<string, PanelContribution>();
