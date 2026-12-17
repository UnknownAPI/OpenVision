<script lang="ts">
  import { SvelteFlowProvider } from '@xyflow/svelte';
  import type { Snippet } from 'svelte';
  import Canvas from './Canvas.svelte';
  let { children, start = 'fit' }: { children?: Snippet; start?: 'fit' | 'end' } = $props();
</script>
<SvelteFlowProvider><Canvas {start}>{@render children?.()}</Canvas></SvelteFlowProvider>
