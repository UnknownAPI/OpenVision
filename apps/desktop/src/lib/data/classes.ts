// The words for what a class of annotations is and does.
import type { Acceptance } from '$lib/bindings/Acceptance';
import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import type { ClassMigration } from '$lib/bindings/data/ClassMigration';
import type { ClassRole } from '$lib/bindings/data/ClassRole';
import type { Loose } from '$lib/backend/data';
import { PALETTE } from '$lib/components/ui/color';
import type { DataModel } from '$lib/state/data.svelte';
import { identifier } from './show';

export const ROLES: { role: ClassRole; name: string; about: string }[] = [
  { role: 'label', name: 'Classification', about: 'Applies to the whole sample, without a position' },
  { role: 'object', name: 'Object', about: 'An instance with a position and an extent' },
  { role: 'region', name: 'Region', about: 'An area of pixels, for segmentation' },
  { role: 'ignore', name: 'Ignored region', about: 'An area excluded from evaluation' },
  { role: 'background', name: 'Background', about: 'Pixels that belong to no other class' },
];
export const roleName = (role: ClassRole) => ROLES.find((r) => r.role === role)?.name ?? role;

export const OUTCOMES: { outcome: Acceptance; name: string; about: string }[] = [
  { outcome: 'accept', name: 'Accept', about: 'The part is good' },
  { outcome: 'reject', name: 'Reject', about: 'The part is defective' },
  { outcome: 'rework', name: 'Rework', about: 'The part can be repaired' },
  { outcome: 'review', name: 'Manual review', about: 'A person decides' },
  { outcome: 'undecided', name: 'Undecided', about: 'The class does not determine the outcome' },
];

/** Classes that cannot be the parent of one: itself and what is below it. */
export function below(classes: readonly ClassDefinition[], id: string): Set<string> {
  const found = new Set([id]);
  for (let before = 0; before < found.size; ) {
    before = found.size;
    for (const c of classes) if (c.parent !== undefined && found.has(c.parent)) found.add(c.id);
  }
  return found;
}

/** The rules a class has for its annotations, in a few words; empty when it has none. */
export function rules(c: ClassDefinition): string {
  const span = (least: number | undefined, most: number | undefined, unit: string) =>
    least === undefined && most === undefined ? '' : least === undefined ? `at most ${most} ${unit}` : most === undefined ? `at least ${least} ${unit}` : least === most ? `exactly ${least} ${unit}` : `${least} to ${most} ${unit}`;
  return [span(c.minimum_count, c.maximum_count, 'per sample'), span(c.minimum_area, c.maximum_area, 'px'), c.maximum_overlap === undefined ? '' : `IoU up to ${c.maximum_overlap}`].filter(Boolean).join(' · ');
}

/** Writes the classes; what is not said of the schema stays. */
export async function storeClasses(data: DataModel, classes: ClassDefinition[], migrate: Record<string, ClassMigration> = {}, single?: boolean): Promise<boolean> {
  const schema = data.overview!.header.schema;
  return (await data.edit({ edit: 'set_schema', schema: { ...schema, classes, single_label: single ?? schema.single_label ?? false } as Loose<typeof schema>, migrate })) !== null;
}
/**
 * A new class under a name. A dataset whose first class is a classification
 * begins as one that has one of them per sample: what a part is.
 */
export async function addClass(data: DataModel, name: string, role: ClassRole): Promise<boolean> {
  const { classes } = data.overview!.header.schema;
  const id = identifier(name);
  if (id === '' || classes.some((c) => c.id === id)) return false;
  const free = PALETTE.find((p) => !classes.some((c) => c.color === p.color)) ?? PALETTE[classes.length % PALETTE.length]!;
  const made = await storeClasses(data, [...classes, { id, name: name.trim(), role, color: free.color }], {}, classes.length === 0 && role === 'label' ? true : undefined);
  if (made) data.classShown = id;
  return made;
}
/** Takes a class away; its annotations become another one's (`to`) or go with it (`''`). */
export function deleteClass(data: DataModel, id: string, to: string): Promise<boolean> {
  // Those below it lose their parent, nothing else.
  const rest = data.overview!.header.schema.classes.filter((c) => c.id !== id).map((c) => {
    const { parent, ...others } = c;
    return parent === id ? others : c;
  });
  return storeClasses(data, rest, { [id]: to ? { do: 'become', class: to } : { do: 'delete' } });
}
