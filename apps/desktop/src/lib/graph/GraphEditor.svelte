<script lang="ts">
  import { SvelteFlowProvider } from '@xyflow/svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import GraphCanvas from './GraphCanvas.svelte';

  let { model }: { model: AppModel } = $props();
</script>

<SvelteFlowProvider>
  <GraphCanvas {model} />
</SvelteFlowProvider>
