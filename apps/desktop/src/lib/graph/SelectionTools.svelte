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
  import Group from '@lucide/svelte/icons/group';
  import X from '@lucide/svelte/icons/x';
  import { tick } from 'svelte';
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
    naming = false;
    if (await model.groupSelection(label)) label = '';
  }
  // Without room for the label field, Group asks for the name first.
  let naming = $state(false);
  let grouping = $state<HTMLElement>();
  let named = $state<HTMLInputElement>();
  $effect(() => {
    if (naming) void tick().then(() => named?.focus());
  });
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

  // What precedes the tools in the bar (the state of the run, the find field)
  // changes in length, so no width of the graph says whether they fit: they
  // are measured, and give way one step at a time while they do not. 1: the
  // six ways to arrange go into their menu; 2: the count says the number only;
  // 3: Group is its icon; 4: zoom to the selection goes; 5: Undo and Redo
  // leave the bar (they are in its menu at the end while several nodes are
  // chosen); 6: so does Add comment; 7: and Debug, and the state of the run is
  // its icon; 8: the label of a group (Group then asks for it); 9: Group goes
  // into the menu of the ways to arrange; 10: so does Clear the selection
  // (Escape clears it as well). What a person types stays longest.
  const MOST = 10;
  let tight = $state(0);
  let form = $state<HTMLFormElement>();
  const over = () => !!form && form.scrollWidth > form.clientWidth + 1;
  async function settle() {
    await tick();
    while (over() && tight < MOST) {
      tight += 1;
      await tick();
    }
  }
  // The bar is told, for what in it is not part of these tools.
  $effect(() => {
    const bar = form?.closest<HTMLElement>('[role="toolbar"]');
    if (!bar) return;
    bar.dataset.tight = tight >= 5 ? 'true' : 'false';
    bar.dataset.tighter = tight >= 6 ? 'true' : 'false';
    bar.dataset.tightest = tight >= 7 ? 'true' : 'false';
    return () => void ((bar.dataset.tight = 'false'), (bar.dataset.tighter = 'false'), (bar.dataset.tightest = 'false'));
  });
  $effect(() => {
    if (!form) return;
    let area: HTMLElement | null = form.parentElement;
    while (area && getComputedStyle(area).containerType === 'normal') area = area.parentElement;
    let width = -1;
    const seen = new ResizeObserver(() => {
      const now = (area ?? form!.parentElement!).clientWidth;
      // More room: everything is tried again; less: one more step if needed.
      if (now > width) tight = 0;
      width = now;
      void settle();
    });
    seen.observe(area ?? form.parentElement!);
    seen.observe(form);
    return () => seen.disconnect();
  });
  $effect(() => {
    // What is shown changes with the number chosen and with what they reach.
    void model.selection.length;
    void model.reach;
    tight = 0;
    void settle();
  });
</script>

<form
  bind:this={form}
  class="flex h-8 max-w-full min-w-0 items-center gap-0.5 text-xs"
  data-tight={tight}
  onsubmit={(event) => {
    event.preventDefault();
    void group();
  }}
  data-testid="selection-tools"
