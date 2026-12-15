<script lang="ts">
  // The arrangements of the window: taken with a click, and the one it has now
  // kept under a name.
  import Pencil from '@lucide/svelte/icons/pencil';
  import Trash from '@lucide/svelte/icons/trash-2';
  import { onMount } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { GIVEN } from './arrangements.svelte';
  import type { ShellModel } from './shell.svelte';

  let { shell }: { shell: ShellModel } = $props();
  const all = $derived(shell.arrangements);
  let name = $state('');
  let renamed = $state<string | null>(null);
  let to = $state('');
  let box: HTMLElement;
  const there = $derived(all.names.includes(name.trim()));
  const wrong = $derived(name.trim() === '' ? null : all.wrong(name));
  const before = document.activeElement as HTMLElement | null;

  onMount(() => box.querySelector<HTMLElement>('[data-take]')?.focus());
  function close() {
    shell.arranging = false;
    before?.focus?.({ preventScroll: true });
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      if (renamed !== null) renamed = null;
      else close();
    } else if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && !(event.target instanceof HTMLInputElement)) {
      const rows = [...box.querySelectorAll<HTMLElement>('[data-take]')];
      const at = rows.indexOf(document.activeElement as HTMLElement);
      rows[(at + (event.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length]?.focus();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }
  const focused = (node: HTMLInputElement) => node.select();
</script>

<div class="fixed inset-0 z-50" role="presentation" onpointerdown={close}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="ov-float box" role="dialog" aria-label="Window layouts" tabindex="-1" bind:this={box} onkeydown={key} data-testid="arrangements">
  <h2 class="px-2 pt-1 pb-1.5 font-semibold">Layouts</h2>
  {#each GIVEN as { name, what } (name)}
    <button class="take" data-take onclick={() => all.take(name)} data-testid="arrangement-{name}"><span class="w-28 shrink-0 truncate text-left">{name}</span><span class="truncate text-2xs text-muted-foreground">{what}</span></button>
  {/each}
  {#if all.names.length > 0}<h3 class="px-2 pt-3 pb-1 text-2xs text-muted-foreground">Custom</h3>{/if}
  {#each all.names as own (own)}
    <div class="line">
      {#if renamed === own}
        <form
          class="flex flex-1 items-center gap-1.5 py-0.5 pl-1"
          onsubmit={(event) => {
            event.preventDefault();
            if (all.rename(own, to)) renamed = null;
          }}
        >
          <input class="field" aria-label="New name of {own}" bind:value={to} use:focused data-testid="arrangement-to" />
          <Button size="xs" type="submit" disabled={all.wrong(to, own) !== null} title={all.wrong(to, own) ?? undefined}>Rename</Button>
        </form>
      {:else}
        <button class="take min-w-0 flex-1" data-take onclick={() => all.take(own)} data-testid="arrangement-{own}"><span class="truncate">{own}</span></button>
        <button class="act" title="Rename" aria-label="Rename {own}" onclick={() => ([renamed, to] = [own, own])} data-testid="arrangement-rename-{own}"><Pencil size={13} /></button>
        <button class="act" title="Remove" aria-label="Remove {own}" onclick={() => all.remove(own)} data-testid="arrangement-remove-{own}"><Trash size={13} /></button>
      {/if}
    </div>
  {/each}
  <form
    class="flex items-center gap-1.5 px-1 pt-3 pb-1"
    onsubmit={(event) => {
      event.preventDefault();
      if (all.save(name)) name = '';
    }}
  >
    <input class="field" placeholder="Save current layout as…" aria-label="Name of the current layout" maxlength="60" bind:value={name} data-testid="arrangement-name" />
    <Button size="xs" type="submit" disabled={name.trim() === '' || wrong !== null} data-testid="arrangement-save">{there ? 'Replace' : 'Keep'}</Button>
  </form>
  {#if wrong}<p class="px-2 text-2xs text-warning" role="status">{wrong}</p>{/if}
  {#if all.before}<button class="take text-muted-foreground" onclick={() => all.back()} data-testid="arrangement-back">Restore previous arrangement</button>{/if}
</div>

<style>
  .box {
    position: fixed;
    z-index: 51;
    top: 84px;
    left: 50%;
    width: min(400px, calc(100vw - 32px));
    max-height: calc(100vh - 110px);
    margin-left: max(-200px, calc(-50vw + 16px));
    padding: 6px;
    overflow-y: auto;
    font-size: var(--text-xs);
    outline: none;
    transition:
      opacity var(--motion-menu) var(--ease),
      translate var(--motion-menu) var(--ease);
  }
  .take {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: calc(var(--spacing) * 7.5);
    padding: 0 8px;
    border-radius: var(--radius-md);
  }
  .line {
    display: flex;
    align-items: center;
    border-radius: var(--radius-md);
  }
  .take:hover,
  .take:focus-visible {
    background: var(--accent);
    outline: none;
  }
  .act {
    display: flex;
    padding: 8px;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .act:hover {
    color: var(--foreground);
    background: var(--accent);
  }
  .field {
    min-width: 0;
    flex: 1;
    height: calc(var(--spacing) * 7);
    padding: 0 8px;
    border-radius: var(--radius-md);
    background: var(--field);
  }
  .take:active,
  .act:active {
    background: var(--pressed);
  }
  @starting-style {
    .box {
      opacity: 0;
      translate: 0 -6px;
    }
  }
</style>
