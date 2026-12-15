import type { AppModel } from '$lib/state/app.svelte';

export type PlaceId = 'workflow' | 'datasets' | 'calibrate' | 'learn';

/** The place shown now: where one works. */
export function placeOf(model: AppModel): PlaceId {
  return model.bench.learn.center ? 'learn' : model.studio.open ? 'calibrate' : model.data.open ? 'datasets' : 'workflow';
}
