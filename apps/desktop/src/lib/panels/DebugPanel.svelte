<script lang="ts">
  // Where a debug run waits and what it has computed so far
  // (docs/debugging.md). The values come from the one real run, paused;
  // nothing is executed again to show them.
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const debug = $derived(model.debug);
  const paused = $derived(debug.paused);
  const outputs = $derived(Object.entries(paused?.node_outputs ?? {}));

  async function view(handle: number, label: string) {
    const pin = await model.pinImage(handle, label);
    if (pin) model.pinSelection = pin.info.handle;
  }
</script>

<div class="flex h-full min-h-0 text-xs" data-testid="debug-panel">
  <div class="min-w-0 flex-1 overflow-auto p-2">
    {#if paused}
      <div class="mb-2" data-testid="debug-paused">
        <span class="font-semibold">Paused {paused.when}</span>
        <span class="font-mono">{paused.node}</span>
        <span class="text-muted-foreground">
          ({paused.reason === 'breakpoint' ? 'breakpoint' : paused.reason === 'step' ? 'step' : 'paused'})
        </span>
      </div>
      {#if paused.frames.length > 0}
        <div class="mb-2" data-testid="debug-frames">
          <div class="text-[10px] font-semibold text-muted-foreground">Inside</div>
          {#each paused.frames as frame, index (index)}
            <div class="font-mono" style="padding-left: {index * 10}px">
              {frame.node} → {frame.subgraph}{frame.label ? ` (${frame.label})` : ''}{frame.iteration !== undefined
                ? ` · iteration ${frame.iteration}`
                : ''}
            </div>
          {/each}
        </div>
      {/if}
      <div class="text-[10px] font-semibold text-muted-foreground">Computed so far in this graph</div>
      {#if outputs.length === 0}
        <div class="text-muted-foreground">Nothing yet.</div>
      {:else}
        <table class="w-full">
          <tbody>
            {#each outputs as [node, values] (node)}
              {#each values ?? [] as value (value.port)}
                <tr class="border-b" data-testid="debug-value-{node}-{value.port}">
                  <td class="px-1 py-0.5 font-mono whitespace-nowrap">{node}.{value.port}</td>
                  <td class="px-1 py-0.5"><ValueView value={value.value} types={model.types} /></td>
                  <td class="px-1 py-0.5 text-right">
                    {#if value.image}
                      {@const image = value.image}
                      <Button variant="outline" size="xs" title="Pin this image to look at it in the image viewer" onclick={() => view(image.handle, `${node}.${value.port} (paused)`)}>
                        View
                      </Button>
                    {/if}
                  </td>
                </tr>
              {/each}
            {/each}
          </tbody>
        </table>
      {/if}
      {#if paused.variables.length > 0}
        <div class="mt-2 text-[10px] font-semibold text-muted-foreground">Variables</div>
        {#each paused.variables as variable (variable.variable)}
          <div class="flex gap-2"><span class="font-mono">{variable.variable}</span><ValueView value={variable.value} types={model.types} /></div>
        {/each}
      {/if}
    {:else if debug.active}
      <div class="text-muted-foreground">The debug run is running.</div>
    {:else}
      <div class="text-muted-foreground">
        Debug (Ctrl+F5) runs the workflow and pauses at breakpoints; Ctrl+Shift+F5 pauses before the first node. Set
        breakpoints in the inspector.
      </div>
    {/if}
  </div>
  <div class="w-56 shrink-0 overflow-auto border-l p-2" data-testid="debug-breakpoints">
    <div class="mb-1 flex items-center text-[10px] font-semibold text-muted-foreground">
      Breakpoints
      {#if debug.breakpoints.length > 0}
        <button class="ml-auto hover:text-foreground" onclick={() => debug.clearAll()}>clear</button>
      {/if}
    </div>
    {#each debug.breakpoints as breakpoint, index (index)}
      <div class="flex items-center gap-1 font-mono" class:opacity-50={!debug.live.includes(breakpoint)}>
        <span class="size-2 shrink-0 rounded-full bg-destructive"></span>
        <span class="truncate">{breakpoint.subgraph ? `${breakpoint.subgraph}/` : ''}{breakpoint.node} {breakpoint.when}</span>
        <button
          class="ml-auto text-muted-foreground hover:text-foreground"
          aria-label="Remove breakpoint"
          onclick={() => debug.toggle(breakpoint.node, breakpoint.when, breakpoint.subgraph ?? null)}
        >
          <X class="size-3" />
        </button>
      </div>
    {:else}
      <div class="text-muted-foreground">None.</div>
    {/each}
  </div>
</div>
