<script lang="ts">
  // What opens at something: a list, a menu, a small editor. There is one way
  // for all of them. It lies in the top layer, so that no panel cuts it off and
  // nothing lies over it; it goes to the other side where there is no room; it
  // closes with Escape and when something else is pressed, and gives the focus
  // back. It stays in the document where it was written, so that what is opened
  // from inside it belongs to it.
  import type { Snippet } from 'svelte';
  import { placeAt, type Place } from './place';

  let {
    anchor,
    open = true,
    opener,
    onclose,
    align = 'start',
    side = 'below',
    fit = false,
    gap = 4,
    label,
    role,
    testid,
    class: more = '',
    onkeydown,
    children,
  }: {
    /** What it opens at: an element, or a point of the window. */
    anchor: HTMLElement | { x: number; y: number } | undefined;
    /** Closed it keeps what is in it: what was filled in, and for whoever looks for a thing the way to it. */
    open?: boolean;
    /** The test id of what opens it. */
    opener?: string;
    /** `escape`: given up; `outside`: something else was pressed. */
    onclose: (why: 'escape' | 'outside') => void;
    align?: 'start' | 'end';
    side?: 'below' | 'above';
    /** At least as wide as what it opens at. */
    fit?: boolean;
    gap?: number;
    label?: string;
    role?: 'dialog' | 'menu' | 'listbox' | 'presentation';
    testid?: string;
    class?: string;
    onkeydown?: (event: KeyboardEvent) => void;
    children: Snippet;
  } = $props();

  let box = $state<HTMLElement>();
  /** The focus is in here. */
  let held = false;
  let place = $state.raw<Place | null>(null);
  const element = $derived(anchor instanceof HTMLElement ? anchor : null);
  function rect() {
    if (anchor instanceof HTMLElement) return anchor.getBoundingClientRect();
    const { x, y } = anchor ?? { x: 0, y: 0 };
    return { left: x, right: x, top: y, bottom: y };
  }

  function put(): void {
    if (!box || !open) return;
    place = placeAt(rect(), { width: box.offsetWidth, height: box.scrollHeight }, { width: innerWidth, height: innerHeight }, { align, side, gap });
  }

  $effect(() => {
    if (!open) return;
    const before = document.activeElement;
    const here = box!;
    const from = element;
    // A web view without the top layer still has it above the panels.
    here.showPopover?.();
    put();
    const grown = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(put);
    grown?.observe(here);
    // Opened from where the focus is, it goes on inside, so that the keys belong
    // to what is open. A list that is chosen from keeps it where a person types.
    if (role !== 'presentation' && from?.contains(before)) first(here)?.focus({ preventScroll: true });
    from?.addEventListener('keydown', key);
    return () => {
      grown?.disconnect();
      from?.removeEventListener('keydown', key);
      // Only what was in here goes back; a person who went on elsewhere stays there.
      const back = before instanceof HTMLElement && before.isConnected && before !== document.body ? before : from;
      // Taken out of the page with the focus in it, the page itself has it.
      if (here.contains(document.activeElement) || (held && document.activeElement === document.body)) back?.focus({ preventScroll: true });
      held = false;
      if (here.isConnected) here.hidePopover?.();
    };
  });

  function pressed(event: PointerEvent): void {
    const on = event.target;
    if (!open || !(on instanceof Node) || box?.contains(on) || element?.contains(on)) return;
    onclose('outside');
  }
  const STOPS = 'button:not(:disabled), a[href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex="0"]';
  const stops = (of: HTMLElement) => [...of.querySelectorAll<HTMLElement>(STOPS)].filter((e) => e.tabIndex >= 0 && e.checkVisibility?.() !== false);
  const first = (of: HTMLElement) => of.querySelector<HTMLElement>('[autofocus]') ?? stops(of)[0];
  /** In a menu the arrows go from one thing to the next. */
  function walk(event: KeyboardEvent): void {
    const by = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (by === undefined || event.defaultPrevented || !box || !/\bov-menu\b/.test(more)) return;
    const at = event.target as HTMLElement;
    if (at.matches('input:not([type="checkbox"], [type="radio"]), select, textarea, [role="slider"], [role="listbox"]')) return;
    const all = stops(box);
    if (all.length === 0) return;
    event.preventDefault();
    const now = all.indexOf(at);
    all[now < 0 ? (by > 0 ? 0 : all.length - 1) : (now + by + all.length) % all.length]!.focus();
  }
  function key(event: KeyboardEvent): void {
    onkeydown?.(event);
    walk(event);
    if (event.key === 'Escape' && !event.defaultPrevented) {
      event.preventDefault();
      event.stopPropagation();
      onclose('escape');
    }
  }
</script>

<svelte:window onpointerdowncapture={pressed} onresize={put} onscrollcapture={(e) => !(e.target instanceof Node && box?.contains(e.target)) && put()} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  popover="manual"
  class="ov-popup {more}"
  class:hidden={!open}
  data-opener={opener}
  bind:this={box}
  {role}
  aria-label={label}
  data-testid={testid}
  data-side={place?.side}
  style:left="{place?.left ?? 0}px"
  style:top="{place?.top ?? 0}px"
  style:max-height={place ? `${place.height}px` : undefined}
  style:min-width={fit && element ? `${element.offsetWidth}px` : undefined}
  onkeydown={key}
  onfocusin={() => (held = true)}
  onfocusout={(event) => event.relatedTarget instanceof Node && !box?.contains(event.relatedTarget) && (held = false)}
>
  {@render children()}
</div>
