<script lang="ts" module>
  /** What the arrangement of one side can be told by a row of it. */
  export interface Arranging {
    titles: string[];
    of: (id: string) => string;
    into: (id: string, title: string) => Promise<boolean>;
  }
</script>

<script lang="ts">
  // Inputs or outputs in the order and the groups the workflow gives them. A
  // row is moved by its grip or its name: it follows the hand, the others make
  // room, and letting go is one change that one undo takes back. From the
  // keyboard the grip moves it with the arrows. What is moved keeps its name,
  // so nothing that refers to it changes.
  import { tick, type Snippet } from 'svelte';
  import ArrowDown from '@lucide/svelte/icons/arrow-down';
  import ArrowUp from '@lucide/svelte/icons/arrow-up';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import GripVertical from '@lucide/svelte/icons/grip-vertical';
  import More from '$lib/data/More.svelte';
  import { still } from '$lib/shell/motion';
  import { advance, gap, place, placePart, regroup, retitle, same, step, type Part } from './arrange';

  let { parts, shown = null, side, onarrange, row, says }: {
    parts: Part[];
    /** Only these, while something is looked for; nothing is moved then. */
    shown?: ReadonlySet<string> | null;
    side: 'input' | 'output';
    onarrange: (parts: Part[]) => Promise<boolean>;
    row: Snippet<[string, Arranging]>;
    /** What a folded group holds that has to be seen. */
    says?: (members: string[]) => { text: string; warning: boolean };
  } = $props();

  /** What a person opened or folded; advanced groups are folded otherwise. */
  let turned = $state<Record<string, boolean>>({});
  const open = (part: Part) => shown !== null || (turned[part.title] ?? !part.advanced);

  type Item = { key: string; part: Part; id: string | null };
  const items = $derived(
    parts.flatMap((part): Item[] => {
      const members = part.members.filter((id) => shown === null || shown.has(id));
      const head = part.title !== '' && (members.length > 0 || shown === null) ? [{ key: `#${part.title}`, part, id: null }] : [];
      return [...head, ...(open(part) ? members.map((id) => ({ key: id, part, id })) : [])];
    }),
  );
  const movable = $derived(shown === null && parts.reduce((n, p) => n + p.members.length, 0) > 1);

  const arranging: Arranging = {
    get titles() {
      return parts.slice(1).map((p) => p.title);
    },
    of: (id) => parts.find((p) => p.members.includes(id))?.title ?? '',
    into: (id, title) => onarrange(regroup(parts, id, title)),
  };

  let list = $state<HTMLElement>();
  let held = $state<string | null>(null);
  let said = $state('');
  const elementOf = (key: string) => [...(list?.children ?? [])].find((e) => (e as HTMLElement).dataset.item === key) as HTMLElement | undefined;

  function tell(next: Part[], id: string): void {
    const part = next.find((p) => p.members.includes(id));
    if (part) said = `${id}: ${part.members.indexOf(id) + 1} of ${part.members.length}${part.title ? ` in ${part.title}` : ''}`;
  }

  /** Opens the group `id` is in and looks there. */
  export async function reveal(id: string): Promise<HTMLElement | undefined> {
    const part = parts.find((p) => p.members.includes(id));
    if (part?.title) turned[part.title] = true;
    await tick();
    const element = elementOf(id);
    element?.scrollIntoView?.({ block: 'nearest' });
    return element;
  }

  // ---- From the keyboard ----
  let moving = false;
  async function keyed(event: KeyboardEvent, item: Item): Promise<void> {
    const by = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    const grip = (event.target as Element).closest('.grip') !== null;
    if (by === 0 || !movable || (!grip && !event.altKey) || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    event.stopPropagation();
    if (moving) return;
    const next = item.id !== null ? step(parts, item.id, by) : placePart(parts, item.part.title, parts.indexOf(item.part) - 1 + by);
    if (!next || same(next, parts)) return;
    moving = true;
    try {
      // Into a folded group: it opens, so that one sees where it is.
      const into = item.id === null ? undefined : next.find((p) => p.members.includes(item.id!));
      if (into && into.title) turned[into.title] = true;
      if (!(await onarrange(next))) return;
      await tick();
      const moved = elementOf(item.key);
      moved?.querySelector<HTMLElement>(grip ? '.grip' : '.name')?.focus({ preventScroll: true });
      moved?.scrollIntoView?.({ block: 'nearest' });
    } finally {
      moving = false;
    }
    if (item.id !== null) tell(next, item.id);
    else said = `${item.part.title}: group ${next.findIndex((p) => p.title === item.part.title)} of ${next.length - 1}`;
  }

  // ---- With the hand ----
  const START = 4;
  const EDGE = 28;
  let swallow = false;

  function press(event: PointerEvent, item: Item): void {
    const from = event.target as Element;
    const handle = from.closest('.grip') ?? (item.id === null ? from.closest('.head') : from.closest('.name'));
    if (event.button !== 0 || !movable || !handle || held !== null || from.closest('.keep, input')) return;
    swallow = false;
    const down = event.clientY;
    const pointer = event.pointerId;
    const stop = new AbortController();
    const on = { signal: stop.signal, capture: true };
    let drag: ReturnType<typeof take> | null = null;
    const over = (done: boolean) => {
      stop.abort();
      if (drag) void drag.end(done);
    };
    window.addEventListener('pointermove', (e) => {
      if (e.pointerId !== pointer) return;
      if (!drag && Math.abs(e.clientY - down) < START) return;
      if (!drag) swallow = true;
      drag ??= take(item, down);
      drag?.to(e.clientY);
    }, on);
    window.addEventListener('pointerup', (e) => e.pointerId === pointer && over(true), on);
    window.addEventListener('pointercancel', (e) => e.pointerId === pointer && over(false), on);
    window.addEventListener('blur', (e) => e.target === window && over(false), on);
    // Text that gets selected on the way would be dragged by the browser next time.
    for (const of of ['selectstart', 'dragstart']) window.addEventListener(of, (e) => e.preventDefault(), on);
    window.addEventListener('keydown', (e) => {
      if (e.key !== 'Escape' || !drag) return;
      e.preventDefault();
      e.stopPropagation();
      over(false);
    }, on);
  }

  /** Takes a row, or a group with its rows, into the hand. */
  function take(item: Item, down: number) {
    interface Unit { elements: HTMLElement[]; keys: string[]; part: Part; top: number; height: number }
    const unit = (some: Item[]): Unit => {
      const elements = some.flatMap((i) => elementOf(i.key) ?? []);
      const first = elements[0]?.getBoundingClientRect();
      const last = elements.at(-1)?.getBoundingClientRect();
      return { elements, keys: some.map((i) => i.key), part: some[0]!.part, top: first?.top ?? 0, height: (last?.bottom ?? 0) - (first?.top ?? 0) };
    };
    const before = parts;
    // What belongs to no group stays before the groups.
    const units = item.id !== null ? items.map((i) => unit([i])) : parts.slice(1).map((p) => unit(items.filter((i) => i.part === p)));
    const at = units.findIndex((u) => u.keys.includes(item.key));
    const own = units[at]!;
    const others = units.filter((u) => u !== own);
    const ease = still() ? '' : 'transform 140ms cubic-bezier(0.2, 0.7, 0.2, 1)';
    for (const u of others) for (const e of u.elements) e.style.transition = ease;
    for (const e of own.elements) e.style.transition = '';
    held = item.key;

    let scroller: HTMLElement | null = list ?? null;
    while (scroller && !(/(auto|scroll)/.test(getComputedStyle(scroller).overflowY) && scroller.scrollHeight > scroller.clientHeight)) scroller = scroller.parentElement;
    const scrolled = scroller?.scrollTop ?? 0;
    let hand = down;
    let now = at;
    const draw = () => {
      const by = hand - down + (scroller?.scrollTop ?? 0) - scrolled;
      for (const e of own.elements) e.style.transform = `translateY(${by}px)`;
      now = gap(others, at, own.top + own.height / 2 + by);
      others.forEach((u, i) => {
        const shift = i < at && i >= now ? own.height : i >= at && i < now ? -own.height : 0;
        for (const e of u.elements) e.style.transform = shift ? `translateY(${shift}px)` : '';
      });
    };
    let frame = 0;
    const along = () => {
      frame = 0;
      if (!scroller) return;
      const box = scroller.getBoundingClientRect();
      const by = hand < box.top + EDGE ? hand - box.top - EDGE : hand > box.bottom - EDGE ? hand - box.bottom + EDGE : 0;
      const was = scroller.scrollTop;
      if (by !== 0) scroller.scrollTop += Math.sign(by) * Math.min(12, Math.abs(by) / 3);
      if (scroller.scrollTop === was) return;
      draw();
      frame = requestAnimationFrame(along);
    };

    const target = (): Part[] => {
      if (item.id === null) return placePart(before, item.part.title, now);
      const passed = others.slice(0, now);
      const head = passed.map((u) => u.keys[0]!.startsWith('#')).lastIndexOf(true);
      const title = head < 0 ? '' : passed[head]!.part.title;
      const into = before.find((p) => p.title === title)!;
      // Put on a folded group, it becomes its last one.
      const folded = !open(into);
      return place(before, item.id, title, folded ? into.members.length : now - head - 1);
    };
    const clear = () => {
      for (const u of units) for (const e of u.elements) {
        e.style.transition = '';
        e.style.transform = '';
      }
      held = null;
    };
    return {
      to(y: number) {
        hand = y;
        draw();
        if (!frame) frame = requestAnimationFrame(along);
      },
      async end(done: boolean) {
        cancelAnimationFrame(frame);
        const next = target();
        // Everything stays where the hand left it until the document says so.
        const kept = done && !same(next, before) && (await onarrange(next));
        if (kept) {
          if (item.id !== null) tell(next, item.id);
          await tick();
          return clear();
        }
        for (const e of own.elements) e.style.transition = ease;
        for (const u of units) for (const e of u.elements) e.style.transform = '';
        if (ease) await new Promise((r) => setTimeout(r, 150));
        clear();
      },
    };
  }

  let naming = $state<string | null>(null);
  function named(part: Part, text: string): void {
    naming = null;
    const title = text.trim();
    if (title === '' || title === part.title) return;
    turned[title] = open(part);
    void onarrange(retitle(parts, part.title, title));
  }
  const focused = (element: HTMLInputElement) => {
    element.focus();
    element.select();
  };
</script>

<div bind:this={list} class="arranged" class:moving={held !== null} onclickcapture={(event) => {
  if (!swallow) return;
  swallow = false;
  event.preventDefault();
  event.stopPropagation();
}} role="presentation" data-testid="arranged-{side}s">
  {#each items as item (item.key)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="item" class:held={held === item.key || (held !== null && held.startsWith('#') && held === `#${item.part.title}`)} data-item={item.key} onpointerdown={(event) => press(event, item)} onkeydown={(event) => void keyed(event, item)}>
      {#if movable}
        <button class="grip" tabindex={0} aria-label="Move {item.id ?? `group ${item.part.title}`}" title="Drag to move; with the arrow keys from the keyboard" data-testid="move-{item.key}"><GripVertical class="size-3" /></button>
      {/if}
      {#if item.id !== null}
        {@render row(item.id, arranging)}
      {:else}
        {@const part = item.part}
        {@const seen = open(part)}
        {@const said = says?.(part.members)}
        <div class="head" data-testid="{side}-group-{part.title}">
          {#if naming === part.title}
            <input class="ov-field h-6 min-w-0 flex-1 text-xs" aria-label="Name of the group {part.title}" value={part.title} use:focused onblur={(event) => named(part, event.currentTarget.value)} onkeydown={(event) => {
              if (event.key === 'Enter') event.currentTarget.blur();
              if (event.key !== 'Escape') return;
              event.stopPropagation();
              naming = null;
            }} />
          {:else}
            <button class="fold" aria-expanded={seen} onclick={() => (turned[part.title] = !seen)} ondblclick={() => (naming = part.title)}>
              <ChevronRight class="size-3 shrink-0 {seen ? 'rotate-90' : ''}" /><span class="truncate">{part.title}</span>
            </button>
            {#if !seen || part.advanced}
              <span class="truncate text-2xs font-normal {said?.warning ? 'text-warning' : 'text-muted-foreground'}">{[...(part.advanced ? ['advanced'] : []), ...(seen ? [] : [`${part.members.length}`, ...(said?.text ? [said.text] : [])])].join(' · ')}</span>
            {/if}
            <span class="keep ml-auto">
              <More testid="{side}-group-more-{part.title}" label="Change the group {part.title}">
                <button onclick={() => (naming = part.title)}>Rename</button>
                <button title="Advanced groups are folded until they are opened" onclick={() => { delete turned[part.title]; void onarrange(advance(parts, part.title, !part.advanced)); }}>{part.advanced ? 'Show with the others' : 'Treat as advanced settings'}</button>
                <button class="flex items-center gap-2" disabled={parts.indexOf(part) === 1} onclick={() => onarrange(placePart(parts, part.title, parts.indexOf(part) - 2))}><ArrowUp class="size-3.5" />Move up</button>
                <button class="flex items-center gap-2" disabled={parts.indexOf(part) === parts.length - 1} onclick={() => onarrange(placePart(parts, part.title, parts.indexOf(part)))}><ArrowDown class="size-3.5" />Move down</button>
                <button title="The {side}s stay" onclick={() => onarrange(retitle(parts, part.title, ''))}>Ungroup</button>
              </More>
            </span>
          {/if}
        </div>
      {/if}
    </div>
  {/each}
  <span class="sr-only" aria-live="polite">{said}</span>
</div>

<style>
  .arranged {
    position: relative;
  }
  .item {
    position: relative;
  }
  .item.held {
    z-index: 2;
    border-radius: var(--radius-lg);
    background: var(--popover);
    box-shadow: var(--shadow-md, 0 4px 16px rgb(0 0 0 / 0.25));
  }
  .moving {
    cursor: grabbing;
    user-select: none;
  }
  .moving :global(*) {
    cursor: grabbing;
  }
  .grip {
    position: absolute;
    top: 0.125rem;
    left: 0;
    z-index: 1;
    display: grid;
    place-items: center;
    width: 0.75rem;
    height: 1.5rem;
    border-radius: var(--radius-sm);
    color: var(--muted-foreground);
    opacity: 0;
    cursor: grab;
    touch-action: none;
  }
  .item:hover > .grip,
  .grip:focus-visible,
  .held > .grip {
    opacity: 1;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 1.75rem;
    margin-top: 0.25rem;
    padding: 0 0.75rem;
    font-size: var(--text-xs);
    font-weight: 600;
  }
  .item:hover > .grip + .head {
    cursor: grab;
  }
  .head > .fold {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    min-width: 0;
    height: 1.5rem;
    margin-left: -0.125rem;
    border-radius: var(--radius-md);
  }
  .head .keep {
    opacity: 0;
  }
  .item:hover .keep,
  .keep:focus-within,
  .keep:has(:global([aria-expanded='true'])) {
    opacity: 1;
  }
</style>
