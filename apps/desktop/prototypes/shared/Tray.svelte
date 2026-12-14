<script lang="ts">
  // The node tray: one line for a node, the rest on asking. Shows what is used
  // first, hides what only takes values apart until it is searched for.
  import Search from '@lucide/svelte/icons/search';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Star from '@lucide/svelte/icons/star';
  import { carry } from './carry.svelte';
  import { defs, fits, graph, GROUPS, needed, plumbing, search, typeHue, typeName, type NodeDef } from './graph.svelte';
  import { view } from './view.svelte';

  let { autofocus = false, onplaced }: { autofocus?: boolean; onplaced?: () => void } = $props();
  let text = $state('');
  let kept = $state(['std.image.load', 'std.image.threshold', 'std.segment.blobs', 'std.inspect.surface', 'std.find.circle']);
  let shut = $state<Record<string, boolean>>({ 'Data and tensors': true, Decide: true, Measure: true });
  let at = $state(0);
  let told = $state<{ def: NodeDef; y: number; x: number } | null>(null);
  let list: HTMLElement;

  const chosen = $derived(graph.selected.size === 1 ? graph.node([...graph.selected][0]!) : undefined);
  /** What can take what the chosen node gives. */
  const next = $derived.by(() => {
    const outs = chosen?.def.outputs.filter((o) => typeof o.type === 'string') ?? [];
    if (!outs.length) return [];
    const wanted = ['std.segment.blobs', 'std.segment.label', 'std.image.threshold', 'std.inspect.surface', 'std.find.circle', 'std.find.line', 'std.measure.within_tolerance', 'std.logic.and', 'std.logic.not', 'std.draw.mask'];
    return wanted.map((id) => defs.get(id)).filter((d): d is NodeDef => !!d && d.inputs.some((i) => needed(i) && typeof i.type === 'string' && outs.some((o) => fits(o.type, i.type)))).slice(0, 4);
  });
  const groups = $derived.by((): { name: string; list: NodeDef[]; shut: boolean }[] => {
    if (text.trim()) return [{ name: '', list: search(text).slice(0, 60), shut: false }];
    const all = search('');
    return [
      ...(next.length ? [{ name: `After ${graph.title(chosen!)}`, list: next, shut: false }] : []),
      { name: 'Favourites', list: kept.map((id) => defs.get(id)!).filter(Boolean), shut: shut['Favourites'] ?? false },
      ...GROUPS.map((g) => ({ name: g.name, list: all.filter((d) => g.of.includes(d.category)), shut: shut[g.name] ?? false })),
    ];
  });
  const flat = $derived(groups.flatMap((g) => (g.shut ? [] : g.list)));
  const many = $derived([...defs.values()].filter(plumbing).length);

  /** Without a pointer: beside the chosen node and connected to it, or in the middle. */
  function add(def: NodeDef) {
    const from = chosen;
    const into = from && def.inputs.find((i) => needed(i) && from.def.outputs.some((o) => fits(o.type, i.type)));
    const out = into && from?.def.outputs.find((o) => fits(o.type, into.type));
    const place = from ? { x: from.x + 290, y: from.y } : view.middle();
    while (graph.nodes.some((n) => Math.abs(n.x - place.x) < 200 && Math.abs(n.y - place.y) < 60)) place.y += 90;
    const id = graph.place(def, place, (me) => (from && into && out ? [{ from: from.id, out: out.id, to: me, in: into.id }] : []));
    view.show(id);
    onplaced?.();
  }
  function key(event: KeyboardEvent) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      at = Math.max(0, Math.min(flat.length - 1, at + (event.key === 'ArrowDown' ? 1 : -1)));
      list.querySelectorAll('[data-tile]')[at]?.scrollIntoView({ block: 'nearest' });
    } else if (event.key === 'Enter' && flat[at]) { event.preventDefault(); add(flat[at]!); }
    else if (event.key === 'Escape') text = '';
  }
  let waits: ReturnType<typeof setTimeout> | undefined;
  function hover(event: PointerEvent, def: NodeDef) {
    clearTimeout(waits);
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    waits = setTimeout(() => (told = { def, y: Math.min(box.top, innerHeight - 260), x: box.right + 8 }), told ? 60 : 450);
  }
  function leave() { clearTimeout(waits); waits = setTimeout(() => (told = null), 80); }
  const focused = (node: HTMLInputElement) => { if (autofocus) node.focus(); };
</script>

