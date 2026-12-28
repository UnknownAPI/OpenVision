// What a value on the graph is, seen from a change: looked at, kept and
// different, or from before it. What is the same has no mark, on purpose. Which
// values differ is the backend's word (`RunDifference`); here it is written.
import type { NodeId } from '$lib/bindings/NodeId';
import type { OutputDifference } from '$lib/bindings/OutputDifference';
import type { PortDifference } from '$lib/bindings/PortDifference';
import type { PortId } from '$lib/bindings/PortId';
import type { RecordedOutput } from '$lib/bindings/RecordedOutput';
import type { RecordedValue } from '$lib/bindings/RecordedValue';
import type { RunDifference } from '$lib/bindings/RunDifference';
import type { SkipReason } from '$lib/bindings/SkipReason';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { formatValue } from '$lib/format';
import type { TypeMap } from '$lib/types';

export type MarkKind = 'preview' | 'approximate' | 'changed' | 'waiting';

/** One output before and now; a side that cannot be said in a word is null. */
export interface PortMark {
  was: string | null;
  now: string | null;
  /** All of it, for the pointer. */
  title: string;
}

export interface NodeMark {
  how: MarkKind;
  at: Record<PortId, PortMark>;
}

export const MARK_WORDS: Record<MarkKind, string> = { preview: 'Preview', approximate: 'Approximate', changed: 'Changed', waiting: 'Waiting' };
export const MARK_TITLES: Record<MarkKind, string> = {
  preview: 'The result of the value being tried. The workflow is unchanged.',
  approximate: 'A quick look on a smaller picture. The exact result follows.',
  changed: 'The last change gave another result here.',
  waiting: 'From before the change; not computed again yet.',
};

export const WAITING: NodeMark = { how: 'waiting', at: {} };

/** Why a node did not run. */
const SKIPPED: Record<SkipReason, string> = {
  dependency: 'a node it reads did not give a result',
  cancelled: 'the run was stopped',
  invalid_inputs: 'its inputs are invalid',
  not_requested: 'nothing that was asked for needs it',
  effects_refused: 'it acts on something outside the workflow',
};
export const notRunBecause = (why: SkipReason | null | undefined): string => SKIPPED[why ?? 'dependency'];

/** Longer than this a value is not said beside another. */
const WORD = 24;

/** A value in a word; null where it is none. */
export function inAWord(value: ValueSummary | null | undefined, types: TypeMap): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value === 'object' && ('width' in value || 'element' in value)) return null;
  const text = formatValue(value, types);
  return text.length > WORD ? null : text;
}

const summary = (value: RecordedValue | undefined) => value?.summary as ValueSummary | undefined;

/** How far two pictures differ, where that is known. */
function pixels({ pixels }: PortDifference): string {
  if (!pixels) return '';
  if (pixels.different === 0) return ', no pixel differs';
  return `, ${pixels.different.toLocaleString('en-US')} of ${pixels.of.toLocaleString('en-US')} pixels differ`;
}

function portMark(port: PortDifference, types: TypeMap): PortMark {
  const [was, now] = [inAWord(summary(port.before), types), inAWord(summary(port.after), types)];
  const said = (value: RecordedValue | undefined) => (value === undefined ? 'nothing' : formatValue(summary(value), types));
  return { was, now, title: `Was ${said(port.before)}, now ${said(port.after)}${pixels(port)}` };
}

/**
 * The marks of a difference. `how`: what a node with another result is.
 * A node that nobody asked for shows what it had: it waits.
 */
export function marksOf(difference: RunDifference, how: Exclude<MarkKind, 'waiting'>, types: TypeMap): Map<NodeId, NodeMark> {
  const marks = new Map<NodeId, NodeMark>();
  for (const { node, before, after, outputs } of difference.nodes) {
    if (after.state === 'absent' || after.state === 'not_reached') continue;
    if (after.state === 'skipped') {
      if (after.why === 'not_requested' && before.state === 'ran') marks.set(node, WAITING);
      continue;
    }
    const at = Object.fromEntries(outputs.filter((o) => o.same === 'changed').map((o) => [o.port, portMark(o, types)]));
    if (Object.keys(at).length > 0 || before.state !== after.state) marks.set(node, { how, at });
  }
  return marks;
}

/** One side of an output of the workflow, in words. */
function side(output: RecordedOutput | undefined, types: TypeMap): string {
  if (output === undefined) return 'nothing';
  if (output.validity !== 'valid') return 'invalid';
  const value = summary(output.value);
  if (value === undefined) return 'nothing';
  return `${formatValue(value, types)}${output.unit ? ` ${output.unit}` : ''}`;
}

export interface OutputChange {
  id: string;
  /** Both sides in full. */
  before: string;
  after: string;
  /** `12 → 15`, or that it is another picture. */
  short: string;
  /** Why it is invalid now, if it is. */
  reason: string | null;
  /** False: the two cannot be compared. */
  certain: boolean;
}

/** What became of the outputs of the workflow that differ. */
export function outputChanges(differing: readonly OutputDifference[], types: TypeMap): OutputChange[] {
  return differing.map(({ output, before, after, certain }) => {
    const sides = [side(before, types), side(after, types)] as const;
    const words = sides.every((text) => text.length <= WORD) && sides[0] !== sides[1];
    return {
      id: output,
      before: sides[0],
      after: sides[1],
      short: words ? `${output} ${sides[0]} → ${sides[1]}` : `${output} ${certain ? 'changed' : 'cannot be compared'}`,
      reason: after?.reason ?? null,
      certain,
    };
  });
}
