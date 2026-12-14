<script lang="ts">
  // Where a debug run waits and what it has computed so far
  // (docs/debugging.md). The values come from the one real run, paused;
  // nothing is executed again to show them.
  import X from '@lucide/svelte/icons/x';
  import { Button } from '$lib/components/ui/button';
  import type { WatchView } from '$lib/bindings/WatchView';
  import ValueView from '$lib/inspectors/ValueView.svelte';
  import Recordings from './Recordings.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model }: { model: AppModel } = $props();

  const debug = $derived(model.debug);
  const paused = $derived(debug.paused);
  const outputs = $derived(Object.entries(paused?.node_outputs ?? {}));
  /** The graphs around the paused one, innermost first, with the frame that runs the next one in. */
  const around = $derived(
    paused
      ? paused.around
          .map((graph, index) => ({ graph, depth: paused.around.length - index, frame: paused.frames[index]! }))
          .reverse()
      : [],
  );
  const reasons: Record<string, string> = { breakpoint: 'breakpoint', step: 'step', run_to: 'run to', pause: 'paused', failure: 'the node failed', rejection: 'the part is rejected' };
  let expression = $state('');

  /** Shows a paused image in the viewer; it is released by the next pause. */
  function view(depth: number, node: string, port: string) {
    model.debug.showImage(`paused:${depth}:${node}:${port}`);
  }

  /** Keeps a paused image beyond the pause. */
  async function pin(handle: number, label: string) {
    const pinned = await model.pinImage(handle, label);
    if (pinned) model.pinSelection = pinned.info.handle;
  }
</script>

