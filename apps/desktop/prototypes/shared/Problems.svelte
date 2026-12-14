<script lang="ts">
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import { problems } from './wrong.svelte';
</script>
<div class="list" data-testid="problems">
  {#each problems.list as p (p.id)}
    <button class="item" onclick={() => problems.show(p)}><span class={p.kind === 'stops' ? 'bad' : 'warn'}>{#if p.kind === 'stops'}<CircleX />{:else}<CircleAlert />{/if}</span><span class="cut">{p.says}</span><span class="quiet cut grow">{p.where}</span><span class="quiet">{p.kind === 'stops' ? 'keeps it from running' : 'this picture'}</span></button>
  {:else}<p class="quiet">Nothing is wrong: the workflow can run, and this picture passed every check.</p>{/each}
</div>
<style> .list { padding: 2px 8px 8px; overflow-y: auto; height: 100%; } p { padding: 10px; } .item :global(svg) { color: currentColor; } span { display: inline-flex; } .cut { display: block; } </style>
