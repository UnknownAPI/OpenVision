<script lang="ts">
  // Running the workflow, and how.
  import Bug from '@lucide/svelte/icons/bug';
  import Play from '@lucide/svelte/icons/play';
  import Square from '@lucide/svelte/icons/square';
  import { Button } from '$lib/components/ui/button';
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
  <Button variant="destructive" size="sm" title={model.stopping ? 'Asked to stop. What computes right now ends first; nothing more is begun' : 'Cancel the run'} disabled={model.stopping} onclick={() => model.cancelRun()} data-testid="run-cancel">
    <Square />{model.stopping ? 'Stopping…' : 'Cancel'}
  </Button>
{:else}
  <span class="ov-place flex" use:carry.takes={run}><Button size="sm" title={withKeys(model.shell, 'run.run', 'Run the workflow')} disabled={!doc} onclick={() => model.runWorkflow()}><Play />Run</Button></span>
  <span class="ov-place flex" use:carry.takes={debug}><Button
    variant="ghost"
    size="sm"
    title="{withKeys(model.shell, 'debug.start', 'Debug: run to the first breakpoint')}; with Shift, pause before the first node"
    disabled={!doc}
    onclick={(e: MouseEvent) => model.debug.start(e.shiftKey)}
    data-testid="debug-run"><Bug />Debug</Button
  ></span>
{/if}
<label
  class="flex min-w-0 items-center gap-1 text-xs whitespace-nowrap"
  class:text-muted-foreground={model.autoRunBlockers.length > 0}
  title={model.autoRunBlockers.length > 0
    ? `Not run automatically: ${model.autoRunBlockers.map((b) => b.message).join('; ')}`
    : 'Run again after every edit or change of run inputs'}
>
  <input
    type="checkbox"
    class="shrink-0 accent-primary"
    checked={model.autoRun}
    disabled={!doc || model.autoRunBlockers.length > 0}
    onchange={(e) => (model.autoRun = e.currentTarget.checked)}
    data-testid="auto-run"
  />
  <span class="truncate">on change</span>
</label>
