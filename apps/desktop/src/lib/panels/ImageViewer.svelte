<script lang="ts">
  // Shows an image output of the last run. Pixels arrive over the binary
  // preview channel (never JSON or Base64) and are drawn on a canvas.
  import Maximize from '@lucide/svelte/icons/maximize';
  import ZoomIn from '@lucide/svelte/icons/zoom-in';
  import ZoomOut from '@lucide/svelte/icons/zoom-out';
  import { toBackendError } from '$lib/backend/api';
  import type { Preview } from '$lib/backend/preview';
  import type { ImageInfo } from '$lib/bindings/ImageInfo';
  import { Button } from '$lib/components/ui/button';
  import type { AppModel } from '$lib/state/app.svelte';
  import { centered, fit, samplePixel, toImage, zoomAt, type PixelSample, type ViewTransform } from '$lib/viewer/transform';

  let { model }: { model: AppModel } = $props();

  interface Entry {
    key: string;
    node: string;
    port: string;
    info: ImageInfo;
  }

  /** Every image produced by the last run, in execution order. */
  const images = $derived.by<Entry[]>(() => {
    const run = model.run;
    if (!run) return [];
    const list: Entry[] = [];
    for (const report of run.report.nodes) {
      for (const output of run.node_outputs[report.node] ?? []) {
        if (output.image) {
          list.push({ key: `${report.node}:${output.port}`, node: report.node, port: output.port, info: output.image });
        }
      }
    }
    return list;
  });

  const current = $derived.by<Entry | null>(() => {
    const selected = model.imageSelection;
    const match = selected && images.find((e) => e.node === selected.node && e.port === selected.port);
    return match ?? images[0] ?? null;
  });
  const handle = $derived(current?.info.handle);

  let container = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let size = $state({ width: 0, height: 0 });
  let loaded = $state.raw<{ preview: Preview; bitmap: HTMLCanvasElement | null } | null>(null);
  let view = $state<ViewTransform>({ scale: 1, x: 0, y: 0 });
  let loadError = $state<string | null>(null);
  let sample = $state.raw<PixelSample | null>(null);
  let dragging: { x: number; y: number } | null = null;

  const preview = $derived(loaded?.preview ?? null);

  // Fetch pixels whenever the displayed handle changes. A response that
  // arrives after the selection moved on is discarded.
  $effect(() => {
    const wanted = handle;
    let cancelled = false;
    sample = null;
    if (wanted === undefined) {
      loaded = null;
      loadError = null;
      return;
    }
    model.backend.fetchPreview(wanted).then(
      (result) => {
        if (cancelled) return;
        loaded = { preview: result, bitmap: rasterise(result) };
        loadError = null;
        view = fit(size, result);
      },
      (error: unknown) => {
        if (cancelled) return;
        loaded = null;
        loadError = toBackendError(error).message;
      },
    );
    return () => {
      cancelled = true;
    };
  });

  function rasterise(source: Preview): HTMLCanvasElement | null {
    if (source.width === 0 || source.height === 0) return null;
    const surface = document.createElement('canvas');
    surface.width = source.width;
    surface.height = source.height;
    const context = surface.getContext('2d');
    if (!context) return null;
    const data = context.createImageData(source.width, source.height);
    data.data.set(source.pixels);
    context.putImageData(data, 0, 0);
    return surface;
  }

  $effect(() => {
    const element = container;
    if (!element || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      const first = size.width === 0 && size.height === 0;
      size = { width: element.clientWidth, height: element.clientHeight };
      // An image that arrived before the panel had a size is fitted now.
      if (first && preview) view = fit(size, preview);
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  // Redraw on any change of image, geometry or size.
  $effect(() => {
    const context = canvas?.getContext('2d');
    if (!canvas || !context) return;
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.round(size.width * ratio));
    canvas.height = Math.max(1, Math.round(size.height * ratio));
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, canvas.width, canvas.height);
    if (!loaded?.bitmap) return;
    context.setTransform(view.scale * ratio, 0, 0, view.scale * ratio, view.x * ratio, view.y * ratio);
    // Show real pixels when magnified; smooth only when shrinking.
    context.imageSmoothingEnabled = view.scale < 1;
    context.drawImage(loaded.bitmap, 0, 0);
  });

  function local(event: MouseEvent): { x: number; y: number } {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  }

  function wheel(event: WheelEvent) {
    if (!preview) return;
    event.preventDefault();
    const point = local(event);
    view = zoomAt(view, point.x, point.y, event.deltaY < 0 ? 1.2 : 1 / 1.2);
  }

  function pointerMove(event: PointerEvent) {
    const point = local(event);
    if (dragging) {
      view = { ...view, x: view.x + point.x - dragging.x, y: view.y + point.y - dragging.y };
      dragging = point;
    }
    if (!preview) return;
    const pixel = toImage(view, preview, point.x, point.y);
    sample = pixel ? samplePixel(preview, pixel.x, pixel.y) : null;
  }

  function zoomCentre(factor: number) {
    view = zoomAt(view, size.width / 2, size.height / 2, factor);
  }
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="image-viewer">
  <div class="ov-section flex items-center gap-1 py-0.5">
    <span>Image</span>
    <select
      class="ov-select ml-1 min-w-0 flex-1 font-mono font-normal normal-case"
      aria-label="Image output"
      disabled={images.length === 0}
      value={current?.key ?? ''}
      onchange={(event) => {
        const entry = images.find((e) => e.key === event.currentTarget.value);
        if (entry) model.imageSelection = { node: entry.node, port: entry.port };
      }}
    >
      {#each images as entry (entry.key)}
        <option value={entry.key}>{entry.node}.{entry.port}</option>
      {:else}
        <option value="">no images</option>
      {/each}
    </select>
    <Button variant="ghost" size="icon-xs" title="Zoom out" aria-label="Zoom out" disabled={!preview} onclick={() => zoomCentre(1 / 1.5)}>
      <ZoomOut />
    </Button>
    <Button variant="ghost" size="icon-xs" title="Zoom in" aria-label="Zoom in" disabled={!preview} onclick={() => zoomCentre(1.5)}>
      <ZoomIn />
    </Button>
    <Button variant="ghost" size="xs" title="Show at 100 %" disabled={!preview} onclick={() => preview && (view = centered(size, preview, 1))}>
      1:1
    </Button>
    <Button variant="ghost" size="icon-xs" title="Fit to the panel (double-click)" aria-label="Fit" disabled={!preview} onclick={() => preview && (view = fit(size, preview))}>
      <Maximize />
    </Button>
  </div>
  <div
    bind:this={container}
    class="relative min-h-0 flex-1 overflow-hidden bg-background"
    class:cursor-grab={preview !== null}
    role="img"
    aria-label={current ? `Image ${current.node}.${current.port}` : 'No image'}
    onwheel={wheel}
    onpointerdown={(event) => {
      if (!preview) return;
      dragging = local(event);
      event.currentTarget.setPointerCapture(event.pointerId);
    }}
    onpointermove={pointerMove}
    onpointerup={() => (dragging = null)}
    onpointerleave={() => (sample = null)}
    ondblclick={() => preview && (view = fit(size, preview))}
  >
    <canvas bind:this={canvas} class="absolute inset-0 h-full w-full"></canvas>
    {#if loadError}
      <div class="absolute inset-0 flex items-center justify-center p-3 text-center text-xs text-destructive" data-testid="image-error">
        {loadError}
      </div>
    {:else if !current}
      <div class="absolute inset-0 flex items-center justify-center p-3 text-center text-xs text-muted-foreground">
        {model.run ? 'The last run produced no images.' : 'Run the workflow to see its images.'}
      </div>
    {/if}
  </div>
  <div class="flex h-5 shrink-0 items-center gap-3 border-t px-2 font-mono text-[10px] text-muted-foreground" data-testid="image-info">
    {#if current}
      <span>{current.info.width}×{current.info.height} {current.info.format}</span>
      <span title="The coordinate frame of the pixel coordinates" data-testid="image-frame"
        >frame {current.info.frame}{#if current.info.origin_x !== 0 || current.info.origin_y !== 0}
          at ({current.info.origin_x}, {current.info.origin_y}){/if}</span
      >
      {#if preview && preview.width !== preview.sourceWidth}
        <span title="The preview was subsampled for display">preview {preview.width}×{preview.height}</span>
      {/if}
      <span>{Math.round(view.scale * 100)}%</span>
      {#if model.runIsStale}<span class="text-warning">out of date</span>{/if}
      {#if sample}
        <span class="ml-auto" data-testid="pixel">x {sample.x} y {sample.y}</span>
        <span>R {sample.rgba[0]} G {sample.rgba[1]} B {sample.rgba[2]} A {sample.rgba[3]}</span>
      {/if}
    {/if}
  </div>
</section>
