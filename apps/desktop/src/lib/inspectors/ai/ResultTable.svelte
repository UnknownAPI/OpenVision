<script lang="ts">
  // A table of AI results (ADR 0059), one row per item of a list output:
  // the columns come from the registration, every value from the backend.
  // A row and the item's overlay are linked: clicking a row emphasises the
  // overlay in the image viewer, and clicking the overlay there emphasises
  // the row (`state/emphasis.svelte.ts`). A score bar shows the score as
  // decoded (a softmax value, a sigmoid …), never as a calibrated
  // probability.
  import type { ValueSummary } from '$lib/bindings/ValueSummary';
  import { emphasis, emphasize } from '$lib/state/emphasis.svelte';
  import type { TypeMap } from '$lib/types';
  import { num } from './results';

  export interface Column {
    title: string;
    text: (item: ValueSummary) => string;
    mono?: boolean;
  }

  let {
    items,
    len,
    source,
    columns,
    kind,
    rejected = () => false,
    empty = 'No result.',
  }: {
    items: ValueSummary[];
    len: number;
    types: TypeMap;
    source: string | null;
    columns: Column[];
    /** What the rows are (`detections`), for tests and people. */
    kind: string;
    /** Rows shown apart (a class below the threshold). */
    rejected?: (item: ValueSummary) => boolean;
    empty?: string;
  } = $props();

  const emphasised = $derived(source !== null && emphasis.current?.key === source ? emphasis.current.item : null);
  let showRejected = $state(true);
  const anyRejected = $derived(items.some((i) => rejected(i)));
</script>

<div class="text-[10px]" data-testid="ai-results-{kind}">
  <div class="mb-0.5 flex items-center gap-2 text-muted-foreground">
    <span>{len} {kind}{#if len > items.length} ({items.length} shown){/if}</span>
    {#if anyRejected}
      <label class="flex items-center gap-1"><input type="checkbox" bind:checked={showRejected} data-testid="ai-results-{kind}-rejected" />below threshold</label>
    {/if}
    {#if source !== null}<span title="Click a row to emphasise its overlay in the image viewer">· linked to the viewer</span>{/if}
  </div>
  {#if items.length === 0}
    <div class="text-muted-foreground italic">{empty}</div>
  {:else}
    <table class="w-full border-collapse">
      <thead>
        <tr class="border-b text-left text-muted-foreground">
          <th class="pr-1 font-normal">#</th>
          {#each columns as c (c.title)}<th class="pr-1.5 font-normal">{c.title}</th>{/each}
        </tr>
      </thead>
      <tbody>
        {#each items as item, i (i)}
          {#if showRejected || !rejected(item)}
            {@const s = num(item, 'score')}
            <tr
              class="cursor-pointer border-b hover:bg-accent {emphasised === i ? 'bg-amber-400/25' : ''} {rejected(item) ? 'text-muted-foreground' : ''}"
              data-testid="ai-row-{kind}-{i}"
              aria-selected={emphasised === i}
              onclick={() => source !== null && emphasize(source, i)}
            >
              <td class="pr-1 font-mono text-muted-foreground">{i}</td>
              {#each columns as c (c.title)}
                <td class="pr-1.5 {c.mono ? 'font-mono' : ''}">
                  {#if c.title === 'score' && s !== null}
                    <span class="inline-flex items-center gap-1">
                      <span class="inline-block h-1.5 w-10 rounded bg-muted"><span class="block h-1.5 rounded bg-primary" style="width: {Math.max(0, Math.min(1, s)) * 100}%"></span></span>
                      {c.text(item)}
                    </span>
                  {:else}
                    {c.text(item)}
                  {/if}
                </td>
              {/each}
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}
</div>
