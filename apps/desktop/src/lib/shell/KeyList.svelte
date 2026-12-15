<script lang="ts">
  // The keys of every command: found by name or by pressing them, and changed
  // by pressing others.
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import { onMount } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import type { Command } from '$lib/extensibility/registry';
  import { allCommands } from './commands';
  import { keysOf, shown, unfinished, unfit } from './keys.svelte';
  import type { Workbench } from './workbench.svelte';

  let { bench }: { bench: Workbench } = $props();
  const keys = $derived(bench.shell.keys);
  const all = $derived(allCommands(bench));
  let query = $state('');
  /** The command that waits for its keys, and what was pressed for it. */
  let waits = $state.raw<Command | null>(null);
  let pressed = $state<string | null>(null);
  const wrong = $derived(waits && pressed ? unfit(pressed, waits.typing === true) : null);
  const holder = $derived(waits && pressed ? keys.holder(pressed, all, waits) : null);
  const groups = $derived.by(() => {
    const wanted = query.trim().toLowerCase();
    const fits = (c: Command) => wanted === '' || `${c.name} ${c.group} ${c.also ?? ''} ${keys.of(c).map(shown).join(' ')} ${keys.of(c).join(' ')}`.toLowerCase().includes(wanted);
    const found = new Map<string, Command[]>();
    for (const c of all) if (fits(c)) found.set(c.group, [...(found.get(c.group) ?? []), c]);
    return [...found];
  });
  let field: HTMLInputElement;
  let box: HTMLElement;
  const before = document.activeElement as HTMLElement | null;
  onMount(() => field.focus());

  function close() {
    bench.shell.keyList = false;
    before?.focus?.({ preventScroll: true });
  }
  function wait(command: Command | null) {
    const was = waits;
    [waits, pressed] = [command, null];
    if (command === null && was) queueMicrotask(() => box.querySelector<HTMLElement>(`[data-command="${CSS.escape(was.id)}"]`)?.focus());
  }
  function take() {
    if (!waits || !pressed || wrong) return;
    keys.set(waits, [pressed], all);
    wait(null);
  }
  function key(event: KeyboardEvent) {
    // Nothing pressed in here is a command.
    event.stopPropagation();
    if (waits === null) {
      if (event.key === 'Escape') (event.preventDefault(), close());
      return;
    }
    const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
    // The buttons beside the keys can be reached and pressed.
    if (plain && (event.key === 'Tab' || (event.key === 'Enter' && event.target instanceof HTMLButtonElement && event.target.dataset.command === undefined))) return;
    event.preventDefault();
    if (plain && event.key === 'Escape') return wait(null);
    if (plain && event.key === 'Enter' && pressed) return take();
    if (!unfinished(event)) pressed = keysOf(event);
  }
</script>

<div class="fixed inset-0 z-50" role="presentation" onpointerdown={close}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="ov-float box" role="dialog" aria-label="Keyboard shortcuts" tabindex="-1" bind:this={box} onkeydowncapture={key} data-testid="keys">
  <header class="flex items-center gap-2 px-3 pt-3 pb-2">
    <h2 class="text-sm font-semibold">Keyboard shortcuts</h2>
    <input class="h-7 min-w-0 flex-1 rounded-md bg-field px-2" placeholder="Search by command or shortcut" aria-label="Find a command" bind:this={field} bind:value={query} onfocus={() => wait(null)} data-testid="keys-query" />
    {#if keys.any}<Button size="xs" variant="outline" onclick={() => keys.usualForAll()} data-testid="keys-usual">Reset all</Button>{/if}
  </header>
  <div class="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
    {#each groups as [group, commands] (group)}
      <h3 class="px-2 pt-2 pb-1 text-2xs text-muted-foreground">{group}</h3>
      {#each commands as command (command.id)}
        <div class="line" class:on={waits?.id === command.id} data-testid="keys-{command.id}">
          <span class="min-w-0 flex-1 truncate">{command.name}</span>
          {#if keys.changed(command)}
            <button class="again" title="Default: {command.keys?.map(shown).join(' or ') || 'none'}" aria-label="Reset the shortcut of {command.name}" onclick={() => keys.usual(command, all)}><RotateCcw size={12} /></button>
          {/if}
          <button class="has" class:none={keys.of(command).length === 0} data-command={command.id} aria-label="Change the shortcut of {command.name}" onclick={() => wait(command)}>
            {#if waits?.id === command.id}{pressed ? shown(pressed) : 'Press the keys…'}{:else}{keys.of(command).map(shown).join('  ·  ') || 'Assign'}{/if}
          </button>
        </div>
        {#if waits?.id === command.id}
          <div class="flex flex-wrap items-center gap-1.5 px-2 pb-2 text-2xs" role="status" data-testid="keys-answer">
            <span class="min-w-40 flex-1 {wrong || holder ? 'text-warning' : 'text-muted-foreground'}">
              {#if wrong}{wrong}{:else if holder}{shown(pressed!)} is “{holder.name}”, which would have {keys.of(holder).length > 1 ? 'Its other shortcut is kept' : 'No shortcut'}.{:else if pressed}Nothing else has it.{:else}Escape leaves it as it was.{/if}
            </span>
            {#if pressed && !wrong}<Button size="xs" onclick={take} data-testid="keys-take">{holder ? 'Reassign' : 'Use it'}</Button>{/if}
            {#if keys.of(command).length > 0}<Button size="xs" variant="outline" onclick={() => (keys.set(command, [], all), wait(null))} data-testid="keys-none">Remove shortcut</Button>{/if}
          </div>
        {/if}
      {/each}
    {:else}
      <p class="px-2 py-3 text-muted-foreground">No matches.</p>
    {/each}
    <p class="px-2 pt-3 text-2xs text-muted-foreground">Delete, Escape, the arrow keys and the image tool shortcuts depend on the active editor and cannot be changed.</p>
  </div>
</div>

<style>
  .box {
    position: fixed;
    z-index: 51;
    top: 84px;
    left: 50%;
    display: flex;
    flex-direction: column;
    width: min(520px, calc(100vw - 32px));
    max-height: min(640px, calc(100vh - 110px));
    margin-left: max(-260px, calc(-50vw + 16px));
    font-size: var(--text-xs);
    outline: none;
    transition:
      opacity var(--motion-menu) var(--ease),
      translate var(--motion-menu) var(--ease);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: calc(var(--spacing) * 7.5);
    padding: 0 4px 0 8px;
    border-radius: var(--radius-md);
  }
  .line:hover {
    background: var(--accent);
  }
  .line.on {
    background: var(--chosen);
  }
  .has {
    min-width: 76px;
    height: calc(var(--spacing) * 5.5);
    padding: 0 8px;
    border-radius: var(--radius-md);
    background: var(--field);
    font-size: var(--text-2xs);
    white-space: pre;
  }
  .none {
    color: var(--muted-foreground);
  }
  .again {
    padding: 5px;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .again:hover {
    color: var(--foreground);
  }
  .has:hover {
    background: var(--accent);
  }
  .has:active,
  .again:active {
    background: var(--pressed);
  }
  @starting-style {
    .box {
      opacity: 0;
      translate: 0 -6px;
    }
  }
</style>
