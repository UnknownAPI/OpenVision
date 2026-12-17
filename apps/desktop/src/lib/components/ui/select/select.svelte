<script lang="ts">
  // One of several. Below what is seen is a real `select` with its `option`s:
  // its label, its value, its place in the order of the keys and what a reader
  // says of it are those of the platform. What is opened is ours: the list of
  // the browser is never shown.
  //
  // An `option` may say more: `title` explains it, `data-detail` stands at its
  // right, `data-color` is shown before it.
  import { tick, type Snippet } from 'svelte';
  import type { HTMLSelectAttributes } from 'svelte/elements';
  import Check from '@lucide/svelte/icons/check';
  import Search from '@lucide/svelte/icons/search';
  import { Popup } from '../popup';

  let {
    value = $bindable(),
    ref = $bindable(),
    bare = false,
    children,
    class: more = '',
    ...rest
  }: Omit<HTMLSelectAttributes, 'children'> & {
    ref?: HTMLSelectElement;
    /** Only the list: what is pressed is drawn by whoever uses it. */
    bare?: boolean;
    children: Snippet;
  } = $props();

  /** From this many on one can search. */
  const MANY = 10;

  interface Offer {
    index: number;
    text: string;
    group: string | null;
    disabled: boolean;
    title: string;
    detail: string;
    color: string | null;
  }
  let offers = $state.raw<Offer[] | null>(null);
  let wanted = $state('');
  let at = $state(-1);
  let list = $state<HTMLElement>();
  let count = $state(2);
  const id = $props.id();

  const shown = $derived.by(() => {
    const words = wanted.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return (offers ?? []).filter((o) => words.every((w) => `${o.text} ${o.group ?? ''} ${o.detail}`.toLowerCase().includes(w)));
  });
  const searching = $derived((offers?.length ?? 0) >= MANY);

  // With a single one there is nothing to choose: it is said, not offered.
  $effect(() => {
    const select = ref!;
    const look = () => (count = select.options.length);
    look();
    const seen = new MutationObserver(look);
    seen.observe(select, { childList: true, subtree: true });
    return () => seen.disconnect();
  });

  async function open(): Promise<void> {
    const select = ref!;
    if (select.matches(':disabled') || count < 2) return;
    wanted = '';
    offers = [...select.options].flatMap((o, index) =>
      o.hidden ? [] : [{ index, text: o.textContent.trim(), group: o.parentElement instanceof HTMLOptGroupElement ? o.parentElement.label : null, disabled: o.disabled, title: o.title, detail: o.dataset.detail ?? '', color: o.dataset.color ?? null }],
    );
    at = Math.max(0, offers.findIndex((o) => o.index === select.selectedIndex));
    await tick();
    if (offers === null) return;
    (list?.parentElement?.querySelector('input') ?? list)?.focus({ preventScroll: true });
    reveal();
  }
  const reveal = () => list?.querySelector(`[data-at="${at}"]`)?.scrollIntoView?.({ block: 'nearest' });

  function close(): void {
    offers = null;
    ref?.focus({ preventScroll: true });
  }
  function choose(offer: Offer | undefined): void {
    if (!offer || offer.disabled) return;
    const select = ref!;
    const other = select.selectedIndex !== offer.index;
    close();
    if (!other) return;
    select.selectedIndex = offer.index;
    select.dispatchEvent(new Event('input', { bubbles: true }));
    select.dispatchEvent(new Event('change', { bubbles: true }));
  }

  function step(by: number): void {
    for (let i = at + by; i >= 0 && i < shown.length; i += by)
      if (!shown[i]!.disabled) {
        at = i;
        void tick().then(reveal);
        return;
      }
  }
  let typed = '';
  let late: ReturnType<typeof setTimeout> | undefined;
  /** The first one that begins with what is typed, from where one is. */
  function find(letter: string): void {
    clearTimeout(late);
    late = setTimeout(() => (typed = ''), 600);
    typed += letter.toLowerCase();
    const from = typed.length > 1 ? at : at + 1;
    const round = [...shown.keys()].map((i) => (i + from) % shown.length);
    const found = round.find((i) => !shown[i]!.disabled && shown[i]!.text.toLowerCase().startsWith(typed));
    if (found === undefined) return;
    at = found;
    void tick().then(reveal);
  }

  function inList(event: KeyboardEvent): void {
    const by = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[event.key];
    if (by !== undefined) {
      if (Math.abs(by) > 1) at = Math.max(-1, Math.min(shown.length, at + by - Math.sign(by)));
      step(Math.sign(by));
    } else if ((event.key === 'Home' || event.key === 'End') && !searching) {
      at = event.key === 'Home' ? -1 : shown.length;
      step(event.key === 'Home' ? 1 : -1);
    } else if (event.key === 'Tab') {
      // Takes it and goes on to what comes next.
      choose(shown[at]);
      return;
    } else if (event.key === 'Enter' || (event.key === ' ' && !searching)) choose(shown[at]);
    else if (event.key.length === 1 && !searching && !event.ctrlKey && !event.metaKey && !event.altKey) find(event.key);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  /** On the closed one: what would open the browser's list opens this one. */
  function closed(event: KeyboardEvent): void {
    rest.onkeydown?.(event as never);
    const opens = event.key === ' ' || event.key === 'Enter' || event.key === 'F4' || event.key === 'ArrowDown' || event.key === 'ArrowUp';
    if (!opens || event.defaultPrevented) return;
    event.preventDefault();
    event.stopPropagation();
    void open();
  }
</script>

<select
  {...rest}
  class="{bare ? '' : 'ov-field ov-choice'} {more}"
  bind:value
  bind:this={ref}
  data-single={count === 1 || undefined}
  data-open={offers !== null || undefined}
  onmousedown={(event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    if (offers) close();
    else void open();
  }}
  onkeydown={closed}>{@render children()}</select
>
{#if offers && ref}
  <!-- Pressing in it is nothing for the label around it. -->
  <Popup anchor={ref} fit role="presentation" onclose={(why) => (why === 'escape' ? close() : (offers = null))} class="ov-options" testid="options">
    {#if searching}
      <label class="ov-search">
        <Search class="size-3.5 shrink-0" />
        <input bind:value={wanted} oninput={() => (at = shown.findIndex((o) => !o.disabled))} onkeydown={inList} placeholder="Search" aria-label="Search" role="combobox" aria-expanded="true" aria-controls="{id}-list" aria-activedescendant={shown[at] ? `${id}-${at}` : undefined} autocomplete="off" spellcheck="false" />
      </label>
    {/if}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="ov-list" id="{id}-list" role="listbox" tabindex={searching ? undefined : -1} aria-label={rest['aria-label'] ?? 'Options'} aria-activedescendant={shown[at] ? `${id}-${at}` : undefined} bind:this={list} onkeydown={inList}>
      {#each shown as offer, i (offer.index)}
        {#if offer.group !== null && offer.group !== (shown[i - 1]?.group ?? null)}<div class="group" role="presentation">{offer.group}</div>{/if}
        <div
          id="{id}-{i}"
          role="option"
          tabindex="-1"
          aria-selected={offer.index === ref.selectedIndex}
          aria-disabled={offer.disabled || undefined}
          data-at={i}
          data-here={i === at || undefined}
          title={offer.disabled ? offer.title : undefined}
          onpointermove={() => !offer.disabled && (at = i)}
          onclick={(event) => {
            event.preventDefault();
            event.stopPropagation();
            choose(offer);
          }}
        >
          <Check class="check size-3.5 shrink-0 {offer.index === ref.selectedIndex ? '' : 'invisible'}" />
          {#if offer.color}<span class="size-2.5 shrink-0 rounded-full" style:background={offer.color}></span>{/if}
          <span class="min-w-0 flex-1"><span class="block">{offer.text}</span>{#if offer.title}<small>{offer.title}</small>{/if}</span>
          {#if offer.detail}<span class="detail">{offer.detail}</span>{/if}
        </div>
      {:else}<p class="none">No matches.</p>{/each}
    </div>
  </Popup>
{/if}
