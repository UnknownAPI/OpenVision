<script lang="ts">
  // A number that is dragged, typed or stepped. Dragging shows every value at
  // once and is one change; Escape puts the old one back.
  let { value, min = null, max = null, step = 1, unit = '', label, onchange, oninput }: { value: number; min?: number | null; max?: number | null; step?: number; unit?: string; label: string; onchange: (v: number) => void; oninput?: (v: number) => void } = $props();
  let held = $state<number | null>(null);
  let typing = $state(false);
  let from = $state({ x: 0, v: 0, moved: false });
  const shown = $derived(held ?? value);
  const digits = $derived(Math.max(0, -Math.floor(Math.log10(step))));
  const hold = (v: number) => Math.min(max ?? Infinity, Math.max(min ?? -Infinity, Number(v.toFixed(digits))));
  function move(e: PointerEvent) {
    if (held === null) return;
    const d = e.clientX - from.x;
    if (!from.moved && Math.abs(d) < 3) return;
    from.moved = true;
    const next = hold(from.v + Math.round(d / 4) * step * (e.shiftKey ? 10 : e.altKey ? 0.1 : 1));
    if (next !== held) { held = next; oninput?.(next); }
  }
  function up() {
    if (held === null) return;
    if (!from.moved) typing = true;
    else if (held !== value) onchange(held);
    held = null;
  }
  const ready = (n: HTMLInputElement) => { n.focus(); n.select(); };
</script>

{#if typing}
  <input class="field box" aria-label={label} value={String(value)} use:ready onblur={() => (typing = false)}
    onkeydown={(e) => { if (e.key === 'Escape') typing = false; if (e.key === 'Enter') { const v = Number(e.currentTarget.value.replace(',', '.')); if (Number.isFinite(v) && v !== value) onchange(hold(v)); typing = false; } }} />
{:else}
  <button class="box scrub" class:held={held !== null && from.moved} role="spinbutton" aria-label={label} aria-valuenow={shown} aria-valuemin={min ?? undefined} aria-valuemax={max ?? undefined} data-testid="scrub-{label}"
    onpointerdown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); from = { x: e.clientX, v: value, moved: false }; held = value; }} onpointermove={move} onpointerup={up} onpointercancel={() => { held = null; oninput?.(value); }}
    onkeydown={(e) => { if (e.key === 'Escape' && held !== null) { held = null; oninput?.(value); } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { e.preventDefault(); onchange(hold(value + (e.key === 'ArrowUp' ? 1 : -1) * step * (e.shiftKey ? 10 : 1))); } }}>
    {#if min !== null && max !== null && max - min <= 1000}<i style:width="{((shown - min) / (max - min)) * 100}%"></i>{/if}
    <span>{shown.toFixed(digits)}</span>{#if unit}<em>{unit}</em>{/if}
  </button>
{/if}

<style>
  .box { width: 100%; height: 26px; }
  .scrub { position: relative; overflow: hidden; display: flex; align-items: center; gap: 4px; padding: 0 8px; border: 1px solid var(--line-2); border-radius: var(--r-2); background: var(--canvas); cursor: ew-resize; touch-action: none; }
  .scrub:hover { border-color: var(--text-3); }
  .scrub.held { border-color: var(--accent); }
  i { position: absolute; left: 0; top: 0; bottom: 0; background: var(--chosen); }
  span, em { position: relative; } em { font-style: normal; color: var(--text-3); }
</style>
