<script lang="ts">
  // Running the workflow, and how.
  import Bug from '@lucide/svelte/icons/bug';
  import Play from '@lucide/svelte/icons/play';
  import Square from '@lucide/svelte/icons/square';
  import { Button } from '$lib/components/ui/button';
  import LiveRun from './LiveRun.svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import type { AppModel } from '$lib/state/app.svelte';
  import { withKeys } from './commands';
  import { runPlace } from './drops';

  let { model }: { model: AppModel } = $props();
  const doc = $derived(model.doc);
  const run = $derived(runPlace(model, 'run'));
  const debug = $derived(runPlace(model, 'debug'));
</script>

{#if model.running}
  <Button variant="destructive" size="sm" title={model.stopping ? 'Stopping after the current computation' : 'Cancel the run'} disabled={model.stopping} onclick={() => model.cancelRun()} data-testid="run-cancel">
    <Square />{model.stopping ? 'Stopping…' : 'Cancel'}
  </Button>
{:else}
  <span class="ov-place flex" use:carry.takes={run}><Button size="sm" title={withKeys(model.shell, 'run.run', 'Run the workflow')} disabled={!doc} onclick={() => model.runWorkflow()}><Play />Run</Button></span>
  <span class="ov-place flex group-data-[tightest=true]/bar:hidden" use:carry.takes={debug}><Button
    variant="ghost"
    size="sm"
    title="{withKeys(model.shell, 'debug.start', 'Debug: run to the first breakpoint')}; with Shift, pause before the first node"
    disabled={!doc}
    onclick={(e: MouseEvent) => model.debug.start(e.shiftKey)}
    data-testid="debug-run"><Bug /><span class="@max-[34rem]:sr-only @max-[60rem]:group-data-[several=true]/bar:sr-only">Debug</span></Button
  ></span>
{/if}
<LiveRun {model} />
