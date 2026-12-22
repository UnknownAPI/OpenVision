<script lang="ts">
  // Any setting of the dataset, found by a word in its name, in a field or in
  // one of its choices, and opened where it lives. In the application this is
  // the command palette that exists; here it stands for it.
  import { tick } from 'svelte';
  import { opts } from './opt.svelte';
  let text = $state('');
  let at = $state(0);
  let field: HTMLInputElement | undefined = $state();
  const found = $derived(opts.find(text));
  $effect(() => { if (opts.finding) { text = ''; at = 0; void tick().then(() => field?.focus()); } });
  function key(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (found.length) at = (at + (e.key === 'ArrowDown' ? 1 : found.length - 1)) % found.length; }
    else if (e.key === 'Enter') { e.preventDefault(); const hit = found[at]; if (hit) opts.go(hit.o.id); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); opts.finding = false; }
  }
</script>

{#if opts.finding}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="veil" onclick={() => (opts.finding = false)}></div>
  <div class="float find" role="dialog" aria-label="Find a setting">
    <input bind:this={field} bind:value={text} placeholder="Find a setting: a name, a field, a choice" aria-label="Find a setting" spellcheck="false" data-testid="find" oninput={() => (at = 0)} onkeydown={key} />
    {#each found as hit, i (hit.o.id)}
      <button class="hit" class:at={i === at} data-testid="hit-{hit.o.id}" onpointerenter={() => (at = i)} onclick={() => opts.go(hit.o.id)}>
        <span class="cut"><b>{hit.o.name}</b>{#if hit.by}<span class="quiet by">has “{hit.by}”</span>{/if}</span>
        <span class="quiet cut where">{hit.where}</span>
      </button>
    {:else}
      <p class="quiet">{text.trim() ? 'No setting has that word.' : 'Sixty-nine settings in five tabs. Type a word: seed, IoU, kappa, export, duplicate…'}</p>
    {/each}
  </div>
{/if}

<style>
  .veil { position: absolute; inset: 0; z-index: 7; }
  .find { position: absolute; left: 50%; top: 52px; translate: -50% 0; z-index: 8; width: min(620px, calc(100% - 32px)); padding: 6px; display: grid; gap: 2px; }
  input { height: 36px; padding: 0 12px; border: 0; outline: none; background: none; font: inherit; font-size: var(--t-3); color: var(--text); }
  .hit { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 14px; align-items: center; height: 32px; padding: 0 12px; border-radius: var(--r-2); text-align: left; }
  .hit.at { background: var(--hover); } .by { margin-left: 10px; } .where { max-width: 280px; font-size: var(--t-1); }
  p { padding: 6px 12px 10px; }
</style>
