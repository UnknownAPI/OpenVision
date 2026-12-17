<script lang="ts">
  // The outputs of the workflow, or of the subgraph that is open, as a view of the panel of their own.
  import { scrolled } from '$lib/shell/kept';
  import type { AppModel } from '$lib/state/app.svelte';
  import OutputsSection from './OutputsSection.svelte';

  let { model }: { model: AppModel } = $props();
</script>

<section class="h-full min-h-0 overflow-y-auto bg-panel pb-3" use:scrolled={[model.memory, 'outputs']} data-testid="outputs-view">
  {#if model.scope !== null}<div class="ov-section">Subgraph {model.scope}</div>{/if}
  {#if model.current}<OutputsSection {model} view />{/if}
</section>
