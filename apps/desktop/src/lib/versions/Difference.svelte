<script lang="ts">
  // One file in two states: what it means where that is known, its lines
  // otherwise.
  import { Button } from '$lib/components/ui/button';
  import type { Looked } from './versions.svelte';

  let { looked, oncompare = null }: { looked: Looked; oncompare?: (() => void) | null } = $props();
  const answer = $derived(looked.answer);
  // What git says about the files stands above already: from the first place on.
  const lines = $derived.by(() => {
    const all = (answer?.text ?? '').trimEnd().split('\n');
    const first = all.findIndex((line) => line.startsWith('@@'));
    return first < 0 ? all : all.slice(first);
  });
  const MOST = 400;
  const kind = (line: string) => (line.startsWith('+') ? 'plus' : line.startsWith('-') ? 'minus' : line.startsWith('@@') ? 'at' : '');
  const reach = $derived(answer?.workflow?.impact);
</script>

<div class="ov-text pt-0.5 pr-1 pb-2 pl-5" data-testid="difference">
  {#if !answer}
    <p class="text-muted-foreground">Comparing…</p>
  {:else}
    {#if answer.sentences.length > 0}
      <ul>
        {#each answer.sentences as sentence, i (i)}<li class="break-words">{sentence}</li>{/each}
      </ul>
    {/if}
    {#if reach && reach.outputs.length > 0}<p class="text-2xs text-muted-foreground">Affected outputs: {reach.outputs.join(', ')}. Run the workflow to see the effect.</p>{/if}
    {#if answer.problem}<p class="text-muted-foreground">Compared as text: {answer.problem}</p>{/if}
    {#if answer.text}
      <pre class="lines" data-testid="lines">{#each lines.slice(0, MOST) as line, i (i)}<span class={kind(line)}>{line || ' '}</span>{/each}</pre>
      {#if answer.cut || lines.length > MOST}<p class="text-2xs text-muted-foreground">Only the first changes are shown.</p>{/if}
    {:else if answer.sentences.length === 0 && !answer.problem}
      <p class="text-muted-foreground">No semantic changes.</p>
    {/if}
    {#if oncompare}<Button class="mt-1" size="xs" variant="outline" title="Highlights the changes in the graph, where each can be reverted" onclick={oncompare} data-testid="compare-in-graph">Show in graph</Button>{/if}
  {/if}
</div>

<style>
  .lines {
    max-height: 16rem;
    margin-top: 0.25rem;
    overflow: auto;
    border-radius: var(--radius-md);
    background: var(--field);
    padding: 0.375rem;
    font-size: var(--text-2xs);
    line-height: 1.45;
    user-select: text;
  }
  .lines span {
    display: block;
    width: max-content;
    min-width: 100%;
  }
  .plus {
    background: color-mix(in oklab, var(--success) 16%, transparent);
  }
  .minus {
    background: color-mix(in oklab, var(--destructive) 14%, transparent);
  }
  .at {
    color: var(--muted-foreground);
  }
</style>
