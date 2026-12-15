<script lang="ts">
  // The workflow runs again by itself after every change: one switch, the same
  // below the graph and over the picture, so that one can turn it on where one
  // looks at what it changes.
  import { Live } from '$lib/components/ui/live';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, testid = 'auto-run' }: { model: AppModel; testid?: string } = $props();
</script>

<Live
  on={model.autoRun}
  onchange={(on) => (model.autoRun = on)}
  busy={model.running}
  blocked={!model.doc ? 'no workflow' : model.autoRunBlockers.map((b) => b.message).join('; ')}
  title="Run again after every edit or change of run inputs"
  {testid}
/>
