<script lang="ts">
  // What is in the hand. Mounted once, above everything; its transform is
  // written by the gesture and never by Svelte.
  import { carry } from './carry.svelte';
  import { graph } from './graph.svelte';
  import NodeFace from './NodeFace.svelte';

  const drawn = $derived(carry.def !== null && carry.phase !== 'idle' && carry.phase !== 'pressed');
  const says = $derived.by(() => {
    if (carry.phase !== 'held') return '';
    if (!carry.over) return 'Esc or let go: nothing changes';
    if (carry.target?.kind === 'wire') return 'Insert into this wire';
    if (carry.target?.kind === 'near') return carry.target.wires.length === 2 ? 'Connect both sides' : 'Connect';
    return '';
  });
</script>

{#if drawn && carry.def}
  <div class="held" class:away={!carry.over && carry.phase === 'held'} bind:this={carry.element} data-testid="carried" data-phase={carry.phase} data-target={carry.target?.kind ?? ''}>
    <div bind:this={carry.inner}>
      <NodeFace title={carry.def.display_name} rows={graph.rows(carry.fake)} held={carry.phase === 'held'} />
    </div>
    {#if says}<div class="says" style:scale={1 / carry.zoom}>{says}</div>{/if}
  </div>
{/if}

<style>
  .held { position: fixed; left: 0; top: 0; z-index: 1000; pointer-events: none; transform-origin: 0 0; will-change: transform; }
  .held > div:first-child { transition: opacity var(--m-press) var(--ease-out); }
  .away > div:first-child { opacity: 0.72; }
  .says { position: absolute; left: 0; top: 100%; transform-origin: 0 0; margin-top: 8px; padding: 2px 7px; border-radius: var(--r-1); background: var(--text); color: var(--surface); font-size: var(--t-1); white-space: nowrap; }
</style>
