<script lang="ts">
  // What stands where nothing is yet: what it would be, and the one thing
  // that leads there (docs/ux/design-system.md).
  import type { Snippet } from 'svelte';
  import { Button } from '$lib/components/ui/button';

  interface Props {
    title: string;
    /** What to do next; a place that needs nothing from here has none. */
    action?: string;
    onact?: () => void;
    testid?: string;
    children: Snippet;
  }
  let { title, action, onact, testid, children }: Props = $props();
</script>

<div class="ov-text flex max-w-md flex-col items-start gap-1.5 p-6" data-testid={testid}>
  <p class="text-sm font-medium">{title}</p>
  <div class="text-muted-foreground">{@render children()}</div>
  {#if action && onact}<Button class="mt-2" size="xs" onclick={onact} data-testid={testid ? `${testid}-next` : undefined}>{action}</Button>{/if}
</div>
