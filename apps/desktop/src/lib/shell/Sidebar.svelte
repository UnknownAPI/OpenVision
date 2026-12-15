<script lang="ts">
  import PanelLeft from '@lucide/svelte/icons/panel-left';
  import { Button } from '$lib/components/ui/button';
  import type { AppModel } from '$lib/state/app.svelte';
  import { withKeys } from './commands';
  import { Switcher } from '$lib/components/ui/switcher';
  import { allCommands, shownKeys } from './commands';
  import { sideViews } from './views';

  let { model }: { model: AppModel } = $props();
  const views = sideViews();
  // A view that was kept and is no longer there is not shown as an empty panel.
  const wanted = $derived(model.shell.side ?? model.shell.lastSide);
  const side = $derived(views.some((v) => v.id === wanted) ? wanted : views[0]?.id);
  const keysOf = (id: string) => {
    const command = allCommands().find((c) => c.id === `view.side.${id}`);
    return command ? shownKeys(model.shell, command) : '';
  };
  const items = $derived(views.map((v) => ({ id: v.id, name: v.name, icon: v.icon, group: v.group, hint: v.hint, count: v.count?.(model), keys: keysOf(v.id), testid: `view-${v.id}` })));
</script>

<aside class="ov-sheet relative z-10 flex h-full min-h-0 flex-col" aria-label="Panel">
  <header class="flex shrink-0 items-center gap-1 py-2 pr-2 pl-1.5">
    <Switcher {items} value={side ?? ''} onchoose={(id) => model.shell.show(id)} label="Panel" testid="panel-view" class="min-w-0 flex-1" wide={320} />
    <Button variant="ghost" size="icon-sm" title={withKeys(model.shell, 'view.side', 'Hide panel')} aria-label="Hide panel" onclick={() => model.shell.hideSide()}><PanelLeft /></Button>
  </header>
  <!-- All of them stay: what was searched and where a list stood is kept. -->
  {#each views as view (view.id)}
    {@const Subject = view.component}
    <div class="min-h-0 flex-1 overflow-hidden rounded-b-xl" class:hidden={view.id !== side} data-opener="view-{view.id}">{#if view.shared}<Subject {model} />{:else}{#key model}<Subject {model} />{/key}{/if}</div>
  {/each}
</aside>
