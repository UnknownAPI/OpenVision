<script lang="ts">
  // A small picture of a dataset sample's file, read by the backend
  // (`ovimage://…/sample/<id>`), loaded when the row scrolls into view and
  // kept by the dataset model until the file changes.
  import type { Preview } from '$lib/backend/preview';
  import type { AppModel } from '$lib/state/app.svelte';

  let { model, sample, version, size = 40 }: { model: AppModel; sample: string; version: string; size?: number } = $props();

  let canvas: HTMLCanvasElement | undefined = $state();
  let preview = $state.raw<Preview | null>(null);
  let failed = $state(false);
  let visible = $state(false);

  $effect(() => {
    if (!canvas) return;
    if (typeof IntersectionObserver === 'undefined') {
      visible = true;
      return;
    }
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) visible = true;
    });
    observer.observe(canvas);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (!visible) return;
    const key = `${sample}:${version}`;
    let current = true;
    failed = false;
    model.datasets.thumbnail(key, sample, size * 2).then(
      (loaded) => {
        if (current) preview = loaded;
      },
      () => {
        if (current) failed = true;
      },
    );
    return () => {
      current = false;
    };
  });

  $effect(() => {
    if (!canvas || !preview || typeof ImageData === 'undefined') return;
    canvas.width = preview.width;
    canvas.height = preview.height;
    canvas.getContext('2d')?.putImageData(new ImageData(new Uint8ClampedArray(preview.pixels), preview.width, preview.height), 0, 0);
  });
</script>

<canvas
  bind:this={canvas}
  class="inline-block rounded-sm bg-muted object-contain align-middle"
  style="width: {size}px; height: {size}px; image-rendering: pixelated"
  data-testid="thumbnail-{sample}"
  data-state={preview ? 'loaded' : failed ? 'failed' : 'loading'}
  title={failed ? 'The file cannot be read' : undefined}
></canvas>
