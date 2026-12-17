<script lang="ts">
  // A value between two others, where about is enough. Where it has to be exact there is a number beside it.
  import type { HTMLInputAttributes } from 'svelte/elements';

  let { value = $bindable(0), min = 0, max = 1, step = 0.01, class: more = '', ...rest }: Omit<HTMLInputAttributes, 'type' | 'value' | 'min' | 'max' | 'step'> & { value?: number; min?: number; max?: number; step?: number; [data: `data-${string}`]: unknown } = $props();
  const part = $derived(max > min ? Math.max(0, Math.min(1, (value - min) / (max - min))) : 0);
</script>

<input {...rest} type="range" class="ov-slider {more}" {min} {max} {step} bind:value style:--at={part} />
