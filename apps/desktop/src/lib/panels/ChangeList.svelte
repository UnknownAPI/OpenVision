<script lang="ts">
  // What the change did, output by output, opened from the line below the graph.
  // What is the same is counted and folded.
  import { Button } from '$lib/components/ui/button';
  import { Popup } from '$lib/components/ui/popup';
  import { shownKeys, command } from '$lib/shell/commands';
  import { told } from '$lib/state/change.svelte';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, anchor }: { model: AppModel; anchor: HTMLElement | undefined } = $props();
  const change = $derived(model.change);
  const difference = $derived(change.difference);
  const kept = $derived(change.last !== null && !model.trying.shown?.report);
  const keys = $derived(shownKeys(model.shell, command('view.before')));
  const unknown = $derived(difference?.nodes.reduce((n, node) => n + node.outputs.filter((o) => o.same === 'unknown').length, 0) ?? 0);
  const source = (id: string) => model.doc?.workflow.outputs?.[id]?.source.node ?? null;
  const close = () => (change.open = false);
  function show(id: string) {
    const node = source(id);
    if (node !== null) model.revealNode(null, node);
  }
</script>

<Popup {anchor} side="above" role="dialog" label="What changed" opener="lower-toggle" testid="what-changed" class="w-96 max-w-[calc(100vw-2rem)] p-2 text-xs" onclose={close}>
  <h2 class="ov-heading px-2 pt-1 pb-0.5">What changed</h2>
  <ul class="ov-text px-2 pb-2 font-mono text-2xs text-muted-foreground">
    {#each change.changes as one, index (index)}<li data-testid="changed-setting">{told(one)}</li>{/each}
  </ul>
  {#if difference}
    <h2 class="ov-heading px-2 pt-1 pb-0.5">Outputs</h2>
    {#each change.outputs as output (output.id)}
      <button class="flex w-full flex-col gap-0.5 hover:bg-accent rounded-md px-2 py-1 text-left" title="Show the node that gives it" onclick={() => show(output.id)} data-testid="output-change-{output.id}">
        <span class="font-medium">{output.id}</span>
        {#if !output.certain}<span class="text-muted-foreground">Cannot be compared: its value has no identity.</span>
        {:else if output.before === output.after}<span class="text-muted-foreground">Changed: {output.after}</span>
        {:else}<span class="ov-text"><span class="text-muted-foreground">{output.before}</span> → {output.after}</span>{/if}
        {#if output.reason}<span class="ov-text text-destructive">{output.reason}</span>{/if}
      </button>
    {/each}
    {#if change.outputs.length === 0 && difference.equal.length > 0}<p class="px-2 py-1" data-testid="no-output-changed">No output changed.</p>{/if}
    {#if difference.equal.length > 0}
      <details class="px-2 py-1 text-muted-foreground" data-testid="same-outputs">
        <summary>{difference.equal.length} the same</summary>
        <p class="ov-text pt-1 font-mono text-2xs">{difference.equal.join(', ')}</p>
      </details>
    {/if}
    {#if difference.not_asked.length > 0}<p class="px-2 py-1 text-muted-foreground" data-testid="not-computed">Not computed for this look: {difference.not_asked.join(', ')}</p>{/if}
    {#if difference.equal.length + difference.not_asked.length + change.outputs.length === 0}<p class="px-2 py-1 text-muted-foreground">The workflow has no outputs.</p>{/if}
    {#if !difference.same_configuration}<p class="px-2 py-1 text-warning">The two were given other inputs: a difference may come from those.</p>{/if}
    {#if unknown > 0}<p class="px-2 py-1 text-muted-foreground">{unknown} value{unknown === 1 ? '' : 's'} on the graph cannot be compared.</p>{/if}
  {:else}
    <p class="px-2 py-1 text-muted-foreground">{model.trying.pending ? 'Computing the exact result…' : 'The outputs are known after the next run.'}</p>
  {/if}
  {#if kept && Object.keys(change.last?.before.left_out ?? {}).length > 0}<p class="px-2 py-1 text-muted-foreground">Some pictures from before were too large to keep.</p>{/if}
  <div class="flex flex-wrap items-center gap-1.5 px-1 pt-2 pb-0.5">
    {#if change.canShowBefore}
      <Button size="xs" variant="outline" aria-pressed={change.before} title="Shows graph and picture as they were{keys ? `; or hold ${keys}` : ''}" onclick={() => change.hold(!change.before)} data-testid="change-list-before">Before{#if keys}<span class="text-muted-foreground">{keys}</span>{/if}</Button>
    {/if}
    {#if kept}<Button size="xs" variant="ghost" title="Takes the marks off the graph. The workflow stays as it is." onclick={() => change.putAway()} data-testid="change-put-away">Clear marks</Button>{/if}
    <span class="flex-1"></span>
    <Button size="xs" variant="ghost" onclick={() => ((model.shell.lower = !model.shell.lower), close())} data-testid="change-lower">{model.shell.lower ? 'Hide bottom panel' : 'All results'}</Button>
  </div>
</Popup>
