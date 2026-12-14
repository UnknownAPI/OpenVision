<script lang="ts">
  // What a check or an analysis found; a click shows the samples it is about.
  import type { Finding } from '$lib/bindings/data/Finding';
  import type { DataModel } from '$lib/state/data.svelte';

  let { data, findings, empty = 'Nothing was found.' }: { data: DataModel; findings: Finding[]; empty?: string } = $props();
  const color = { error: 'text-destructive', warning: 'text-amber-600 dark:text-amber-400', info: 'text-muted-foreground' };
  async function look(finding: Finding): Promise<void> {
    await data.filter([{ is: 'listed', samples: finding.samples ?? [] }]);
    data.tab = 'samples';
  }
</script>

{#if findings.length === 0}
  <p class="text-muted-foreground">{empty}</p>
{:else}
  <ul class="max-h-96 overflow-y-auto border rounded-md" data-testid="data-findings">
    {#each findings as f, i (i)}
      <li class="flex items-baseline gap-2 border-b px-2 py-0.5 last:border-b-0" data-testid="data-finding" data-code={f.code}>
        <span class="w-14 shrink-0 {color[f.level]}">{f.level}</span>
        <span class="ov-text min-w-0 flex-1">{f.message}</span>
        {#if f.samples?.length}<button class="shrink-0 underline" onclick={() => look(f)}>{f.samples.length === 1 ? f.samples[0] : `${f.samples.length} samples`}</button>{/if}
      </li>
    {/each}
  </ul>
{/if}
