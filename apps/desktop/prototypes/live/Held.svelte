<script lang="ts">
  // What is in the hand: the node itself, as it will lie in the graph. Mounted
  // once, above everything; its transform is written by the gesture and never
  // by Svelte. While the graph draws the node as it would be, this steps back.
  import { carry } from './carry.svelte';
  import { KINDS } from './engine';
  import { WIDTH, live } from './live.svelte';
  import { HEAD, HUE, PH, ROW, mainOf } from './shape';

  const kind = $derived(carry.kind ? KINDS[carry.kind] : undefined);
  const drawn = $derived(!!kind && carry.phase !== 'idle' && carry.phase !== 'pressed');
  const says = $derived.by(() => {
    if (carry.phase !== 'held') return '';
    if (!carry.over) return 'Esc or let go: nothing changes';
    if (carry.target?.kind === 'wire') return 'Insert into this wire';
    if (carry.target?.kind === 'near') return carry.target.wires.length === 2 ? 'Connect both sides' : 'Connect';
    return '';
  });
</script>

{#if drawn && kind}
  <div class="held" class:away={!carry.over && carry.phase === 'held'} class:shown={carry.shown} bind:this={carry.element} data-testid="carried" data-phase={carry.phase} data-target={carry.target?.kind ?? ''}>
    <div class="face" bind:this={carry.inner} style:width="{WIDTH}px">
      <div class="title cut" style:height="{HEAD}px">{kind.name}</div>
      {#if live.density === 'pictures' && mainOf(kind)}<div class="pic" style:height="{PH}px"></div>{/if}
      {#if live.density === 'names'}
        {#each kind.inputs as p (p.id)}<i class="port" style:top="{HEAD / 2}px" style:--port={HUE[p.type]}></i>{/each}
        {#each kind.outputs as p (p.id)}<i class="port out" style:top="{HEAD / 2}px" style:--port={HUE[p.type]}></i>{/each}
      {:else}
        <div class="body">
          {#each kind.inputs as p (p.id)}<div class="line" style:height="{ROW}px" style:--port={HUE[p.type]}><i class="port"></i><span class="cut">{p.name}</span></div>{/each}
          {#each kind.outputs as p (p.id)}<div class="line" style:height="{ROW}px" style:--port={HUE[p.type]}><span class="cut name">{p.name}</span><i class="port out"></i></div>{/each}
        </div>
      {/if}
    </div>
    {#if says}<div class="says" style:scale={1 / carry.zoom}>{says}</div>{/if}
  </div>
{/if}

<style>
  .held { position: fixed; left: 0; top: 0; z-index: 1000; pointer-events: none; transform-origin: 0 0; will-change: transform; }
  .face { position: relative; background: var(--raised); border-radius: 12px; font-size: var(--t-1); box-shadow: 0 0 0 1px var(--accent), var(--shadow-2); transition: opacity var(--m-press) var(--ease-out); }
  .away .face { opacity: 0.72; }
  /* The graph draws it where it would lie. */
  .shown .face { opacity: 0; } .shown[data-target='wire'] .face { opacity: 0.3; }
  .title { display: block; padding: 0 12px; line-height: 30px; font-size: var(--t-2); font-weight: 600; }
  .pic { margin: 0 5px; border-radius: 8px; background: var(--field); }
  .body { padding: 4px 0 5px; }
  .line { position: relative; display: flex; align-items: center; padding: 0 12px; color: var(--text-2); } .name { margin-left: auto; }
  .port { position: absolute; left: -4px; top: 50%; width: 8px; height: 8px; margin-top: -4px; border-radius: 50%; border: 1.5px solid var(--raised); background: var(--port, var(--text-3)); box-sizing: border-box; }
  .port.out { left: auto; right: -4px; }
  .says { position: absolute; left: 0; top: 100%; transform-origin: 0 0; margin-top: 8px; padding: 2px 7px; border-radius: var(--r-1); background: var(--text); color: var(--surface); font-size: var(--t-1); white-space: nowrap; }
</style>
