<script lang="ts">
  // Where one works: the workflow, the datasets, calibration or the Learning
  // Center. One button in the corner of the window, the same in every place.
  import Database from '@lucide/svelte/icons/database';
  import GraduationCap from '@lucide/svelte/icons/graduation-cap';
  import Ruler from '@lucide/svelte/icons/ruler';
  import Workflow from '@lucide/svelte/icons/workflow';
  import { Switcher, type SwitchItem } from '$lib/components/ui/switcher';
  import { carry } from '$lib/graph/carry.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { command, shownKeys } from './commands';
  import { datasetPlace, workflowPlace } from './drops';
  import { placeOf } from './places';

  let { model }: { model: AppModel } = $props();
  const bench = $derived(model.bench);

  const here = $derived(placeOf(model));
  const keys = (id: string) => shownKeys(bench.shell, command(id));

  const places = $derived({ workflow: workflowPlace(model), datasets: datasetPlace(model) });
  // Something in the hand that belongs in another place: the places are shown to put it in.
  const offer = $derived(carry.phase === 'held' && Object.entries(places).some(([id, place]) => id !== here && carry.fits(place)));
  const items = $derived<SwitchItem[]>([
    { id: 'workflow', name: 'Workflow', icon: Workflow, hint: 'Build, run and debug the inspection', keys: keys('go.workflow'), testid: 'open-workflow', place: places.workflow },
    { id: 'datasets', name: 'Datasets', icon: Database, hint: 'Collect, annotate, evaluate, train and optimize', keys: keys('go.datasets'), testid: 'open-data', place: places.datasets },
    { id: 'calibrate', name: 'Calibrate', icon: Ruler, hint: 'Calibrate a camera and a measuring plane', keys: keys('go.calibrate'), testid: 'open-studio' },
    { id: 'learn', name: 'Learning Center', icon: GraduationCap, hint: 'Learning paths, algorithms, choosing a method', keys: keys('go.learn'), testid: 'open-learn' },
  ]);

  function go(to: string) {
    if (to === 'workflow') return void command('go.workflow').run(bench);
    if (to === 'datasets') return void command('go.datasets').run(bench);
    if (to === 'calibrate') return void command('go.calibrate').run(bench);
    void command('go.learn').run(bench);
  }
</script>

<Switcher {items} value={here} onchoose={go} label="Place" testid="place" class="w-[11.5rem] shrink-0" takes={carry.takes} {offer} />
