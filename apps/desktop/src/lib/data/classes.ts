// The words for what a class of annotations is and does.
import type { Acceptance } from '$lib/bindings/Acceptance';
import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import type { ClassRole } from '$lib/bindings/data/ClassRole';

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