>
  <span class="shrink-0 px-2 font-medium" title="{model.selection.length} selected" data-testid="selection-count">{model.selection.length}{tight < 2 ? ' selected' : ''}</span>
  {#if model.selection.length > 1 || tight >= 9}
    <!-- Wide: the six ways in a row. Narrow: one button that lists them with their names. -->
    {#if tight < 1 && model.selection.length > 1}<span class="contents @max-[52rem]:hidden">
      {#each WAYS as [how, title, Icon] (how)}
        <button type="button" class="{button} w-7 text-muted-foreground hover:text-foreground" {title} aria-label={title} data-testid="arrange-{how}" onclick={() => onarrange(how)}><Icon /></button>
      {/each}
    </span>{/if}
    <span class="contents {tight >= 1 ? '' : '@min-[52rem]:hidden'}">
      <button type="button" bind:this={ways} class="{button} gap-1 px-2 text-muted-foreground hover:text-foreground" aria-haspopup="menu" aria-expanded={arranging} title={tight >= 9 ? "Group, align or distribute the selected nodes" : "Align or distribute the selected nodes"} data-testid="arrange-menu" aria-label={tight >= 9 ? "Group and arrange" : "Arrange"} onclick={() => (arranging = !arranging)}><AlignLeft /><span class="@max-[60rem]:sr-only">Arrange</span></button>
    </span>
    <Popup anchor={ways} open={arranging} opener="arrange-menu" role="menu" label="Arrange" side="above" class="ov-menu w-64 p-1.5" onclose={() => (arranging = false)}>
      {#if tight >= 9}
        <button type="button" role="menuitem" class="ov-place flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-xs hover:bg-accent [&_svg]:size-3.5" data-testid="arrange-menu-group" onclick={() => ((arranging = false), (naming = true))}><Group />Group…</button>
        {#if tight >= 10}
          <button type="button" role="menuitem" class="ov-place flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-xs hover:bg-accent [&_svg]:size-3.5" data-testid="arrange-menu-clear" onclick={() => ((arranging = false), model.select([]))}><X />Clear the selection</button>
        {/if}
        {#if model.selection.length > 1}<div class="my-1 h-px bg-border" role="separator"></div>{/if}
      {/if}
      {#each model.selection.length > 1 ? WAYS : [] as [how, title, Icon] (how)}
        <button type="button" role="menuitem" class="ov-place flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-xs hover:bg-accent [&_svg]:size-3.5" data-testid="arrange-menu-{how}" onclick={() => ((arranging = false), onarrange(how))}><Icon />{title}</button>
      {/each}
    </Popup>
  {/if}
  {#if tight < 4}<button type="button" class="{button} w-7 text-muted-foreground hover:text-foreground" title="Zoom to selection" aria-label="Zoom to selection" data-testid="fit-selection" onclick={fit}><Scan /></button>{/if}
  {#if model.selection.length === 1}
    <button type="button" class="{button} w-7 {model.following ? 'bg-[var(--chosen)] text-foreground' : 'text-muted-foreground hover:text-foreground'}" title="Highlight upstream and downstream nodes (Shift+F)" aria-label="Highlight connected nodes" aria-pressed={model.following} data-testid="follow" onclick={() => (model.following = !model.following)}><Waypoints /></button>
    {#if model.reach}<span class="px-1 text-2xs text-muted-foreground" data-testid="reach">reads {model.reach.reads.size}, read by {model.reach.readBy.size}</span>{/if}
  {/if}
  {#if !model.reach && tight < 9}
 {#if tight < 8}<input class="h-7 w-28 min-w-10 shrink rounded-md bg-field px-2" placeholder="Group label" aria-label="Group label" spellcheck="false" bind:value={label} />{/if}
  <button type={tight >= 8 ? 'button' : 'submit'} bind:this={grouping} class="{button} px-2" title="Frame the {model.selection.length} selected node(s) as a group (layout only: the workflow does not change)" aria-label="Group" aria-haspopup={tight >= 8 ? 'dialog' : undefined} data-testid="group-selection" onclick={() => tight >= 8 && (naming = true)}>{#if tight < 3}Group{:else}<Group />{/if}</button>
  {/if}
  {#if tight >= 8}
    <!-- Inside the form: Enter in the field makes the group. -->
    <Popup anchor={tight >= 9 ? ways : grouping} open={naming} opener={tight >= 9 ? 'arrange-menu' : 'group-selection'} role="dialog" label="Name the group" side="above" class="ov-menu flex w-64 items-center gap-1.5 p-1.5" onclose={() => (naming = false)}>
      <input bind:this={named} class="h-7 min-w-0 flex-1 rounded-md bg-field px-2" placeholder="Group label" aria-label="Group label" spellcheck="false" bind:value={label} data-testid="group-label-asked" />
      <button type="submit" class="{button} px-2" data-testid="group-named">Group</button>
    </Popup>
  {/if}
  {#if tight < 10}<button type="button" class="{button} w-7 text-muted-foreground hover:text-foreground" title="Clear the selection (Escape)" aria-label="Clear the selection" data-testid="clear-selection" onclick={() => model.select([])}><X /></button>{/if}
</form>
