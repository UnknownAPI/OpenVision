<script lang="ts">
  // Every picture on one line, by a number a node gives for it, in the colour
  // of its label; and the bounds within which the workflow says yes.
  import { nameOf } from '../live/live.svelte';
  let { of, least, most, sample, onpick }: { of: { sample: string; v: number; color?: string; label?: string }[]; least?: number; most?: number; sample: string; onpick: (s: string) => void } = $props();
  const reach = $derived(Math.max(4, Math.ceil(Math.max(most ?? 0, least ?? 0, ...of.map((d) => d.v)) * 1.12)));
  const part = (v: number) => (Math.min(v, reach) / reach) * 100;
  const dots = $derived.by(() => {
    const rows: number[] = [];
    return [...of].sort((a, b) => a.v - b.v).map((d) => {
      const x = part(d.v);
      let row = rows.findIndex((last) => x - last > 2.2);
      if (row < 0) row = rows.length;
      rows[row] = x;
      return { d, x, row };
    });
  });
  const lanes = $derived(Math.max(1, ...dots.map((d) => d.row + 1)));
</script>
<div class="scale" style:--lanes={lanes}>
  {#if least !== undefined && most !== undefined}<i class="zone" style:left="{part(least)}%" style:width="{Math.max(0.6, part(most) - part(least))}%"></i>{/if}
  {#each dots as { d, x, row } (d.sample)}
    <button class="dot" class:on={d.sample === sample} style:left="{x}%" style:bottom="{4 + row * 13}px" style:--c={d.color ?? 'var(--text-3)'} title="{nameOf(d.sample)}{d.label ? `, labelled ${d.label}` : ''}: {d.v}" aria-label="{nameOf(d.sample)}, {d.v}" onclick={() => onpick(d.sample)}></button>
  {/each}
</div>
<div class="axis quiet"><span>0</span><span>{reach}</span></div>
<style>
  .scale { position: relative; height: calc(var(--lanes) * 13px + 12px); margin: 0 8px; border-bottom: 1px solid var(--line-2); }
  .zone { position: absolute; top: 0; bottom: 0; min-width: 6px; margin-left: -3px; background: color-mix(in oklch, var(--good) 16%, transparent); border-radius: 4px 4px 0 0; transition: left var(--m-press) var(--ease-out), width var(--m-press) var(--ease-out); }
  .dot { position: absolute; width: 10px; height: 10px; margin-left: -5px; border-radius: 50%; background: var(--c); box-shadow: 0 0 0 1.5px var(--raised); transition: left var(--m-place) var(--ease-out); }
  .dot:hover { scale: 1.3; } .dot.on { outline: 2px solid var(--accent); outline-offset: 1.5px; }
  .axis { display: flex; justify-content: space-between; margin: 2px 8px 0; font-size: 10.5px; }
</style>
