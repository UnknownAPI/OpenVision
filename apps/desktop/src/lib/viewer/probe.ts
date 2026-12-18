// The read-only test interface of the image viewers.
//
// The end-to-end scenarios drive the built application with real pointer
// input, but handles and overlays are pixels on a canvas: a scenario
// cannot find a handle in the DOM. Each viewer therefore registers a
// function that describes what it shows right now — viewport, the mapping
// from image to screen, the edited value, its handles in screen
// coordinates, the interaction in progress and whether everything asked
// for has been drawn. A scenario reads that description and then moves the
// mouse like a person would; the viewer's own hit testing, the backend's
// `move_handle` and the ordinary edit path do the rest.
//
// Nothing here can change the application: snapshots are copies, and the
// interface exposes no function that edits, runs or selects. It is only
// installed on `window` when the backend says so (`Backend.testInterface`:
// a debug build started for the end-to-end scenarios).

import type { Shape } from '$lib/bindings/Shape';

/** A handle of the value being edited. */
export interface ProbeHandle {
  id: string;
  name: string;
  /** What dragging it does (`HandleRole`), if the type says. */
  role: string | null;
  /** Position in the image's frame. */
  x: number;
  y: number;
  /** Position in CSS pixels of the window (what mouse input uses). */
  screen: { x: number; y: number };
}

