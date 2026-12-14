// How far a calibration is, from what the service says of the project:
// what is there, what speaks against it, and what comes next.
import type { StudioView } from '$lib/bindings/StudioView';

export type StepId = 'target' | 'pictures' | 'compute' | 'judge' | 'keep';
export interface Step {
  id: StepId;
  title: string;
  /** `open`: not yet; `doubt`: there, and something speaks against it. */
  state: 'open' | 'done' | 'doubt';
  /** What there is now, in a few words. */
  now: string;
}

const many = (n: number, one: string, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;

export function stepsOf(view: StudioView): Step[] {
  const { target, fit } = view;
  const fitting = view.views.filter((v) => !v.validation);
  const judging = view.views.filter((v) => v.validation);
  const lost = view.views.filter((v) => v.included && !v.detected).length;
  const used = fitting.some((v) => v.included && v.detected);
  return [
    { id: 'target', title: 'Target', state: target ? 'done' : 'open', now: target ? `${target.reference}, ${many(target.features, 'feature')}` : 'what it is, and how large' },
    {
      id: 'pictures',
      title: 'Pictures of it',
      state: !used ? 'open' : lost > 0 ? 'doubt' : 'done',
      now: view.views.length === 0 ? 'none yet' : `${many(fitting.length, 'to fit with', 'to fit with')}${lost > 0 ? `, not found in ${lost}` : ''}`,
    },
    {
      id: 'compute',
      title: 'Calibration',
      state: !fit ? 'open' : fit.stale || fit.warnings.length > 0 ? 'doubt' : 'done',
      now: !fit ? 'not computed' : fit.stale ? 'out of date' : `fits within ${fit.rms.toFixed(3)} px`,
    },
    {
      id: 'judge',
      title: 'Judged by other pictures',
      state: fit?.validation_problem ? 'doubt' : fit && fit.validation_rms !== null && !fit.stale ? (fit.validation_warnings.length > 0 ? 'doubt' : 'done') : 'open',
      now: judging.length === 0 ? 'no picture kept apart' : fit?.validation_problem ? 'could not be judged' : fit && fit.validation_rms !== null && !fit.stale ? `within ${fit.validation_rms.toFixed(3)} px` : `${many(judging.length, 'picture')} kept apart`,
    },
  ];
}

/** The one thing to do now; `null`: it is for the person to look at the results. */
export function nextOf(view: StudioView): 'target' | 'pictures' | 'apart' | 'compute' | null {
  if (!view.target) return 'target';
  if (!view.views.some((v) => !v.validation && v.included && v.detected)) return 'pictures';
  if (!view.fit || view.fit.stale) return view.fit || view.views.some((v) => v.validation) ? 'compute' : 'apart';
  return null;
}
