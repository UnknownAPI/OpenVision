<script lang="ts">
  import PanelLeft from '@lucide/svelte/icons/panel-left';
  import { Button } from '$lib/components/ui/button';
  import type { AppModel } from '$lib/state/app.svelte';
  import { withKeys } from './commands';
  import FileMenu from './FileMenu.svelte';
  import ViewRow from './ViewRow.svelte';
  import { sideViews } from './views';

  let { model }: { model: AppModel } = $props();
  const views = sideViews();
  // A view that was kept and is no longer there is not shown as an empty panel.
  const wanted = $derived(model.shell.side ?? model.shell.lastSide);
  const side = $derived(views.some((v) => v.id === wanted) ? wanted : views[0]?.id);
</script>

<aside class="ov-sheet relative z-10 flex h-full min-h-0 flex-col" aria-label="Panel">
  <header class="flex shrink-0 items-center gap-1 py-2 pr-2 pl-2.5">
    <FileMenu {model} />
    <Button variant="ghost" size="icon-sm" title={withKeys(model.shell, 'view.side', 'Hide panel')} aria-label="Hide panel" onclick={() => model.shell.hideSide()}><PanelLeft /></Button>
  </header>
  <ViewRow shell={model.shell} {views} />
  <!-- All of them stay: what was searched and where a list stood is kept. -->
  {#each views as view (view.id)}
    {@const Subject = view.component}
    <div class="min-h-0 flex-1 overflow-hidden rounded-b-xl" class:hidden={view.id !== side} data-opener="view-{view.id}">{#if view.shared}<Subject {model} />{:else}{#key model}<Subject {model} />{/key}{/if}</div>
  {/each}
</aside>
