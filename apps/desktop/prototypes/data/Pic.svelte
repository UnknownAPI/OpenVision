<script lang="ts">
  // A picture of the dataset at a width, or what a node gives on it.
  import { isImg, type Value } from '../live/engine';
  import { live } from '../live/live.svelte';
  import Thumb from '../live/Thumb.svelte';
  let { sample, w = 150, value }: { sample: string; w?: number; value?: Value } = $props();
  const v = $derived(value ?? live.picture(sample));
  const h = $derived(isImg(v) ? Math.round((w * v.h) / v.w) : Math.round(w * 0.75));
</script>
<span class="pic" style:width="{w}px" style:height="{h}px">{#if v}{#key h}<Thumb value={v} {w} {h} />{/key}{/if}</span>
<style>.pic { display: block; flex: none; border-radius: 8px; overflow: hidden; background: var(--field); }</style>