export interface ViewerSnapshot {
  /** Which viewer: stable for the lifetime of the panel. */
  id: string;
  /** The main viewer or the comparison pane. */
  pane: 'primary' | 'compare';
  /**
   * True when the image has arrived and nothing the viewer asked the
   * backend for (an overlay, a moved handle, a finished drag) is
   * outstanding.
   */
  ready: boolean;
  /** True when the image's pixels have been painted on the canvas. */
  drawn: boolean;
  /** Incremented on every repaint of the canvas. */
  paints: number;
  /**
   * How the other pane's image relates to this one (comparison only):
   * `kind` and problem code from the backend, whether views show exactly
   * the same region, whether this pane follows the other, and whether it
   * follows by pixel position only (unrelated images, on request).
   */
  /** `via`: the pose the images are related through; `choices`: the poses the person can choose among. */
  link: { kind: string; problem: string | null; exact: boolean; via: string | null; choices: string[]; following: boolean; pixelGrid: boolean } | null;
  /** The other pane's pointer mapped into this image: window position and image pixels. */
  crosshair: { x: number; y: number; image: number[] } | null;
  /** The displayed image, or null. */
  image: {
    node: string;
    port: string;
    frame: string;
    width: number;
    height: number;
    origin_x: number;
    origin_y: number;
    handle: number;
    /** A pinned image, kept from an earlier run. */
    pinned: boolean;
  } | null;
  /** The coordinate space of `view`: the image's source pixels. */
  raster: { width: number; height: number } | null;
  /** The drawing area in CSS pixels of the window. */
  area: { left: number; top: number; width: number; height: number } | null;
  devicePixelRatio: number;
  /** Canvas backing store in device pixels. */
  canvas: { width: number; height: number } | null;
  /** `area = raster * scale + offset`. */
  view: { scale: number; x: number; y: number };
  /** What a pointer drag currently does; `commit` while a finished drag is applied. */
  mode: 'idle' | 'pan' | 'drag-handle' | 'commit' | 'draw-line' | 'create';
  /** The value edited in the image, or null. */
  editing: {
    label: string;
    /** Error shown for the edit, if any. */
    error: string | null;
    /** The placement it is drawn through (`node.port`), if any. */
    placement: string | null;
    /** The frame of the edited value when it differs from the image's. */
    frame: string | null;
    /** The handle the arrow keys and the numeric fields move, if one is selected. */
    selected: string | null;
  } | null;
  handles: ProbeHandle[];
  overlays: { run: number; edited: number; hiddenFrames: string[]; assistantPointed: number; assistantProposed: number };
  /** What a diagnostic plot points at (ADR 0043): its frame, whether it is drawn over the shown image, its shapes. */
  focus: { frame: string; drawn: boolean; shapes: Shape[] } | null;
  /** Every layer picked (Ctrl or Cmd adds one); `picked` is the first. */
  pickedAll: string[];
  /** The overlay layers drawn, bottom first (`viewer/layers.ts`). */
  layers: {
    key: string;
    selection: boolean;
    locked: boolean;
    style: { color: string; width: number; opacity: number; line?: string; fill?: boolean };
    overlays: number;
    /** A point on its first shape in window coordinates (where a click picks it), if drawn. */
    at: { x: number; y: number } | null;
  }[];
  /** The layer whose overlay was last clicked. */
  picked: string | null;
  /** The instance emphasised and shown in its card (P105), with the overlapping ones of the last click. */
  instance: { key: string; item: number; of: number; facts: { name: string; text: string }[]; choices: { count: number; at: number } | null } | null;
  /** Wheel events the viewer received, and those it zoomed with. */
  wheels: { received: number; applied: number };
  /** The last changes of the view (at most 30), with what made each one. */
  viewLog: { cause: string; scale: number; x: number; y: number; at: number }[];
  /** The overview drawn first (at most `OVERVIEW_DIMENSION` on its longer edge). */
  overview: { width: number; height: number } | null;
  /**
   * Tiles: the level the view needs (null when the overview suffices), the
   * cache's tiles and bytes against its budget, requests outstanding, and
   * failed requests.
   */
  tiles: { level: number | null; cached: number; bytes: number; budget: number; pending: number; errors: number };
  /** The pixel under the pointer; `values` null until its full-resolution tile has arrived. */
  sample: { x: number; y: number; values: number[] | null; channels: number } | null;
  /**
   * Raster overlays (ADR 0033): those drawn, bottom first, with their
   * handles and whether the coloured raster has arrived; those the backend
   * did not store, with why; the value under the pointer (`text` null
   * until it has arrived).
   */
  rasters: {
    drawn: { key: string; kind: string; display: number; values: number; loaded: boolean }[];
    problems: { key: string; problem: string }[];
    sample: { key: string; x: number; y: number; text: string | null } | null;
  };
  /**
   * Temporary measurements (not part of the workflow): their shapes in
   * image pixels, the values the backend measured (text as listed), and
   * the calibration status the panel shows.
   */
  measurements: {
    items: { id: number; shape: unknown; label: string; values: string[] | null; limitation: string | null; error: string | null }[];
    selected: number | null;
    drawing: boolean;
    unit: string | null;
    calibration: string | null;
    canUndo: boolean;
    canRedo: boolean;
  };
  /**
   * Exploratory analysis: the active tool, the segment drawn with the
   * profile tool (source pixels), and summaries of what the backend
   * computed for it and for the visible part.
   */
  analysis: {
    tool: 'navigate' | 'profile' | 'draw' | 'measure';
    line: { from: number[]; to: number[] } | null;
    histogram: { region: { x: number; y: number; width: number; height: number }; pixels: number; channels: { name: string; min: number; max: number; mean: number }[] } | null;
    /** Length in pixels, number of samples, and the first channel's values. */
    profile: { length: number; samples: number; values: number[] } | null;
    error: string | null;
  };
}

const probes = new Map<string, () => ViewerSnapshot>();

/** Registers a viewer; returns the function that removes it again. */
export function registerViewerProbe(id: string, snapshot: () => ViewerSnapshot): () => void {
  probes.set(id, snapshot);
  return () => {
    if (probes.get(id) === snapshot) probes.delete(id);
  };
}

/** Copies of the snapshots of every registered viewer. */
export function viewerSnapshots(): ViewerSnapshot[] {
  return [...probes.values()].map((snapshot) => structuredClone(snapshot()));
}

export interface TestInterface {
  readonly version: 1;
  viewers(): ViewerSnapshot[];
}

export const TEST_INTERFACE = '__openvisionTest';

/** Installs the interface on `target` (the window), once, read-only. */
export function installTestInterface(target: object): void {
  if (Object.prototype.hasOwnProperty.call(target, TEST_INTERFACE)) return;
  const api: TestInterface = Object.freeze({
    version: 1 as const,
    viewers: viewerSnapshots,
  });
  Object.defineProperty(target, TEST_INTERFACE, {
    value: api,
    writable: false,
    configurable: false,
    enumerable: false,
  });
}
