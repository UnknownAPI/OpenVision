<script lang="ts">
  // Several methods for one task, side by side: when to choose each, what it
  // needs and where it ends. Wide, a table; narrow, one card per method.
  import type { Comparison } from '$lib/bindings/Comparison';
  import type { LearningView } from '$lib/bindings/LearningView';
  import type { LearnModel } from './learn.svelte';

  let { learn, view, comparison, full }: { learn: LearnModel; view: LearningView; comparison: Comparison; full: boolean } = $props();
</script>

{#snippet name(entry: string, text: string)}
  {#if view.leads[entry]}<button class="link font-medium" onclick={() => learn.open(entry)}>{text}</button>{:else}<span class="font-medium">{text}</span> <span class="text-muted-foreground">(not part of this build)</span>{/if}
{/snippet}

<p class="question">{comparison.question}</p>
{#if full}
  <div class="wrap">
    <table data-testid="comparison">
      <thead><tr><th scope="col">Method</th><th scope="col">Choose it when</th><th scope="col">Needs</th><th scope="col">Limits</th></tr></thead>
      <tbody>
        {#each comparison.options as o (o.entry)}
          <tr><th scope="row">{@render name(o.entry, o.name)}</th><td>{o.choose}</td><td>{o.needs}</td><td>{o.limits}</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
{:else}
  <ul class="cards" data-testid="comparison">
    {#each comparison.options as o (o.entry)}
      <li>
        <p>{@render name(o.entry, o.name)}</p>
        <p>{o.choose}</p>
        <p class="text-muted-foreground"><span class="font-medium">Needs:</span> {o.needs}</p>
        <p class="text-muted-foreground"><span class="font-medium">Limits:</span> {o.limits}</p>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .question {
    font-weight: 600;
  }
  .wrap {
    overflow-x: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 0.5rem 0.75rem 0.5rem 0;
    vertical-align: top;
    text-align: left;
  }
  thead th {
    color: var(--muted-foreground);
    font-weight: 600;
  }
  tbody tr {
    border-top: 1px solid var(--border);
  }
  tbody th {
    width: 22%;
    font-weight: 400;
  }
  td:nth-child(3),
  td:nth-child(4) {
    color: var(--muted-foreground);
  }
  .cards > li {
    padding: 0.5rem 0.625rem;
    border-radius: var(--radius-lg);
    background: var(--field);
  }
  .cards > li + li {
    margin-top: 0.375rem;
  }
  .cards p + p {
    margin-top: 0.25rem;
  }
  .link {
    color: var(--primary);
    text-align: left;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
