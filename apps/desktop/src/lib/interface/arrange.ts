// The order and the groups of inputs and outputs, as a person changes them.
// What declares them stays where it is: an arrangement only names them.
import type { Interface } from '$lib/bindings/Interface';
import type { InterfaceSection } from '$lib/bindings/InterfaceSection';

/** The first one has no title and is always there: what belongs to no group. */
export interface Part {
  title: string;
  advanced: boolean;
  members: string[];
}

export function partsOf(sections: InterfaceSection[] | undefined, declared: string[]): Part[] {
  const given = (sections ?? []).map((s) => ({ title: s.title ?? '', advanced: s.advanced ?? false, members: [...s.members] }));
  const plain = given.find((s) => s.title === '') ?? { title: '', advanced: false, members: [] };
  const placed = new Set(given.flatMap((s) => s.members));
  plain.members.push(...declared.filter((id) => !placed.has(id)));
  return [plain, ...given.filter((s) => s.title !== '')];
}

/** As the service takes it: without what holds nothing. */
export const sectionsOf = (parts: Part[]): InterfaceSection[] =>
  parts.filter((p) => p.members.length > 0).map((p) => ({ ...(p.title ? { title: p.title } : {}), ...(p.advanced ? { advanced: true } : {}), members: p.members }));

/** One side in another arrangement, the other one as it is. */
export const withSide = (now: Interface | undefined, side: 'inputs' | 'outputs', parts: Part[]): Interface => ({ ...now, [side]: sectionsOf(parts) });

export const same = (a: Part[], b: Part[]): boolean => JSON.stringify(sectionsOf(a)) === JSON.stringify(sectionsOf(b));

/** `id` at `index` of the members `title` has without it. */
export function place(parts: Part[], id: string, title: string, index: number): Part[] {
  return parts.map((part) => {
    const members = part.members.filter((m) => m !== id);
    if (part.title === title) members.splice(index, 0, id);
    return { ...part, members };
  });
}

/** One step up or down, across the headings; `null` at the ends. */
export function step(parts: Part[], id: string, by: 1 | -1): Part[] | null {
  const at = parts.findIndex((p) => p.members.includes(id));
  if (at < 0) return null;
  const { title, members } = parts[at]!;
  const next = members.indexOf(id) + by;
  if (next >= 0 && next < members.length) return place(parts, id, title, next);
  const beside = parts[at + by];
  return beside ? place(parts, id, beside.title, by > 0 ? 0 : beside.members.length) : null;
}

/** A group at another place among the groups (0: the first). */
export function placePart(parts: Part[], title: string, index: number): Part[] {
  const [plain, ...groups] = parts;
  const moved = groups.filter((g) => g.title === title);
  const rest = groups.filter((g) => g.title !== title);
  rest.splice(Math.max(0, Math.min(rest.length, index)), 0, ...moved);
  return [plain!, ...rest];
}

/** Into a group, at its end; into a new one where there is none of this name. */
export function regroup(parts: Part[], id: string, title: string): Part[] {
  const name = title.trim();
  const known = parts.find((p) => p.title === name);
  const all = known ? parts : [...parts, { title: name, advanced: false, members: [] }];
  return place(all, id, name, known ? known.members.filter((m) => m !== id).length : 0);
}

/** Another title; with that of another group the two become one. */
export function retitle(parts: Part[], title: string, to: string): Part[] {
  const name = to.trim();
  if (name === title) return parts;
  const moved = parts.find((p) => p.title === title);
  if (!moved) return parts;
  if (!parts.some((p) => p.title === name)) return parts.map((p) => (p === moved ? { ...p, title: name } : p));
  return parts.filter((p) => p !== moved).map((p) => (p.title === name ? { ...p, members: [...p.members, ...moved.members] } : p));
}

export const advance = (parts: Part[], title: string, advanced: boolean): Part[] => parts.map((p) => (p.title === title ? { ...p, advanced } : p));

/** Where something as high as `height` goes whose middle is held at `middle`:
 *  the number of others before it. `at` is where it was among them. */
export function gap(others: { top: number; height: number }[], at: number, middle: number): number {
  return others.filter(({ top, height }, i) => (i < at ? middle >= top + height / 2 : middle > top + height / 2)).length;
}
