<script lang="ts">
  // A value as a small picture. Painted again only when the value is another one.
  import { shell } from '../shared/shell.svelte';
  import { paint } from './draw';
  import type { Img, Value } from './engine';
  let { value, backdrop, w, h }: { value: Value | undefined; backdrop?: Img; w: number; h: number } = $props();
  let canvas: HTMLCanvasElement;
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  $effect(() => { void shell.theme; paint(canvas, value, backdrop); });
</script>
<canvas bind:this={canvas} width={Math.round(w * dpr)} height={Math.round(h * dpr)} style:width="{w}px" style:height="{h}px"></canvas>
<style>canvas { display: block; border-radius: inherit; }</style>
