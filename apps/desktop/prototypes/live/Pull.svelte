<script lang="ts">
  // A number in the hand: pulled, typed or stepped. While it is held it is only
  // looked at; letting go keeps it and Escape does not. `bare` is the same
  // thing written into the row of a node.
  let { value, min = 0, max = 100, step = 1, unit = '', label, bare = false, onhold, onkeep, ondrop }: {
    value: number; min?: number; max?: number; step?: number; unit?: string; label: string; bare?: boolean;
    onhold: (v: number) => void; onkeep: () => void; ondrop: () => void;
  } = $props();
  let held = $state<number | null>(null);
  let typing = $state(false);
  let from = $state({ x: 0, v: 0, moved: false });
  /** Stepped with an arrow key that is still down: looked at, and kept when the key is let go. */
  let keyed = false;
  const shown = $derived(held ?? value);
  /** Pixels for one step: the whole range within a hand's width, a single step never lost. */
  const per = $derived(Math.min(16, Math.max(2, 240 / ((max - min) / step))));
  const fit = (v: number) => Math.min(max, Math.max(min, Math.round(v / step) * step));
  function down(e: PointerEvent & { currentTarget: HTMLElement }) {
    if (e.button !== 0) return;
    try { e.currentTarget.setPointerCapture(e.pointerId); } catch { /* a pointer that is gone already */ }
    from = { x: e.clientX, v: value, moved: false };
    held = value;
  }
  function move(e: PointerEvent) {
    if (held === null) return;
    const d = e.clientX - from.x;
    if (!from.moved && Math.abs(d) < 3) return;
    from.moved = true;
    const next = fit(from.v + Math.round(d / per) * step * (e.shiftKey ? 10 : 1));
    if (next !== held) { held = next; onhold(next); }
  }
  function up() {
    if (held === null) return;
    held = null;
    if (from.moved) onkeep(); else typing = true;
  }
  function cancel() {
    if (held === null) return;
    held = null;
    ondrop();
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') { keyed = false; cancel(); return; }
    const by = e.key === 'ArrowUp' || e.key === 'ArrowRight' ? 1 : e.key === 'ArrowDown' || e.key === 'ArrowLeft' ? -1 : 0;
    if (by === 0) { if (e.key === 'Enter') typing = true; return; }
    e.preventDefault();
    e.stopPropagation();
    const next = fit((held ?? value) + by * step * (e.shiftKey ? 10 : 1));
    if (next === (held ?? value)) return;
    keyed = true;
    from = { ...from, moved: true };
    held = next;
    onhold(next);
  }
  /** The arrow key is let go, or the number is left: what it showed is kept, as one step. */
  function settle() {
    if (!keyed) return;
    keyed = false;
    if (held === null) return;
    held = null;
    onkeep();
  }
  const ready = (n: HTMLInputElement) => { n.focus(); n.select(); };
</script>

{#if typing}
  <input class="box nodrag nopan" class:bare class:field={!bare} aria-label={label} value={String(value)} use:ready
    oninput={(e) => { const v = Number(e.currentTarget.value.replace(',', '.')); if (e.currentTarget.value.trim() !== '' && Number.isFinite(v)) onhold(fit(v)); else ondrop(); }}
    onblur={() => { ondrop(); typing = false; }}
    onkeydown={(e) => { e.stopPropagation(); if (e.key === 'Escape') { ondrop(); typing = false; } else if (e.key === 'Enter') { onkeep(); typing = false; } }} />
{:else}
  <button class="box pull nodrag nopan" class:bare class:held={held !== null && from.moved} role="spinbutton" aria-label={label} aria-valuenow={shown} aria-valuemin={min} aria-valuemax={max} data-testid="pull-{label}"
    onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={cancel} onkeydown={key} onkeyup={(e) => { if (e.key.startsWith('Arrow')) settle(); }} onblur={settle}>
    {#if !bare}<i style:width="{((shown - min) / (max - min)) * 100}%"></i>{/if}
    <span>{shown}</span>{#if unit}<em>{unit}</em>{/if}
  </button>
{/if}

<style>
  .box { width: 100%; height: 28px; }
  .pull { position: relative; overflow: hidden; display: flex; align-items: center; gap: 4px; padding: 0 10px; border-radius: var(--r-2); background: var(--field); cursor: ew-resize; touch-action: none; }
  .pull:hover { background: var(--active); }
  .pull.held { box-shadow: 0 0 0 1.5px var(--accent); }
  i { position: absolute; left: 0; top: 0; bottom: 0; background: var(--chosen); }
  span, em { position: relative; } em { font-style: normal; color: var(--text-3); }
  .bare { width: auto; min-width: 26px; height: 18px; padding: 0 5px; margin-right: -5px; border-radius: 5px; background: none; justify-content: flex-end; color: var(--text); }
  .bare:hover { background: var(--field); }
  input.bare { width: 52px; border: 0; background: var(--field); text-align: right; user-select: text; outline: 1.5px solid var(--accent); }
</style>
