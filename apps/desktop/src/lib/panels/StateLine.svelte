<script lang="ts">
  // The one line below the graph: what the results are, what changed, what that
  // did to the outputs, and how long it took. What matters least gives way first.
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import CircleDashed from '@lucide/svelte/icons/circle-dashed';
  import CircleDot from '@lucide/svelte/icons/circle-dot';
  import Clock from '@lucide/svelte/icons/clock';
  import History from '@lucide/svelte/icons/history';
  import type { Line } from '$lib/state/change.svelte';

  let { line }: { line: Line } = $props();
  const Mark = $derived(({ Before: History, Preview: CircleDashed, Approximate: CircleDashed, Waiting: Clock, 'Up to date': CircleCheck } as Record<string, typeof Clock>)[line.state] ?? CircleDot);
</script>

<Mark class="size-3.5 shrink-0 {line.state === 'Up to date' ? 'text-success' : line.state === 'Waiting' ? 'text-muted-foreground' : 'text-warning'}" />
<span class="min-w-0 shrink-[0.01] truncate" data-testid="line-state">{line.state}</span>
{#if line.what}<span class="min-w-0 shrink-[3] truncate font-mono text-2xs text-muted-foreground @max-[52rem]:hidden" title={line.what} data-testid="line-what">{line.what}</span>{/if}
{#if line.outputs}<span class="min-w-0 truncate @max-[46rem]:hidden" title={line.outputs} data-testid="line-outputs">{line.outputs}</span>{/if}
{#if line.took}
  {#if line.state !== 'Preview' && line.state !== 'Approximate'}<span class="sr-only">Run completed</span>{/if}
  <span class="shrink-0 text-muted-foreground @max-[46rem]:hidden" data-testid="line-took">{line.took}</span>
{/if}
