// A shape that was measured or annotated, as something to carry: to a property
// that takes one, to a picture that is annotated. What it can be used as is
// the answer of the backend: the types that draw exactly this shape, in the
// frame it was drawn in. Whether it means anything on another picture is the
// backend's answer as well (`ov_session::Carry`): two pictures of one size are
// not therefore pictures of one place. What is not known, a person is asked.
import { untrack } from 'svelte';
import type { Assumption } from '$lib/bindings/Assumption';
import type { Carry } from '$lib/bindings/Carry';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { PictureSpace } from '$lib/bindings/PictureSpace';
import type { ShapeValue } from '$lib/bindings/ShapeValue';
import type { Type } from '$lib/bindings/Type';
import { toBackendError } from '$lib/backend/api';
import { typesEqual } from '$lib/types';
import type { Item } from './item';

/** Where the positions of a picture are: all that travels of it. */
export const spaceOf = ({ width, height, frame, to_frame, to_source, source }: ImageInfo): PictureSpace => ({ width, height, frame, to_frame, to_source, source });

/** The annotation it is, when it is one. */
export interface Drawn {
  dataset: string;
  sample: string;
  image?: string;
  annotation: string;
}

type Ask = (assume: Assumption | null) => Promise<Carry>;

export class Form {
  values = $state.raw<readonly ShapeValue[]>([]);
  /** What it is on the places it was held over, for what they showed then. */
  #known = $state.raw(new Map<string, { of: unknown; carry: Carry }>());
  #asked = new Map<string, unknown>();

  constructor(
    /** Where it was drawn, as a person calls it. */
    readonly from: string,
    readonly picture: PictureSpace,
    values: Promise<readonly ShapeValue[]>,
    readonly drawn: Drawn | null = null,
  ) {
    void values.then(
      (all) => (this.values = all),
      () => undefined,
    );
  }

  as(type: Type | null): ShapeValue | null {
    return type === null ? null : (this.values.find((v) => typesEqual(v.type, type)) ?? null);
  }

  /** What it is on a place; undefined while the backend is asked. `of`: what the place shows now. */
  on(place: string, of: unknown, ask: Ask): Carry | undefined {
    if (!this.#asked.has(place) || this.#asked.get(place) !== of) {
      this.#asked.set(place, of);
      void answered(ask(null)).then((carry) => {
        if (this.#asked.get(place) === of) this.#known = new Map(untrack(() => this.#known)).set(place, { of, carry });
      });
    }
    const known = this.#known.get(place);
    return known && known.of === of ? known.carry : undefined;
  }
}

const answered = (asked: Promise<Carry>): Promise<Carry> =>
  asked.catch((error: unknown) => {
    const { kind, message } = toBackendError(error);
    return { relation: 'unrelated', assumed: null, shape: null, moved: false, pixels: null, problem: { code: kind, message }, choices: [] };
  });

/** Whether a place can say yes: what is known, or what a person may say. */
export const possible = (carry: Carry | undefined): boolean => carry === undefined || carry.shape !== null || carry.choices.length > 0;

/** What a person is asked, or told, about a shape that was put somewhere. */
export interface Question {
  name: string;
  form: Form;
  onto: string;
  problem: string;
  choices: readonly Assumption[];
  answer: (assume: Assumption | null) => void;
}
class Asking {
  now = $state.raw<Question | null>(null);

  /** The shape as it is on the place, after a person said what is not known; null: it is not used. */
  async settle(item: Item, onto: string, ask: Ask): Promise<{ carry: Carry; assume: Assumption | null } | null> {
    const first = await answered(ask(null));
    if (first.shape !== null) return { carry: first, assume: null };
    const assume = await this.#put(item, onto, first);
    if (assume === null) return null;
    const second = await answered(ask(assume));
    if (second.shape !== null) return { carry: second, assume };
    await this.#put(item, onto, { ...second, choices: [] });
    return null;
  }
  /** Says why something cannot be, where the question would be asked. */
  async tell(item: Item, onto: string, problem: string): Promise<void> {
    await this.#put(item, onto, { problem: { code: '', message: problem }, choices: [] });
  }

  #put(item: Item, onto: string, { problem, choices }: Pick<Carry, 'problem' | 'choices'>): Promise<Assumption | null> {
    this.now?.answer(null);
    return new Promise((resolve) => {
      this.now = {
        name: item.name,
        form: item.form!,
        onto,
        problem: problem?.message ?? '',
        choices,
        answer: (assume) => {
          this.now = null;
          resolve(assume);
        },
      };
    });
  }
}
export const asking = new Asking();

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
