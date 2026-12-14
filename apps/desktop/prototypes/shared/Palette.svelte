<script lang="ts">
  // One list for commands, things of the project, pictures and nodes.
  import Search from '@lucide/svelte/icons/search';
  import { shell } from './shell.svelte';
  let text = $state('');
  let at = $state(0);
  let list: HTMLElement | undefined = $state();
  let back: Element | null = null;
  const found = $derived.by(() => {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    const hit = shell.commands.filter((c) => words.every((w) => `${c.name} ${c.group}`.toLowerCase().includes(w)));
    return words.length ? hit.sort((a, b) => Number(!a.name.toLowerCase().startsWith(words[0]!)) - Number(!b.name.toLowerCase().startsWith(words[0]!))).slice(0, 40) : hit.slice(0, 14);
  });
  $effect(() => { if (shell.palette) { text = ''; at = 0; } });
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') close();
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); at = (at + (e.key === 'ArrowDown' ? 1 : -1) + found.length) % Math.max(1, found.length); list?.children[at]?.scrollIntoView({ block: 'nearest' }); }
    else if (e.key === 'Enter' && found[at]) { const c = found[at]!; close(); c.run(); }
    e.stopPropagation();
  }
  function close() { shell.palette = false; (back as HTMLElement | null)?.focus?.(); }
  const ready = (n: HTMLInputElement) => { back = document.activeElement; n.focus(); };
</script>

{#if shell.palette}
  <div class="veil" role="presentation" onpointerdown={close}></div>
  <div class="float box" role="dialog" aria-label="Find anything" data-testid="palette">
    <label><Search size={15} /><input placeholder="Find a command, a file, a picture or a node" aria-label="Find anything" bind:value={text} oninput={() => (at = 0)} onkeydown={key} use:ready spellcheck="false" /></label>
    <div class="list" bind:this={list} role="listbox" aria-label="Found">
      {#each found as c, i (c.id)}
        <button class="item" class:on={i === at} role="option" aria-selected={i === at} tabindex="-1" onpointerenter={() => (at = i)} onclick={() => { close(); c.run(); }}><span class="grow cut">{c.name}</span><span class="quiet">{c.group}</span>{#if c.keys}<span class="key">{c.keys}</span>{/if}</button>
      {:else}<p class="quiet none">Nothing is called that.</p>{/each}
    </div>
  </div>
{/if}

<style>
  .veil { position: fixed; inset: 0; z-index: 90; }
  .box { position: fixed; z-index: 91; top: 84px; left: 50%; translate: -50% 0; width: min(560px, 92vw); animation: in var(--m-menu) var(--ease-out); overflow: hidden; }
  label { display: flex; align-items: center; gap: 8px; padding: 0 14px; height: 42px; border-bottom: 1px solid var(--line); color: var(--text-3); }
  input { flex: 1; border: 0; outline: 0; background: none; font-size: var(--t-3); color: var(--text); user-select: text; }
  .list { max-height: 360px; overflow-y: auto; padding: 4px; }
  .none { padding: 14px; }
  @keyframes in { from { opacity: 0; translate: -50% -6px; } }
</style>
