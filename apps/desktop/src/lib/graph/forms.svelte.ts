// A shape that was measured or annotated, as something to carry: to a property
// that takes one, to a picture that is annotated. What it can be used as is
// the answer of the backend: the types that draw exactly this shape, in the
// frame it was drawn in. Nothing is approximated and no scale is made up.
import type { ShapeValue } from '$lib/bindings/ShapeValue';
import type { Type } from '$lib/bindings/Type';
import { typesEqual } from '$lib/types';
import type { Item } from './item';

export interface Size {
  width: number;
  height: number;
}

export class Form {
  values = $state.raw<readonly ShapeValue[]>([]);

  constructor(
    /** Where it was drawn, as a person calls it. */
    readonly from: string,
    readonly frame: string,
    /** Of the picture it was drawn on: positions hold on no other size. */
    readonly size: Size | null,
    values: Promise<readonly ShapeValue[]>,
  ) {
    void values.then(
      (all) => (this.values = all),
      () => undefined,
    );
  }

  as(type: Type | null): ShapeValue | null {
    return type === null ? null : (this.values.find((v) => typesEqual(v.type, type)) ?? null);
  }
}

export const formOf = (name: string, form: Form): Item => ({ kind: 'form', id: `${form.from}/${name}`, name, definition: null, form });

/** A shape set aside to be used somewhere: the way without dragging. */
class Aside {
  item = $state.raw<Item | null>(null);
  has(id: string): boolean {
    return this.item?.id === id;
  }
  toggle(item: Item): void {
    this.item = this.has(item.id) ? null : item;
  }
}
export const aside = new Aside();
