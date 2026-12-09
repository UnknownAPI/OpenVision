<script lang="ts">
  // Shows an image output of the last run, also from inside subgraph runs.
  // Pixels arrive over the binary preview channel (never JSON or Base64)
  // and are drawn on a canvas. Overlays are drawn on top, never into the
  // pixels: those of the selected node's outputs, of outputs the inspector
  // chose, and the handles of a constant being edited. Only overlays in the
  // image's frame are drawn; the viewer says which frames it left out. A
  // constant of another frame is edited through a placement (a fixture)
  // when the last run found one from its frame to the image's.
  import Maximize from '@lucide/svelte/icons/maximize';
  import ZoomIn from '@lucide/svelte/icons/zoom-in';
  import ZoomOut from '@lucide/svelte/icons/zoom-out';
  import { toBackendError } from '$lib/backend/api';
  import type { Preview } from '$lib/backend/preview';
  import type { Handle } from '$lib/bindings/Handle';
  import type { ImageInfo } from '$lib/bindings/ImageInfo';
  import type { Literal } from '$lib/bindings/Literal';
  import type { Overlay } from '$lib/bindings/Overlay';
  import type { Placement } from '$lib/bindings/Placement';
  import type { PlacementCandidate } from '$lib/bindings/PlacementCandidate';
  import { Button } from '$lib/components/ui/button';
  import { editLabel, type AppModel } from '$lib/state/app.svelte';
  import { drawOverlay } from '$lib/viewer/draw';
  import { fromScreen, hitHandle, partition, runImages, runValues, toScreen, valueKey } from '$lib/viewer/overlays';
  import { registerViewerProbe, type ViewerSnapshot } from '$lib/viewer/probe';
  import { centered, fit, samplePixel, toImage, zoomAt, type PixelSample, type ViewTransform } from '$lib/viewer/transform';

  let { model }: { model: AppModel } = $props();

  interface Entry {
    key: string;
    node: string;
    port: string;
    info: ImageInfo;
  }

  /** Every image produced by the last run, in execution order, nested ones included. */
  const images = $derived.by<Entry[]>(() =>
    runImages(model.run).map((value) => ({ key: value.key, node: value.path, port: value.port, info: value.info })),
  );

  const current = $derived.by<Entry | null>(() => {
    const selected = model.imageSelection;
    const match = selected && images.find((e) => e.node === selected.node && e.port === selected.port);
    return match ?? images[0] ?? null;
  });
  const handle = $derived(current?.info.handle);

  /** Overlays of run values: the selected node's outputs and those chosen in the inspector. */
  const runOverlays = $derived.by<Overlay[]>(() => {
    const selectedPath = model.selectedNode === null ? null : model.pathOf(model.selectedNode);
    const shown = new Set(model.shownOverlays);
    return runValues(model.run)
      .filter((value) => value.path === selectedPath || shown.has(valueKey(value.path, value.port)))
      .flatMap((value) => value.output.overlays ?? []);
  });

  // The constant being edited: its overlay as the backend draws it, or
  // the preview of a drag in progress.
  let edited = $state.raw<Overlay[]>([]);
  let editError = $state<string | null>(null);
  let dragged = $state.raw<{ handle: Handle; base: Literal; moved: Literal | null } | null>(null);
  let pendingMove: [number, number] | null = null;
  let moving = false;
  // Whether the edited value's overlays are still being asked for; read by
  // the test interface only, so not reactive.
  let editLoading = false;
  // Whether a finished drag is being applied to the document (test interface only).
  let committing = false;

  // A constant of another frame than the image (a region in the part
  // frame over the camera image) is drawn and edited through a placement
  // the last run found: a fixture or transform from its frame to the
  // image's. The backend lists them; with several, the person chooses.
  interface Placed {
    frame: string;
    candidates: PlacementCandidate[];
    used: PlacementCandidate | null;
  }
  let placed = $state.raw<Placed | null>(null);
  let placementKey = $state<string | null>(null);
  const candidateKey = (candidate: PlacementCandidate) => `${candidate.node}.${candidate.port}`;

  $effect(() => {
    const target = model.editTarget;
    const constant = model.editedValue;
    const info = current?.info ?? null;
    const chosen = placementKey;
    let cancelled = false;
    if (!target || constant === null) {
      editLoading = false;
      edited = [];
      placed = null;
      editError = target ? 'The edited value is not a constant in the graph that is shown.' : null;
      return;
    }
    const backend = model.backend;
    editLoading = true;
    const draw = async (): Promise<Overlay[]> => {
      const own = await backend.literalOverlays(target.type, constant);
      const frames = [...new Set(own.map((overlay) => overlay.frame))];
      const [frame] = frames;
      if (!info || frames.length !== 1 || frame === undefined || frame === info.frame) {
        if (!cancelled) placed = null;
        return own;
      }
      const candidates = await backend.placementsFor(info.handle, frame);
      const usable = candidates.filter((candidate) => !candidate.problem);
      const used = usable.find((candidate) => candidateKey(candidate) === chosen) ?? (usable.length === 1 ? usable[0] : null) ?? null;
      if (!cancelled) placed = { frame, candidates, used };
      return used ? backend.literalOverlays(target.type, constant, used.placement) : own;
    };
    draw().then(
      (overlays) => {
        if (cancelled) return;
        editLoading = false;
        if (dragged) return;
        edited = overlays;
        editError = null;
      },
      (error: unknown) => {
        if (cancelled) return;
        editLoading = false;
        editError = toBackendError(error).message;
      },
    );
    return () => {
      cancelled = true;
    };
  });

  /** The placement in use, as the status line shows it. */
  function describe(placement: Placement): string {
    const degrees = (placement.angle * 180) / Math.PI;
    const round = (v: number) => Math.round(v * 100) / 100;
    return `${placement.from}→${placement.to}: (${round(placement.x)}, ${round(placement.y)}) ${round(degrees)}° ×${round(placement.scale)}`;
  }

  const frame = $derived(current?.info.frame ?? null);
  const shownRunOverlays = $derived(frame === null ? { drawn: [], hidden: [] } : partition(runOverlays, frame));
  const shownEdited = $derived(frame === null ? { drawn: [], hidden: [] } : partition(edited, frame));
  const hiddenFrames = $derived([...new Set([...shownRunOverlays.hidden, ...shownEdited.hidden])].sort());
  const handles = $derived(shownEdited.drawn.flatMap((overlay) => overlay.handles ?? []));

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

  // Device pixels per CSS pixel. Changes when the window moves to a
  // display with another scale or the system scale changes; the canvas is
  // then resized and redrawn at the new resolution.
  let ratio = $state(typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1);
  $effect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia(`(resolution: ${ratio}dppx)`);
    const changed = () => (ratio = window.devicePixelRatio || 1);
    query.addEventListener('change', changed);
    return () => query.removeEventListener('change', changed);
  });

  // Repaints so far; read by the test interface only.
  let paints = 0;
  let painted = false;

  // Redraw on any change of image, geometry or size.
  $effect(() => {
    const context = canvas?.getContext('2d');
    if (!canvas || !context) return;
    paints += 1;
    canvas.width = Math.max(1, Math.round(size.width * ratio));
    canvas.height = Math.max(1, Math.round(size.height * ratio));
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, canvas.width, canvas.height);
    painted = Boolean(loaded?.bitmap);
    if (!loaded?.bitmap) return;
    context.setTransform(view.scale * ratio, 0, 0, view.scale * ratio, view.x * ratio, view.y * ratio);
    // Show real pixels when magnified; smooth only when shrinking.
    context.imageSmoothingEnabled = view.scale < 1;
    context.drawImage(loaded.bitmap, 0, 0);
    // Overlays in screen coordinates, so lines stay thin at any zoom.
    const info = current?.info;
    if (!info || !preview) return;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    const map = (x: number, y: number) => toScreen(view, info, preview, x, y);
    const unit = view.scale * (info.width > 0 ? preview.width / info.width : 1);
    const extent = Math.hypot(size.width, size.height);
    for (const overlay of shownRunOverlays.drawn) drawOverlay(context, overlay, map, unit, extent, overlayColor, false);
    for (const overlay of shownEdited.drawn) drawOverlay(context, overlay, map, unit, extent, editColor, true);
  });

  const overlayColor = '#22d3ee';
  const editColor = '#facc15';

  /** Asks the backend where the dragged handle puts the constant; one request at a time. */
  function requestMove(x: number, y: number) {
    const target = model.editTarget;
    const drag = dragged;
    if (!target || !drag) return;
    if (moving) {
      pendingMove = [x, y];
      return;
    }
    moving = true;
    const backend = model.backend;
    const step = async () => {
      const placement = placed?.used?.placement ?? null;
      const moved = await backend.moveHandle(target.type, drag.base, drag.handle.id, x, y, placement);
      const overlays = await backend.literalOverlays(target.type, moved, placement);
      if (dragged !== drag) return;
      dragged = { ...drag, moved };
      edited = overlays;
      editError = null;
    };
    step()
      .catch((error: unknown) => {
        // A position the value cannot take (an invariant) is shown, not applied.
        editError = toBackendError(error).message;
      })
      .finally(() => {
        moving = false;
        const next = pendingMove;
        pendingMove = null;
        if (next) requestMove(next[0], next[1]);
      });
  }

  /** Applies the drag as one edit: one revision, one undo step. */
  async function finishDrag() {
    const drag = dragged;
    const target = model.editTarget;
    // Let the last requested position arrive.
    while (moving) await new Promise((resolve) => setTimeout(resolve, 5));
    const moved = drag?.moved;
    // Until the edit is applied the viewer is not settled: the drawn
    // handles show the drop point, the document does not hold it yet.
    committing = Boolean(drag && target && moved);
    dragged = null;
    if (!drag || !target || !moved) return;
    try {
      await model.setEditedValue(moved);
    } finally {
      committing = false;
    }
  }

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
    if (dragged && preview && current) {
      const [x, y] = fromScreen(view, current.info, preview, point.x, point.y);
      requestMove(x, y);
      return;
    }
    if (dragging) {
      view = { ...view, x: view.x + point.x - dragging.x, y: view.y + point.y - dragging.y };
      dragging = point;
    }
    if (!preview) return;
    const pixel = toImage(view, preview, point.x, point.y);
    sample = pixel ? samplePixel(preview, pixel.x, pixel.y) : null;
  }

  // The wheel zooms; registered as non-passive so that it can keep the
  // panel from scrolling.
  $effect(() => {
    const element = container;
    if (!element) return;
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  });

  // What the test interface reports about this viewer (`viewer/probe.ts`):
  // read-only copies of its state, the handles in window coordinates.
  const probeId = `image-viewer-${Math.random().toString(36).slice(2, 8)}`;
  function snapshot(): ViewerSnapshot {
    const info = current?.info ?? null;
    const box = container?.getBoundingClientRect() ?? null;
    const raster = preview ? { width: preview.width, height: preview.height } : null;
    const target = model.editTarget;
    return {
      id: probeId,
      ready: preview !== null && !moving && pendingMove === null && dragged === null && !committing && !editLoading,
      drawn: painted,
      paints,
      image:
        current && info
          ? { node: current.node, port: current.port, frame: info.frame, width: info.width, height: info.height, origin_x: info.origin_x, origin_y: info.origin_y }
          : null,
      raster,
      area: box ? { left: box.left, top: box.top, width: box.width, height: box.height } : null,
      devicePixelRatio: ratio,
      canvas: canvas ? { width: canvas.width, height: canvas.height } : null,
      view: { ...view },
      mode: dragged ? 'drag-handle' : committing ? 'commit' : dragging ? 'pan' : 'idle',
      editing: target
        ? {
            label: editLabel(target),
            error: editError,
            placement: placed?.used ? candidateKey(placed.used) : null,
            frame: placed?.frame ?? null,
          }
        : null,
      handles:
        info && raster && box
          ? handles.map((h) => {
              const [x, y] = toScreen(view, info, raster, h.x, h.y);
              return { id: h.id, name: h.name, x: h.x, y: h.y, screen: { x: box.left + x, y: box.top + y } };
            })
          : [],
      overlays: { run: shownRunOverlays.drawn.length, edited: shownEdited.drawn.length, hiddenFrames: [...hiddenFrames] },
    };
  }
  $effect(() => registerViewerProbe(probeId, snapshot));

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
    onpointerdown={(event) => {
      if (!preview) return;
      const point = local(event);
      const base = model.editedValue;
      const grabbed = current && base !== null ? hitHandle(handles, view, current.info, preview, point.x, point.y) : null;
      if (grabbed && base !== null) dragged = { handle: grabbed, base, moved: null };
      else dragging = point;
      event.currentTarget.setPointerCapture?.(event.pointerId);
    }}
    onpointermove={pointerMove}
    onpointerup={() => {
      dragging = null;
      if (dragged) void finishDrag();
    }}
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
      {#if shownRunOverlays.drawn.length + shownEdited.drawn.length > 0}
        <span data-testid="overlay-count">{shownRunOverlays.drawn.length + shownEdited.drawn.length} overlays</span>
      {/if}
      {#if hiddenFrames.length > 0}
        <span class="text-warning" data-testid="overlay-hidden" title="Overlays are drawn only over an image of their frame"
          >not drawn: frame {hiddenFrames.join(', ')} ≠ {current.info.frame}</span
        >
      {/if}
      {#if model.editTarget}
        <span class="text-primary" data-testid="overlay-editing"
          >editing {editLabel(model.editTarget)}{#if editError}: <span class="text-destructive">{editError}</span>{/if}</span
        >
        <button class="underline" onclick={() => model.editInImage(null)}>done</button>
        {#if placed}
          {@const usable = placed.candidates.filter((candidate) => !candidate.problem)}
          {@const stale = placed.candidates.filter((candidate) => candidate.problem)}
          {#if placed.used}
            <span data-testid="overlay-placement" title="The value stays in its own frame; the handles are mapped through this placement"
              >through {candidateKey(placed.used)} ({describe(placed.used.placement)})</span
            >
          {:else}
            <span class="text-warning" data-testid="overlay-placement"
              >{usable.length > 1 ? 'choose a placement' : 'no placement'} of frame {placed.frame} in {current.info.frame}{#if stale.length > 0}; stale:
                {stale.map(candidateKey).join(', ')}{/if}</span
            >
          {/if}
          {#if usable.length > 1}
            <select
              class="ov-select font-mono"
              aria-label="Placement"
              data-testid="placement-choice"
              value={placed.used ? candidateKey(placed.used) : ''}
              onchange={(event) => (placementKey = event.currentTarget.value || null)}
            >
              <option value="">none</option>
              {#each usable as candidate (candidateKey(candidate))}
                <option value={candidateKey(candidate)}>{candidateKey(candidate)}</option>
              {/each}
            </select>
          {/if}
        {/if}
      {/if}
      {#if sample}
        <span class="ml-auto" data-testid="pixel">x {sample.x} y {sample.y}</span>
        <span>R {sample.rgba[0]} G {sample.rgba[1]} B {sample.rgba[2]} A {sample.rgba[3]}</span>
      {/if}
    {/if}
  </div>
</section>
