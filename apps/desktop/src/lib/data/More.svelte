<script lang="ts">
  // What is done now and then, behind one button. It goes away when it was
  // used, when something else is pressed and with Escape.
  import type { Snippet } from 'svelte';
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import { Button } from '$lib/components/ui/button';

  let { testid, label = 'More', stays = false, icon: Icon = Ellipsis, disabled = false, children }: { testid: string; label?: string; /** Several things are done in it, one after the other. */ stays?: boolean; icon?: typeof Ellipsis; disabled?: boolean; children: Snippet } = $props();
  let open = $state(false);
  let place = $state<HTMLElement>();
</script>

<svelte:window
  onpointerdown={(e) => {
    if (open && !(e.target instanceof Node && place?.contains(e.target))) open = false;
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="relative"
  bind:this={place}
  onkeydown={(e) => {
    if (e.key !== 'Escape' || !open) return;
    e.stopPropagation();
    open = false;
  }}
>
  <Button variant="ghost" size="icon-sm" title={label} aria-label={label} aria-expanded={open} onclick={() => (open = !open)} {disabled} data-testid={testid}><Icon /></Button>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="ov-float ov-menu absolute top-full right-0 z-40 mt-1 flex w-56 flex-col p-1" class:hidden={!open} data-opener={testid} onclick={() => !stays && (open = false)}>{@render children()}</div>
</div>
