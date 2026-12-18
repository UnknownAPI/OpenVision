<script lang="ts">
  // Shows an image output of the last run, also from inside subgraph runs.
  // Pixels arrive over the binary preview channel (never JSON or Base64)
  // and are drawn on a canvas. Overlays are drawn on top, never into the
  // pixels: those of the selected node's outputs, of outputs the inspector
  // chose, and the handles of a constant being edited. Only overlays in the
  // image's frame are drawn; the viewer says which frames it left out. A
  // constant of another frame is edited through a placement (a fixture)
  // when the last run found one from its frame to the image's.
  import { Select } from '$lib/components/ui/select';
  import { onDestroy, untrack } from 'svelte';
  import LiveRun from '$lib/shell/LiveRun.svelte';
  import Columns2 from '@lucide/svelte/icons/columns-2';
  import Link from '@lucide/svelte/icons/link';
  import Expand from '@lucide/svelte/icons/expand';
  import Pin from '@lucide/svelte/icons/pin';
  import PinOff from '@lucide/svelte/icons/pin-off';
  import X from '@lucide/svelte/icons/x';
  import MeasurePanel from './MeasurePanel.svelte';
  import { formatValue, headline, measureHandles, outline } from '$lib/viewer/measure';
  import OverlayLayers from './OverlayLayers.svelte';
  import EditCard from './EditCard.svelte';
  import ViewerTools, { type ViewerTool } from './ViewerTools.svelte';
  import { anchors, caught, cursorOf, dimensions, outlineAt, WHOLE } from '$lib/viewer/live';
  import { toBackendError } from '$lib/backend/api';
  import type { Preview } from '$lib/backend/preview';
  import type { Handle } from '$lib/bindings/Handle';
  import type { Histogram } from '$lib/bindings/Histogram';
  import type { Profile } from '$lib/bindings/Profile';
  import ImageAnalysis from './ImageAnalysis.svelte';
  import type { ImageInfo } from '$lib/bindings/ImageInfo';
  import type { ImageRelation } from '$lib/bindings/ImageRelation';
  import type { Affine2 } from '$lib/bindings/Affine2';
  import { IDENTITY, apply, meanScale } from '$lib/viewer/affine';
  import type { Gesture } from '$lib/bindings/Gesture';
  import { frameText } from '$lib/format';
  import type { Literal } from '$lib/bindings/Literal';
  import type { Overlay } from '$lib/bindings/Overlay';
  import type { Type } from '$lib/bindings/Type';
  import type { Shape } from '$lib/bindings/Shape';
  import type { Placement } from '$lib/bindings/Placement';
  import type { PlacementCandidate } from '$lib/bindings/PlacementCandidate';
  import { Button } from '$lib/components/ui/button';
  import { editLabel, type AppModel, type ImageView } from '$lib/state/app.svelte';
  import { drawOverlay, labelAnchor } from '$lib/viewer/draw';
  import { constrainDrawing, constrainHandle, nudge, type Point } from '$lib/viewer/constrain';
  import { fromScreen, hitHandle, partition, runImages, runValues, toScreen } from '$lib/viewer/overlays';
  import { cycle, hitSceneItem, hitSceneItems, sceneOf, type Candidate, type SceneLayer, pickLayers } from '$lib/viewer/layers';
  import { instanceOf, type Instance } from '$lib/viewer/instances';
  import { emphasis, emphasize } from '$lib/state/emphasis.svelte';
  import { carry } from '$lib/graph/carry.svelte';
  import { spaceOf } from '$lib/graph/forms.svelte';
  import { viewerPlace } from '$lib/shell/drops';
  import { describeValue, rasterPixel, rasterToScreen, sceneRasters } from '$lib/viewer/rasters';
  import { registerViewerProbe, type ViewerSnapshot } from '$lib/viewer/probe';
  import {
    cachedPixel,
    levelFor,
    makeTile,
    OVERVIEW_DIMENSION,
    paintTile,
    TILE,
    TileCache,
    tileKey,
    tilesCovering,
    visibleSource,
  } from '$lib/viewer/raster';
  import type { RegionRequest } from '$lib/backend/preview';
  import { tangled } from '$lib/viewer/outline';
  import { centered, fit, toImage, wheelFactor, ZOOM_STEP, zoomAt, type ViewTransform } from '$lib/viewer/transform';

  // `pane`: the main viewer, or the second pane shown for comparison. Only
  // the main pane edits values; each pane chooses its own image.
  let { model, pane = 'primary' }: { model: AppModel; pane?: 'primary' | 'compare' } = $props();

  interface Entry {
    key: string;
    node: string;
    port: string;
    info: ImageInfo;
    /** A pinned image (kept from an earlier run): `node` is its label. */
    pinned: boolean;
    /** An image of the paused debug run (not a result of a finished run). */
    paused?: boolean;
  }

  /** Every image produced by the last run, in execution order, nested ones included. */
  const images = $derived.by<Entry[]>(() =>
    runImages(model.shownResults).map((value) => ({ key: value.key, node: value.path, port: value.port, info: value.info, pinned: false })),
  );
  /** The images pinned across runs. */
  const pinnedEntries = $derived.by<Entry[]>(() =>
    model.pins.map((pin) => ({ key: `pin:${pin.info.handle}`, node: pin.label, port: '', info: pin.info, pinned: true })),
  );

  /** While values are tried: the pictures of the run where the preview has others. */
  const beforeEntries = $derived.by<Entry[]>(() => {
    if (!model.trying.comparable || model.trying.before) return [];
    const now = new Set(images.map((e) => e.info.handle));
    return runImages(model.run)
      .filter((value) => !now.has(value.info.handle))
      .map((value) => ({ key: `before:${value.key}`, node: `${value.path} before`, port: value.port, info: value.info, pinned: false }));
  });

  /** Images of the paused debug run, shown without pinning while it waits. */
  const pausedEntries = $derived.by<Entry[]>(() =>
    model.debug.pausedImages.map((image) => ({
      key: image.key,
      node: image.depth === 0 ? image.node : `${image.node} (around)`,
      port: image.port,
      info: image.info,
      pinned: false,
      paused: true,
    })),
  );

  const current = $derived.by<Entry | null>(() => {
    const shownPause = pane === 'primary' ? pausedEntries.find((e) => e.key === model.debug.shownImage) : undefined;
    if (shownPause) return shownPause;
    if (pane === 'compare') {
      const all = [...images, ...beforeEntries, ...pinnedEntries];
      const beside = model.imageSelection;
      const before = beforeEntries.find((e) => beside !== null && e.node === `${beside.node} before` && e.port === beside.port) ?? beforeEntries[0];
      return all.find((e) => e.key === model.compareKey) ?? before ?? pinnedEntries.at(-1) ?? images[0] ?? null;
    }
    const pin = model.pinSelection;
    const pinned = pin === null ? null : pinnedEntries.find((e) => e.info.handle === pin);
    if (pinned) return pinned;
    const selected = model.imageSelection;
    const match = selected && images.find((e) => e.node === selected.node && e.port === selected.port);
    return match ?? images[0] ?? null;
  });
  /** Values are edited in the main pane, over an image of the last run only. */
  const editable = $derived(pane === 'primary' && current !== null && !current.pinned && !current.paused);
  const editTarget = $derived(editable ? model.editTarget : null);
  const editedValue = $derived(editable ? model.editedValue : null);
  const handle = $derived(current?.info.handle);
  const dropped = $derived(viewerPlace(model, pane));

  /**
   * Overlays of run values, by layer (`viewer/layers.ts`): the layers the
   * person added, in their order and style, then the selected node's
   * outputs.
   */
  const scene = $derived.by<SceneLayer[]>(() => {
    // A pinned image is from an earlier run, a paused one from a run not
    // finished: the last run's overlays are not their own.
    if (current?.pinned || current?.paused) return [];
    const selectedPath = model.selectedNode === null ? null : model.pathOf(model.selectedNode);
    const layers = model.overlayAlone === null ? model.layers : model.layers.filter((layer) => layer.key === model.overlayAlone);
    return sceneOf(runValues(model.shownResults), layers, model.overlayAlone === null ? selectedPath : null, { hidden: model.overlaysHidden, hideLabels: model.overlayLabelsHidden, opacity: model.overlayOpacity, hiddenGroups: model.hiddenGroups, emphasis: emphasis.current });
  });
  const runOverlays = $derived(scene.flatMap((layer) => layer.overlays));
  /** The layer whose overlay was clicked, highlighted until another click. */
  // Layers picked by clicks on their overlays; Ctrl or Cmd adds one.
  let pickedLayers = $state.raw<string[]>([]);
  const pickedLayer = $derived(pickedLayers[0] ?? null);
  /** What the last click offered and took, so that a click again on overlapping instances takes the next. */
  let lastPick: { candidates: Candidate[]; taken: number } | null = null;
  /** Several instances under the last click: how many, and which of them is taken. */
  let choices = $state.raw<{ count: number; at: number; key: string; item: number | null } | null>(null);
  /** The emphasised instance, when it is drawn here: which item of which value, and its values. */
  const instance = $derived.by<Instance | null>(() => {
    const e = emphasis.current;
    if (e === null || pane !== 'primary' || !drawnScene.some((layer) => layer.key === e.key && !layer.emphasis)) return null;
    const value = runValues(model.shownResults).find((v) => v.key === e.key);
    return value ? instanceOf(e.key, value.output.value, e.item, model.types) : null;
  });
  let pressedAt: { x: number; y: number } | null = null;
  let showLayers = $state(false);

  // The constant being edited: its overlay as the backend draws it, or
  // the preview of a drag in progress.
  let edited = $state.raw<Overlay[]>([]);
  let editError = $state<string | null>(null);
  let dragged = $state.raw<{
    handle: Handle;
    base: Literal;
    moved: Literal | null;
    before: Overlay[];
    /** Where the handle was when grabbed, and its overlay's `move` handle: what a constraint keeps to. */
    start: Point;
    anchor: Point | null;
    /** From the hand to the handle: it does not jump to where it is taken. */
    offset: Point;
    /** Taken by the outline: without a movement that was a click on the shape. */
    whole: boolean;
    /** Moved by the arrow keys: one change once they rest. */
    keys?: boolean;
  } | null>(null);
  /** What the hand would take, while it holds nothing. */
  let near = $state.raw<{ handle: Handle; whole: boolean } | null>(null);
  /** A point of another shape the hand holds on to while Ctrl is down. */
  let held = $state.raw<Point | null>(null);
  /** The hand while it draws or changes something: what is said of it goes along. */
  let hand = $state.raw<{ x: number; y: number } | null>(null);
  /** The space bar is down: the picture is moved with any tool. */
  let space = $state(false);
  // The handle the arrow keys and the numeric fields move (its id).
  let selectedHandle = $state<string | null>(null);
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
    const target = editTarget;
    const constant = editedValue;
    const info = current?.info ?? null;
    const chosen = placementKey;
    let cancelled = false;
    if (!target || constant === null) {
      editLoading = false;
      edited = [];
      placed = null;
      // With no constant yet, a value can still be drawn when the type has
      // a creation gesture.
      editError = target && !untrack(() => gesture) ? 'The edited value is not a constant in the graph that is shown.' : null;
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
  const ownRunOverlays = $derived(frame === null ? { drawn: [], hidden: [] } : partition(runOverlays, frame));

  // Run overlays of another frame (a measurement in the part frame) are
  // drawn over the image through the placement the run found for that
  // frame (a fixture, a transform), when there is exactly one that fits.
  // The backend maps them (`place_overlays`); with none or several the
  // frame stays listed as not drawn.
  interface PlacedRun {
    byLayer: Map<string, Overlay[]>;
    via: Map<string, string>;
  }
  const noPlaced: PlacedRun = { byLayer: new Map(), via: new Map() };
  let placedRun = $state.raw<PlacedRun>(noPlaced);
  let placingRun = false;
  /** Why overlays of another frame could not be placed: said, never left out silently. */
  let placingError = $state<string | null>(null);
  $effect(() => {
    const layers = scene;
    const info = current?.info ?? null;
    const shownFrame = frame;
    const foreign = shownFrame === null ? [] : ownRunOverlays.hidden;
    let cancelled = false;
    placingError = null;
    if (!info || foreign.length === 0) {
      placedRun = noPlaced;
      placingRun = false;
      return;
    }
    placingRun = true;
    const backend = model.backend;
    (async () => {
      const result: PlacedRun = { byLayer: new Map(), via: new Map() };
      for (const other of foreign) {
        const usable = (await backend.placementsFor(info.handle, other)).filter((candidate) => !candidate.problem);
        if (usable.length !== 1) continue;
        const used = usable[0]!;
        result.via.set(other, candidateKey(used));
        for (const layer of layers) {
          const own = layer.overlays.filter((overlay) => overlay.frame === other);
          if (own.length === 0) continue;
          const placed = await backend.placeOverlays(own, used.placement);
          result.byLayer.set(layer.key, [...(result.byLayer.get(layer.key) ?? []), ...placed]);
        }
      }
      return result;
    })().then(
      (result) => {
        if (cancelled) return;
        placingRun = false;
        placedRun = result;
      },
      (error: unknown) => {
        if (cancelled) return;
        placingRun = false;
        placedRun = noPlaced;
        placingError = toBackendError(error).message;
      },
    );
    return () => {
      cancelled = true;
    };
  });
  /** What is drawn of each layer over the shown image: its own frame's overlays and those placed into it. */
  const drawnScene = $derived<SceneLayer[]>(
    scene.map((layer) => ({ ...layer, overlays: [...layer.overlays.filter((o) => o.frame === frame), ...(placedRun.byLayer.get(layer.key) ?? [])] })),
  );
  const shownRunOverlays = $derived({
    drawn: drawnScene.flatMap((layer) => layer.overlays),
    hidden: ownRunOverlays.hidden.filter((other) => !placedRun.via.has(other)),
  });
  /** The plot focus (ADR 0043), when it is in the shown image's frame. */
  const shownFocus = $derived(model.plotFocus && frame !== null && model.plotFocus.frame === frame ? model.plotFocus : null);

  // What the assistant shows here, in the main pane: places it pointed out
  // on this very image, and constants its waiting proposals would set,
  // drawn as proposals (dashed). Neither has handles: nothing is edited
  // until the person accepts a proposal.
  const assistantColor = '#a78bfa';
  const pointedHere = $derived<Overlay[]>(
    pane !== 'primary'
      ? []
      : model.bench.assistant.marksOn(current?.info.handle ?? null).map((mark) => ({
          frame: mark.frame,
          shapes: mark.shapes.flatMap((s) => {
            const shape =
              s.kind === 'point'
                ? { kind: 'point' as const, x: s.x, y: s.y }
                : { kind: 'polyline' as const, points: [[s.x, s.y], [s.x + s.width, s.y], [s.x + s.width, s.y + s.height], [s.x, s.y + s.height]] as [number, number][], closed: true };
            return s.label ? [shape, { kind: 'label' as const, x: s.x, y: Math.max(0, s.y - 2), text: s.label }] : [shape];
          }),
        })),
  );
  /** The type of an input of a node of the shown graph, from the catalog. */
  function inputType(node: string, port: string): Type | null {
    const instance = model.doc?.workflow.nodes[node] as { type?: string } | undefined;
    const definition = instance?.type ? model.definitions.get(instance.type)?.definition : undefined;
    return definition?.inputs.find((p) => p.id === port)?.type ?? null;
  }
  let proposedOverlays = $state.raw<Overlay[]>([]);
  $effect(() => {
    const wanted = pane === 'primary' ? model.bench.assistant.proposedConstants : [];
    const backend = model.backend;
    let cancelled = false;
    void Promise.all(
      wanted.map(async (c) => {
        const type = inputType(c.node, c.port);
        if (type === null) return [];
        try {
          return await backend.literalOverlays(type, c.literal as Literal);
        } catch {
          return [];
        }
      }),
    ).then((drawn) => {
      if (!cancelled) proposedOverlays = drawn.flat();
    });
    return () => {
      cancelled = true;
    };
  });
  const shownAssistant = $derived(frame === null ? { pointed: [], proposed: [] } : { pointed: partition(pointedHere, frame).drawn, proposed: partition(proposedOverlays, frame).drawn });
  const shownEdited = $derived(frame === null ? { drawn: [], hidden: [] } : partition(edited, frame));
  /** Raster overlays of the drawn layers (ADR 0033) and those the backend did not store. */
  const sceneRasterList = $derived(sceneRasters(drawnScene));
  /** Coloured rasters fetched by their `display` handle, like any image of the run. */
  let rasterBitmaps = $state.raw(new Map<number, { preview: Preview; bitmap: HTMLCanvasElement | null }>());
  const RASTER_DIMENSION = 2048;
  $effect(() => {
    const wanted = new Set(sceneRasterList.drawn.map((r) => r.raster.display!));
    const have = untrack(() => rasterBitmaps);
    // Rasters of an earlier run are released with it.
    if ([...have.keys()].some((h) => !wanted.has(h))) {
      rasterBitmaps = new Map([...have].filter(([h]) => wanted.has(h)));
    }
    for (const display of wanted) {
      if (have.has(display)) continue;
      model.backend.fetchPreview(display, RASTER_DIMENSION).then(
        (result) => {
          if (!sceneRasterList.drawn.some((r) => r.raster.display === display)) return;
          rasterBitmaps = new Map(rasterBitmaps).set(display, { preview: result, bitmap: rasterise(result) });
        },
        () => {
          // A stale handle (a newer run) draws nothing; the next run brings its own.
        },
      );
    }
  });
  /** The value of the topmost raster under the pointer, read from its exact values. */
  let rasterSample = $state.raw<{ key: string; x: number; y: number; text: string | null } | null>(null);
  let rasterReading = '';
  function readRaster(point: { x: number; y: number } | null) {
    const frameAt = point ? imagePoint(point) : null;
    const hit = frameAt
      ? [...sceneRasterList.drawn].reverse().flatMap((r) => {
          const pixel = rasterPixel(r.raster, frameAt[0], frameAt[1]);
          return pixel ? [{ ...r, pixel }] : [];
        })[0]
      : undefined;
    if (!hit) {
      rasterSample = null;
      rasterReading = '';
      return;
    }
    const reading = `${hit.raster.values}:${hit.pixel.x}:${hit.pixel.y}`;
    if (reading === rasterReading) return;
    rasterReading = reading;
    rasterSample = { key: hit.key, x: hit.pixel.x, y: hit.pixel.y, text: null };
    model.backend.sampleValues(hit.raster.values!, hit.pixel.x, hit.pixel.y).then(
      (values) => {
        if (rasterReading !== reading) return;
        const value = values?.[0];
        rasterSample = { key: hit.key, x: hit.pixel.x, y: hit.pixel.y, text: value === undefined ? 'outside' : describeValue(hit.raster, value) };
      },
      () => {
        // Read again on the next move: a failed request must not stick to the pixel.
        if (rasterReading !== reading) return;
        rasterSample = null;
        rasterReading = '';
      },
    );
  }
  const hiddenFrames = $derived([...new Set([...shownRunOverlays.hidden, ...shownEdited.hidden])].sort());
  const handles = $derived(shownEdited.drawn.flatMap((overlay) => overlay.handles ?? []));

  let container = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let size = $state({ width: 0, height: 0 });
  /** Device pixels of the panel as the browser reports them, if it does. */
  let devicePixels = $state<{ width: number; height: number } | null>(null);
  /**
   * Device pixels of the canvas along one side: those the browser reports
   * while they agree with the current ratio (a ratio that changed without
   * a new observation is not yet in them), else the CSS size times it.
   */
  function backing(css: number, reported: number | undefined): number {
    const computed = css * ratio;
    return Math.max(1, reported !== undefined && Math.abs(reported - computed) <= 1 ? reported : Math.round(computed));
  }
  interface Loaded {
    handle: number;
    preview: Preview;
    bitmap: HTMLCanvasElement | null;
  }
  let loaded = $state.raw<Loaded | null>(null);
  /** The last pictures shown: going back to one of them shows it at once. */
  const recent = new Map<number, Loaded>();
  const RECENT = 4;
  /** The picture asked for takes long: the one before it is taken away. */
  let late = $state(false);
  const LATE = 150;
  let view = $state<ViewTransform>({ scale: 1, x: 0, y: 0 });
  /** The last changes of the view and what made them; read by the test interface only. */
  const viewLog: { cause: string; scale: number; x: number; y: number; at: number }[] = [];
  function setView(next: ViewTransform, cause: string): void {
    viewLog.push({ cause, scale: next.scale, x: next.x, y: next.y, at: Math.round(performance.now()) });
    if (viewLog.length > 30) viewLog.shift();
    view = next;
    const { width, height } = size;
    if (['loaded', 'sized', 'resized'].includes(cause) || !source || width === 0) return;
    const part = cause === 'fit' ? null : { ...source, scale: next.scale, cx: (width / 2 - next.x) / next.scale, cy: (height / 2 - next.y) / next.scale };
    if (pane === 'primary') model.imageView = part;
    else beside = part;
  }
  // What the assistant may be asked about: the image shown and the part in view.
  $effect(() => {
    if (pane !== 'primary') return;
    const shown = current;
    if (shown === null || source === null) {
      model.viewing = null;
      return;
    }
    const rect = visibleSource(view, size, source);
    const all = rect === null || (rect.x0 === 0 && rect.y0 === 0 && rect.x1 === source.width && rect.y1 === source.height);
    const region = all ? null : { x: rect.x0, y: rect.y0, width: rect.x1 - rect.x0, height: rect.y1 - rect.y0 };
    const next = { handle: shown.info.handle, label: shown.pinned ? shown.node : `${shown.node}.${shown.port}`, width: source.width, height: source.height, frame: shown.info.frame, region };
    if (JSON.stringify(next) !== JSON.stringify(untrack(() => model.viewing))) model.viewing = next;
  });
  $effect(() => () => {
    if (pane === 'primary') model.viewing = null;
  });

  /** The whole picture, above the tools that float over its foot. */
  const FOOT = 44;
  const whole = (image: { width: number; height: number }) => fit(size, image, 8, FOOT);
  /** The part the person chose to see in the second pane; that of the first is kept with the document. */
  let beside: ImageView | null = null;
  /** The view as it was before the picture took the whole window, while it has not been changed there. */
  let small: { view: ViewTransform; grown: ViewTransform } | null = null;
  let maximised = untrack(() => model.viewerMaximised);
  /** The same part of the picture in a pane that became the window, or is itself again. */
  function resized(image: { width: number; height: number }, was: { width: number; height: number }): void {
    if (maximised === model.viewerMaximised || (pane === 'primary' ? model.imageView : beside) === null) return setView(atKept(image), 'resized');
    maximised = model.viewerMaximised;
    if (!maximised && small && small.grown.scale === view.scale && small.grown.x === view.x && small.grown.y === view.y) {
      setView(small.view, 'maximised');
      small = null;
      return;
    }
    // As much larger as the whole picture would be.
    const scale = (view.scale * whole(image).scale) / fit(was, image, 8, FOOT).scale;
    const [cx, cy] = [(was.width / 2 - view.x) / view.scale, (was.height / 2 - view.y) / view.scale];
    const next = { scale, x: size.width / 2 - cx * scale, y: size.height / 2 - cy * scale };
    small = maximised ? { view, grown: next } : null;
    setView(next, 'maximised');
  }
  /** The part the person chose, when it was chosen in an image of this size, otherwise all of it. */
  function atKept(image: { width: number; height: number }): ViewTransform {
    const kept = untrack(() => (pane === 'primary' ? model.imageView : beside));
    if (!kept || kept.width !== image.width || kept.height !== image.height) return whole(image);
    const { scale } = kept;
    const snap = (v: number) => Math.round(v * ratio) / ratio;
    return { scale, x: snap(size.width / 2 - kept.cx * scale), y: snap(size.height / 2 - kept.cy * scale) };
  }
  let loadError = $state<string | null>(null);
  /** The pixel under the pointer, with its exact values once they have arrived. */
  let sample = $state.raw<{ x: number; y: number; values: number[] | null; channels: number } | null>(null);
  let dragging: { x: number; y: number } | null = null;
  /** Where the pointer is over the panel, while it is. */
  let pointer: { x: number; y: number } | null = null;
  /** The hand is where the readout stands. */
  let high = $state(false);

  // Exploratory analysis from source pixels (`ImageAnalysis.svelte`): the
  // profile tool draws a segment in source pixels, the histogram covers the
  // visible part of the image. Both are computed by the backend.
  let tool = $state<ViewerTool>('navigate');
  // Temporary measurements of the shown image (criterion 24): never part of the workflow.
  // They belong to the document, and are there again after a studio was open.
  const measures = untrack(() => model.measuresOf(pane));
  onDestroy(() => measures.cancel());
  $effect(() => {
    const key = current ? `${current.node}.${current.port}` : '';
    const shown = handle ?? null;
    const info = current?.info;
    untrack(() => measures.show(key, shown, info ? { name: key, space: spaceOf(info) } : null));
  });
  let line = $state<{ from: [number, number]; to: [number, number] } | null>(null);
  let drawingLine = $state(false);
  let showHistogram = $state(false);
  let histogram = $state.raw<Histogram | null>(null);
  let profile = $state.raw<Profile | null>(null);
  let analysisError = $state<string | null>(null);
  let analysing = 0;

  const preview = $derived(loaded?.preview ?? null);
  // The coordinate space of `view`: source pixels of the displayed image.
  // The overview and every tile are drawn scaled into it.
  const source = $derived(current ? { width: current.info.width, height: current.info.height } : null);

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
    const show = (next: Loaded) => {
      recent.delete(wanted);
      recent.set(wanted, next);
      for (const old of [...recent.keys()].slice(0, -RECENT)) recent.delete(old);
      loaded = next;
      late = false;
      loadError = null;
      setView(atKept({ width: next.preview.sourceWidth, height: next.preview.sourceHeight }), 'loaded');
    };
    const known = recent.get(wanted);
    if (known) {
      untrack(() => show(known));
      return;
    }
    // Until it arrives the one before stays as it was drawn, for a moment only.
    const timer = setTimeout(() => (late = true), LATE);
    model.backend.fetchPreview(wanted, OVERVIEW_DIMENSION).then(
      (result) => {
        clearTimeout(timer);
        if (!cancelled) show({ handle: wanted, preview: result, bitmap: rasterise(result) });
      },
      (error: unknown) => {
        clearTimeout(timer);
        if (cancelled) return;
        loaded = null;
        loadError = toBackendError(error).message;
      },
    );
    return () => {
      cancelled = true;
      clearTimeout(timer);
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

  /** The whole pane: what opens in it takes room from the picture and does not move it. */
  let outer = $state<HTMLElement | null>(null);
  let outerWidth = $state(0);
  /** Room for the panels beside the picture instead of below it. */
  const wide = $derived(outerWidth >= 760);
  /** What is said of the picture needs a second line; by the width alone, never by what is said. */
  const narrow = $derived(outerWidth > 0 && outerWidth < 300);
  let paneWas = '';
  $effect(() => {
    const element = container;
    if (!element || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries?: ResizeObserverEntry[]) => {
      const was = size;
      const first = size.width === 0 && size.height === 0;
      const box = outer ? `${outer.offsetWidth}x${outer.offsetHeight}` : '';
      const paneChanged = box !== paneWas || box === '0x0';
      paneWas = box;
      outerWidth = outer?.offsetWidth ?? 0;
      // The exact CSS size (a panel can be 299.38 px tall; clientHeight
      // rounds it) and, where reported, the device pixels the canvas
      // really covers: a backing store of another size would be rescaled
      // by the browser and no longer show one source pixel per device pixel.
      const entry = entries?.[0];
      const inner = entry?.contentRect;
      size = inner && inner.width > 0 && inner.height > 0 ? { width: inner.width, height: inner.height } : { width: element.clientWidth, height: element.clientHeight };
      const device = entry?.devicePixelContentBoxSize?.[0];
      devicePixels = device ? { width: device.inlineSize, height: device.blockSize } : null;
      // Observing the device-pixel box reports a change of the ratio too,
      // also where neither the media query nor a resize event does.
      ratio = window.devicePixelRatio || 1;
      // An image that arrived before the panel had a size is fitted now.
      // In a panel of another size the same part stays in the middle.
      if (!first && paneChanged && source && preview && (size.width !== was.width || size.height !== was.height)) resized(source, was);
      if (first && source && preview) setView(atKept(source), 'sized');
    });
    try {
      observer.observe(element, { box: 'device-pixel-content-box' });
    } catch {
      observer.observe(element);
    }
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
    // Not every change of the ratio is reported to the media query (an
    // emulated one, a window moved between screens on some systems): a
    // resize event is the other signal.
    window.addEventListener('resize', changed);
    // WebView2 reports an emulated ratio to none of these signals (CI run
    // 48305164803: the page at 2, the viewer still at 1); a cheap check
    // once a second is the last resort.
    const poll = window.setInterval(() => {
      if ((window.devicePixelRatio || 1) !== ratio) changed();
    }, 1000);
    return () => {
      query.removeEventListener('change', changed);
      window.removeEventListener('resize', changed);
      window.clearInterval(poll);
    };
  });

  // Tiles of full or reduced resolution where the view needs more detail
  // than the overview has (`viewer/raster.ts`). Fetched for the visible
  // part only, at most four at a time; a tile that is no longer needed when
  // its turn comes is skipped. `tileVersion` makes the canvas redraw when
  // one arrives.
  const cache = new TileCache();
  let tileVersion = $state(0);
  let tileTimer: ReturnType<typeof setTimeout> | null = null;
  const queued = new Map<string, { handle: number; region: RegionRequest }>();
  const inFlight = new Set<string>();
  let tileErrors = 0;

  /** The level the view needs, or null when the overview has enough detail. */
  function neededLevel(): number | null {
    if (!preview || !source || preview.width === 0) return null;
    const level = levelFor(view.scale * ratio);
    const overviewStep = source.width / preview.width;
    return 2 ** level < overviewStep ? level : null;
  }

  function wantedTiles(): { handle: number; region: RegionRequest }[] {
    const level = neededLevel();
    const wanted = handle;
    if (level === null || wanted === undefined || !source) return [];
    const rect = visibleSource(view, size, source);
    return rect ? tilesCovering(level, rect, source).map((region) => ({ handle: wanted, region })) : [];
  }

  function pumpTiles() {
    const wanted = new Set(wantedTiles().map((t) => tileKey(t.handle, t.region)));
    for (const key of [...queued.keys()]) {
      // Keep the readout's level-0 requests; drop tiles the view moved away from.
      if (!wanted.has(key) && !key.includes('/0/')) queued.delete(key);
    }
    for (const [key, request] of queued) {
      if (inFlight.size >= 4) break;
      queued.delete(key);
      inFlight.add(key);
      model.backend.fetchRegion(request.handle, request.region).then(
        (region) => {
          cache.put(key, makeTile(request.handle, region));
          inFlight.delete(key);
          if (request.handle === handle) tileVersion += 1;
          pumpTiles();
        },
        () => {
          tileErrors += 1;
          inFlight.delete(key);
          pumpTiles();
        },
      );
    }
  }

  function requestTile(tileHandle: number, region: RegionRequest) {
    const key = tileKey(tileHandle, region);
    if (cache.peek(key) || inFlight.has(key) || queued.has(key)) return;
    queued.set(key, { handle: tileHandle, region });
  }

  // Ask for the visible tiles shortly after the view settles.
  $effect(() => {
    void [view, size, ratio, preview, handle];
    if (tileTimer) clearTimeout(tileTimer);
    tileTimer = setTimeout(() => {
      tileTimer = null;
      for (const tile of wantedTiles()) requestTile(tile.handle, tile.region);
      pumpTiles();
    }, 30);
    return () => {
      if (tileTimer) clearTimeout(tileTimer);
    };
  });

  // Tiles of images the last run no longer holds are released.
  $effect(() => {
    cache.retain(new Set(images.map((entry) => entry.info.handle)));
    const alive = new Set([...images, ...beforeEntries, ...pinnedEntries, ...pausedEntries].map((entry) => entry.info.handle));
    for (const old of [...recent.keys()]) if (!alive.has(old)) recent.delete(old);
  });

  // Repaints so far; read by the test interface only.
  let paints = 0;
  let painted = false;

  // Redraw on any change of image, geometry or size.
  $effect(() => {
    const context = canvas?.getContext('2d');
    if (!canvas || !context) return;
    const waiting = loaded !== null && loaded.handle !== handle;
    if (waiting && !late) return;
    paints += 1;
    canvas.width = backing(size.width, devicePixels?.width);
    canvas.height = backing(size.height, devicePixels?.height);
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, canvas.width, canvas.height);
    painted = Boolean(loaded?.bitmap) && !waiting;
    if (!loaded?.bitmap || waiting) return;
    void tileVersion;
    const info = current?.info;
    if (!info || !preview || !source) return;
    // Source pixels to device pixels.
    context.setTransform(view.scale * ratio, 0, 0, view.scale * ratio, view.x * ratio, view.y * ratio);
    // Show real pixels when magnified; smooth only when shrinking.
    context.imageSmoothingEnabled = view.scale * ratio < 1;
    context.drawImage(loaded.bitmap, 0, 0, source.width, source.height);
    const level = neededLevel();
    const rect = visibleSource(view, size, source);
    if (level !== null && rect && handle !== undefined) {
      // Coarser cached tiles first, then the level the view needs.
      const overviewStep = source.width / preview.width;
      for (let l = Math.floor(Math.log2(overviewStep)); l >= level; l--) {
        if (2 ** l >= overviewStep) continue;
        for (const region of tilesCovering(l, rect, source)) {
          const tile = cache.peek(tileKey(handle, region));
          if (tile) paintTile(context, tile);
        }
      }
    }
    // Overlays in screen coordinates, so lines stay thin at any zoom.
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    const map = (x: number, y: number) => toScreen(view, info, source, x, y);
    const unit = view.scale;
    const extent = Math.hypot(size.width, size.height);
    for (const layer of drawnScene) {
      const picked = pickedLayers.includes(layer.key);
      const style = { ...layer.style, width: layer.style.width + (picked ? 2 : 0) };
      // A layer's rasters below its shapes, placed by their own pixel
      // mapping; masks and labels never smoothed (no invented classes).
      for (const overlay of layer.overlays) {
        for (const raster of overlay.rasters ?? []) {
          const shown = raster.display === null ? undefined : rasterBitmaps.get(raster.display);
          if (!shown?.bitmap || raster.problem !== null) continue;
          const m = rasterToScreen(view, info, source, raster, shown.preview);
          if (!m) continue;
          context.save();
          context.setTransform(m.a * ratio, m.c * ratio, m.b * ratio, m.d * ratio, m.tx * ratio, m.ty * ratio);
          context.imageSmoothingEnabled = raster.interpolation === 'bilinear' && raster.kind === 'field';
          context.globalAlpha = Math.max(0, Math.min(1, layer.style.opacity));
          context.drawImage(shown.bitmap, 0, 0, shown.preview.width, shown.preview.height);
          context.restore();
        }
      }
      for (const overlay of layer.overlays) drawOverlay(context, overlay, map, unit, extent, style, false);
    }
    // Dark below the bright line: it is seen on a light part as on a dark one.
    for (const overlay of shownEdited.drawn) drawOverlay(context, overlay, map, unit, extent, { color: '#000000', width: 3.5, opacity: 0.4, labels: false }, false);
    const grip = dragged ?? near;
    for (const overlay of shownEdited.drawn) drawOverlay(context, overlay, map, unit, extent, { color: editColor, width: grip?.whole ? 2.5 : 1.5, opacity: 1 }, true, selectedHandle, grip?.handle.id);
    if (held) {
      const [x, y] = map(held[0], held[1]);
      context.save();
      context.strokeStyle = focusColor;
      context.lineWidth = 2;
      context.beginPath();
      context.arc(x, y, 8, 0, 2 * Math.PI);
      context.stroke();
      context.restore();
    }
    // Where a diagnostic plot points (its cursor or selected marker), over an image of its frame.
    if (shownFocus) drawOverlay(context, shownFocus, map, unit, extent, { color: focusColor, width: 2, opacity: 1 }, false);
    for (const overlay of shownAssistant.proposed) drawOverlay(context, overlay, map, unit, extent, { color: assistantColor, width: 1.5, opacity: 1, line: 'dashed' }, false);
    for (const overlay of shownAssistant.pointed) drawOverlay(context, overlay, map, unit, extent, { color: assistantColor, width: 2, opacity: 1, labels: true }, false);
    if (line) {
      context.save();
      context.strokeStyle = lineColor;
      context.lineWidth = 1.5;
      context.setLineDash([6, 3]);
      context.beginPath();
      context.moveTo(line.from[0] * view.scale + view.x, line.from[1] * view.scale + view.y);
      context.lineTo(line.to[0] * view.scale + view.x, line.to[1] * view.scale + view.y);
      context.stroke();
      context.restore();
    }
    // Measurements, dashed, with their main value; the selected one with handles.
    {
      const shapes = measures.items.map((m) => ({ id: m.id, shape: measures.shapeOf(m), label: m.label }));
      if (measures.drawing?.shape) shapes.push({ id: -1, shape: measures.drawing.shape, label: '' });
      const results = measures.results;
      context.save();
      context.lineWidth = 1.5;
      context.font = '11px sans-serif';
      for (const { id, shape, label } of shapes) {
        const { points, closed } = outline(shape);
        context.strokeStyle = id === measures.selected ? editColor : lineColor;
        context.setLineDash([5, 3]);
        context.beginPath();
        points.forEach(([x, y], i) => {
          const [sx, sy] = map(x, y);
          if (i === 0) context.moveTo(sx, sy);
          else context.lineTo(sx, sy);
        });
        if (closed) context.closePath();
        context.stroke();
        if (measures.drawing && id === -1) {
          for (const [x, y] of measures.drawing.points) {
            const [sx, sy] = map(x, y);
            context.strokeRect(sx - 2, sy - 2, 4, 4);
          }
        }
        if (id === measures.selected) {
          context.setLineDash([]);
          for (const h of measureHandles(shape)) {
            const [sx, sy] = map(h.x, h.y);
            context.fillStyle = editColor;
            context.fillRect(sx - 3, sy - 3, 6, 6);
          }
        }
        const result = results.get(id);
        const main = result && !('error' in result) && measures.dragging?.id !== id ? headline(shape, result.values) : null;
        const text = [id > 0 ? `#${id}` : '', label, main ? formatValue(main) : ''].filter(Boolean).join(' ');
        if (text && points[0]) {
          const [sx, sy] = map(points[0][0], points[0][1]);
          context.fillStyle = 'rgba(0,0,0,0.6)';
          const w = context.measureText(text).width;
          context.fillRect(sx + 4, sy - 16, w + 6, 14);
          context.fillStyle = '#ffffff';
          context.fillText(text, sx + 7, sy - 5);
        }
      }
      context.restore();
    }
    // Where the other pane's pointer is, mapped through the images' relation.
    if (crosshair) {
      const [cx, cy] = [crosshair[0] * view.scale + view.x, crosshair[1] * view.scale + view.y];
      context.save();
      context.strokeStyle = crosshairColor;
      context.lineWidth = 1;
      context.setLineDash([4, 3]);
      context.beginPath();
      context.moveTo(cx, 0);
      context.lineTo(cx, size.height);
      context.moveTo(0, cy);
      context.lineTo(size.width, cy);
      context.stroke();
      context.restore();
    }
  });

  const crosshairColor = '#22d3ee';
  const lineColor = '#e879f9';

  const editColor = '#facc15';
  const focusColor = '#22d3ee';

  /**
   * Picks the topmost overlay within a few pixels of a viewer point:
   * highlights its layer and selects the node that produced it, if that
   * node is in the graph that is shown.
   */
  function pick(point: { x: number; y: number }, additive = false) {
    if (!current || !source) return;
    const info = current.info;
    const raster = source;
    const map = (x: number, y: number) => toScreen(view, info, raster, x, y);
    // Overlapping instances: a click again on the same ones takes the next of them.
    const candidates = additive ? [] : hitSceneItems(drawnScene, () => true, map, view.scale, point.x, point.y);
    const taken = cycle(candidates, lastPick);
    const chosen = candidates[taken];
    lastPick = chosen ? { candidates, taken } : null;
    choices = candidates.length > 1 && chosen ? { count: candidates.length, at: taken, key: chosen.key, item: chosen.item } : null;
    const found = chosen ? { layer: drawnScene.find((l) => l.key === chosen.key)!, item: chosen.item } : hitSceneItem(drawnScene, () => true, map, view.scale, point.x, point.y);
    const hit = found?.layer ?? null;
    pickedLayers = pickLayers(pickedLayers, hit?.key ?? null, additive);
    // A click on an item of a list of results emphasises it and its row; a
    // click that goes round overlapping ones keeps the one it reached.
    if (found && found.item !== null && !additive) {
      const already = emphasis.current?.key === found.layer.key && emphasis.current.item === found.item;
      if (!(already && choices !== null)) emphasize(found.layer.key, found.item);
    }
    if (hit && !additive && pane === 'primary') {
      const node = model.graph.nodes.find((n) => model.pathOf(n.id) === hit.path);
      if (node) model.focusNode(node.id);
    }
  }

  /** Asks the backend where the dragged handle puts the constant; one request at a time. */
  function requestMove(x: number, y: number) {
    const target = editTarget;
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
      const moved =
        drag.handle.id === WHOLE
          ? await backend.moveShape(target.type, drag.base, [drag.handle.x, drag.handle.y], [x, y], placement)
          : await backend.moveHandle(target.type, drag.base, drag.handle.id, x, y, placement);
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
    const begun = dragged;
    const target = editTarget;
    // Let the last requested position arrive: what is applied is where the hand let go.
    while (moving) await new Promise((resolve) => setTimeout(resolve, 5));
    // Given up meanwhile, or another one is under way.
    const drag = dragged;
    if (!begun || drag?.base !== begun.base || drag.handle !== begun.handle) return;
    const moved = drag.moved;
    if (moved && tangled(edited[0]) && !tangled(drag.before[0])) {
      cancelDrag();
      editError = 'Left as it was: the outline would cross itself.';
      return;
    }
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

  /** The selected handle as it is drawn now, while it exists (an edit can remove it). */
  const selected = $derived(selectedHandle === null ? null : (handles.find((h) => h.id === selectedHandle) ?? null));
  // Edits from the keyboard or the numeric fields not yet applied (test interface only).
  let typing = 0;

  /**
   * Puts a handle at (x, y) of the shown image as one edit: the same backend
   * move as a drag, so typed and dragged positions give the same value.
   */
  async function moveSelected(id: string, x: number, y: number) {
    const target = editTarget;
    const base = editedValue;
    if (!target || base === null || !Number.isFinite(x) || !Number.isFinite(y)) return;
    typing += 1;
    try {
      const moved = await model.backend.moveHandle(target.type, base, id, x, y, placed?.used?.placement ?? null);
      await model.setEditedValue(moved);
      editError = null;
    } catch (error) {
      editError = toBackendError(error).message;
    } finally {
      typing -= 1;
    }
  }

  /** Takes a vertex out, as one edit; the value says what too little would be. */
  async function removeSelected(id: string) {
    const target = editTarget;
    const base = editedValue;
    if (!target || base === null) return;
    typing += 1;
    try {
      const left = await model.backend.removeHandle(target.type, base, id);
      // The corner after it is chosen now, or the last one: pressing again takes that.
      const after = await model.backend.literalOverlays(target.type, left, placed?.used?.placement ?? null);
      const corners = after.flatMap((o) => o.handles ?? []).filter((h) => h.role === 'vertex');
      if (selectedHandle === id) selectedHandle = (corners.find((h) => h.id === id) ?? corners.at(-1))?.id ?? null;
      await model.setEditedValue(left);
      editError = null;
    } catch (error) {
      editError = toBackendError(error).message;
    } finally {
      typing -= 1;
    }
  }

  // Drawing a new value of the edited type (its gesture comes from the
  // catalog). Every preview is the backend's answer for the points so far,
  // so a value the type refuses is never shown as if it were valid; the
  // value is applied once, as one edit, when the gesture is complete.
  const gesture = $derived.by<Gesture | null>(() => {
    const type = editTarget?.type;
    const id = typeof type === 'string' ? type : type && 'type' in type ? type.type : null;
    return (id ? model.types.get(id)?.creation : null) ?? null;
  });
  let creating = $state.raw<{ points: [number, number][]; preview: Literal | null } | null>(null);
  // Previews asked for and not answered (test interface only).
  let previewing = 0;

  function imagePoint(point: { x: number; y: number }): [number, number] | null {
    if (!current || !source) return null;
    const [x, y] = fromScreen(view, current.info, source, point.x, point.y);
    return [x, y];
  }

  /** Asks the backend for the value the points make, and draws it. */
  function previewCreation(points: [number, number][]) {
    const target = editTarget;
    const info = current?.info;
    if (!target || !info) return;
    const placement = placed?.used?.placement ?? null;
    previewing += 1;
    const backend = model.backend;
    backend
      .createGeometry(target.type, info.frame, points, placement)
      .then(async (literal) => {
        const overlays = await backend.literalOverlays(target.type, literal, placement);
        if (creating?.points !== points) return;
        creating = { points, preview: literal };
        edited = overlays;
        editError = null;
      })
      .catch((error: unknown) => {
        if (creating?.points === points) editError = toBackendError(error).message;
      })
      .finally(() => (previewing -= 1));
  }

  /** Applies the drawn value as one edit; the tool goes back to navigating. */
  async function commitCreation(points: [number, number][]) {
    const target = editTarget;
    const info = current?.info;
    creating = null;
    if (!target || !info) return;
    committing = true;
    try {
      const placement = placed?.used?.placement ?? null;
      const literal = await model.backend.createGeometry(target.type, info.frame, points, placement);
      // An outline without an inside that is meant is not applied; its corners are still there to be taken back.
      if (gesture?.kind === 'clicks' && (await model.backend.literalOverlays(target.type, literal, placement)).some((o) => tangled(o))) {
        creating = { points, preview: literal };
        edited = await model.backend.literalOverlays(target.type, literal, placement);
        editError = 'The outline crosses itself. Backspace takes the last corner back.';
        return;
      }
      await model.setEditedValue(literal);
      tool = 'navigate';
      editError = null;
    } catch (error) {
      editError = toBackendError(error).message;
    } finally {
      committing = false;
    }
  }

  /** The last corner that was clicked goes; the first one gone, it is given up. */
  function takeBack() {
    const points = creating?.points.slice(0, -1) ?? [];
    if (points.length === 0) return cancelCreation();
    const enough = gesture?.kind === 'clicks' && points.length >= gesture.min;
    creating = { points, preview: enough ? creating!.preview : null };
    if (enough) previewCreation(points);
    else edited = [];
  }

  function cancelCreation() {
    creating = null;
    editError = null;
    // The value as the document has it is drawn again.
    const restore = editedValue;
    const target = editTarget;
    if (target && restore !== null) {
      void model.backend.literalOverlays(target.type, restore, placed?.used?.placement ?? null).then((overlays) => {
        if (!creating) edited = overlays;
      });
    } else edited = [];
  }

  function local(event: MouseEvent): { x: number; y: number } {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  }

  /** The point of the source raster under a viewer position, unrounded. */
  function sourcePoint(point: { x: number; y: number }): [number, number] {
    return [(point.x - view.x) / view.scale, (point.y - view.y) / view.scale];
  }

  // Wheel events received and applied (test interface only, not reactive).
  let wheels = { received: 0, applied: 0 };

  function wheel(event: WheelEvent) {
    wheels.received += 1;
    if (!preview) return;
    wheels.applied += 1;
    event.preventDefault();
    const point = local(event);
    setView(zoomAt(view, point.x, point.y, wheelFactor(event)), 'wheel');
  }

  /** What a press here takes of the edited value: a handle, or the whole of it by its outline. */
  function grabAt(point: { x: number; y: number }): { handle: Handle; whole: boolean } | null {
    if (!current || !source || editedValue === null) return null;
    const { info } = current;
    const raster = source;
    const handle = hitHandle(handles, view, info, raster, point.x, point.y);
    if (handle) return { handle, whole: false };
    const move = outlineAt(shownEdited.drawn, (x, y) => toScreen(view, info, raster, x, y), view.scale, point.x, point.y, imagePoint(point) ?? [0, 0]);
    return move && { handle: move, whole: true };
  }

  /** A point worth holding on to near the hand: of the results drawn, and the corners and the middle of the picture. */
  function catchAt(point: { x: number; y: number }): Point | null {
    if (!current || !source) return null;
    const { info } = current;
    const raster = source;
    const { width, height } = raster;
    const corners: Point[] = [
      [0, 0],
      [width, 0],
      [0, height],
      [width, height],
      [width / 2, height / 2],
    ];
    const own = corners.map(([x, y]): Point => {
      const [fx, fy] = fromScreen({ scale: 1, x: 0, y: 0 }, info, raster, x, y);
      return [fx, fy];
    });
    return caught([...anchors(shownRunOverlays.drawn), ...own], (x, y) => toScreen(view, info, raster, x, y), point.x, point.y);
  }

  /** What is told of a movement: what the hand would take, what it holds on to, where it is. */
  function follows(event: PointerEvent, point: { x: number; y: number }) {
    const busy = dragged !== null || creating !== null || drawingLine || measures.dragging !== null || measures.drawing !== null;
    if (busy || hand) hand = busy ? point : null;
    const next = busy || event.buttons > 0 || tool !== 'navigate' || space ? null : grabAt(point);
    if (next?.handle.id !== near?.handle.id || next?.whole !== near?.whole) near = next;
    // With Ctrl the hand holds on to points of what else is drawn.
    const point2 = busy && (event.ctrlKey || event.metaKey) ? catchAt(point) : null;
    if (point2?.[0] !== held?.[0] || point2?.[1] !== held?.[1]) held = point2;
  }

  /** What is being drawn or changed, in numbers, beside the hand. */
  const live = $derived.by<string | null>(() => {
    if (hand === null) return null;
    if (dragged) {
      const { handle: taken } = dragged;
      const at = taken.role === 'resize' || taken.role === 'rotate' ? undefined : handles.find((h) => h.id === taken.id);
      return [at && `${Number(at.x.toFixed(1))}, ${Number(at.y.toFixed(1))}`, dimensions(shownEdited.drawn)].filter(Boolean).join(' · ') || null;
    }
    if (creating) return dimensions(shownEdited.drawn);
    const sizesOf = (shape: Shape) => dimensions([{ frame: '', shapes: [shape] }]);
    const shape = measures.dragging?.shape ?? measures.drawing?.shape ?? null;
    if (shape?.shape === 'circle') return sizesOf({ kind: 'circle', x: shape.center[0], y: shape.center[1], radius: shape.radius });
    if (shape) return sizesOf({ kind: 'polyline', ...outline(shape) });
    if (line) return sizesOf({ kind: 'polyline', points: [line.from, line.to], closed: false });
    return null;
  });

  /** The pointer says what a press does. */
  const cursor = $derived.by(() => {
    if (!preview) return 'default';
    if (space) return 'grab';
    if (tool !== 'navigate') return 'crosshair';
    const grip = dragged ?? near;
    if (!grip || !current || !source) return 'grab';
    if (grip.whole) return 'move';
    const { info } = current;
    const raster = source;
    const middle = shownEdited.drawn.find((o) => o.handles?.some((h) => h.id === grip.handle.id))?.handles?.find((h) => h.role === 'move');
    const to = (h: Handle) => toScreen(view, info, raster, h.x, h.y);
    return cursorOf(grip.handle, to(grip.handle), middle ? to(middle) : null);
  });

  /** The card of the edited value stands where it covers no handle. */
  let cardHigh = $state(false);
  $effect(() => {
    if (!current || !source || dragged || creating) return;
    const { info } = current;
    const raster = source;
    const ys = handles.map((h) => toScreen(view, info, raster, h.x, h.y)[1]);
    cardHigh = ys.some((y) => y > size.height - 84) && !ys.some((y) => y < 44);
  });

  const hint = $derived.by(() => {
    if (tool !== 'draw' || !gesture || !editTarget) return null;
    if (gesture.kind === 'click') return 'Click where it goes';
    if (gesture.kind === 'drag') return 'Drag over the picture. Shift: straight, Ctrl: holds on to points';
    return creating ? 'Enter ends it, Esc cancels' : 'Click each corner';
  });

  /** Takes a tool, or puts it away for the hand; what was begun with another is dropped. */
  function take(next: ViewerTool) {
    if (next === 'draw' && !(editTarget && gesture)) return;
    if (creating) cancelCreation();
    measures.cancel();
    near = null;
    tool = next;
  }

  /** What the arrow keys moved is applied: however often one was pressed, it is one change. */
  let resting: ReturnType<typeof setTimeout> | undefined;
  const REST = 350;
  function rest() {
    clearTimeout(resting);
    if (dragged?.keys) void finishDrag();
  }
  function moveByKey(chosen: Handle, by: string, step: number) {
    const going = dragged?.keys ? dragged : null;
    const [x, y] = nudge(going ? keyed : [chosen.x, chosen.y], by, step)!;
    if (!going && editedValue !== null) dragged = { handle: chosen, base: editedValue, moved: null, before: edited, start: [chosen.x, chosen.y], anchor: null, offset: [0, 0], whole: false, keys: true };
    keyed = [x, y];
    requestMove(x, y);
    clearTimeout(resting);
    resting = setTimeout(rest, REST);
  }
  let keyed: Point = [0, 0];

  /** A drag that is not to be: everything is as it was. */
  function cancelDrag() {
    if (!dragged) return;
    edited = dragged.before;
    dragged = null;
    pendingMove = null;
    editError = null;
    hand = null;
    held = null;
  }

  function pointerMove(event: PointerEvent) {
    const point = local(event);
    pointer = point;
    high = point.y < 64;
    shareCursor(point);
    if (!dragging) follows(event, point);
    if (dragged && source && current) {
      const at = fromScreen(view, current.info, source, point.x, point.y);
      const free: Point = [at[0] + dragged.offset[0], at[1] + dragged.offset[1]];
      const [x, y] = held ?? (event.shiftKey ? constrainHandle(dragged.handle.role, dragged.start, dragged.anchor, free) : free);
      requestMove(x, y);
      return;
    }
    if (tool === 'measure' && (measures.dragging || measures.drawing)) {
      const at = held ?? imagePoint(point);
      if (at) measures.move([at[0], at[1]]);
    }
    if (drawingLine && line) line = { from: line.from, to: sourcePoint(point) };
    if (creating && gesture?.kind === 'drag' && creating.points.length === 2) {
      const free = imagePoint(point);
      const [start] = creating.points;
      if (free && start) {
        const at = held ?? (event.shiftKey ? constrainDrawing(start, free) : free);
        const points: [number, number][] = [start, at];
        creating = { points, preview: creating.preview };
        if (previewing === 0) previewCreation(points);
      }
    }
    if (dragging) {
      setView({ ...view, x: view.x + point.x - dragging.x, y: view.y + point.y - dragging.y }, 'drag');
      dragging = point;
    }
    if (!preview || !source) return;
    readPixel(toImage(view, source, point.x, point.y));
    readRaster(point);
  }

  /**
   * Shows the exact values of a source pixel: from its full-resolution
   * tile when cached, otherwise once that tile has arrived (it is fetched
   * like any other tile and kept for the neighbouring pixels).
   */
  function readPixel(pixel: { x: number; y: number } | null) {
    const shown = handle;
    if (!pixel || shown === undefined || !source) {
      sample = null;
      return;
    }
    const exact = cachedPixel(cache, shown, pixel.x, pixel.y);
    sample = { x: pixel.x, y: pixel.y, values: exact?.values ?? null, channels: exact?.channels ?? 0 };
    if (exact) return;
    const x = Math.floor(pixel.x / TILE) * TILE;
    const y = Math.floor(pixel.y / TILE) * TILE;
    requestTile(shown, { x, y, width: Math.min(TILE, source.width - x), height: Math.min(TILE, source.height - y), level: 0 });
    pumpTiles();
  }

  // A view changed by the keyboard or a button moves the image under a
  // pointer that stays still: the readout follows, or it would name the
  // pixel that was under the pointer before.
  $effect(() => {
    const shown = view;
    const space = source;
    untrack(() => {
      if (pointer && preview && space) readPixel(toImage(shown, space, pointer.x, pointer.y));
    });
  });

  // When a tile arrives, the pending readout is completed.
  $effect(() => {
    void tileVersion;
    const pending = untrack(() => sample);
    if (pending && pending.values === null) readPixel({ x: pending.x, y: pending.y });
  });

  // The wheel zooms; registered as non-passive so that it can keep the
  // panel from scrolling.
  $effect(() => {
    const element = container;
    if (!element) return;
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  });

  // The histogram of the visible part, shortly after the view settles.
  let histogramTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    const shown = handle;
    const wanted = showHistogram && source ? visibleSource(view, size, source) : null;
    if (shown === undefined || !wanted) {
      histogram = null;
      return;
    }
    const region = { x: wanted.x0, y: wanted.y0, width: wanted.x1 - wanted.x0, height: wanted.y1 - wanted.y0 };
    let cancelled = false;
    histogramTimer = setTimeout(() => {
      histogramTimer = null;
      analysing += 1;
      model.backend
        .imageHistogram(shown, region)
        .then(
          (result) => {
            if (cancelled) return;
            histogram = result;
            analysisError = null;
          },
          (error: unknown) => {
            if (!cancelled) analysisError = toBackendError(error).message;
          },
        )
        .finally(() => (analysing -= 1));
    }, 120);
    return () => {
      cancelled = true;
      if (histogramTimer) clearTimeout(histogramTimer);
      histogramTimer = null;
    };
  });

  // The profile along the drawn segment, once it is drawn.
  $effect(() => {
    const shown = handle;
    const segment = line;
    if (shown === undefined || !segment || drawingLine) {
      if (!segment) profile = null;
      return;
    }
    let cancelled = false;
    analysing += 1;
    model.backend
      .imageProfile(shown, segment.from, segment.to)
      .then(
        (result) => {
          if (cancelled) return;
          profile = result;
          analysisError = null;
        },
        (error: unknown) => {
          if (!cancelled) analysisError = toBackendError(error).message;
        },
      )
      .finally(() => (analysing -= 1));
    return () => {
      cancelled = true;
    };
  });

  // A new image clears the segment drawn over the previous one.
  $effect(() => {
    void handle;
    untrack(() => {
      line = null;
      profile = null;
    });
  });

  /** Shows the image `key` chosen in the list. */
  function choose(key: string) {
    const paused = pausedEntries.find((e) => e.key === key);
    if (paused && pane === 'primary') {
      model.debug.showImage(key);
      return;
    }
    if (pane === 'primary') model.debug.shownImage = null;
    if (pane === 'compare') {
      model.compareKey = key;
      return;
    }
    const pin = pinnedEntries.find((e) => e.key === key);
    if (pin) {
      model.pinSelection = pin.info.handle;
      return;
    }
    const entry = images.find((e) => e.key === key);
    model.pinSelection = null;
    if (entry) model.imageSelection = { node: entry.node, port: entry.port };
  }

  // Linked views (ADR 0032). Each pane says which image it shows; the
  // backend says how the other pane's image relates to this one
  // (`relateImages`). A pane publishes the point of its image at the centre
  // of its view and its zoom; the other maps that point into its own image
  // and divides the zoom by the relation's scale, so both show the same
  // place at the same spatial scale. Screen offsets are never copied.
  $effect(() => {
    const shown = current?.info.handle ?? null;
    untrack(() => {
      if (model.paneHandles[pane] !== shown) model.paneHandles = { ...model.paneHandles, [pane]: shown };
    });
  });
  const otherHandle = $derived(model.comparing ? model.paneHandles[pane === 'primary' ? 'compare' : 'primary'] : null);
  /** How the other pane's image relates to this one (other → this). */
  let link = $state.raw<ImageRelation | null>(null);
  let linkRequests = 0;
  /** Whether this pane follows since its link was established. */
  let synced = false;
  $effect(() => {
    const other = otherHandle;
    const mine = handle;
    const through = model.linkThrough;
    link = null;
    synced = false;
    if (other === null || other === undefined || mine === undefined) return;
    let stale = false;
    linkRequests += 1;
    model.backend
      .relateImages(other, mine, through)
      .then(
        (relation) => {
          if (stale) return;
          // A chosen pose the run no longer has: back to the default.
          if (through && relation.problem?.code === 'unknown-placement') {
            untrack(() => (model.linkThrough = null));
            return;
          }
          link = relation;
        },
        () => {
          if (!stale) link = null;
        },
      )
      .finally(() => (linkRequests -= 1));
    return () => {
      stale = true;
    };
  });
  /** The map from the other image's pixels to this one's, when views follow. */
  const follow = $derived.by<{ map: Affine2; scale: number; pixelGrid: boolean } | null>(() => {
    if (!model.syncViews || !link) return null;
    if (link.a_to_b) return { map: link.a_to_b, scale: link.view?.scale ?? meanScale(link.a_to_b), pixelGrid: false };
    // Not related: only on explicit request, by pixel position.
    if (model.alignPixels) return { map: IDENTITY, scale: 1, pixelGrid: true };
    return null;
  });
  let followed: ViewTransform | null = null;
  $effect(() => {
    const own = { scale: view.scale, x: view.x, y: view.y };
    const shown = handle;
    const box = { ...size };
    if (!model.comparing || !model.syncViews || shown === undefined || !preview || box.width === 0) return;
    // A view this pane was moved to by the other is not news.
    if (followed && followed.scale === own.scale && followed.x === own.x && followed.y === own.y) return;
    // The comparison pane adopts the main pane's view first.
    if (pane === 'compare' && !synced && follow) return;
    untrack(() => {
      model.sharedView = { handle: shown, cx: (box.width / 2 - own.x) / own.scale, cy: (box.height / 2 - own.y) / own.scale, scale: own.scale, from: probeId };
    });
  });
  $effect(() => {
    const shared = model.sharedView;
    const how = follow;
    const box = { ...size };
    if (!shared || shared.from === probeId || !how || !model.comparing || shared.handle !== otherHandle || box.width === 0 || !preview) return;
    untrack(() => {
      const [px, py] = apply(how.map, shared.cx, shared.cy);
      const scale = shared.scale / how.scale;
      const next = { scale, x: box.width / 2 - px * scale, y: box.height / 2 - py * scale };
      followed = next;
      synced = true;
      if (view.scale !== next.scale || view.x !== next.x || view.y !== next.y) setView(next, 'follow');
    });
  });
  /** Where the other pane's pointer is, in this image's pixels. */
  const crosshair = $derived.by<[number, number] | null>(() => {
    const cursor = model.linkedCursor;
    if (!cursor || cursor.from === probeId || !follow || cursor.handle !== otherHandle) return null;
    return apply(follow.map, cursor.x, cursor.y);
  });
  function shareCursor(point: { x: number; y: number } | null) {
    if (!model.comparing || !model.syncViews || handle === undefined) return;
    if (point === null) {
      if (model.linkedCursor?.from === probeId) model.linkedCursor = null;
      return;
    }
    const [x, y] = sourcePoint(point);
    model.linkedCursor = { handle, x, y, from: probeId };
  }
  /** `node.port`, or `node.port[i]` for one item of a list (a match among several). */
  function placementLabel(candidate: { node: string; port: string; index?: number | null }): string {
    return `${candidate.node}.${candidate.port}${candidate.index === undefined || candidate.index === null ? '' : `[${candidate.index}]`}`;
  }
  /** Poses of the last run that relate the two images, when there is a choice. */
  const linkChoices = $derived((link?.candidates ?? []).filter((candidate) => !candidate.problem));
  const chosenLink = $derived(link?.via ? placementLabel(link.via) : '');
  function chooseLink(label: string) {
    const candidate = linkChoices.find((c) => placementLabel(c) === label);
    model.linkThrough = candidate ? { node: candidate.node, port: candidate.port, index: candidate.index ?? undefined } : null;
  }
  const linkStatus = $derived.by<{ text: string; code: string | null; exact: boolean } | null>(() => {
    if (!model.comparing || pane !== 'compare' || !link) return null;
    if (!model.syncViews) return { text: 'Views not linked', code: null, exact: false };
    if (link.problem) {
      const prefix = model.alignPixels ? 'Aligned by pixel position, not registered' : 'Not linked';
      return { text: `${prefix}: ${link.problem.message}`, code: link.problem.code, exact: false };
    }
    const kind =
      link.kind === 'same_acquisition' ? 'same acquisition' : link.kind === 'placed' && link.via ? `through ${placementLabel(link.via)}` : 'shared frame';
    if (link.view && !link.view.exact) return { text: `Linked (${kind}), approximate: ${link.view.approximation ?? ''}`, code: null, exact: false };
    return { text: `Linked (${kind})`, code: null, exact: true };
  });

  // What the test interface reports about this viewer (`viewer/probe.ts`):
  // read-only copies of its state, the handles in window coordinates.
  const probeId = `image-viewer-${Math.random().toString(36).slice(2, 8)}`;
  function snapshot(): ViewerSnapshot {
    const info = current?.info ?? null;
    const box = container?.getBoundingClientRect() ?? null;
    const raster = preview && source ? { ...source } : null;
    const target = editTarget;
    return {
      id: probeId,
      pane,
      ready:
        preview !== null &&
        loaded?.handle === handle &&
        // The view is the one of the place it has now, not of the one before.
        (box === null || box.width === 0 || (Math.abs(box.width - size.width) < 1 && Math.abs(box.height - size.height) < 1)) &&
        !moving &&
        pendingMove === null &&
        dragged === null &&
        !committing &&
        !editLoading &&
        !placingRun &&
        tileTimer === null &&
        queued.size === 0 &&
        inFlight.size === 0 &&
        analysing === 0 &&
        histogramTimer === null &&
        !drawingLine &&
        typing === 0 &&
        previewing === 0 &&
        linkRequests === 0,
      drawn: painted,
      paints,
      link: link
        ? {
            kind: link.kind,
            problem: link.problem?.code ?? null,
            exact: link.view?.exact ?? false,
            via: link.via ? placementLabel(link.via) : null,
            choices: linkChoices.map(placementLabel),
            following: follow !== null,
            pixelGrid: follow?.pixelGrid ?? false,
          }
        : null,
      crosshair: crosshair && box ? { x: box.left + crosshair[0] * view.scale + view.x, y: box.top + crosshair[1] * view.scale + view.y, image: [...crosshair] } : null,
      image:
        current && info
          ? {
              node: current.node,
              port: current.port,
              frame: info.frame,
              width: info.width,
              height: info.height,
              origin_x: info.origin_x,
              origin_y: info.origin_y,
              handle: info.handle,
              pinned: current.pinned,
            }
          : null,
      raster,
      area: box ? { left: box.left, top: box.top, width: box.width, height: box.height } : null,
      devicePixelRatio: ratio,
      canvas: canvas ? { width: canvas.width, height: canvas.height } : null,
      view: { ...view },
      mode: dragged
        ? 'drag-handle'
        : committing
          ? 'commit'
          : creating
            ? 'create'
            : drawingLine
              ? 'draw-line'
              : dragging
                ? 'pan'
                : 'idle',
      editing: target
        ? {
            label: editLabel(target),
            error: editError,
            placement: placed?.used ? candidateKey(placed.used) : null,
            frame: placed?.frame ?? null,
            selected: selected?.id ?? null,
          }
        : null,
      handles:
        info && raster && box
          ? handles.map((h) => {
              const [x, y] = toScreen(view, info, raster, h.x, h.y);
              return { id: h.id, name: h.name, role: h.role ?? null, x: h.x, y: h.y, screen: { x: box.left + x, y: box.top + y } };
            })
          : [],
      overlays: { run: shownRunOverlays.drawn.length, edited: shownEdited.drawn.length, hiddenFrames: [...hiddenFrames], assistantPointed: shownAssistant.pointed.length, assistantProposed: shownAssistant.proposed.length },
      focus: model.plotFocus
        ? {
            frame: model.plotFocus.frame,
            drawn: shownFocus !== null,
            shapes: model.plotFocus.shapes.map((shape) => ({ ...shape })),
          }
        : null,
      layers: drawnScene.map((layer) => {
        // A point on the layer's first shape, in window coordinates: where a click picks it.
        const first = layer.overlays[0];
        const anchor = first && info && raster && box ? labelAnchor(first, (x, y) => toScreen(view, info, raster, x, y), view.scale) : null;
        return {
          key: layer.key,
          selection: layer.selection,
          locked: layer.locked,
          style: { ...layer.style },
          overlays: layer.overlays.length,
          at: anchor && box ? { x: box.left + anchor[0], y: box.top + anchor[1] } : null,
        };
      }),
      picked: pickedLayer,
      pickedAll: [...pickedLayers],
      instance: instance && { ...instance, facts: instance.facts.map((f) => ({ ...f })), choices: choices && choices.key === instance.key && choices.item === instance.item ? { count: choices.count, at: choices.at } : null },
      wheels: { ...wheels },
      viewLog: viewLog.map((entry) => ({ ...entry })),
      overview: preview ? { width: preview.width, height: preview.height } : null,
      tiles: { level: neededLevel(), cached: cache.size, bytes: cache.bytes, budget: cache.budget, pending: queued.size + inFlight.size, errors: tileErrors },
      sample: sample ? { ...sample, values: sample.values ? [...sample.values] : null } : null,
      rasters: {
        drawn: sceneRasterList.drawn.map((r) => ({
          key: r.key,
          kind: r.raster.kind,
          display: r.raster.display!,
          values: r.raster.values!,
          loaded: rasterBitmaps.has(r.raster.display!),
        })),
        problems: sceneRasterList.problems.map((p) => ({ ...p })),
        sample: rasterSample ? { ...rasterSample } : null,
      },
      measurements: {
        items: measures.items.map((m) => {
          const result = measures.results.get(m.id);
          return {
            id: m.id,
            shape: JSON.parse(JSON.stringify(m.shape)),
            label: m.label,
            values: result && !('error' in result) ? result.values.map(formatValue) : null,
            limitation: result && !('error' in result) ? result.limitation : null,
            error: result && 'error' in result ? result.error : null,
          };
        }),
        selected: measures.selected,
        drawing: measures.drawing !== null,
        unit: measures.unit,
        calibration: measures.calibration?.status ?? null,
        canUndo: measures.canUndo,
        canRedo: measures.canRedo,
      },
      analysis: {
        tool,
        line: line ? { from: [...line.from], to: [...line.to] } : null,
        histogram: histogram
          ? { region: { ...histogram.region }, pixels: histogram.pixels, channels: histogram.channels.map((c) => ({ name: c.name, min: c.min, max: c.max, mean: c.mean })) }
          : null,
        profile: profile ? { length: profile.length, samples: profile.samples.length, values: profile.samples.map((s) => s.values[0] ?? 0) } : null,
        error: analysisError,
      },
    };
  }
  $effect(() => registerViewerProbe(probeId, snapshot));

  function zoomCentre(factor: number) {
    setView(zoomAt(view, size.width / 2, size.height / 2, factor), 'zoom');
  }

  /**
   * Keyboard navigation of the focused viewer: arrows pan (Shift: further),
   * + and − zoom about the centre, 0 fits, 1 shows 100 %, Escape cancels a
   * handle drag (nothing is applied).
   */
  /** The measurement tool's keys: Enter ends a polygon, Esc cancels, Delete removes, Ctrl+Z/Y undo and redo. */
  function measureKey(event: KeyboardEvent): boolean {
    const ctrl = event.ctrlKey || event.metaKey;
    if (ctrl && event.key.toLowerCase() === 'z' && !event.shiftKey) measures.undo();
    else if (ctrl && (event.key.toLowerCase() === 'y' || (event.shiftKey && event.key.toLowerCase() === 'z'))) measures.redo();
    else if (event.key === 'Enter' && measures.drawing) measures.finish();
    else if (event.key === 'Escape') {
      if (!measures.cancel()) {
        if (measures.selected !== null) measures.selected = null;
        else tool = 'navigate';
      }
    } else if ((event.key === 'Delete' || event.key === 'Backspace') && measures.selected !== null) measures.remove();
    else return false;
    return true;
  }

  const TOOLS: Record<string, ViewerTool> = { v: 'navigate', d: 'draw', m: 'measure', p: 'profile' };

  /** What floats over the picture has the events on it for itself. */
  const floats = (event: Event) => (event.target as Element | null)?.closest?.('[data-floats]') != null;

  function key(event: KeyboardEvent) {
    if (!source) return;
    // What is typed in a field, and what presses a button.
    const on = event.target as Element | null;
    if (on?.closest?.('input, select') || ((event.key === ' ' || event.key === 'Enter') && on?.closest?.('button'))) return;
    if (tool === 'measure' && measureKey(event)) {
      event.preventDefault();
      // The graph listens to the whole window: Delete would remove its nodes, too.
      event.stopPropagation();
      return;
    }
    const chosen = selected;
    const nudged = chosen && (!dragged || dragged.keys) && !creating && !(event.ctrlKey || event.metaKey || event.altKey) && nudge([0, 0], event.key, 1) !== null;
    if (!nudged && event.key !== 'Escape' && event.key !== 'Shift') rest();
    if (event.key === ' ') {
      space = true;
      near = null;
      event.preventDefault();
      return;
    }
    if (chosen && nudged) {
      event.preventDefault();
      moveByKey(chosen, event.key, event.shiftKey ? 10 : 1);
      return;
    }
    const back = (event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === 'z';
    if (event.key === 'Delete' || event.key === 'Backspace' || (back && (creating || dragged))) {
      event.preventDefault();
      // The graph listens to the whole window: the node of the value would go,
      // also when nothing is chosen here.
      event.stopPropagation();
      if (creating && gesture?.kind === 'clicks') takeBack();
      else if (back) creating ? cancelCreation() : cancelDrag();
      else if (chosen?.role === 'vertex' && !dragged && !creating) void removeSelected(chosen.id);
      return;
    }
    if (event.key === 'Escape' && chosen && !dragged && !creating && !line) {
      selectedHandle = null;
      event.preventDefault();
      return;
    }
    if ((event.key === '[' || event.key === ']') && editTarget && !dragged && !creating) {
      // Handles one after another, for who does not use a pointer.
      const all = shownEdited.drawn.flatMap((overlay) => overlay.handles ?? []);
      const at = all.findIndex((h) => h.id === selectedHandle);
      if (all.length > 0) selectedHandle = all[event.key === ']' ? (at + 1) % all.length : (at <= 0 ? all.length : at) - 1]!.id;
      event.preventDefault();
      return;
    }
    const step = event.shiftKey ? 200 : 40;
    const letter = event.ctrlKey || event.metaKey || event.altKey ? '' : event.key.toLowerCase();
    const pan: Record<string, [number, number]> = { ArrowLeft: [step, 0], ArrowRight: [-step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const move = pan[event.key];
    if (move) setView({ ...view, x: view.x + move[0], y: view.y + move[1] }, 'key');
    else if (event.key === '+' || event.key === '=') zoomCentre(ZOOM_STEP);
    else if (event.key === '-' || event.key === '_') zoomCentre(1 / ZOOM_STEP);
    else if (event.key === '0') setView(whole(source), 'fit');
    else if (event.key === '1') setView(centered(size, source, 1 / ratio, ratio), 'key');
    else if (event.key === 'Escape' && creating) cancelCreation();
    else if (event.key === 'Escape' && tool === 'draw') tool = 'navigate';
    else if (event.key === 'Enter' && creating && gesture?.kind === 'clicks') void commitCreation(creating.points);
    else if (event.key === 'Escape' && !dragged && line) {
      line = null;
      drawingLine = false;
    } else if (event.key === 'Escape' && dragged) cancelDrag();
    else if (event.key === 'Escape' && tool === 'profile') tool = 'navigate';
    else if (letter in TOOLS) take(tool === TOOLS[letter] ? 'navigate' : TOOLS[letter]!);
    else if (event.key.toLowerCase() === 'f' && !event.ctrlKey && !event.metaKey && !event.altKey) model.viewerMaximised = !model.viewerMaximised;
    else return;
    event.preventDefault();
  }
</script>

<section class="flex h-full min-h-0 flex-col bg-panel" data-testid="image-viewer" bind:this={outer}>
  <div class="flex shrink-0 flex-wrap items-center gap-0.5 p-2">
    <Select
      class="mr-auto min-w-32 max-w-md flex-1 font-mono"
      aria-label="Image output"
      disabled={images.length + pinnedEntries.length + pausedEntries.length === 0}
      value={current?.key ?? ''}
      onchange={(event) => choose(event.currentTarget.value)}
    >
      {#each images as entry (entry.key)}
        <option value={entry.key}>{entry.node}.{entry.port}</option>
      {:else}
        <option value="">No images</option>
      {/each}
      {#if pausedEntries.length > 0 && pane === 'primary'}
        <optgroup label="Paused run">
          {#each pausedEntries as entry (entry.key)}
            <option value={entry.key}>⏸ {entry.node}.{entry.port}</option>
          {/each}
        </optgroup>
      {/if}
      {#if beforeEntries.length > 0 && pane === 'compare'}
        <optgroup label="Before the change">
          {#each beforeEntries as entry (entry.key)}
            <option value={entry.key}>{entry.node}.{entry.port}</option>
          {/each}
        </optgroup>
      {/if}
      {#if pinnedEntries.length > 0}
        <optgroup label="Pinned">
          {#each pinnedEntries as entry (entry.key)}
            <option value={entry.key}>📌 {entry.node}</option>
          {/each}
        </optgroup>
      {/if}
    </Select>
    {#if pane === 'primary'}<LiveRun {model} testid="viewer-live" />{/if}
    {#if current?.pinned}
      <Button variant="ghost" size="icon-xs" title="Unpin this image" aria-label="Unpin" onclick={() => current && model.unpinImage(current.info.handle)}>
        <PinOff />
      </Button>
    {:else}
      <Button
        variant="ghost"
        size="icon-xs"
        title="Pin this image: keep it after the next run, to compare with later results"
        aria-label="Pin"
        disabled={!current}
        onclick={() => current && model.pinImage(current.info.handle, `${current.node}.${current.port} (revision ${model.run?.revision ?? '?'})`)}
      >
        <Pin />
      </Button>
    {/if}
    {#if pane === 'primary'}
      <Button
        variant={model.comparing ? 'secondary' : 'ghost'}
        size="icon-xs"
        title="Compare: show a second image beside this one"
        aria-label="Compare"
        aria-pressed={model.comparing}
        disabled={!preview}
        onclick={() => (model.comparing = !model.comparing)}
      >
        <Columns2 />
      </Button>
      {#if model.comparing}
        <Button
          variant={model.syncViews ? 'secondary' : 'ghost'}
          size="icon-xs"
          title="Link pan and zoom where the images are spatially related (same acquisition or shared frame)"
          aria-label="Link views"
          aria-pressed={model.syncViews}
          onclick={() => (model.syncViews = !model.syncViews)}
        >
          <Link />
        </Button>
      {/if}
    {:else}
      <Button variant="ghost" size="icon-xs" title="Close the comparison" aria-label="Close comparison" onclick={() => (model.comparing = false)}>
        <X />
      </Button>
    {/if}
    {#if pane === 'primary'}
      <Button
        variant={model.viewerMaximised ? 'secondary' : 'ghost'}
        size="icon-xs"
        title="Maximise the viewer in the window (F), Escape brings the rest back"
        aria-label="Maximise the viewer"
        aria-pressed={model.viewerMaximised}
        onclick={() => {
          model.viewerMaximised = !model.viewerMaximised;
          // The keys of the viewer go on working.
          container?.focus({ preventScroll: true });
        }}
        data-testid="viewer-maximise"
      >
        <Expand />
      </Button>
      {#if !model.viewerMaximised}
        <Button variant="ghost" size="icon-xs" title="Close the viewer" aria-label="Close the viewer" onclick={() => (model.shell.viewer = false)}><X /></Button>
      {/if}
    {/if}
  </div>
  <div class="flex min-h-0 flex-1 {wide ? '' : 'flex-col'}">
  <!-- The viewer is a focusable surface: the keyboard pans and zooms it
       (see `key`), the pointer drags handles and the view. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    bind:this={container}
    class="ov-place relative min-h-0 flex-1 overflow-hidden bg-background"
    use:carry.takes={dropped}
    style:cursor
    role="application"
    tabindex="0"
    aria-roledescription="image viewer"
    aria-label={current ? `Image ${current.node}.${current.port}` : 'No image'}
    onkeydown={key}
    onkeyup={(event) => event.key === ' ' && (space = false)}
    onblur={() => {
      space = false;
      rest();
    }}
    onpointercancel={() => {
      // The system took the pointer away: nothing is applied.
      cancelDrag();
      if (creating) cancelCreation();
      measures.cancel();
      dragging = null;
      pressedAt = null;
      hand = null;
      if (drawingLine) line = null;
      drawingLine = false;
    }}
    onpointerdown={(event) => {
      if (!preview || event.button === 2 || floats(event)) return;
      event.currentTarget.focus({ preventScroll: true });
      rest();
      const point = local(event);
      if (event.button === 1 || space) {
        // The middle button moves the picture with any tool; the browser would scroll with it.
        event.preventDefault();
        dragging = point;
        event.currentTarget.setPointerCapture?.(event.pointerId);
        return;
      }
      const base = editedValue;
      const taken = grabAt(point);
      const grabbed = taken?.handle ?? null;
      const under = imagePoint(point);
      const onto = event.ctrlKey || event.metaKey ? catchAt(point) : null;
      const at = tool === 'measure' ? (onto ?? under) : null;
      if (tool === 'measure' && at && current && source) {
        const info = current.info;
        const shown = source;
        measures.press((x, y) => toScreen(view, info, shown, x, y), [at[0], at[1]], point.x, point.y);
      } else if (tool === 'draw' && gesture && editTarget) {
        const at: [number, number] | null = onto ? [onto[0], onto[1]] : under;
        if (at && gesture.kind === 'click') void commitCreation([at]);
        else if (at && gesture.kind === 'drag') creating = { points: [at, at], preview: null };
        else if (at && gesture.kind === 'clicks') {
          const last = creating?.points.at(-1);
          const points: [number, number][] = [...(creating?.points ?? []), last && event.shiftKey && !onto ? constrainDrawing(last, at) : at];
          creating = { points, preview: creating?.preview ?? null };
          if (points.length >= gesture.min) previewCreation(points);
          if (points.length >= gesture.max) void commitCreation(points);
        }
      } else if (taken && grabbed && under && base !== null) {
        const owner = shownEdited.drawn.find((overlay) => overlay.handles?.includes(grabbed));
        const anchor = owner?.handles?.find((h) => h.role === 'move' && h !== grabbed);
        dragged = { handle: grabbed, base, moved: null, before: edited, start: [grabbed.x, grabbed.y], anchor: anchor ? [anchor.x, anchor.y] : null, offset: [grabbed.x - under[0], grabbed.y - under[1]], whole: taken.whole };
        if (taken.whole) pressedAt = point;
        else selectedHandle = grabbed.id;
      }
      else if (tool === 'profile' && source) {
        const at = sourcePoint(point);
        line = { from: at, to: at };
        drawingLine = true;
      } else {
        dragging = point;
        pressedAt = point;
      }
      event.currentTarget.setPointerCapture?.(event.pointerId);
    }}
    onpointermove={pointerMove}
    onpointerup={(event) => {
      // A click that did not pan picks the overlay under the pointer.
      const point = local(event);
      const click = pressedAt !== null && Math.hypot(point.x - pressedAt.x, point.y - pressedAt.y) < 3;
      if (click && dragged) cancelDrag();
      if (click) pick(point, event.ctrlKey || event.metaKey);
      pressedAt = null;
      dragging = null;
      drawingLine = false;
      held = null;
      hand = null;
      if (tool === 'measure') measures.release();
      if (dragged) void finishDrag();
      // A drag is complete when released, if it moved.
      if (creating && gesture?.kind === 'drag') {
        const [start, end] = creating.points;
        if (start && end && (start[0] !== end[0] || start[1] !== end[1])) void commitCreation(creating.points);
        else cancelCreation();
      }
    }}
    onpointerleave={() => {
      pointer = null;
      near = null;
      sample = null;
      readRaster(null);
      shareCursor(null);
    }}
    ondblclick={(event) => {
      if (floats(event)) return;
      // A double-click finishes a shape clicked point by point.
      if (tool === 'measure') {
        // Its two clicks added the last point twice.
        if (measures.drawing) measures.finish(true);
        return;
      }
      if (tool === 'draw' && creating && gesture?.kind === 'clicks') {
        // Its two clicks added the last point twice.
        const points = creating.points.slice(0, -1);
        if (points.length >= gesture.min) void commitCreation(points);
        return;
      }
      if (source) setView(whole(source), 'fit');
    }}
  >
    <canvas bind:this={canvas} class="absolute inset-0 h-full w-full"></canvas>
    {#if linkStatus}
      <div
        class="pointer-events-auto absolute left-1 top-1 z-10 flex max-w-[95%] items-center gap-1 rounded bg-background/85 px-1.5 py-0.5 text-2xs {linkStatus.exact ? 'text-muted-foreground' : 'text-warning'}"
        data-testid="link-status"
        data-code={linkStatus.code ?? ''}
        title={linkStatus.text}
      >
        <span class="truncate">{linkStatus.text}</span>
        {#if linkStatus.code && linkStatus.code !== 'invalid-pixel-mapping'}
          <button
            class="shrink-0 rounded border px-1 hover:bg-muted"
            aria-pressed={model.alignPixels}
            onpointerdown={(event) => event.stopPropagation()}
            onclick={() => (model.alignPixels = !model.alignPixels)}>{model.alignPixels ? 'Unalign' : 'Align by pixel'}</button
          >
        {/if}
        {#if linkChoices.length > 1}
          <Select
            class="shrink-0 rounded rounded-md bg-field px-1 text-2xs"
            aria-label="Relate images through"
            data-testid="link-through"
            value={chosenLink}
            onpointerdown={(event) => event.stopPropagation()}
            onchange={(event) => chooseLink(event.currentTarget.value)}
          >
            <option value="">{link?.via ? 'All poses agree' : 'Select a pose'}</option>
            {#each linkChoices as candidate (placementLabel(candidate))}
              <option value={placementLabel(candidate)}>{placementLabel(candidate)} ({describe(candidate.placement)})</option>
            {/each}
          </Select>
        {/if}
      </div>
    {/if}
      <!-- Under the hand, so that it never takes the pointer away, and out of its way. -->
      {#if (sample || rasterSample) && !hand}
        <div class="pointer-events-none absolute right-2 z-10 flex max-w-[calc(100%-1rem)] gap-x-3 rounded-lg bg-popover/90 px-2 font-mono text-2xs leading-5 shadow-sm {high ? 'bottom-12' : linkStatus || (cardHigh && editTarget) ? 'top-11' : 'top-2'}" data-testid="readout">
          {#if rasterSample}
            <span class="truncate" data-testid="raster-value" title="Exact value of the raster overlay under the pointer">{rasterSample.key.split(':')[0]}: {rasterSample.text ?? '…'}</span>
          {/if}
          {#if sample}
            <span class="shrink-0" data-testid="pixel">x {sample.x} y {sample.y}</span>
            <span class="shrink-0" data-testid="pixel-values" title="Values of the source pixel, at full resolution"
              >{#if sample.values === null}…{:else}{#each sample.values as value, index (index)}{(sample.channels === 1 ? ['I'] : ['R', 'G', 'B', 'A'])[index]}
                  {value}{' '}{/each}{/if}</span
            >
          {/if}
        </div>
      {/if}
    {#if live && hand}
      {@const left = hand.x > size.width - 170}
      <div
        class="pointer-events-none absolute z-20 rounded-md bg-foreground px-1.5 py-0.5 font-mono text-2xs whitespace-nowrap text-background tabular-nums"
        style:left={left ? null : `${hand.x + 16}px`}
        style:right={left ? `${size.width - hand.x + 14}px` : null}
        style:top="{hand.y > size.height - 48 ? hand.y - 32 : hand.y + 18}px"
        data-testid="live"
      >
        {live}
      </div>
    {/if}
    <!-- While something is drawn or changed this is out of its way. -->
    <div class="foot" class:away={hand !== null || creating !== null} class:high={cardHigh} data-floats>
      {#if editTarget && current}
        <EditCard
          label={editLabel(editTarget)}
          size={creating ? null : dimensions(shownEdited.drawn)}
          error={editError}
          {hint}
          handle={selected}
          {placed}
          frame={current.info.frame}
          bind:placementKey
          keyOf={candidateKey}
          {describe}
          onmove={(id, x, y) => void moveSelected(id, x, y)}
          onremove={(id) => void removeSelected(id)}
          ondone={() => model.editInImage(null)}
        />
      {:else if tool === 'profile' && !line}
        <div class="ov-float px-2.5 py-1 text-2xs text-muted-foreground">Drag a line across the image</div>
      {:else if instance}
        <!-- The instance chosen in the image or in its results table: which one, and its values. -->
        <div class="ov-float max-w-80 px-2.5 py-1.5 text-2xs" role="status" aria-label="Selected instance" data-testid="instance-card" data-key={instance.key} data-item={instance.item}>
          <div class="flex items-center gap-2">
            <span class="font-medium">Item {instance.item + 1} of {instance.of}</span>
            <span class="min-w-0 truncate font-mono text-muted-foreground" title={instance.key}>{instance.key}</span>
            {#if choices && choices.key === instance.key && choices.item === instance.item}<span class="shrink-0 text-muted-foreground" data-testid="instance-choices" title="Several instances overlap here: click again to take the next">{choices.at + 1} of {choices.count} here</span>{/if}
          </div>
          <div class="mt-0.5 grid grid-cols-[auto_1fr] gap-x-2 font-mono tabular-nums">
            {#each instance.facts as fact (fact.name)}
              <span class="text-muted-foreground">{fact.name}</span><span class="truncate" title={fact.text}>{fact.text}</span>
            {/each}
          </div>
        </div>
      {/if}
      {#if pane === 'primary' && model.trying.comparable && !model.debug.active}
        <div class="ov-float ov-switch" role="group" aria-label="Before or after the change" data-testid="preview-before-after">
          <button aria-pressed={model.trying.before} title="Result of the last run" onclick={() => (model.trying.before = true)} data-testid="preview-before">Before</button>
          <button aria-pressed={!model.trying.before} title="Result with the current value" onclick={() => (model.trying.before = false)} data-testid="preview-after">Preview</button>
          {#if !model.comparing}<button aria-label="Side by side" title="Side by side" onclick={() => ((model.trying.before = false), (model.compareKey = null), (model.comparing = true))} data-testid="preview-beside"><Columns2 size={13} /></button>{/if}
        </div>
      {/if}
      <div class="row" class:middle={wide}>
        <ViewerTools
          {tool}
          draw={editTarget ? gesture : null}
          ready={preview !== null}
          percent={Math.round(view.scale * ratio * 100)}
          bind:layers={() => (pane === 'primary' ? showLayers : null), (open) => (showLayers = open ?? false)}
          bind:histogram={showHistogram}
          onpick={(next) => {
            take(next);
            container?.focus({ preventScroll: true });
          }}
          onzoom={(steps) => zoomCentre(ZOOM_STEP ** steps)}
          onactual={() => source && setView(centered(size, source, 1 / ratio, ratio), '100%')}
          onfit={() => source && setView(whole(source), 'fit')}
        />
      </div>
    </div>
    {#if loadError}
      <div class="absolute inset-0 flex items-center justify-center p-3 text-center text-xs text-destructive" data-testid="image-error">
        {loadError}
      </div>
    {:else if late && loaded?.handle !== handle}
      <div class="pointer-events-none absolute inset-0 flex items-center justify-center text-xs text-muted-foreground" role="status">Loading image…</div>
    {:else if !current}
      <div class="absolute inset-0 flex items-center justify-center p-3 text-center text-xs text-muted-foreground">
        {model.run ? 'The last run produced no images.' : 'Run the workflow to see its images.'}
      </div>
    {/if}
  </div>
  {#if (showLayers && pane === 'primary') || (tool === 'measure' && current) || (current && (histogram || profile || analysisError))}
    <div class="shrink-0 overflow-y-auto {wide ? 'w-80 border-l' : 'max-h-[45%] border-t'}" data-testid="viewer-aside">
      {#if showLayers && pane === 'primary'}
        <OverlayLayers {model} picked={pickedLayers} />
      {/if}
      {#if tool === 'measure' && current}
        <MeasurePanel {model} tool={measures} />
      {/if}
      {#if current && (histogram || profile || analysisError)}
        <ImageAnalysis {histogram} {profile} frame={current.info.frame} origin={{ x: current.info.origin_x, y: current.info.origin_y }} error={analysisError} />
      {/if}
    </div>
  {/if}
  </div>
  <!-- One line of the pane (two of a narrow one), what matters most first and never
       shortened; what follows ends in an ellipsis where it does not fit, never cut, and the
       rest shows under the pointer. Neither the picture nor its tools move for what is said. -->
  <div class="relative shrink-0 {narrow ? 'h-10' : 'h-5'}" class:hidden={!current}>
  <div
    class="absolute inset-x-0 bottom-0 z-10 flex {narrow ? 'h-10 flex-wrap content-start' : 'h-5'} items-center gap-x-3 overflow-hidden border-t bg-panel px-2 font-mono text-2xs leading-5 text-muted-foreground hover:h-auto hover:flex-wrap [&>*]:max-w-full [&>*]:min-w-0 [&>*]:truncate [&>:first-child]:-order-2 [&>:first-child]:shrink-0 [&>.text-destructive]:-order-1 [&>.text-destructive]:shrink-0 [&>.text-warning]:-order-1 [&>.text-warning]:shrink-0"
    data-testid="image-info"
  >
    {#if current}
      <span>{current.info.width}×{current.info.height} {current.info.format}</span>
      <span title="The coordinate frame of the pixel coordinates" data-testid="image-frame"
        >{frameText(current.info)}</span
      >
      {#if pane === 'primary' && model.trying.shown?.report}
        {@const tried = model.trying.shown}
        <span class="text-warning" data-testid="preview-note" data-level={tried.level} title="Preview only, not an inspection result: output of {model.trying.of} with the values in the inspector. Run the workflow for a result."
          >{model.trying.before ? 'before the change; ' : ''}preview{tried.reduction ? `, reduced ${Math.round(tried.reduction.factor * 10) / 10}×` : ', not a result'}</span
        >
      {/if}
      {#if model.runIsStale}<span class="text-warning">out of date</span>{/if}
      {#if shownRunOverlays.drawn.length + shownEdited.drawn.length > 0}
        <span data-testid="overlay-count">{shownRunOverlays.drawn.length + shownEdited.drawn.length} overlay{shownRunOverlays.drawn.length + shownEdited.drawn.length === 1 ? '' : 's'}</span>
      {/if}
      {#each [...placedRun.via] as [other, through] (other)}
        <span data-testid="overlay-placed-{other}" title="Overlays of this frame are drawn through the placement the run found"
          >frame {other} through {through}</span
        >
      {/each}
      {#if hiddenFrames.length > 0}
        <span class="text-warning" data-testid="overlay-hidden" title={placingError ?? 'Overlays are drawn only over an image of their frame'}
          >not drawn: frame {hiddenFrames.join(', ')} {placingError === null ? `≠ ${current.info.frame}` : `(${placingError})`}</span
        >
      {/if}
      {#if sceneRasterList.problems.length > 0}
        <span class="text-warning" data-testid="raster-problems" title={sceneRasterList.problems.map((p) => `${p.key}: ${p.problem}`).join('\n')}
          >{sceneRasterList.problems.length} raster overlay(s) not shown</span
        >
      {/if}
    {/if}
  </div>
  </div>
</section>

<style>
  .ov-switch {
    display: flex;
    gap: 2px;
    padding: 3px;
    font-size: var(--text-2xs);
    pointer-events: auto;
  }
  .ov-switch button {
    display: flex;
    align-items: center;
    height: 22px;
    padding: 0 8px;
    border-radius: var(--radius-md);
    color: var(--muted-foreground);
  }
  .ov-switch button:hover {
    color: var(--foreground);
  }
  .ov-switch button[aria-pressed='true'] {
    background: var(--chosen);
    color: var(--foreground);
  }
  .foot {
    position: absolute;
    inset: auto 8px 8px;
    z-index: 10;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    pointer-events: none;
    transition: opacity var(--motion-press) var(--ease);
  }
  .foot.away {
    opacity: 0.25;
  }
  .foot.away :global(*) {
    pointer-events: none;
  }
  .foot.high {
    top: 8px;
  }
  .row {
    display: flex;
    flex-wrap: wrap-reverse;
    justify-content: space-between;
    gap: 6px;
    width: 100%;
    margin-top: auto;
  }
  .row.middle {
    justify-content: center;
  }
</style>
