<script lang="ts">
  import GraphView from './GraphView.svelte';
  import Picture from './Picture.svelte';
  import Samples from './Samples.svelte';
  import Study from './Study.svelte';
  import { shell } from './shell.svelte';
  import { runs } from './runs.svelte';
  let { id, edit = $bindable(false) }: { id: string; edit?: boolean } = $props();
  const thing = $derived(shell.thing(id));
  function follow(s: string) { void runs.show(s); shell.open('inspection'); shell.open('picture'); }
</script>
{#if id === 'inspection'}<GraphView start="end" />
{:else if id === 'picture'}<Picture bind:edit />
{:else if id === 'parts'}<div class="col"><Samples onopen={follow} /></div>
{:else if id === 'study'}<Study onopen={follow} />
{:else}<div class="plain"><h2>{thing.name}</h2><p>{thing.says}</p><p class="quiet">This one is listed to judge how things are found and opened. What it holds is not drawn in the prototype.</p></div>{/if}
<style>
  .col { display: flex; flex-direction: column; height: 100%; } .plain { padding: 32px; max-width: 460px; } h2 { font-size: var(--t-4); font-weight: 600; } p { margin-top: 6px; }
</style>
