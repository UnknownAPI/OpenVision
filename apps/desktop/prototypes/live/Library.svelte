<script lang="ts">
  // The node library as the application has it, in the left sidebar: found by
  // typing, folded by category with a count, one line for each node. A row is
  // dragged onto the graph or into a wire. What the live graph adds: with a
  // node selected, a row that can follow it shows in the graph what it would
  // give there, after a moment of rest. A node is added as in the workbench:
  // carried there, or with a double-click or Enter, never by one press.
  import { onDestroy } from 'svelte';
  import { carry } from './carry.svelte';
  import { KINDS, START, kindOf, type Kind } from './engine';
  import { needed } from './shape';
  import { live, say } from './live.svelte';

  let { onhide }: { onhide: () => void } = $props();
  const REST_MS = 150;
  const GROUPS: [string, string[]][] = [['Find', ['blobs', 'area']], ['Image', ['smooth', 'threshold', 'open', 'cut']], ['Logic', ['range', 'both']]];
  let find = $state('');
  let only = $state(false);
  let at = $state(0);
  let folded = $state<Record<string, boolean>>({});
  let field: HTMLInputElement;
  /** The row that is told about beside it, as in the workbench: what the node does, needs and gives. */
  let told = $state<{ kind: Kind; x: number; y: number } | null>(null);
  let waits = 0;
  const TYPES = { image: 'picture', int: 'number', bool: 'yes or no', blobs: 'blobs', class: 'class' } as const;
  function tell(e: PointerEvent, kind: Kind) {
    clearTimeout(waits);
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    waits = window.setTimeout(() => (told = { kind, x: box.right + 8, y: Math.min(box.top, innerHeight - 220) }), told ? 60 : 450);
  }
  function untell(now = false) {
    clearTimeout(waits);
    if (now) told = null; else waits = window.setTimeout(() => (told = null), 80);
  }
  /** The row whose node is in the graph as it would be. */
  let shown = $state<string | null>(null);
  let timer = 0;

  const sel = $derived(live.selected ? live.doc.find((n) => n.id === live.selected) : undefined);
  const words = $derived(find.trim().toLowerCase().split(/\s+/).filter(Boolean));
  const meets = (k: Kind) => words.every((w) => `${k.name} ${k.says}`.toLowerCase().includes(w)) && (!only || !sel || live.follows(k.id));
  /** The kinds of the nodes that were added to the workflow, the last first. */
  const last = $derived([...new Set(live.doc.filter((n) => !START.some((s) => s.id === n.id) && live.library.some((k) => k.id === n.kind)).map((n) => n.kind).reverse())].map((id) => KINDS[id]!));
  const groups = $derived([{ name: 'Added last', kinds: last.filter(meets) }, ...GROUPS.map(([name, ids]) => ({ name, kinds: live.library.filter((k) => ids.includes(k.id) && meets(k)) }))]);
  /** With words in the field the categories give way to what was found. */
  const found = $derived(words.length ? live.library.filter(meets) : []);
  $effect(() => { if (at >= found.length) at = Math.max(0, found.length - 1); });

  function look(kind: string) {
    clearTimeout(timer);
    if (shown === kind) return;
    unlook();
    if (!live.follows(kind)) return;
    timer = window.setTimeout(() => { if (!live.carry && !live.menu && live.offerAfter(kind)) shown = kind; }, REST_MS);
  }
  function unlook() {
    clearTimeout(timer);
    if (shown) { shown = null; live.drop('add'); }
  }
  // Whatever took the look away elsewhere (Esc, another hand) took it away here.
  $effect(() => { if (shown && live.hand?.kind !== 'add') shown = null; });
  onDestroy(() => { unlook(); clearTimeout(waits); });

  /** What the node of a row would give on this picture, while the graph shows it.
   *  It stands beside the name, so the row keeps its height and no row moves. */
  function gives(kind: string): { text: string; bad?: boolean } | null {
    const id = shown === kind ? live.hand?.node : undefined;
    const n = id && live.node(id);
    if (!n) return null;
    const v = live.view(n.id);
    const why = live.why(v.told, 'preview');
    if (why) return { text: why, bad: !!v.told?.error };
    if (!v.told?.outputs) return { text: 'Waiting' };
    const outs = kindOf(n).outputs;
    const o = outs.find((p) => p.type === 'int' || p.type === 'bool') ?? outs.find((p) => p.type === 'blobs');
    const value = o && v.told.outputs[o.id];
    return { text: o && value !== undefined ? `${o.name} ${say(value)}` : 'a picture' };
  }
  /** A double-click or Enter: the node is added after the selected one where it can follow, else in the middle. */
  function press(kind: string) {
    shown = null;
    clearTimeout(timer);
    live.tray?.press(kind);
  }
  function key(e: KeyboardEvent) {
    const n = found.length;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (n) { at = (at + (e.key === 'ArrowDown' ? 1 : n - 1)) % n; look(found[at]!.id); } }
    else if (e.key === 'Enter') { e.preventDefault(); const k = found[at]; if (k) press(k.id); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); if (shown) unlook(); else if (find) find = ''; else field.blur(); }
  }
  export function focus() { field?.focus(); field?.select(); }
