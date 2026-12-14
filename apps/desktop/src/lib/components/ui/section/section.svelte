<script lang="ts">
  // A part of a form: what it is about, and at its right what is set in it,
  // so that a folded part never hides that it holds something.
  import type { Snippet } from 'svelte';

  let { title, summary = '', note = '', tone = '', folds = false, open = $bindable(true), testid, children }: {
    title: string;
    /** What is set in it, in a few words. */
    summary?: string;
    /** One sentence on what it is for. */
    note?: string;
    tone?: '' | 'warning' | 'destructive';
    /** It can be folded: what is set now and then. */
    folds?: boolean;
    open?: boolean;
    testid?: string;
    children: Snippet;
  } = $props();
  const looks = $derived(tone === 'destructive' ? 'text-destructive' : tone === 'warning' ? 'text-warning' : 'text-muted-foreground');
</script>

{#snippet inside()}
  {#if note}<p class="ov-text mb-2 text-muted-foreground">{note}</p>{/if}
  <div class="flex flex-col gap-1">{@render children()}</div>
{/snippet}

{#if folds}
  <details class="ov-part" bind:open data-testid={testid}>
    <summary class="flex items-center gap-2"><span class="font-semibold">{title}</span><span class="ml-auto truncate {looks}">{summary}</span></summary>
    <div class="pt-1">{@render inside()}</div>
  </details>
{:else}
  <section class="ov-part" aria-label={title} data-testid={testid}>
    <div class="mb-1.5 flex items-center gap-2"><h3 class="font-semibold">{title}</h3><span class="ml-auto truncate {looks}">{summary}</span></div>
    {@render inside()}
  </section>
{/if}
