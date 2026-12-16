<script lang="ts">
  // What can be done with the nodes that are chosen: in the bar below the graph,
  // in place of its tools, for as long as several are chosen.
  import AlignCenterH from '@lucide/svelte/icons/align-center-horizontal';
  import AlignCenterV from '@lucide/svelte/icons/align-center-vertical';
  import AlignLeft from '@lucide/svelte/icons/align-start-vertical';
  import AlignTop from '@lucide/svelte/icons/align-start-horizontal';
  import DistributeX from '@lucide/svelte/icons/align-horizontal-space-between';
  import DistributeY from '@lucide/svelte/icons/align-vertical-space-between';
  import Scan from '@lucide/svelte/icons/scan';
  import Waypoints from '@lucide/svelte/icons/waypoints';
  import X from '@lucide/svelte/icons/x';
  import { Popup } from '$lib/components/ui/popup';
  import { carry } from './carry.svelte';
  import { glide } from '$lib/shell/motion';
  import type { AppModel } from '$lib/state/app.svelte';
  import { arrange, type Arrangement } from './arrange';

  let { model }: { model: AppModel } = $props();
  const flow = () => carry.surfaceOf(model)?.flow;
  function onarrange(how: Arrangement) {
    const selected = new Set(model.selection);
    const positions = arrange((flow()?.getNodes() ?? []).filter((n) => selected.has(n.id)), how);
    if (Object.keys(positions).length > 0) void model.updateLayout({ op: 'move_nodes', positions });
  }
  let label = $state('');

  async function group() {
    if (await model.groupSelection(label)) label = '';
  }
  function fit() {
    void flow()?.fitView({ nodes: model.selection.map((id) => ({ id })), duration: glide(200), maxZoom: 1.5, padding: '12%' });
  }
  let arranging = $state(false);
  let ways = $state<HTMLElement>();
  const WAYS = [
    ['left', 'Align left edges', AlignLeft],
    ['top', 'Align top edges', AlignTop],
    ['center-x', 'Align centres vertically', AlignCenterV],
    ['center-y', 'Align centres horizontally', AlignCenterH],
    ['distribute-x', 'Distribute horizontally (equal gaps)', DistributeX],
    ['distribute-y', 'Distribute vertically (equal gaps)', DistributeY],
  ] as const;
  const button = 'flex h-7 shrink-0 items-center justify-center rounded-md hover:bg-accent [&_svg]:size-3.5';
</script>

<form
  class="flex h-8 max-w-full min-w-0 items-center gap-0.5 text-xs"
  onsubmit={(event) => {
    event.preventDefault();
    void group();
  }}
  data-testid="selection-tools"
>
  <span class="shrink-0 px-2 font-medium" data-testid="selection-count">{model.selection.length} selected</span>
  {#if model.selection.length > 1}
    <!-- Wide: the six ways in a row. Narrow: one button that lists them with their names. -->
    <span class="contents @max-[52rem]:hidden">
      {#each WAYS as [how, title, Icon] (how)}
        <button type="button" class="{button} w-7 text-muted-foreground hover:text-foreground" {title} aria-label={title} data-testid="arrange-{how}" onclick={() => onarrange(how)}><Icon /></button>
      {/each}
    </span>
    <span class="contents @min-[52rem]:hidden">
      <button type="button" bind:this={ways} class="{button} gap-1 px-2 text-muted-foreground hover:text-foreground" aria-haspopup="menu" aria-expanded={arranging} title="Align or distribute the selected nodes" data-testid="arrange-menu" aria-label="Arrange" onclick={() => (arranging = !arranging)}><AlignLeft /><span class="@max-[60rem]:sr-only">Arrange</span></button>
    </span>
    <Popup anchor={ways} open={arranging} opener="arrange-menu" role="menu" label="Arrange" side="above" class="ov-menu w-64 p-1.5" onclose={() => (arranging = false)}>
      {#each WAYS as [how, title, Icon] (how)}
        <button type="button" role="menuitem" class="ov-place flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-xs hover:bg-accent [&_svg]:size-3.5" data-testid="arrange-menu-{how}" onclick={() => ((arranging = false), onarrange(how))}><Icon />{title}</button>
      {/each}
    </Popup>
  {/if}
  <button type="button" class="{button} w-7 text-muted-foreground hover:text-foreground" title="Zoom to selection" aria-label="Zoom to selection" data-testid="fit-selection" onclick={fit}><Scan /></button>
  {#if model.selection.length === 1}
    <button type="button" class="{button} w-7 {model.following ? 'bg-[var(--chosen)] text-foreground' : 'text-muted-foreground hover:text-foreground'}" title="Highlight upstream and downstream nodes (Shift+F)" aria-label="Highlight connected nodes" aria-pressed={model.following} data-testid="follow" onclick={() => (model.following = !model.following)}><Waypoints /></button>
    {#if model.reach}<span class="px-1 text-2xs text-muted-foreground" data-testid="reach">reads {model.reach.reads.size}, read by {model.reach.readBy.size}</span>{/if}
  {/if}
  {#if !model.reach}
  <input class="h-7 w-28 min-w-10 shrink rounded-md bg-field px-2 @max-[44rem]:hidden" placeholder="Group label" aria-label="Group label" spellcheck="false" bind:value={label} />
  <button type="submit" class="{button} px-2" title="Frame the {model.selection.length} selected node(s) as a group (layout only: the workflow does not change)" data-testid="group-selection">Group</button>
  {/if}
  <button type="button" class="{button} w-7 text-muted-foreground hover:text-foreground" title="Clear the selection (Escape)" aria-label="Clear the selection" data-testid="clear-selection" onclick={() => model.select([])}><X /></button>
</form>
