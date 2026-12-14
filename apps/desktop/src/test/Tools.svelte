<script lang="ts">
  // The controls of the workflow, which stand in three places of the window.
  import Toolbar from '$lib/panels/Toolbar.svelte';
  import FileMenu from '$lib/shell/FileMenu.svelte';
  import RunBar from '$lib/shell/RunBar.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();
</script>

<FileMenu {model} />
<RunBar {model} />
<Toolbar {model} />
