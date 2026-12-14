<script lang="ts">
  // Editors beside each other, with tabs that are taken by hand: along the
  // strip they change places, over an editor the half shows where they will be.
  import Columns2 from '@lucide/svelte/icons/columns-2';
  import X from '@lucide/svelte/icons/x';
  import Maximize2 from '@lucide/svelte/icons/maximize-2';
  import Minimize2 from '@lucide/svelte/icons/minimize-2';
  import { untrack } from 'svelte';
  import Doc from './Doc.svelte';
  import Sign from './Sign.svelte';
  import { shell } from './shell.svelte';
  import { view } from './view.svelte';

  interface Group { key: number; tabs: string[]; tab: string; share: number }
  // `left` and `right` are covered by panels that float: a graph goes on under
  // them, anything else keeps clear.
  let { start = [['inspection', 'study'], ['picture']], left = 10, right = 10, bottom = 10 }: { start?: string[][]; left?: number; right?: number; bottom?: number } = $props();
  const GAP = 5;
  /** The graph is the ground itself; everything else is a sheet on it. */
  const ground = (g: Group, i: number) => g.tab === 'inspection' && (i === 0 || alone === g.key);
  let groups = $state<Group[]>(untrack(() => start).map((tabs, i) => ({ key: i, tabs, tab: tabs[0]!, share: i === 0 ? 1.35 : 1 })));
  let next = 9;
  let here = $state(0);
  let alone = $state<number | null>(null);
  let host: HTMLElement;

  // Opened from anywhere: shown where it is, or added beside what was used last.
  $effect(() => {
    const wanted = shell.tab;
    void shell.tabs;
    untrack(() => {
      if (!wanted) return;
      const at = groups.findIndex((g) => g.tabs.includes(wanted));
      if (at >= 0) { groups[at]!.tab = wanted; here = at; }
      else { const g = groups[Math.min(here, groups.length - 1)]; if (g) { g.tabs.push(wanted); g.tab = wanted; } else groups = [{ key: next++, tabs: [wanted], tab: wanted, share: 1 }]; }
    });
  });
  $effect(() => {
    const i = groups.findIndex((g, n) => (alone === null || alone === g.key) && ground(g, n));
    const last = alone !== null || i === groups.length - 1;
    view.under = i < 0 ? { left: 0, right: 0, top: 0, bottom: 0 } : { left: i === 0 || alone !== null ? left : 0, right: last ? right : 24, top: 52, bottom };
    return () => { view.under = { left: 0, right: 0, top: 0, bottom: 0 }; };
  });
  function choose(i: number, id: string) { groups[i]!.tab = id; here = i; shell.open(id); }
  function close(i: number, id: string) {
    const g = groups[i]!;
    const at = g.tabs.indexOf(id);
    g.tabs = g.tabs.filter((t) => t !== id);
    if (g.tab === id) g.tab = g.tabs[Math.max(0, at - 1)] ?? '';
    if (!g.tabs.length && groups.length > 1) groups = groups.filter((x) => x !== g);
    shell.close(id);
  }
  function split(i: number) {
    const g = groups[i]!;
    if (g.tabs.length < 2) return;
    const id = g.tab;
    g.tabs = g.tabs.filter((t) => t !== id);
    g.tab = g.tabs[0]!;
    groups.splice(i + 1, 0, { key: next++, tabs: [id], tab: id, share: g.share });
  }

  let held = $state<{ id: string; from: number; x: number; y: number; hold: number; wide: number; moved: boolean } | null>(null);
  let dock = $state<{ left: number; top: number; width: number; height: number; to: number; side: 'left' | 'right' | 'in' } | null>(null);
  let before = 0;
  function take(e: PointerEvent, i: number, id: string) {
    if (e.button === 1) return close(i, id);
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const r = el.getBoundingClientRect();
    held = { id, from: i, x: e.clientX, y: e.clientY, hold: e.clientX - r.left, wide: r.width, moved: false };
    before = e.clientX;
  }
  function carry(e: PointerEvent) {
    if (!held) return;
    if (!held.moved && Math.abs(e.clientX - before) + Math.abs(e.clientY - held.y) < 5) return;
    held = { ...held, x: e.clientX, y: e.clientY, moved: true };
    dock = null;
    for (const [i, el] of [...host.querySelectorAll<HTMLElement>('[data-group]')].entries()) {
      const all = el.getBoundingClientRect();
      const r = { left: all.left + (i === 0 ? left : GAP), right: all.right - (i === groups.length - 1 ? right : GAP), top: all.top, bottom: all.bottom - bottom, width: 0 };
      r.width = r.right - r.left;
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) continue;
      const strip = el.querySelector('.strip')!.getBoundingClientRect();
      if (e.clientY < strip.bottom) {
        const g = groups[held.from]!;
        if (i !== held.from) { if (g.tabs.length > 1) { g.tabs = g.tabs.filter((t) => t !== held!.id); if (g.tab === held.id) g.tab = g.tabs[0]!; groups[i]!.tabs.push(held.id); groups[i]!.tab = held.id; held.from = i; } return; }
        const tabs = [...el.querySelectorAll<HTMLElement>('[data-tab]')].filter((t) => t.dataset.tab !== held!.id);
        const at = tabs.findIndex((t) => { const b = t.getBoundingClientRect(); return e.clientX < b.left + b.width / 2; });
        const rest = g.tabs.filter((t) => t !== held!.id);
        const order = at < 0 ? [...rest, held.id] : [...rest.slice(0, at), held.id, ...rest.slice(at)];
        if (order.join() !== g.tabs.join()) g.tabs = order;
        return;
      }
      const share = (e.clientX - r.left) / r.width;
      const side = share < 0.28 ? 'left' : share > 0.72 ? 'right' : 'in';
      if (side === 'in' && i === held.from) return;
      if (side !== 'in' && i === held.from && groups[i]!.tabs.length < 2) return;
      const top = strip.bottom;
      dock = { to: i, side, left: side === 'right' ? r.left + r.width / 2 : r.left, width: side === 'in' ? r.width : r.width / 2, top, height: r.bottom - top };
    }
  }
  function let_go() {
    const [h, d] = [held, dock];
    held = null; dock = null;
    if (!h) return;
    if (!h.moved) return choose(h.from, h.id);
    if (!d) return;
    const from = groups[h.from]!;
    const to = groups[d.to]!;
    from.tabs = from.tabs.filter((t) => t !== h.id);
    if (from.tab === h.id) from.tab = from.tabs[0] ?? '';
    if (d.side === 'in') { to.tabs.push(h.id); to.tab = h.id; }
    else { const at = groups.indexOf(to) + (d.side === 'right' ? 1 : 0); to.share /= 2; groups.splice(at, 0, { key: next++, tabs: [h.id], tab: h.id, share: to.share }); }
    groups = groups.filter((g) => g.tabs.length);
    here = Math.max(0, groups.findIndex((g) => g.tab === h.id));
    shell.tab = h.id;
  }

  /** The others slide to their new place; the one in the hand does not. */
  function slide(node: HTMLElement) {
    let was = node.offsetLeft;
    const see = new MutationObserver(() => {
      const now = node.offsetLeft;
      if (now !== was && node.dataset.held !== 'true' && !document.documentElement.classList.contains('still')) node.animate([{ translate: `${was - now}px 0` }, { translate: '0 0' }], { duration: 130, easing: 'cubic-bezier(0.2, 0.7, 0.2, 1)' });
      was = now;
    });
    see.observe(node.parentElement!, { childList: true });
    return { destroy: () => see.disconnect() };
  }
  function size(e: PointerEvent, i: number) {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const [a, b] = [groups[i]!, groups[i + 1]!];
    const [from, x, sum] = [a.share, e.clientX, a.share + b.share];
    const wide = [...host.querySelectorAll<HTMLElement>('[data-group]')].slice(i, i + 2).reduce((w, g) => w + g.offsetWidth, 0) - (i === 0 ? left : 0) - (i + 1 === groups.length - 1 ? right : 0);
    const go = (m: PointerEvent) => { a.share = Math.min(sum * 0.88, Math.max(sum * 0.12, from + ((m.clientX - x) / wide) * sum)); b.share = sum - a.share; };
    const end = () => { el.removeEventListener('pointermove', go); el.removeEventListener('pointerup', end); };
    el.addEventListener('pointermove', go);
    el.addEventListener('pointerup', end);
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape' && held) { held = null; dock = null; } }} />
<div class="groups" bind:this={host}>
  {#each groups as g, i (g.key)}
    {#if alone === null || alone === g.key}
      {@const first = i === 0 || alone !== null}
      {@const last = i === groups.length - 1 || alone !== null}
      <section class="group" class:ground={ground(g, i)} data-group={g.key} style:flex-grow={g.share} style:flex-basis="{(first ? left : 0) + (last ? right : 0)}px" style:--l="{first ? left : GAP}px" style:--r="{last ? right : GAP}px" style:--b="{bottom}px" style:--over={last ? '0px' : '-24px'} style:z-index={i} aria-label="Editors" onpointerdowncapture={() => (here = i)}>
        <div class="strip"><div class="tabs" role="tablist">
          {#each g.tabs as id (id)}
            {@const t = shell.thing(id)}
            <div class="tab" class:on={g.tab === id} class:here={here === i} class:taken={held?.id === id && held.moved} data-held={held?.id === id && held.moved} data-tab={id} role="tab" tabindex={g.tab === id ? 0 : -1} aria-selected={g.tab === id} use:slide
              onpointerdown={(e) => { if (!(e.target as Element).closest('button')) take(e, i, id); }} onpointermove={carry} onpointerup={let_go} onpointercancel={() => { held = null; dock = null; }} onkeydown={(e) => { const at = g.tabs.indexOf(id) + (e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0); if (g.tabs[at] && g.tabs[at] !== id) choose(i, g.tabs[at]!); }}>
              <Sign kind={t.kind} /><span class="cut">{t.name}</span><button class="x" aria-label="Close {t.name}" onclick={() => close(i, id)}><X size={12} /></button>
            </div>
          {/each}
          </div><span class="ways">
          <button class="icon" title="Beside" aria-label="Put beside" disabled={g.tabs.length < 2} onclick={() => split(i)}><Columns2 /></button>
          <button class="icon" title={alone === null ? 'Only this one' : 'All again'} aria-label="Only this one" onclick={() => (alone = alone === null ? g.key : null)}>{#if alone === null}<Maximize2 />{:else}<Minimize2 />{/if}</button>
        </span></div>
        <div class="body">{#key g.tab}<Doc id={g.tab} />{/key}</div>
        {#if i < groups.length - 1 && alone === null}<div class="edge" role="separator" aria-orientation="vertical" onpointerdown={(e) => size(e, i)}></div>{/if}
      </section>
    {/if}
  {/each}
</div>
{#if dock}<div class="dock" data-testid="dock" style:transform="translate({dock.left}px, {dock.top}px)" style:width="{dock.width}px" style:height="{dock.height}px"></div>{/if}
{#if held?.moved}<div class="ghost" style:transform="translate({held.x - held.hold}px, {held.y - 14}px)" style:width="{held.wide}px"><Sign kind={shell.thing(held.id).kind} /><span class="cut">{shell.thing(held.id).name}</span></div>{/if}

<style>
  .groups { display: flex; width: 100%; height: 100%; min-width: 0; }
  .group { position: relative; flex: 1 1 0; min-width: 0; }
  /* A sheet: what it holds and its tabs in one piece. */
  .group::before { content: ''; position: absolute; inset: 10px var(--r) var(--b) var(--l); background: var(--surface); border-radius: var(--r-4); box-shadow: var(--rim), var(--shadow-2); }
  .body { position: absolute; inset: 54px var(--r) var(--b) var(--l); border-radius: 0 0 var(--r-4) var(--r-4); overflow: hidden; }
  .strip { position: absolute; z-index: 3; top: 10px; left: var(--l); right: var(--r); height: 44px; padding: 0 8px; display: flex; align-items: center; justify-content: space-between; gap: 6px; pointer-events: none; }
  .strip > * { pointer-events: auto; }
  .tabs { display: flex; gap: 2px; min-width: 0; overflow: auto hidden; scrollbar-width: none; }
  .ways { display: flex; flex: none; opacity: 0; transition: opacity var(--m-press) var(--ease-out); }
  .group:hover .ways, .ways:focus-within { opacity: 1; }
  .ways .icon:disabled { display: none; }
  /* The graph lies under everything and has no edge of its own. */
  .ground::before { display: none; }
  .ground > .body { inset: 0 var(--over) 0 0; border-radius: 0; }
  .ground > .strip { padding: 0; justify-content: flex-start; }
  .ground .tabs { padding: 3px; border-radius: 12px; background: var(--surface); box-shadow: var(--rim), var(--shadow-1); }
  .tab { position: relative; min-width: 88px; flex: 0 1 auto; display: flex; align-items: center; gap: 7px; height: 30px; max-width: 210px; padding: 0 4px 0 10px; border-radius: 9px; color: var(--text-2); touch-action: none; transition: background var(--m-press) var(--ease-out); }
  .tab:hover { color: var(--text); background: var(--hover); }
  .tab.on { color: var(--text); font-weight: 600; background: var(--field); }
  .tab.taken { opacity: 0.25; }
  .x { padding: 4px; border-radius: 6px; opacity: 0; display: flex; } .tab:hover .x, .x:focus-visible { opacity: 0.7; } .x:hover { background: var(--active); opacity: 1 !important; }
  .ground :global(.svelte-flow__attribution) { margin: 0 0 6px calc(var(--l) + 4px); background: none; }
  .edge { position: absolute; z-index: 4; top: 60px; bottom: var(--b); right: -7px; width: 14px; cursor: col-resize; touch-action: none; display: grid; place-items: center; }
  .edge::after { content: ''; width: 4px; height: 36px; border-radius: 2px; background: var(--text-3); opacity: 0; transition: opacity var(--m-press) var(--ease-out); } .edge:hover::after, .edge:active::after { opacity: 0.8; }
  .dock { position: fixed; left: 0; top: 0; z-index: 70; pointer-events: none; background: color-mix(in oklch, var(--accent) 14%, transparent); box-shadow: inset 0 0 0 2px var(--accent); border-radius: var(--r-4); transition: transform var(--m-menu) var(--ease-out), width var(--m-menu) var(--ease-out), height var(--m-menu) var(--ease-out); animation: show var(--m-press) var(--ease-out); }
  .ghost { position: fixed; left: 0; top: 0; z-index: 80; pointer-events: none; display: flex; align-items: center; gap: 7px; height: 32px; padding: 0 12px; background: var(--raised); border-radius: 10px; box-shadow: var(--rim), var(--shadow-held); }
  @keyframes show { from { opacity: 0; } }
</style>
