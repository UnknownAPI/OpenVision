<script lang="ts">
  // What is in the hand, above everything. It is drawn by the node renderer, so
  // that it is the node that will stand there; its transform is written by the
  // gesture (`carry.svelte.ts`) and never from here.
  import type { AppModel } from '$lib/state/app.svelte';
  import { carry } from './carry.svelte';
  import GenericNode from './GenericNode.svelte';
  import { heldView } from './projection';

  let { model }: { model: AppModel } = $props();

  const drawn = $derived(carry.item !== null && carry.phase !== 'idle' && carry.phase !== 'pressed');
  const definition = $derived(carry.offer?.definition ?? carry.item?.definition ?? null);
  const view = $derived(drawn ? heldView(carry.offer?.node ?? '', carry.item?.name ?? '', definition, model.types) : null);
  const says = $derived.by(() => {
    if (carry.phase !== 'held') return '';
    if (carry.refused) return carry.refused;
    if (!carry.over) return carry.been ? 'Let go here and nothing changes' : '';
    if (carry.proposal?.kind === 'wire') return 'Into this connection';
    if (carry.proposal?.kind === 'near') return carry.proposal.links.length === 2 ? 'Connect both sides' : 'Connect';
    return '';
  });
</script>

{#if view}
  <div class="held" class:away={carry.phase === 'held' && ((carry.been && !carry.over) || carry.refused !== null)} bind:this={carry.element} data-testid="carried" data-phase={carry.phase} data-proposal={carry.proposal?.kind ?? ''}>
    <div class="face" class:lifted={carry.phase === 'held'} bind:this={carry.inner}><GenericNode data={view} selected={false} held /></div>
    {#if says}<div class="says" class:refused={carry.refused !== null} style:scale={1 / carry.zoom}>{says}</div>{/if}
  </div>
{/if}

<style>
  .held {
    position: fixed;
    left: 0;
    top: 0;
    z-index: 60;
    pointer-events: none;
    transform-origin: 0 0;
    will-change: transform;
  }
  .face {
    width: fit-content;
    border-radius: var(--radius-lg);
    transition:
      opacity var(--motion-press) var(--ease),
      box-shadow var(--motion-press) var(--ease);
  }
  .lifted {
    box-shadow: var(--shadow-sheet);
  }
  .away .face {
    opacity: 0.85;
  }
  .says {
    position: absolute;
    left: 0;
    top: 100%;
    transform-origin: 0 0;
    margin-top: 8px;
    max-width: 20rem;
    padding: 2px 8px;
    border-radius: 8px;
    background: var(--foreground);
    color: var(--background);
    font-size: 11px;
    width: max-content;
  }
  .refused {
    background: var(--destructive);
    color: white;
  }
</style>
