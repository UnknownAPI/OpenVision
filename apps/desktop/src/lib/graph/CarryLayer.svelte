<script lang="ts">
  // What is in the hand, above everything. It is drawn by the node renderer, so
  // that it is the node that will stand there; its transform is written by the
  // gesture (`carry.svelte.ts`) and never from here.
  import File from '@lucide/svelte/icons/file';
  import FileImage from '@lucide/svelte/icons/file-image';
  import Shapes from '@lucide/svelte/icons/shapes';
  import Share2 from '@lucide/svelte/icons/share-2';
  import type { AppModel } from '$lib/state/app.svelte';
  import { carry } from './carry.svelte';
  import GenericNode from './GenericNode.svelte';
  import { becomesNode } from './item';
  import { FAR, heldView } from './projection';
  import { still } from '$lib/shell/motion';

  let { model }: { model: AppModel } = $props();

  const drawn = $derived(carry.item !== null && carry.phase !== 'idle' && carry.phase !== 'pressed');
  const definition = $derived(carry.offer?.definition ?? carry.item?.definition ?? null);
  const view = $derived(drawn ? heldView(carry.offer?.node ?? '', carry.item?.name ?? '', definition, model.types) : null);
  const says = $derived.by(() => {
    if (carry.phase !== 'held') return '';
    if (carry.refused) return carry.refused;
    if (carry.does) return carry.does;
    if (carry.over && carry.checking) return 'Looking at the file…';
    if (!carry.over) return carry.been ? 'Release here to cancel' : '';
    if (carry.proposal?.kind === 'wire') return 'Into this connection';
    if (carry.proposal?.kind === 'near') return carry.proposal.links.length === 2 ? 'Connect both sides' : 'Connect';
    return '';
  });
  const node = $derived(carry.item !== null && becomesNode(carry.item));
  /** A file is a file until it is over a graph; there it is the node that reads it. */
  const plain = $derived(!node || (carry.item?.reader !== undefined && !carry.over && carry.phase === 'held'));
  const Sign = $derived(carry.item?.kind === 'value' ? Share2 : carry.item?.kind === 'form' ? Shapes : carry.item?.picture ? FileImage : File);
</script>

{#if view}
  <div class="held" data-exact class:away={carry.phase === 'held' && ((carry.been && !carry.over && !carry.place) || carry.refused !== null)} bind:this={carry.element} data-far={carry.zoom < FAR} data-testid="carried" data-phase={carry.phase} data-proposal={carry.proposal?.kind ?? ''}>
    {#if carry.item && (carry.item.reader || !node)}
      <div class="file" class:gone={!plain} style:left="{carry.grip}px" style:scale={1 / carry.zoom} data-testid="carried-file"><Sign size={13} class="shrink-0" /><span class="truncate">{carry.item.name}</span></div>
    {/if}
    {#if node}<div class="face" class:lifted={carry.phase === 'held'} class:calm={still()} class:gone={plain} style:--grip="{carry.grip}px" bind:this={carry.inner}><GenericNode data={view} selected={false} held /></div>{/if}
    {#if says}<div class="says" data-testid="carried-says" class:refused={carry.refused !== null} class:plain style:left={plain ? `${carry.grip}px` : null} style:scale={1 / carry.zoom}>{says}</div>{/if}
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
  .file {
    position: absolute;
    top: 4px;
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 16rem;
    width: max-content;
    margin-left: -10px;
    padding: 4px 10px;
    transform-origin: 10px 0;
    border-radius: 10px;
    background: var(--popover);
    box-shadow: var(--shadow-sheet);
    font-size: var(--text-xs);
    transition: opacity var(--motion-press) var(--ease);
  }
  .gone,
  .face.gone,
  .away .face.gone {
    opacity: 0;
  }
  .lifted {
    box-shadow: var(--shadow-sheet);
  }
  /* Taken from the library, the row becomes the node: it unfolds from its head, where the hand holds it. */
  .lifted:not(.calm) {
    transform-origin: var(--grip, 24px) 12px;
    animation: unfold 140ms var(--ease) both;
  }
  @keyframes unfold {
    from {
      transform: scale(0.82, 0.32);
      opacity: 0.55;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .lifted {
      animation: none !important;
    }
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
    font-size: var(--text-2xs);
    width: max-content;
  }
  /* Under the file, not under the node that is not seen yet. */
  .plain {
    top: 34px;
    margin: 0;
    translate: -50% 0;
    transform-origin: 50% 0;
  }
  .refused {
    background: var(--destructive);
    color: white;
  }
</style>
