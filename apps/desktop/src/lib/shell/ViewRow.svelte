<script lang="ts">
  // Which subject the panel shows, for any number of them. The one shown has its
  // name, the others their sign; as many stand here as the panel is wide, the rest
  // are in one list, where each can be kept in the row or taken out of it.
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import Pin from '@lucide/svelte/icons/pin';
  import { tick } from 'svelte';
  import { allCommands, shownKeys } from './commands';
  import type { ShellModel } from './shell.svelte';
  import { rowOf, type View } from './views';

  let { shell, views }: { shell: ShellModel; views: View[] } = $props();

  const CELL = 32; // a sign and the space after it
  const NAMED = 102; // the margins and the one with its name
  let wide = $state(0);
  const side = $derived(shell.side ?? shell.lastSide);
  const shown = $derived(
    rowOf(shell.kept.filter((id) => views.some((v) => v.id === id)), side, wide === 0 ? views.length : Math.floor((wide - NAMED) / CELL)).flatMap((id) => views.find((v) => v.id === id) ?? []),
  );

  const keysOfView = (id: string) => {
    const command = allCommands().find((c) => c.id === `view.side.${id}`);
    return command ? shownKeys(shell, command) : '';
  };

  let open = $state(false);
  let host: HTMLElement;
  let more: HTMLButtonElement;
  let list: HTMLElement | undefined = $state();
  const rows = () => [...(list?.querySelectorAll<HTMLElement>('[data-view]') ?? [])];

  async function toggle() {
    open = !open;
    if (!open) return;
    await tick();
    (rows().find((row) => row.dataset.view === side) ?? rows()[0])?.focus();
  }
  function shut() {
    open = false;
    more.focus();
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      shut();
      return;
    }
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (by === 0) return;
    event.preventDefault();
    const all = rows();
    const at = all.findIndex((row) => row.parentElement?.contains(document.activeElement));
    all[(at + by + all.length) % all.length]?.focus();
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    if (open && !host.contains(event.target as Node)) open = false;
  }}
/>

<div class="relative mx-3 mb-1 shrink-0" bind:this={host}>
  <div class="flex gap-0.5 rounded-[11px] bg-field p-[3px]" role="group" aria-label="What the panel shows" bind:clientWidth={wide}>
    {#each shown as view (view.id)}
      {@const Icon = view.icon}
      <button class="one" class:on={view.id === side} aria-pressed={view.id === side} aria-label={view.name} title={view.id === side ? undefined : view.name} onclick={() => shell.show(view.id)} data-testid="view-{view.id}">
        <Icon size={15} strokeWidth={1.75} /><span class="truncate">{view.name}</span>
      </button>
    {/each}
    <button class="one" bind:this={more} aria-label="All views" title="All views" aria-expanded={open} onclick={toggle} data-testid="views-all"><Ellipsis size={15} /></button>
  </div>
  {#if open}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="ov-float all" bind:this={list} onkeydown={key} data-testid="views-list">
      {#each views as view (view.id)}
        {@const Icon = view.icon}
        {@const held = shell.kept.includes(view.id)}
        {@const keys = keysOfView(view.id)}
        <div class="line" class:on={view.id === side}>
          <button
            class="name"
            data-view={view.id}
            onclick={() => {
              shell.show(view.id);
              shut();
            }}
          >
            <Icon size={15} strokeWidth={1.75} /><span class="min-w-0 flex-1 truncate">{view.name}</span>{#if keys}<span class="ov-key">{keys}</span>{/if}
          </button>
          <button class="pin" class:held aria-pressed={held} aria-label="Keep {view.name} in the row" title={held ? 'Take out of the row' : 'Keep in the row'} onclick={() => shell.keep(view.id)}><Pin size={13} /></button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .one {
    /* In a font that is wider the signs give way, and the name stays whole. */
    flex: 0 1000 30px;
    min-width: 22px;
    justify-content: center;
    height: calc(var(--spacing) * 7);
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 7px;
    border-radius: var(--radius-md);
    overflow: hidden;
    color: var(--muted-foreground);
    transition: flex-grow var(--motion-panel) var(--ease), background var(--motion-press) var(--ease), color var(--motion-press) var(--ease);
  }
  .one :global(svg) {
    flex: none;
  }
  .one span {
    opacity: 0;
    transition: opacity var(--motion-press) var(--ease);
  }
  .one:hover,
  .one[aria-expanded='true'] {
    color: var(--foreground);
    background: var(--accent);
  }
  .one.on {
    flex: 1 1 auto;
    min-width: 0;
    justify-content: flex-start;
    background: var(--panel);
    color: var(--foreground);
    font-weight: 600;
    box-shadow: var(--shadow-small);
  }
  .one.on span {
    opacity: 1;
  }
  :global(.dark) .one.on {
    background: var(--secondary);
    box-shadow: none;
  }
  .all {
    position: absolute;
    z-index: 30;
    left: 0;
    right: 0;
    top: 40px;
    padding: 5px;
    animation: in var(--motion-menu) var(--ease);
  }
  .line {
    display: flex;
    align-items: center;
    border-radius: var(--radius-md);
  }
  .line:hover,
  .line:focus-within {
    background: var(--accent);
  }
  .line.on {
    background: var(--chosen);
  }
  .name {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    height: calc(var(--spacing) * 8);
    padding: 0 6px 0 9px;
    text-align: left;
  }
  .pin {
    display: flex;
    padding: 8px;
    color: var(--muted-foreground);
    opacity: 0;
  }
  .line:hover .pin,
  .line:focus-within .pin,
  .pin.held {
    opacity: 1;
  }
  .pin.held {
    color: var(--primary);
  }
  .pin.held :global(svg) {
    fill: currentColor;
  }
  @keyframes in {
    from {
      opacity: 0;
      translate: 0 -5px;
    }
  }
</style>