</script>

{#snippet row(k: Kind, on: boolean)}
  {@const fits = !!sel && live.follows(k.id)}
  {@const here = gives(k.id)}
  <button class="row" class:on class:shown={shown === k.id} class:taken={carry.kind === k.id && carry.phase !== 'idle' && carry.phase !== 'pressed'} data-testid="lib-{k.id}"
    onpointerdown={(e) => { unlook(); untell(true); live.tray?.pick(e, k.id); }} onpointerenter={(e) => { look(k.id); if (carry.phase === 'idle') tell(e, k); }} onpointerleave={() => { unlook(); untell(); }} onclick={() => { if (!carry.took) look(k.id); }} ondblclick={() => press(k.id)}
    onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); press(k.id); } }}>
    <span class="cut name">{k.name}</span>{#if here}<span class="cut says" class:bad={here.bad} title="After {sel?.title}: {here.text}" data-testid="lib-gives">{here.text}</span>{/if}
    {#if fits}<i class="after" title="Can follow {sel?.title}"></i>{/if}
  </button>
{/snippet}

<div class="lib" data-testid="library">
  <div class="top">
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="11" width="7" height="9" rx="1.5" /><rect x="14" y="4" width="7" height="7" rx="1.5" /><path d="M10 15h4v5h-4" /><path d="M14 8h-4v3" /></svg>
    <b class="grow cut">Node library</b>
    <button class="icon" aria-label="Hide the node library" title="Hide (N shows it again)" data-testid="hide-library" onclick={onhide}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3" /><path d="M9 4v16" /></svg></button>
  </div>
  <label class="find">
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></svg>
    <input bind:this={field} bind:value={find} placeholder="Find a node" aria-label="Find a node" spellcheck="false" data-testid="lib-find" oninput={() => { at = 0; unlook(); }} onkeydown={key} onblur={unlook} />
    <button class="filter" aria-label="Compatible with the selected node" aria-pressed={only} title={only ? 'Show every node' : sel ? `Only what can follow ${sel.title}` : 'Only what can follow the selected node'} data-testid="lib-only" onclick={() => (only = !only)}><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round"><path d="M4 7h16M7 12h10M10 17h4" /></svg></button>
  </label>
  {#if only}<p class="quiet hint">{#if sel}What can follow <span class="strong">{sel.title}</span>{:else}Choose a node to see what can follow it{/if}</p>{/if}
  <div class="rows" onscroll={() => untell(true)}>
    {#if words.length}
      {#each found as k, i (k.id)}{@render row(k, i === at)}{:else}<p class="quiet hint">No node matches the search.</p>{/each}
    {:else}
      {#each groups as g (g.name)}
        {@const open = !folded[g.name] && g.kinds.length > 0}
        <button class="cat" aria-expanded={open} data-testid="lib-cat-{g.name}" onclick={() => (folded[g.name] = !folded[g.name])}>
          <svg class:open viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6" /></svg>
          <span class="grow cut">{g.name}</span><span class="n">{g.kinds.length}</span>
        </button>
        {#if open}{#each g.kinds as k (k.id)}{@render row(k, false)}{/each}{/if}
      {/each}
      {#if only && sel && !groups.some((g) => g.kinds.length)}<p class="quiet hint">No compatible node.</p>{/if}
    {/if}
  </div>
</div>

{#if told && carry.phase === 'idle'}
  <div class="float tip" style:left="{told.x}px" style:top="{told.y}px" data-testid="lib-tip">
    <strong>{told.kind.name}</strong>
    <p>{told.kind.says}</p>
    <dl>
      <dt>Needs</dt><dd>{told.kind.inputs.filter(needed).map((p) => `${p.name} (${TYPES[p.type]})`).join(', ') || 'nothing'}</dd>
      <dt>Gives</dt><dd>{told.kind.outputs.map((p) => p.name).join(', ')}</dd>
    </dl>
    <p class="quiet how">Carry it to the graph, or double-click{sel && live.follows(told.kind.id) ? ` to add it after ${sel.title}` : ''}.</p>
  </div>
{/if}

<style>
  .lib { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .top { display: flex; align-items: center; gap: 9px; height: 44px; padding: 0 8px 0 14px; flex: none; font-size: var(--t-3); }
  .top > svg { width: 16px; height: 16px; flex: none; stroke-width: 1.8; color: var(--text-2); } .top .icon svg { width: 16px; height: 16px; stroke-width: 1.8; }
  .find { display: flex; align-items: center; gap: 8px; height: 32px; margin: 2px 10px 6px; padding: 0 4px 0 10px; border-radius: 10px; background: var(--field); color: var(--text-3); flex: none; }
  .find:focus-within { outline: 2px solid var(--accent); outline-offset: -1px; } .find > svg { width: 14px; height: 14px; flex: none; stroke-width: 2; }
  .find input { flex: 1; min-width: 0; background: none; border: 0; outline: none; color: var(--text); font: inherit; }
  .filter { display: grid; place-items: center; width: 24px; height: 24px; flex: none; border-radius: var(--r-1); color: var(--text-3); } .filter svg { width: 14px; height: 14px; stroke-width: 2; }
  .filter:hover { color: var(--text); } .filter[aria-pressed='true'] { color: var(--accent); background: var(--chosen); }
  .rows { flex: 1; min-height: 0; overflow-y: auto; padding: 0 6px 12px; }
  .cat { display: flex; align-items: center; gap: 6px; width: 100%; height: 30px; padding: 0 10px 0 6px; border-radius: var(--r-2); font-weight: 600; text-align: left; }
  .cat:hover { background: var(--hover); } .cat svg { width: 12px; height: 12px; flex: none; stroke-width: 2.2; color: var(--text-3); transition: rotate 100ms var(--ease-out); } .cat svg.open { rotate: 90deg; }
  .n { font-weight: 400; color: var(--text-3); font-variant-numeric: tabular-nums; }
  .row { display: flex; align-items: center; gap: 8px; width: 100%; height: 28px; padding: 0 10px 0 24px; border-radius: var(--r-2); text-align: left; cursor: grab; touch-action: none; transition: background var(--m-press) var(--ease-out); }
  .row:hover, .row.on { background: var(--hover); } .row.shown { background: var(--chosen); } .row.taken { opacity: 0.35; }
  .name { flex: 1 1 auto; min-width: 72px; } .says { flex: 0 1 auto; min-width: 0; font-size: var(--t-1); color: var(--accent); } .says.bad { color: var(--bad); }
  .after { flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--accent); }
  .tip { position: fixed; z-index: 50; width: 280px; padding: 10px 12px; pointer-events: none; animation: tip-in var(--m-menu) var(--ease-out); }
  .tip p { margin: 4px 0 8px; color: var(--text-2); } .tip .how { margin: 8px 0 0; font-size: var(--t-1); }
  .tip dl { display: grid; grid-template-columns: auto 1fr; gap: 2px 8px; margin: 0; font-size: var(--t-1); }
  .tip dt { color: var(--text-3); } .tip dd { margin: 0; }
  @keyframes tip-in { from { opacity: 0; translate: -4px 0; } }
  .hint { padding: 2px 16px 8px; font-size: var(--t-1); } .strong { color: var(--text); }
</style>
