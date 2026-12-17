<script lang="ts" module>
  export interface Told { status: 'ok' | 'failed' | 'skipped'; ms: number }
</script>
<script lang="ts">
  // How a node looks: on the canvas, and in the hand on its way there. One
  // component, so that what is carried is what will lie there.
  import type { Snippet } from 'svelte';
  import { HEAD, ROW, WIDTH, typeHue, type PortDef, type Rows } from './graph.svelte';

  let { title, id, rows, values = {}, result = {}, told = null, selected = false, held = false, port, unfold }: {
    title: string; id?: string; rows: Rows; values?: Record<string, string>; result?: Record<string, string>; told?: Told | null;
    selected?: boolean; held?: boolean; port?: Snippet<[PortDef, 'in' | 'out']>; unfold?: () => void;
  } = $props();
</script>

<div class="face" class:selected class:held style:width="{WIDTH}px" data-status={told?.status ?? 'none'}>
  <div class="title" style:height="{HEAD}px">
    <span class="cut grow" title={id}>{title}</span>
    {#if told?.status === 'ok'}<span class="ms">{told.ms < 1 ? '<1' : Math.round(told.ms)} ms</span>
    {:else if told}<span class="ms bad">{told.status}</span>{/if}
  </div>
  <div class="body">
    {#each rows.ins as p (p.id)}
      <div class="line" style:height="{ROW}px" style:--port={typeHue(p.type)}>
        {#if port}{@render port(p, 'in')}{:else}<i class="dot in"></i>{/if}
        <span class="cut">{p.display_name}</span><span class="cut value">{values[p.id] ?? ''}</span>
      </div>
    {/each}
    {#each rows.outs as p (p.id)}
      <div class="line out" style:height="{ROW}px" style:--port={typeHue(p.type)}>
        <span class="cut value">{result[p.id] ?? ''}</span><span class="cut">{p.display_name}</span>
        {#if port}{@render port(p, 'out')}{:else}<i class="dot out"></i>{/if}
      </div>
    {/each}
    {#if rows.folded > 0}
      <button class="line more nodrag" style:height="{ROW}px" onclick={unfold} tabindex="-1">{rows.folded} more</button>
    {/if}
  </div>
</div>

<style>
  .face { background: var(--raised); border: 1px solid transparent; background-clip: padding-box; border-radius: 12px; font-size: var(--t-1); box-shadow: var(--rim), var(--shadow-1); transition: border-color var(--m-press) var(--ease-out), box-shadow var(--m-place) var(--ease-out); box-sizing: border-box; }
  .face:hover { box-shadow: 0 0 0 1px var(--line-2), var(--shadow-1); }
  .face.selected { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent), var(--shadow-2); }
  .face.held { box-shadow: var(--rim), var(--shadow-held); }
  .title { display: flex; align-items: center; gap: 6px; padding: 0 12px; font-size: var(--t-2); font-weight: 600; margin: -1px 0 0; }
  .ms { font-weight: 400; font-size: 10.5px; color: var(--text-3); }
  .ms.bad { color: var(--bad); }
  .body { padding: 5px 0; border-top: 1px solid transparent; margin-bottom: -1px; }
  .line { position: relative; display: flex; align-items: center; gap: 8px; padding: 0 12px; margin: 0; width: 100%; color: var(--text-2); }
  .value { margin-left: auto; color: var(--text); max-width: 60%; }
  .out .value { margin: 0 auto 0 0; }
  .more { color: var(--text-3); justify-content: flex-start; }
  .more:hover { color: var(--text); }
  .dot { position: absolute; width: 8px; height: 8px; border-radius: 50%; background: var(--port); border: 1.5px solid var(--raised); top: 50%; translate: 0 -50%; }
  .dot.in { left: -5px; } .dot.out { right: -5px; }
</style>