<div class="flex h-full min-h-0 text-xs" data-testid="debug-panel">
  <div class="min-w-0 flex-1 overflow-auto p-2">
    {#if paused}
      <div class="mb-2" data-testid="debug-paused">
        <span class="font-semibold">Paused {paused.when}</span>
        <span class="font-mono">{paused.node}</span>
        <span class="text-muted-foreground">
          ({reasons[paused.reason] ?? paused.reason})
        </span>
      </div>
      {#if paused.error}<div class="mb-2 text-destructive" data-testid="debug-error">{paused.error.message}</div>{/if}
      {#if paused.problem}<div class="mb-2 text-warning" data-testid="debug-problem">The condition could not be computed, so the run waits: {paused.problem}</div>{/if}
      {#snippet watched(w: WatchView)}
        {#if w.value !== undefined}<ValueView value={w.value} types={model.types} />{:else}<span class="text-muted-foreground">{w.problem ?? 'no value'}</span>{/if}
        {#if w.depth < paused.frames.length}<span class="text-[11px] text-muted-foreground">around</span>{/if}
      {/snippet}
      <form
        class="mb-2 flex items-center gap-2"
        onsubmit={(event) => {
          event.preventDefault();
          void debug.evaluate(expression);
        }}
      >
        <input class="ov-input h-5 w-64 px-1 font-mono text-xs" bind:value={expression} placeholder="an expression, such as $count.count + 1" aria-label="Expression" data-testid="debug-expression" />
        <Button size="xs" variant="outline" type="submit" data-testid="debug-evaluate">Compute</Button>
        <Button size="xs" variant="ghost" title="Compute it at every pause" onclick={async () => (await debug.watch(expression)) && (expression = '')} data-testid="debug-watch">Watch</Button>
        {#if debug.answer}<span class="flex gap-1" data-testid="debug-answer">= {@render watched(debug.answer)}</span>{/if}
      </form>
      {#each paused.watches as w (w.expression)}
        <div class="flex items-center gap-2" data-testid="debug-watch-value">
          <span class="font-mono">{w.expression}</span>{@render watched(w)}
          <button class="text-muted-foreground hover:text-foreground" aria-label="Stop watching {w.expression}" onclick={() => debug.unwatch(w.expression)}><X class="size-3" /></button>
        </div>
      {/each}
      {#if paused.frames.length > 0}
        <div class="mb-2" data-testid="debug-frames">
          <div class="text-[11px] font-semibold text-muted-foreground">Inside</div>
          {#each paused.frames as frame, index (index)}
            <div class="font-mono" style="padding-left: {index * 10}px">
              {frame.node} → {frame.subgraph}{frame.label ? ` (${frame.label})` : ''}{frame.iteration !== undefined
                ? ` · iteration ${frame.iteration}`
                : ''}
            </div>
          {/each}
        </div>
      {/if}
      <div class="text-[11px] font-semibold text-muted-foreground">Computed so far in this graph</div>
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
                      <Button variant="outline" size="xs" title="Show this image in the image viewer while the run is paused" onclick={() => view(0, node, value.port)}>
                        View
                      </Button>
                      <Button variant="ghost" size="xs" title="Keep this image after the pause (pin)" onclick={() => pin(image.handle, `${node}.${value.port} (paused)`)}>
                        Pin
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
        <div class="mt-2 text-[11px] font-semibold text-muted-foreground">Variables</div>
        {#each paused.variables as variable (variable.variable)}
          <div class="flex gap-2"><span class="font-mono">{variable.variable}</span><ValueView value={variable.value} types={model.types} /></div>
        {/each}
      {/if}
      {#each around as { graph, depth, frame } (depth)}
        <details class="mt-2" data-testid="debug-around-{depth}" open={depth === 1}>
          <summary class="cursor-pointer text-[11px] font-semibold text-muted-foreground">
            Around: the graph that runs {frame.node} → {frame.subgraph}, as it was then
          </summary>
          <table class="w-full">
            <tbody>
              {#each Object.entries(graph.node_outputs) as [node, values] (node)}
                {#each values ?? [] as value (value.port)}
                  <tr class="border-b" data-testid="debug-around-value-{depth}-{node}-{value.port}">
                    <td class="px-1 py-0.5 font-mono whitespace-nowrap">{node}.{value.port}</td>
                    <td class="px-1 py-0.5"><ValueView value={value.value} types={model.types} /></td>
                    <td class="px-1 py-0.5 text-right">
                      {#if value.image}
                        <Button variant="outline" size="xs" title="Show this image in the image viewer" onclick={() => view(depth, node, value.port)}>View</Button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              {:else}
                <tr><td class="text-muted-foreground">Nothing had run.</td></tr>
              {/each}
            </tbody>
          </table>
          {#each graph.variables as variable (variable.variable)}
            <div class="flex gap-2"><span class="font-mono">{variable.variable}</span><ValueView value={variable.value} types={model.types} /></div>
          {/each}
        </details>
      {/each}
    {:else if debug.active}
      <div class="text-muted-foreground">The debug run is running.</div>
    {:else}
      <div class="text-muted-foreground">
        Debug (Ctrl+F5) runs the workflow and pauses at breakpoints; Ctrl+Shift+F5 pauses before the first node. Set
        breakpoints in the inspector.
      </div>
      <Recordings {model} />
    {/if}
  </div>
  <div class="w-56 shrink-0 overflow-auto border-l p-2" data-testid="debug-breakpoints">
    <div class="mb-1 flex items-center text-[11px] font-semibold text-muted-foreground">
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
      <details class="mb-1 pl-3" open={breakpoint.condition !== undefined || breakpoint.iteration !== undefined}>
        <summary class="cursor-pointer text-[11px] text-muted-foreground">{breakpoint.condition || breakpoint.iteration !== undefined ? 'only when' : 'always'}</summary>
        <input class="ov-input h-5 w-full px-1 font-mono text-[11px]" value={breakpoint.condition ?? ''} placeholder="true where… ($count.count > 3)" aria-label="Condition at {breakpoint.node}" onchange={(e) => debug.limit(breakpoint, e.currentTarget.value, String(breakpoint.iteration ?? ''))} data-testid="breakpoint-condition-{breakpoint.node}" />
        <label class="text-[11px] text-muted-foreground">iteration <input class="ov-input h-5 w-12 px-1 text-[11px]" value={breakpoint.iteration ?? ''} placeholder="any" onchange={(e) => debug.limit(breakpoint, breakpoint.condition ?? '', e.currentTarget.value)} data-testid="breakpoint-iteration-{breakpoint.node}" /></label>
      </details>
    {:else}
      <div class="text-muted-foreground">None.</div>
    {/each}
    <div class="mt-2 text-[11px] font-semibold text-muted-foreground">Also pause when</div>
    {#each [['failure', 'a node fails'], ['rejection', 'a part is rejected']] as const as [event, text] (event)}
      <label class="flex items-center gap-1"><input type="checkbox" class="size-3.5 accent-destructive" checked={debug.events.includes(event)} onchange={(e) => debug.pauseOn(event, e.currentTarget.checked)} data-testid="pause-on-{event}" />{text}</label>
    {/each}
  </div>
</div>
