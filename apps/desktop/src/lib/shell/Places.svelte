<script lang="ts">
  // Between the workflow and what is prepared for it.
  import Database from '@lucide/svelte/icons/database';
  import GraduationCap from '@lucide/svelte/icons/graduation-cap';
  import Ruler from '@lucide/svelte/icons/ruler';
  import Workflow from '@lucide/svelte/icons/workflow';
  import { carry } from '$lib/graph/carry.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { datasetPlace, workflowPlace } from './drops';

  let { model }: { model: AppModel } = $props();
  const learn = $derived(model.bench.learn);
  const inside = $derived(model.studio.open || model.data.open || learn.center);
  const dataHere = $derived(model.data.open && !learn.center);
  const studioHere = $derived(model.studio.open && !learn.center);
  const workflow = $derived(workflowPlace(model));
  const datasets = $derived(datasetPlace(model));
  const button = 'flex h-7 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-xs [&_svg]:size-3.5';
  const look = (on: boolean) => `${button} ${on ? 'bg-field font-semibold' : 'text-muted-foreground hover:bg-accent hover:text-foreground'}`;
</script>

{#if inside}
  <button
    class="ov-place {look(false)}"
    use:carry.takes={workflow}
    title="Return to the workflow"
    aria-label="Workflow"
    data-testid="open-workflow"
    onclick={() => {
      learn.exit();
      model.studio.leave();
      model.data.leave();
    }}><Workflow /><span class="@max-2xl:hidden">Workflow</span></button
  >
{/if}
<button
  class="ov-place {look(dataHere)}"
  use:carry.takes={dataHere ? null : datasets}
  aria-label="Datasets"
  title="Dataset Studio: collect and annotate images, evaluate workflows, train models"
  aria-pressed={dataHere}
  data-testid="open-data"
  onclick={() => {
    learn.exit();
    if (dataHere) return model.data.leave();
    model.studio.leave();
    void model.data.enter();
  }}><Database /><span class="@max-2xl:hidden">Datasets</span></button
>
<button
  class={look(studioHere)}
  aria-label="Calibrate"
  title="Calibration Studio: calibrate a camera from images of a target"
  aria-pressed={studioHere}
  data-testid="open-studio"
  onclick={() => {
    learn.exit();
    if (studioHere) return model.studio.leave();
    model.data.leave();
    void model.studio.enter();
  }}><Ruler /><span class="@max-2xl:hidden">Calibrate</span></button
>
<button
  class={look(learn.center)}
  aria-label="Learn"
  title="Learning Center: learning paths, algorithms, method choice, examples"
  aria-pressed={learn.center}
  data-testid="open-learn"
  onclick={() => (learn.center ? learn.exit() : learn.enter())}><GraduationCap /><span class="@max-2xl:hidden">Learn</span></button
>