<div class="tray" data-testid="tray">
  <label class="find"><Search size={14} /><input placeholder="Find a node" aria-label="Find a node" bind:value={text} oninput={() => (at = 0)} onkeydown={key} use:focused spellcheck="false" /></label>
  <div class="list" bind:this={list} onscroll={leave}>
    {#each groups as group (group.name)}
      {#if group.name}
        <button class="group" aria-expanded={!group.shut} onclick={() => (shut[group.name] = !group.shut)}>
          <ChevronRight size={12} /><span class="grow cut">{group.name}</span><span class="quiet">{group.list.length}</span>
        </button>
      {/if}
      {#if !group.shut}
        {#each group.list as def (def.id)}
          {@const here = flat.indexOf(def)}
          <!-- The row is taken with the pointer, or chosen with the arrows from the search field and added with Enter. -->
          <div class="tile" class:taken={carry.def === def && carry.phase !== 'idle'} class:pressed={carry.def === def && carry.phase === 'pressed'} class:at={text !== '' && here === at}
            role="button" tabindex="-1" data-tile data-testid="tile-{def.id}"
            onpointerdown={(e) => { leave(); told = null; if (!(e.target as Element).closest('button')) carry.press(e, def); }}
            onpointerenter={(e) => carry.phase === 'idle' && hover(e, def)} onpointerleave={leave} ondblclick={() => add(def)}
            onkeydown={(e) => e.key === 'Enter' && add(def)}>
            <i style:background={typeHue(def.outputs[0]?.type ?? 'x')}></i>
            <span class="cut grow">{def.display_name}</span>
            <button class="star" class:on={kept.includes(def.id)} aria-label="Favourite" onclick={() => (kept = kept.includes(def.id) ? kept.filter((k) => k !== def.id) : [...kept, def.id])}><Star size={12} /></button>
          </div>
        {/each}
      {/if}
    {:else}<p class="quiet none">Nothing is called that.</p>{/each}
    {#if text.trim() && flat.length === 0}<p class="quiet none">No node matches “{text}”.</p>{/if}
    {#if !text.trim()}<p class="quiet none">{many} nodes that take values apart or build them appear when searched for.</p>{/if}
  </div>
</div>

{#if told && carry.phase === 'idle'}
  <div class="float tip" style:left="{told.x}px" style:top="{told.y}px" data-testid="tile-tip">
    <strong>{told.def.display_name}</strong>
    <p>{told.def.description.split('. ').slice(0, 2).join('. ').replace(/\.?$/, '.')}</p>
    <dl>
      <dt>Needs</dt><dd>{told.def.inputs.filter(needed).map((i) => `${i.display_name} (${typeName(i.type).replace(/core\.|std\./g, '')})`).join(', ') || 'nothing'}</dd>
      <dt>Gives</dt><dd>{told.def.outputs.slice(0, 5).map((i) => i.display_name).join(', ')}</dd>
    </dl>
  </div>
{/if}

<style>
  .tray { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .find { display: flex; align-items: center; gap: 6px; margin: 0 8px 6px; padding: 0 8px; height: 28px; border: 1px solid var(--line-2); border-radius: var(--r-2); background: var(--canvas); color: var(--text-3); }
  .find:focus-within { outline: 2px solid var(--accent); outline-offset: -1px; }
  .find input { border: 0; background: none; outline: 0; width: 100%; color: var(--text); user-select: text; }
  .list { flex: 1; min-height: 0; overflow-y: auto; padding: 0 4px 12px; }
  .group { display: flex; align-items: center; gap: 5px; width: 100%; height: 26px; padding: 0 8px 0 4px; color: var(--text-2); font-size: var(--t-1); font-weight: 600; margin-top: 4px; }
  .group :global(svg) { transition: rotate var(--m-unfold) var(--ease-out); }
  .group[aria-expanded='true'] :global(svg) { rotate: 90deg; }
  .tile { display: flex; align-items: center; gap: 8px; height: 26px; padding: 0 4px 0 12px; border-radius: var(--r-2); cursor: grab; border: 1px solid transparent; touch-action: none; transition: background var(--m-press) var(--ease-out), border-color var(--m-press) var(--ease-out), opacity var(--m-press) var(--ease-out); }
  .tile:hover { background: var(--hover); }
  .tile.at { background: var(--chosen); }
  .tile.pressed { background: var(--active); border-color: var(--line-2); }
  .tile.taken:not(.pressed) { opacity: 0.35; }
  .tile i { width: 7px; height: 7px; border-radius: 50%; flex: none; }
  .star { opacity: 0; padding: 5px; color: var(--text-3); display: flex; }
  .tile:hover .star, .star:focus-visible { opacity: 1; }
  .star.on { color: var(--warn); }
  .none { padding: 12px; font-size: var(--t-1); }
  .tip { position: fixed; z-index: 50; width: 280px; padding: 10px 12px; pointer-events: none; animation: in var(--m-menu) var(--ease-out); }
  .tip p { margin: 4px 0 8px; color: var(--text-2); }
  .tip dl { display: grid; grid-template-columns: auto 1fr; gap: 2px 8px; margin: 0; font-size: var(--t-1); }
  .tip dt { color: var(--text-3); } .tip dd { margin: 0; }
  @keyframes in { from { opacity: 0; translate: -4px 0; } }
</style>
