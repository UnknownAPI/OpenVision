<script lang="ts">
  // Between the workflow and what is prepared for it.
  import Database from '@lucide/svelte/icons/database';
  import Ruler from '@lucide/svelte/icons/ruler';
  import Workflow from '@lucide/svelte/icons/workflow';
  import { carry } from '$lib/graph/carry.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { datasetPlace, workflowPlace } from './drops';

  let { model }: { model: AppModel } = $props();
  const inside = $derived(model.studio.open || model.data.open);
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
      model.studio.leave();
      model.data.leave();
    }}><Workflow /><span class="@max-2xl:hidden">Workflow</span></button
  >
{/if}
<button
  class="ov-place {look(model.data.open)}"
  use:carry.takes={model.data.open ? null : datasets}
  aria-label="Datasets"
  title="Dataset Studio: collect and annotate images, evaluate workflows, train models"
  aria-pressed={model.data.open}
  data-testid="open-data"
  onclick={() => {
    if (model.data.open) return model.data.leave();
    model.studio.leave();
    void model.data.enter();
  }}><Database /><span class="@max-2xl:hidden">Datasets</span></button
>
<button
  class={look(model.studio.open)}
  aria-label="Calibrate"
  title="Calibration Studio: calibrate a camera from images of a target"
  aria-pressed={model.studio.open}
  data-testid="open-studio"
  onclick={() => {
    if (model.studio.open) return model.studio.leave();
    model.data.leave();
    void model.studio.enter();
  }}><Ruler /><span class="@max-2xl:hidden">Calibrate</span></button
>
