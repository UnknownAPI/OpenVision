<script lang="ts">
  // Everything the project holds, by what it is, with its state beside it.
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import { KINDS, things } from './project';
  import { shell } from './shell.svelte';
  import Sign from './Sign.svelte';
  let { onopen, only }: { onopen?: () => void; only?: string[] } = $props();
  let shut = $state<Record<string, boolean>>({});
  let text = $state('');
  const hit = $derived(things.filter((t) => `${t.name} ${t.says} ${t.kind}`.toLowerCase().includes(text.trim().toLowerCase()) && (!only || only.includes(t.kind))));
</script>
<div class="ex" data-testid="explorer">
  {#if !only}<input class="field" placeholder="Filter the project" aria-label="Filter the project" bind:value={text} />{/if}
  {#each KINDS as k (k.kind)}
    {@const list = hit.filter((t) => t.kind === k.kind)}
    {#if list.length}
      <button class="group" aria-expanded={!shut[k.kind]} onclick={() => (shut[k.kind] = !shut[k.kind])}><ChevronRight size={12} />{k.name}</button>
      {#if !shut[k.kind]}{#each list as t (t.id)}<button class="item" class:on={shell.tab === t.id} onclick={() => { shell.open(t.id); onopen?.(); }}><Sign kind={t.kind} /><span class="cut">{t.name}</span><span class="quiet cut grow says">{t.says}</span></button>{/each}{/if}
    {/if}
  {/each}
  {#if !hit.length}<p class="quiet">Nothing is called that.</p>{/if}
</div>
<style>
  .ex { padding: 0 6px 12px; overflow-y: auto; height: 100%; } .field { width: calc(100% - 4px); margin: 0 2px 4px; } p { padding: 10px; }
  .group { display: flex; align-items: center; gap: 5px; width: 100%; height: 26px; padding: 0 6px; color: var(--text-2); font-size: var(--t-1); font-weight: 600; margin-top: 4px; }
  .group :global(svg) { transition: rotate var(--m-unfold) var(--ease-out); } .group[aria-expanded='true'] :global(svg) { rotate: 90deg; }
  .item { padding-left: 14px; } .says { text-align: right; font-size: var(--t-1); }
</style>
