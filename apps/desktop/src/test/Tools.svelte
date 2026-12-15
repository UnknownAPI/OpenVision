<script lang="ts">
  // The controls of the workflow, which stand in two places of the window: the
  // bar at the top and the bar below the graph.
  import Toolbar from '$lib/panels/Toolbar.svelte';
  import TopBar from '$lib/shell/TopBar.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
</script>

<TopBar {model} />
<Toolbar {model} />
