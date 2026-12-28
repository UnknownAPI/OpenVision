<script lang="ts">
  // One of several: beside each other while they are few and short, else a
  // list that opens. Never the browser's own control.
  let { options, value, label, onpick, add = '' }: { options: string[]; value: string; label: string; onpick: (v: string) => void; /** Shown in place of a value: the list then adds, and keeps none chosen. */ add?: string } = $props();
  const few = $derived(!add && options.length <= 4 && options.join('').length <= 46);
  let open = $state(false);
  let at = $state(0);
  let root: HTMLElement | undefined = $state();
  function toggle() { open = !open; at = Math.max(0, options.indexOf(value)); }
  function choose(o: string) { open = false; onpick(o); }
  function key(e: KeyboardEvent) {
    if (!open) { if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); toggle(); } return; }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); at = (at + (e.key === 'ArrowDown' ? 1 : options.length - 1)) % options.length; }
    else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); const o = options[at]; if (o !== undefined) choose(o); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); open = false; }
  }
  $effect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => { if (!root?.contains(e.target as Node)) open = false; };
    addEventListener('pointerdown', away, true);
    return () => removeEventListener('pointerdown', away, true);
  });
</script>

{#if !options.length}
  <span class="quiet none">Nothing to choose from yet</span>
{:else if few}
  <div class="pick" role="radiogroup" aria-label={label}>{#each options as o (o)}<button role="radio" aria-checked={o === value} class:on={o === value} onclick={() => onpick(o)}>{o}</button>{/each}</div>
{:else}
  <div class="menu" bind:this={root}>
    <button class="val" class:add={!!add} aria-haspopup="listbox" aria-expanded={open} aria-label={label} onclick={toggle} onkeydown={key}>
      <span class="cut">{add || value}</span><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6" /></svg>
    </button>
    {#if open}
      <div class="float list" role="listbox" aria-label={label}>
        {#each options as o, i (o)}<button role="option" aria-selected={o === value} class:at={i === at} onpointerenter={() => (at = i)} onclick={() => choose(o)}><span class="tick">{!add && o === value ? '✓' : ''}</span>{o}</button>{/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .pick { display: inline-flex; max-width: 100%; } .pick > button { flex: none; white-space: nowrap; }
  .none { line-height: 28px; }
  .menu { position: relative; display: inline-block; max-width: 100%; }
  .val { display: inline-flex; align-items: center; gap: 8px; max-width: 100%; height: 28px; padding: 0 8px 0 10px; border-radius: var(--r-2); background: var(--field); text-align: left; }
  .val:hover { background: var(--hover); } .val.add { color: var(--text-2); } .val svg { width: 13px; height: 13px; flex: none; stroke-width: 2; color: var(--text-3); }
  .list { position: absolute; left: 0; top: 32px; z-index: 6; min-width: 100%; max-height: 268px; overflow-y: auto; padding: 4px; display: grid; }
  .list button { display: flex; align-items: center; height: 28px; padding: 0 12px 0 4px; border-radius: var(--r-1); text-align: left; white-space: nowrap; }
  .list button.at { background: var(--hover); } .tick { width: 20px; flex: none; text-align: center; color: var(--accent); }
</style>
