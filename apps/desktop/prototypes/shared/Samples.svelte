<script lang="ts">
  // The pictures of the dataset with what became of them.
  import { nameOf, OUTCOMES, picture, runs, samples, all } from './runs.svelte';
  let { strip = false, onopen }: { strip?: boolean; onopen?: (s: string) => void } = $props();
  let only = $state<string | null>(null);
  const shown = $derived(samples.filter((s) => strip || !only || all[s]!.outputs.outcome === only));
  function draw(node: HTMLCanvasElement, s: string) { void picture(s).then((c) => node.getContext('2d')!.drawImage(c, 0, 0, node.width, node.height)); }
</script>
{#if !strip}
  <div class="filters"><button class="btn" aria-pressed={only === null} class:on={only === null} onclick={() => (only = null)}>All {samples.length}</button>
    {#each Object.entries(OUTCOMES) as [id, [name, c]] (id)}<button class="btn" class:on={only === id} aria-pressed={only === id} onclick={() => (only = only === id ? null : id)}><i class="mark {c}"></i>{name} {samples.filter((s) => all[s]!.outputs.outcome === id).length}</button>{/each}
  </div>
{/if}
<div class="grid" class:strip data-testid="samples">
  {#each shown as s (s)}
    {@const [name, c] = OUTCOMES[all[s]!.outputs.outcome]}
    <button class="card" class:on={runs.sample === s} onclick={() => void runs.show(s)} ondblclick={() => onopen?.(s)} title="{nameOf(s)}: {name}">
      <canvas width="200" height="150" use:draw={s}></canvas>
      <span class="row"><i class="mark {c}"></i><span class="cut grow">{nameOf(s)}</span>{#if !strip}<span class={c}>{name}</span>{/if}</span>
    </button>
  {/each}
</div>
<style>
  .filters { display: flex; flex-wrap: wrap; gap: 6px; padding: 6px 12px 10px; flex: none; } .btn.on { border-color: var(--accent); background: var(--chosen); }
  .mark { width: 8px; height: 8px; border-radius: 50%; background: currentColor; flex: none; } .mark.bad { border-radius: 1px; } .mark.warn { rotate: 45deg; border-radius: 1px; } .mark.quiet { background: none; border: 1.5px solid; }
  .grid { flex: 1; min-height: 0; display: grid; grid-auto-rows: max-content; grid-template-columns: repeat(auto-fill, minmax(168px, 1fr)); gap: 10px; padding: 2px 12px 12px; overflow-y: auto; align-content: start; }
  .card { border: 1px solid var(--line); border-radius: var(--r-2); overflow: hidden; background: var(--surface); transition: border-color var(--m-press) var(--ease-out); }
  .card:hover { border-color: var(--text-3); } .card.on { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
  canvas { display: block; width: 100%; } .row { padding: 5px 8px; }
  .strip { display: flex; padding: 8px 12px; overflow: auto hidden; gap: 8px; } .strip .card { flex: 0 0 112px; } .strip .row { padding: 3px 6px; font-size: var(--t-1); }
</style>
