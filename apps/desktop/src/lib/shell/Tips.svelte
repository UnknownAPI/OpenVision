<script lang="ts">
  // What `title` says, in the look of the application and for the whole window.
  // The browser's own tip is kept from showing: while the pointer rests on
  // something, its title waits in `data-title`. The keyboard gets the same tip
  // where the focus goes. A tip never takes a click and never lies on what it
  // explains.
  import { onMount } from 'svelte';
  import { placeAt, type Place } from '$lib/components/ui/popup/place';

  const WAIT = 450;
  let shown = $state.raw<{ text: string; place: Place | null } | null>(null);
  let box = $state<HTMLElement>();
  let on: Element | null = null;
  /** What the title was moved away from while the pointer rests on it, to be given back. */
  let hushed: Element | null = null;
  let wait: ReturnType<typeof setTimeout> | undefined;
  let last = 0;

  const textOf = (el: Element) => el.getAttribute('title') || el.getAttribute('data-title') || '';
  function put(el: Element): void {
    if (!box) return;
    box.showPopover?.();
    const at = el.getBoundingClientRect();
    const middle = (at.left + at.right) / 2;
    const width = box.offsetWidth;
    shown = { text: textOf(el), place: placeAt({ left: middle - width / 2, right: middle + width / 2, top: at.top, bottom: at.bottom }, { width, height: box.offsetHeight }, { width: innerWidth, height: innerHeight }, { align: 'start', side: 'below', gap: 6 }) };
  }
  function over(el: Element, hold: boolean): void {
    if (el === on) return;
    leave();
    const text = textOf(el);
    if (text === '') return;
    on = el;
    if (hold) hush();
    // Going along a row of buttons, the next one says it at once.
    wait = setTimeout(() => {
      if (!on?.isConnected) return leave();
      shown = { text: textOf(on), place: null };
      requestAnimationFrame(() => on && put(on));
    }, performance.now() - last < 300 ? 0 : WAIT);
  }
  function hush(): void {
    const title = on?.getAttribute('title');
    if (!on || title === null || title === undefined) return;
    on.setAttribute('data-title', title);
    on.removeAttribute('title');
    hushed = on;
  }
  function leave(): void {
    clearTimeout(wait);
    if (shown) last = performance.now();
    shown = null;
    // Only what was moved here is moved back: a `data-title` of anything else is not this one's.
    const kept = hushed?.getAttribute('data-title');
    if (hushed && kept !== null && kept !== undefined) {
      // What was said anew meanwhile holds.
      if (!hushed.hasAttribute('title')) hushed.setAttribute('title', kept);
      hushed.removeAttribute('data-title');
    }
    hushed = null;
    on = null;
  }

  onMount(() => {
    const said = (event: Event) => (event.target instanceof Element ? event.target.closest('[title], [data-title]') : null);
    const enter = (event: PointerEvent) => {
      if (event.pointerType === 'touch') return;
      const el = said(event);
      if (el) over(el, true);
      else leave();
    };
    const focus = (event: FocusEvent) => {
      const el = said(event);
      // A field that is written in is not explained over what one writes.
      if (el && el === event.target && el.matches(':focus-visible') && !el.matches('input, textarea')) over(el, false);
    };
    const gone = (event: Event) => {
      if (event.type === 'keydown' && (event as KeyboardEvent).key === 'Escape' && shown) return leave();
      if (event.type === 'keydown' && ['Shift', 'Control', 'Alt', 'Meta'].includes((event as KeyboardEvent).key)) return;
      // Used: it is known. The title stays away until the pointer goes.
      clearTimeout(wait);
      shown = null;
    };
    // A title that changes under the pointer (a switch that was pressed).
    const changes = new MutationObserver((all) => {
      if (!on || !all.some((c) => c.target === on && on.hasAttribute('title'))) return;
      if (on.matches(':hover')) hush();
      if (shown) put(on);
    });
    changes.observe(document.body, { subtree: true, attributeFilter: ['title'] });
    document.addEventListener('pointerover', enter);
    document.addEventListener('focusin', focus);
    document.addEventListener('focusout', leave);
    document.documentElement.addEventListener('pointerleave', leave);
    for (const type of ['pointerdown', 'keydown', 'wheel']) document.addEventListener(type, gone, { capture: true, passive: true });
    return () => {
      leave();
      changes.disconnect();
      document.removeEventListener('pointerover', enter);
      document.removeEventListener('focusin', focus);
      document.removeEventListener('focusout', leave);
      document.documentElement.removeEventListener('pointerleave', leave);
      for (const type of ['pointerdown', 'keydown', 'wheel']) document.removeEventListener(type, gone, { capture: true });
    };
  });
</script>

{#if shown}
  <div popover="manual" class="ov-tip" role="tooltip" bind:this={box} data-testid="tip" style:left="{shown.place?.left ?? 0}px" style:top="{shown.place?.top ?? 0}px" style:visibility={shown.place ? 'visible' : 'hidden'}>{shown.text}</div>
{/if}
