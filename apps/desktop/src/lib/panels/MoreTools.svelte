<script lang="ts">
  // What the bar below the graph folds away when the graph is narrow, in one
  // menu at its end: nothing is reachable only by a key one has to know.
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import { Button } from '$lib/components/ui/button';
  import { Popup } from '$lib/components/ui/popup';
  import { can, command, shownKeys } from '$lib/shell/commands';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, ids, class: more = '' }: { model: AppModel; ids: string[]; class?: string } = $props();
  const bench = $derived(model.bench);
  let open = $state(false);
  let button = $state<HTMLElement | null>(null);
  const items = $derived(ids.map(command));

  function run(id: string) {
    open = false;
    button?.focus();
    void command(id).run(bench);
  }
</script>

<span class="contents {more}">
  <Button bind:ref={button} variant="ghost" size="icon-sm" aria-label="More tools" title="More tools" aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)} data-testid="more-tools"><Ellipsis /></Button>
</span>
<Popup anchor={button ?? undefined} {open} opener="more-tools" role="menu" label="More tools" side="above" align="end" class="ov-menu w-60 p-1.5" onclose={() => (open = false)}>
  {#if open}{#each items as item (item.id)}
    {@const on = item.on?.(bench)}
    <button type="button" role={on === undefined ? 'menuitem' : 'menuitemcheckbox'} aria-checked={on} class="ov-place flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-xs hover:bg-accent disabled:opacity-50" disabled={!can(bench, item)} onclick={() => run(item.id)} data-testid="more-{item.id}">
      <span class="flex-1 truncate">{item.name}</span>
      {#if on !== undefined}<span class="text-2xs {on ? 'text-primary' : 'text-muted-foreground'}">{on ? 'On' : 'Off'}</span>{/if}
      {#if shownKeys(bench.shell, item)}<span class="ov-key">{shownKeys(bench.shell, item)}</span>{/if}
    </button>
  {/each}{/if}
</Popup>
