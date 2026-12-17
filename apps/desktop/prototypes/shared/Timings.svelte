<script lang="ts">
  import { graph } from './graph.svelte';
  import { runs } from './runs.svelte';
  import { view } from './view.svelte';
  const list = $derived(graph.nodes.map((n) => ({ n, ms: runs.of(n.id)?.ms ?? 0 })).filter((x) => x.ms > 0).sort((a, b) => b.ms - a.ms).slice(0, 12));
  const most = $derived(list[0]?.ms ?? 1);
</script>
<div class="t">{#each list as { n, ms } (n.id)}<button class="item" onclick={() => view.show(n.id)}><span class="cut">{graph.title(n)}</span><i style:width="{(ms / most) * 100}%"></i><span class="num">{ms} ms</span></button>{/each}<p class="quiet">Recorded once while the computer had other work; only the order means something.</p></div>
<style> .t { padding: 2px 8px 8px; overflow-y: auto; height: 100%; } .item { display: grid; grid-template-columns: 170px 1fr 70px; } i { height: 6px; border-radius: 3px; background: var(--accent); opacity: 0.55; } p { padding: 8px 10px; } </style>
