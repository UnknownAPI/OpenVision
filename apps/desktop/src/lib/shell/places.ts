// The places of the window: four of its own, and those contributed through the
// registry (`places`), which stand beside them without a change of the shell.
import Puzzle from '@lucide/svelte/icons/puzzle';
import { commands, places, type PlaceContribution } from '$lib/extensibility/registry';
import type { AppModel } from '$lib/state/app.svelte';
import type { Workbench } from './workbench.svelte';

export type PlaceId = 'workflow' | 'datasets' | 'calibrate' | 'learn' | (string & {});

/** The place shown now: where one works. */
export function placeOf(model: AppModel): PlaceId {
  const bench = model.bench;
  if (bench.learn.center) return 'learn';
  if (bench.studio.open) return 'calibrate';
  if (bench.data.open) return 'datasets';
  return contributed(bench) ? bench.elsewhere! : 'workflow';
}

/** The contributed place that is shown, if it is still registered. */
export function contributed(bench: Workbench): PlaceContribution | null {
  return bench.elsewhere === null ? null : (places.get(bench.elsewhere) ?? null);
}

/** Leaves every place but the workflow: what each shows is kept for coming back. */
export function leaveAll(bench: Workbench) {
  bench.learn.exit();
  bench.studio.leave();
  bench.data.leave();
  bench.elsewhere = null;
}

/** Adds a place, with a command `go.<id>` that goes there; returns what takes both away again. */
export function contributePlace(place: PlaceContribution): () => void {
  const id = `go.${place.id}`;
  const away = places.register(place.id, { icon: Puzzle, ...place });
  const command = commands.register(id, {
    id,
    name: place.name,
    group: 'Go',
    also: place.hint,
    keys: place.keys,
    anywhere: true,
    ready: (b: Workbench) => placeOf(b.active) !== place.id,
    run: (b: Workbench) => {
      leaveAll(b);
      b.elsewhere = place.id;
    },
  });
  return () => {
    command();
    away();
  };
}
