<script lang="ts">
  // What moves an output: every value before it, with the nearest place at
  // which the output becomes another one, the nearest first. The band is the
  // range of the value: where the output stays what it is, and where it does
  // not. A value can be pulled here; the graph shows what that does.
  import { bound } from './engine';
  import { live, nameOf, type Move } from './live.svelte';
  import Pull from './Pull.svelte';

  /** As many as are shown before the rest is asked for: the nearest ones. */
  const FIRST = 6;
  let all = $state(false);
  const m = $derived(live.moves!);
  const moving = $derived((m.rows ?? []).filter((r) => r.margin !== Infinity));
  const still = $derived((m.rows ?? []).filter((r) => r.margin === Infinity));
  const more = $derived(Math.max(0, moving.length - FIRST) + still.length);
  /** The value as it is now: in the hand, else kept. */
  function now(r: Move, doc = live.hand?.doc ?? live.doc): number | boolean {
    const n = doc.find((x) => x.id === r.node);
    const b = n && bound(n, r.port);
    return b && 'const' in b ? b.const : r.value;
  }
  const part = (r: Move, v: number) => ((v - r.port.min!) / (r.port.max! - r.port.min! || 1)) * 100;
  /** Each value that was tried stands for the range up to half the way to its neighbours. */
  function cells(r: Move): { left: number; width: number; same: boolean; says: string }[] {
    return r.samples.map((s, i) => {
      const [a, b] = [r.samples[i - 1], r.samples[i + 1]];
      const [from, to] = [a ? (a.v + s.v) / 2 : r.port.min!, b ? (b.v + s.v) / 2 : r.port.max!];
      return { left: part(r, from), width: part(r, to) - part(r, from), same: s.same, says: `${s.v}: ${s.out}` };
    });
  }
  function says(r: Move): string {
    if (typeof r.value === 'boolean') return r.flip === undefined ? 'The same either way' : `${r.flip} when ${r.value ? 'off' : 'on'}`;
    const [a, b] = [r.below, r.above];
    if (a && b) return a.out === b.out ? `${a.out} at ${a.at} and at ${b.at}` : `${a.out} at ${a.at}, ${b.out} at ${b.at}`;
    return a || b ? `${(a ?? b)!.out} at ${(a ?? b)!.at}` : `The same from ${r.port.min} to ${r.port.max}`;
  }
</script>

{#snippet line(r: Move)}
  {@const v = now(r)}
  <div class="row" data-testid="move-{r.id}">
    <button class="cut name" title="Select {r.title}" onclick={() => (live.selected = r.node)}>{r.title}<span class="quiet">{' · '}{r.port.name}</span></button>
    {#if typeof v === 'boolean'}
      <span class="band none"></span>
      <button class="switch" role="switch" aria-checked={v} aria-label="{r.title} {r.port.name}" onclick={() => live.set(r.node, r.port.id, !v)}><i></i></button>
    {:else}
      <span class="band" role="img" aria-label="Where {m.name} stays {m.now} over {r.port.name}">
        {#each cells(r) as c, i (i)}<i class:other={!c.same} title={c.says} style:left="{c.left}%" style:width="{c.width}%"></i>{/each}
        <b style:left="{part(r, v)}%"></b>
      </span>
      <Pull value={now(r, live.doc) as number} min={r.port.min} max={r.port.max} step={r.port.step} unit={r.port.unit} label="{r.title} {r.port.name}" onhold={(x) => live.hold(r.node, r.port.id, x)} onkeep={() => live.keep()} ondrop={() => live.drop('value')} />
    {/if}
    <span class="cut says" class:quiet={r.margin === Infinity}>{says(r)}</span>
  </div>
{/snippet}

<div class="float moves" role="dialog" aria-label="What moves {m.name}" data-testid="moves">
  <div class="head"><span class="grow cut">What moves {m.name}{#if m.now}<span class="quiet">{', now '}{m.now}</span>{/if}</span><button class="icon" aria-label="Close" onclick={() => live.unask()}>✕</button></div>
  <p class="quiet note">On {nameOf(live.sample)}. Each value was tried across its range: where the output stays, and the nearest place at which it becomes another one.{#if m.done < m.all}{' '}{m.done} of {m.all} values tried.{/if}</p>
  {#if m.rows}
    {#each all ? moving : moving.slice(0, FIRST) as r (r.id)}{@render line(r)}{:else}<p class="quiet note">No value before it changes it within its range.</p>{/each}
    {#if all && still.length}
      <p class="quiet note sep">{still.length === 1 ? 'This one does' : 'These do'} not change it anywhere in {still.length === 1 ? 'its' : 'their'} range.</p>
      {#each still as r (r.id)}{@render line(r)}{/each}
    {/if}
    {#if more}<button class="more quiet" aria-expanded={all} data-testid="moves-more" onclick={() => (all = !all)}>{all ? 'Only the nearest' : `${more} more, farther from changing it`}<span>{all ? '−' : '+'}</span></button>{/if}
  {/if}
</div>

<style>
  .moves { position: absolute; left: 12px; bottom: 64px; width: min(720px, calc(100% - 24px)); max-height: calc(100% - 120px); overflow-y: auto; padding-bottom: 8px; }
  .note { padding: 0 16px 8px; } .sep { padding-top: 10px; }
  .row { display: grid; grid-template-columns: 172px minmax(60px, 1fr) 92px 190px; align-items: center; gap: 12px; min-height: 34px; padding: 0 16px; }
  .name { text-align: left; border-radius: var(--r-1); } .name:hover { color: var(--accent); }
  .band { position: relative; height: 10px; border-radius: 5px; background: var(--field); overflow: hidden; } .band.none { background: none; }
  .band i { position: absolute; top: 0; bottom: 0; background: color-mix(in oklch, var(--good) 55%, transparent); }
  .band i.other { background: color-mix(in oklch, var(--accent) 28%, transparent); }
  .band b { position: absolute; top: 0; bottom: 0; width: 2px; margin-left: -1px; background: var(--text); transition: left var(--m-press) var(--ease-out); }
  .says { font-size: var(--t-1); }
  .switch { width: 30px; height: 18px; border-radius: 9px; background: var(--line-2); position: relative; justify-self: start; transition: background var(--m-press) var(--ease-out); }
  .switch i { position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%; background: var(--raised); transition: translate var(--m-press) var(--ease-out); }
  .switch[aria-checked='true'] { background: var(--accent); } .switch[aria-checked='true'] i { translate: 12px 0; }
  .more { display: flex; justify-content: space-between; width: calc(100% - 20px); margin: 6px 10px 0; padding: 6px; border-radius: var(--r-2); text-align: left; } .more:hover { background: var(--hover); }
</style>
