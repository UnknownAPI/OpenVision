<script lang="ts">
  // What can be done with the nodes that are chosen. Below the graph, between
  // its zoom and its map, for as long as something is chosen.
  import AlignCenterH from '@lucide/svelte/icons/align-center-horizontal';
  import AlignCenterV from '@lucide/svelte/icons/align-center-vertical';
  import AlignLeft from '@lucide/svelte/icons/align-start-vertical';
  import AlignTop from '@lucide/svelte/icons/align-start-horizontal';
  import DistributeX from '@lucide/svelte/icons/align-horizontal-space-between';
  import DistributeY from '@lucide/svelte/icons/align-vertical-space-between';
  import Scan from '@lucide/svelte/icons/scan';
  import Waypoints from '@lucide/svelte/icons/waypoints';
  import { useSvelteFlow } from '@xyflow/svelte';
  import { glide } from '$lib/shell/motion';
  import type { AppModel } from '$lib/state/app.svelte';
  import type { Arrangement } from './arrange';

  let { model, onarrange }: { model: AppModel; onarrange: (how: Arrangement) => void } = $props();
  const flow = useSvelteFlow();
  let label = $state('');

  async function group() {
    if (await model.groupSelection(label)) label = '';
  }
  function fit() {
    void flow.fitView({ nodes: model.selection.map((id) => ({ id })), duration: glide(200), maxZoom: 1.5, padding: '12%' });
  }
  const WAYS = [
    ['left', 'Align left edges', AlignLeft],
    ['top', 'Align top edges', AlignTop],
    ['center-x', 'Align centres vertically', AlignCenterV],
    ['center-y', 'Align centres horizontally', AlignCenterH],
    ['distribute-x', 'Distribute horizontally (equal gaps)', DistributeX],
    ['distribute-y', 'Distribute vertically (equal gaps)', DistributeY],
  ] as const;
  const button = 'flex h-6 items-center justify-center rounded-md hover:bg-accent [&_svg]:size-3.5';
</script>

<form
  class="ov-float flex max-w-full flex-wrap items-center justify-center gap-0.5 p-1 text-xs"
  onsubmit={(event) => {
    event.preventDefault();
    void group();
  }}
  data-testid="selection-tools"
>
  {#if model.selection.length > 1}
    {#each WAYS as [how, title, Icon] (how)}
      <button type="button" class="{button} w-6 text-muted-foreground hover:text-foreground" {title} aria-label={title} data-testid="arrange-{how}" onclick={() => onarrange(how)}><Icon /></button>
    {/each}
  {/if}
  <button type="button" class="{button} w-6 text-muted-foreground hover:text-foreground" title="Show the chosen nodes" aria-label="Show the chosen nodes" data-testid="fit-selection" onclick={fit}><Scan /></button>
  {#if model.selection.length === 1}
    <button type="button" class="{button} w-6 {model.following ? 'bg-[var(--chosen)] text-foreground' : 'text-muted-foreground hover:text-foreground'}" title="Only what this node reads and what reads it stands out (Shift+F)" aria-label="Only what belongs to it" aria-pressed={model.following} data-testid="follow" onclick={() => (model.following = !model.following)}><Waypoints /></button>
    {#if model.reach}<span class="px-1 text-[11px] text-muted-foreground" data-testid="reach">reads {model.reach.reads.size}, read by {model.reach.readBy.size}</span>{/if}
  {/if}
  {#if !model.reach}
  <input class="h-6 w-24 rounded-md bg-field px-2" placeholder="Group label" aria-label="Group label" spellcheck="false" bind:value={label} />
  <button type="submit" class="{button} px-2" title="Frame the {model.selection.length} selected node(s) as a group (layout only: the workflow does not change)" data-testid="group-selection">Group</button>
  {/if}
</form>
