<script lang="ts">
  // The workflow runs again by itself after every change: one switch, the same
  // below the graph and over the picture. What it shows is the state of the
  // document's runs as the model knows it.
  import { Live, type LiveState } from '$lib/components/ui/live';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, testid = 'auto-run' }: { model: AppModel; testid?: string } = $props();

  const state = $derived.by<LiveState>(() => {
    if (model.stopping || model.progress?.cancelling) return 'cancelling';
    if (model.running) return 'running';
    if (model.autoPending) return 'pending';
    const status = model.run?.report?.status;
    if (status !== undefined && status !== 'completed') return 'failed';
    return 'idle';
  });
</script>

<Live
  on={model.autoRun}
  onchange={(on) => (model.autoRun = on)}
  {state}
  blocked={!model.doc ? 'no workflow' : model.autoRunBlockers.map((b) => b.message).join('; ')}
  title="Run again after every edit or change of run inputs"
  {testid}
/>
