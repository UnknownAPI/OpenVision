<script lang="ts" module>
  import type { Component } from 'svelte';
  import type { Action } from 'svelte/action';

  /** One of the places or views a switcher goes to. */
  export interface SwitchItem {
    id: string;
    name: string;
    icon: Component<{ size?: number; strokeWidth?: number; class?: string }>;
    /** One line: what one does there. */
    hint?: string;
    /** Items of one group stand together under its name. */
    group?: string;
    /** How many there are of what it shows; nothing when unknown. */
    count?: number | null;
    /** The keys that go there, as the person set them. */
    keys?: string;
    testid?: string;
    /** What something carried in the hand would be put into here (see `takes`). */
    place?: unknown;
  }
</script>

<script lang="ts">
  // Where one is, and every other place one can go, in one button. It stands in the
  // same place whatever is shown: what it names changes, not where it is. The list
  // opens below it, grouped, with what each one is for and its keys; the arrows go
  // through it, a letter goes to the first item it begins, Enter goes there.
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import Check from '@lucide/svelte/icons/check';
  import { tick } from 'svelte';
  import { Popup } from '$lib/components/ui/popup';

  let {
    items,
    value,
    onchoose,
    label,
    testid,
    class: more = '',
    wide = 300,
    takes = (() => {}) as Action<HTMLElement, any>,
    offer = false,
  }: {
    items: SwitchItem[];
    value: string;
    onchoose: (id: string) => void;
    /** What it switches, for those who do not see it: "Place", "Panel view". */
    label: string;
    testid?: string;
    class?: string;
    /** Width of the list. */
    wide?: number;
    /** Marks an item as a place for what is carried in the hand, with its `place`. */
    takes?: Action<HTMLElement, any>;
    /** Opens the list without taking the focus, while one of its items is a place for what is in the hand. */
    offer?: boolean;
  } = $props();

  let open = $state(false);
  // Opened for the hand: closed again when the hand no longer holds something for it.
  let offered = false;
  $effect(() => {
    if (offer && !open) (open = true), (offered = true);
    else if (!offer && offered) (open = false), (offered = false);
  });
  let button = $state<HTMLButtonElement>();
  let list = $state<HTMLElement>();
  const current = $derived(items.find((i) => i.id === value) ?? items[0]);
  const groups = $derived.by(() => {
    const out: { name: string; items: SwitchItem[] }[] = [];
    for (const item of items) {
      const name = item.group ?? '';
      const last = out[out.length - 1];
      if (last && last.name === name) last.items.push(item);
      else out.push({ name, items: [item] });
    }
    return out;
  });

  async function toggle() {
    offered = false;
    open = !open;
    if (!open) return;
    await tick();
    list?.querySelector<HTMLElement>(`[data-item="${CSS.escape(value)}"]`)?.focus();
  }
  function choose(id: string) {
    open = false;
    button?.focus();
    if (id !== value) onchoose(id);
  }
  function key(event: KeyboardEvent) {
    if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey) return;
    const all = [...(list?.querySelectorAll<HTMLElement>('[data-item]') ?? [])];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const letter = event.key.toLowerCase();
    const next = [...all.slice(at + 1), ...all.slice(0, at + 1)].find((row) => row.dataset.name?.toLowerCase().startsWith(letter));
    if (next) (event.preventDefault(), next.focus());
  }
</script>

<button
  bind:this={button}
  type="button"
  class="switch {more}"
  aria-haspopup="menu"
  aria-expanded={open}
  aria-label="{label}: {current?.name ?? ''}"
  title="{label}: {current?.name ?? ''}"
  data-testid={testid}
  data-value={value}
  onclick={toggle}
  onkeydown={(event) => (event.key === 'ArrowDown' || event.key === 'ArrowUp') && !open && (event.preventDefault(), void toggle())}
>
  {#if current}{@const Icon = current.icon}<Icon size={15} strokeWidth={1.75} class="shrink-0" />{/if}
  <span class="min-w-0 flex-1 truncate text-left">{current?.name ?? ''}</span>
  <ChevronDown size={13} class="shrink-0 text-muted-foreground transition-transform {open ? 'rotate-180' : ''}" />
</button>

<Popup anchor={button} {open} opener={testid} role="menu" label={label} class="ov-menu p-1.5" onclose={() => (open = false)} onkeydown={key}>
  <div bind:this={list} style:width="{wide}px" class="flex flex-col" data-testid={testid ? `${testid}-list` : undefined}>
    {#each groups as group, g (g)}
      {#if group.name}<div class="px-2 pt-2 pb-1 text-2xs font-medium text-muted-foreground" class:pt-1={g === 0}>{group.name}</div>{/if}
      {#each group.items as item (item.id)}
        {@const Icon = item.icon}
        <button
          type="button"
          role="menuitemradio"
          aria-checked={item.id === value}
          class="row ov-place"
          class:on={item.id === value}
          data-item={item.id}
          data-name={item.name}
          data-testid={item.testid}
          use:takes={item.place ?? null}
          onclick={() => choose(item.id)}
        >
          <span class="sign"><Icon size={15} strokeWidth={1.75} /></span>
          <span class="min-w-0 flex-1">
            <span class="flex items-center gap-1.5">
              <span class="truncate font-medium">{item.name}</span>
              {#if item.count !== undefined && item.count !== null}<span class="count">{item.count}</span>{/if}
            </span>
            {#if item.hint}<span class="block truncate text-2xs text-muted-foreground">{item.hint}</span>{/if}
          </span>
          {#if item.keys}<span class="ov-key shrink-0">{item.keys}</span>{/if}
          <Check size={14} class="shrink-0 {item.id === value ? 'text-primary' : 'invisible'}" />
        </button>
      {/each}
    {/each}
  </div>
</Popup>

<style>
  .switch {
    display: flex;
    height: calc(var(--spacing) * 8);
    min-width: 0;
    align-items: center;
    gap: calc(var(--spacing) * 2);
    border-radius: 10px;
    padding: 0 calc(var(--spacing) * 2.5);
    font-size: var(--text-sm);
    font-weight: 600;
  }
  .switch:hover,
  .switch[aria-expanded='true'] {
    background: var(--accent);
  }
  .switch:active {
    background: var(--pressed);
  }
  .switch:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 1px;
  }
  .row {
    display: flex;
    width: 100%;
    align-items: center;
    gap: calc(var(--spacing) * 2.5);
    padding: calc(var(--spacing) * 1.5) calc(var(--spacing) * 2);
    font-size: var(--text-sm);
    text-align: left;
  }
  .row:hover {
    background: var(--accent);
  }
  .row.on {
    background: var(--chosen);
  }
  .row:active {
    background: var(--pressed);
  }
  .sign {
    display: flex;
    height: calc(var(--spacing) * 7);
    width: calc(var(--spacing) * 7);
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    background: var(--field);
    color: var(--muted-foreground);
  }
  .row.on .sign {
    color: var(--primary);
  }
  .count {
    border-radius: 999px;
    background: var(--field);
    padding: 0 calc(var(--spacing) * 1.5);
    font-size: var(--text-2xs);
    font-variant-numeric: tabular-nums;
    color: var(--muted-foreground);
  }
</style>
