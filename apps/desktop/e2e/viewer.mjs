// Helpers for end-to-end scenarios that work in the image viewer.
//
// They read the application's read-only test interface
// (`window.__openvisionTest`, `src/lib/viewer/probe.ts`) to learn where
// things are drawn, and then act only through real mouse and keyboard
// input (`cdp.mjs`): the viewer's own hit testing, the backend's
// `move_handle` and the ordinary edit path do the work.

const VIEWER = `(window.__openvisionTest?.viewers() ?? []).find((v) => v.image) ?? null`;

export function viewerTools(page) {
  /** The snapshot of the image viewer, or null. */
  const snapshot = () => page.evaluate(VIEWER);

  /**
   * Waits until the viewer has drawn its image, nothing it asked the
   * backend for is outstanding, and `condition` (an expression over `v`,
   * the snapshot) holds; returns that snapshot.
   */
  async function settled(description, condition = 'true', waitMs = 20_000) {
    try {
      await page.waitFor(`(() => { const v = ${VIEWER}; return !!(v && v.ready && v.drawn && (${condition})); })()`, description, waitMs);
    } catch (error) {
      // Say what the viewer was doing instead.
      const v = await snapshot().catch(() => null);
      const state = v && {
        ready: v.ready,
        drawn: v.drawn,
        mode: v.mode,
        devicePixelRatio: v.devicePixelRatio,
        canvas: v.canvas,
        area: v.area,
        view: v.view,
        tiles: v.tiles,
        editing: v.editing,
        handles: v.handles.length,
        analysis: v.analysis && { tool: v.analysis.tool, error: v.analysis.error },
      };
      const page_ = await page.evaluate('({ devicePixelRatio: window.devicePixelRatio, inner: [innerWidth, innerHeight] })').catch(() => null);
      error.message += `\nviewer: ${JSON.stringify(state)}\npage: ${JSON.stringify(page_)}`;
      throw error;
    }
    return snapshot();
  }

  /** Window position of a point of the image's frame, as the viewer maps it. */
  function toScreen(v, x, y) {
    const sx = v.image.width > 0 ? v.raster.width / v.image.width : 1;
    const sy = v.image.height > 0 ? v.raster.height / v.image.height : 1;
    return {
      x: v.area.left + v.view.x + (x - v.image.origin_x) * sx * v.view.scale,
      y: v.area.top + v.view.y + (y - v.image.origin_y) * sy * v.view.scale,
    };
  }

  /** The point of the image's frame under a window position. */
  function toImage(v, px, py) {
    const sx = v.raster.width > 0 ? v.image.width / v.raster.width : 1;
    const sy = v.raster.height > 0 ? v.image.height / v.raster.height : 1;
    return {
      x: ((px - v.area.left - v.view.x) / v.view.scale) * sx + v.image.origin_x,
      y: ((py - v.area.top - v.view.y) / v.view.scale) * sy + v.image.origin_y,
    };
  }

  /** How far one screen pixel reaches in the image's frame. */
  const pixel = (v) => (v.image.width > 0 ? v.image.width / v.raster.width : 1) / v.view.scale;

  function handle(v, id) {
    const found = v.handles.find((h) => h.id === id);
    if (!found) throw new Error(`no handle ${id}; the viewer shows ${v.handles.map((h) => h.id).join(', ') || 'none'}`);
    return found;
  }

  /** An expression that holds when handle `id` is within `tolerance` of (x, y). */
  const handleAt = (id, x, y, tolerance) =>
    `(() => { const h = v.handles.find((h) => h.id === ${JSON.stringify(id)}); return !!h && Math.abs(h.x - ${x}) <= ${tolerance} && Math.abs(h.y - ${y}) <= ${tolerance}; })()`;

  /**
   * Drags handle `id` with the mouse to the point (x, y) of the image's
   * frame and waits until the viewer shows it there. Returns the snapshot.
   */
  async function dragHandle(id, x, y, description) {
    const before = await settled(`handle ${id} to be shown`, `v.handles.some((h) => h.id === ${JSON.stringify(id)})`);
    const from = handle(before, id).screen;
    const to = toScreen(before, x, y);
    await page.drag(from, to, 12);
    // A tolerance of two screen pixels: mouse input is rounded to pixels.
    return settled(description ?? `handle ${id} at (${x}, ${y})`, handleAt(id, x, y, 2 * pixel(before)));
  }

  /** The RGBA value the viewer's canvas shows at a window position. */
  function canvasPixel(px, py) {
    return page.evaluate(`(() => {
      const canvas = document.querySelector('[data-testid="image-viewer"] canvas');
      const box = canvas.getBoundingClientRect();
      const ratio = canvas.width / box.width;
      const data = canvas.getContext('2d').getImageData(Math.floor((${px} - box.left) * ratio), Math.floor((${py} - box.top) * ratio), 1, 1).data;
      return [data[0], data[1], data[2], data[3]];
    })()`);
  }

  /** Whether the edit colour (#facc15) is drawn at a window position. */
  async function editColourAt(point) {
    const [r, g, b] = await canvasPixel(point.x, point.y);
    return Math.abs(r - 0xfa) <= 12 && Math.abs(g - 0xcc) <= 12 && Math.abs(b - 0x15) <= 12;
  }

  return {
    snapshot,
    settled,
    toScreen,
    toImage,
    pixel,
    handle,
    handleAt,
    dragHandle,
    canvasPixel,
    editColourAt,
  };
}

/** Whether `actual` is within `tolerance` of `expected`. */
export const near = (actual, expected, tolerance) => typeof actual === 'number' && Math.abs(actual - expected) <= tolerance;
