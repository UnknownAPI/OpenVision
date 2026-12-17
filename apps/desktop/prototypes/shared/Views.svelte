<script lang="ts" module>
  import type { Component } from 'svelte';
  /** One subject of the panel. `news` is a number worth a look, such as files changed. */
  export type View = { id: string; name: string; icon: Component<{ size?: number; strokeWidth?: number }>; says: string; news?: number };
</script>
<script lang="ts">
  // Which subject the panel shows, for any number of them. The one shown has its
  // name, the others their sign; as many stand here as the panel is wide, the rest
  // are in one list, where each can be kept in the row or taken out of it.
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import Pin from '@lucide/svelte/icons/pin';
  import { tick } from 'svelte';
  let { views, side, wide, kept = $bindable(), onchoose }: { views: View[]; side: string; wide: number; kept: string[]; onchoose: (id: string) => void } = $props();
  const CELL = 32; // a sign and the space after it
  const NAMED = 134; // the margins and the one with its name
  const room = $derived(Math.max(1, Math.floor((wide - NAMED) / CELL)));
  const shown = $derived.by(() => {
    const row = kept.slice(0, room);
    // What is shown always stands in the row, in the last place when it has none of its own.
    const ids = row.includes(side) ? row : [...row.slice(0, room - 1), side];
    return ids.map((id) => views.find((v) => v.id === id)!);
  });
  const hidden = $derived(views.some((v) => v.news && !shown.includes(v)));
  let open = $state(false);
  let host: HTMLElement;
  let more: HTMLButtonElement;
  let list: HTMLElement | undefined = $state();
  const rows = () => [...(list?.querySelectorAll<HTMLElement>('[data-view]') ?? [])];
  async function toggle() {
    open = !open;
    if (!open) return;
    await tick();
    (rows().find((r) => r.dataset.view === side) ?? rows()[0])?.focus();
  }
  function shut() { open = false; more.focus(); }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.stopPropagation(); shut(); return; }
    const by = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
    if (!by) return;
    e.preventDefault();
    const all = rows();
    const at = all.findIndex((r) => r.parentElement!.contains(document.activeElement));
    all[(at + by + all.length) % all.length]?.focus();
  }
  const keep = (id: string) => (kept = kept.includes(id) ? kept.filter((k) => k !== id) : [...kept, id]);
</script>

<svelte:window onpointerdown={(e) => { if (open && !host.contains(e.target as Node)) open = false; }} />
<div class="views" bind:this={host}>
  <div class="row-of" role="group" aria-label="What the panel shows">
    {#each shown as v (v.id)}
      {@const Icon = v.icon}
      <button class="one" class:on={v.id === side} aria-pressed={v.id === side} aria-label={v.news ? `${v.name}, ${v.news}` : v.name} title={v.id === side ? undefined : v.name} onclick={() => onchoose(v.id)} data-testid="rail-{v.id}">
        <Icon size={15} strokeWidth={1.75} /><span class="cut">{v.name}</span>{#if v.news}<i class="news"></i>{/if}
      </button>
    {/each}
    <button class="one" bind:this={more} aria-label="All views" title="All views" aria-expanded={open} onclick={toggle} data-testid="rail-more"><Ellipsis size={15} />{#if hidden}<i class="news"></i>{/if}</button>
  </div>
  {#if open}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="float all" bind:this={list} onkeydown={key} data-testid="views">
      {#each views as v, i (v.id)}
        {@const Icon = v.icon}
        {@const held = kept.includes(v.id)}
        <div class="line" class:on={v.id === side}>
          <button class="name" data-view={v.id} onclick={() => { onchoose(v.id); shut(); }}>
            <Icon size={15} strokeWidth={1.75} /><span class="cut grow">{v.name}</span>{#if v.news}<b>{v.news}</b>{/if}{#if i < 9}<span class="key">Ctrl {i + 1}</span>{/if}
          </button>
          <button class="pin" class:held aria-pressed={held} aria-label="Keep {v.name} in the row" title={held ? 'Take out of the row' : 'Keep in the row'} onclick={() => keep(v.id)}><Pin size={13} /></button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .views { position: relative; margin: 0 12px 10px; flex: none; }
  .row-of { display: flex; gap: 2px; padding: 3px; border-radius: 11px; background: var(--field); }
  .one { position: relative; flex: 0 1000 30px; min-width: 22px; justify-content: center; height: 28px; display: flex; align-items: center; gap: 6px; padding: 0 7px; border-radius: var(--r-2); overflow: hidden; color: var(--text-2); transition: flex-grow var(--m-panel) var(--ease-out), background var(--m-press) var(--ease-out), color var(--m-press) var(--ease-out); }
  .one :global(svg) { flex: none; }
  .one span { opacity: 0; transition: opacity var(--m-press) var(--ease-out); }
  .one:hover, .one[aria-expanded='true'] { color: var(--text); background: var(--hover); }
  .one.on { flex: 1 1 auto; min-width: 0; justify-content: flex-start; background: var(--raised); color: var(--text); font-weight: 600; box-shadow: var(--shadow-1); }
  .one.on span { opacity: 1; }
  :global(.dark) .one.on { background: var(--active); box-shadow: none; }
  .news { position: absolute; left: 20px; top: 5px; width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
  .all { position: absolute; z-index: 30; left: 0; right: 0; top: 40px; padding: 5px; animation: in var(--m-menu) var(--ease-out); }
  .line { display: flex; align-items: center; border-radius: var(--r-2); } .line:hover, .line:focus-within { background: var(--hover); } .line.on { background: var(--chosen); }
  .name { flex: 1; min-width: 0; display: flex; align-items: center; gap: 9px; height: 32px; padding: 0 6px 0 9px; border-radius: var(--r-2); text-align: left; } .name :global(svg) { flex: none; color: var(--text-2); }
  .name b { color: var(--accent); font-weight: 600; }
  .pin { display: flex; padding: 8px; border-radius: var(--r-2); color: var(--text-3); opacity: 0; } .line:hover .pin, .line:focus-within .pin, .pin.held { opacity: 1; } .pin:hover { color: var(--text); }
  .pin.held { color: var(--accent); } .pin.held :global(svg) { fill: currentColor; }
  @keyframes in { from { opacity: 0; translate: 0 -5px; } }
</style>
