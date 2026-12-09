# ADR 0027 — Image viewer rendering: Canvas 2D over a tiled, multi-level raster

Status: accepted (2026-12-09)

## Context

Milestone 5 asks the image viewer to show images far larger than the screen
(industrial cameras give 5–150 megapixels), to zoom from a whole-image view to
single pixels, to stay sharp on HiDPI screens, to read exact pixel values, and
to draw overlays of many primitives (up to 10 000 per image in the M5
performance criteria) together with editable handles.

Until now (ADR 0011) the viewer fetched one preview of at most 4096 pixels on
the longer edge, as RGBA. That limit loses detail on any image larger than
4096 pixels and makes the first transfer of a large image expensive: 47–64 MiB
and 40–70 ms of encoding alone for 12–67 megapixel images (`viewer_bench`, see
[benchmark-results.md](../benchmark-results.md#milestone-5-image-viewer)).

## Alternatives

Drawing technology:

1. **Canvas 2D** (what the viewer uses). Available in every web view Tauri
   targets (WebView2, WKWebView, WebKitGTK), hardware-accelerated in all of
   them, with exact pixel readback (`getImageData`) that the end-to-end
   scenarios use to check what is drawn. `drawImage` of a bitmap with a
   transform is the whole raster path; overlays are paths.
2. **WebGL 2.** Faster for very many primitives and for per-pixel display
   operations (look-up tables, false colour, contrast stretching on the GPU).
   Costs: a shader and buffer layer to maintain, context loss to handle,
   readback that differs between drivers, text and hit-testing done by us.
3. **WebGPU.** Not available in every target web view at the time of writing
   (WebKitGTK, older WebView2 runtimes); rejected for now.
4. **SVG / DOM.** Accessible and easy to hit-test, but one DOM node per
   primitive does not scale to 10 000 primitives redrawn on every pan, and it
   cannot draw the raster at the pixel level. Rejected for the image and its
   overlays; it stays fine for chrome (toolbars, readouts).

What to send for large images:

1. One preview capped at some size (ADR 0011). Loses detail beyond the cap.
2. The full image once, then draw from it. Up to 192 MiB for an 8192² RGB
   image, all of it copied into the web view before the first frame.
3. **An overview plus tiles at levels of detail**, fetched on demand for what
   is visible (what the viewer does).

## Decision

Canvas 2D, with a tiled raster:

- The backend serves *regions* through the same binary scheme
  (`ovimage://localhost/<handle>?x=&y=&w=&h=&level=`, `encode_region`,
  `OVRG` header of 48 bytes). Level L averages 2^L × 2^L source pixels
  (rounded mean); level 0 is the exact source bytes. Grey images cross in one
  channel and RGB in three, not RGBA. A region is limited to 4096² output
  pixels and level 12.
- The viewer first fetches an overview of at most 1024 pixels on the longer
  edge (`encode_preview`, ≤ 4 MiB, ~2 ms), drawn scaled to the source size.
- Where the view needs more detail than the overview has, it fetches
  512 × 512-output-pixel tiles of the level whose output pixels are no smaller
  than a device pixel (`levelFor`), only for the visible area, at most four
  at a time, debounced by 30 ms while the view moves. Finer tiles are drawn
  over coarser ones, so the image is never blank while tiles arrive.
- Tiles live in an LRU cache with a byte budget (256 MiB by default,
  counting each tile's RGBA surface and its source bytes)
  and are dropped for images that are no longer shown.
- The pixel readout reads exact values from level-0 tiles (fetching the one
  under the pointer if needed), never from a reduced level.
- Zoom is expressed against device pixels: 100 % shows one source pixel per
  device pixel, whatever the device-pixel ratio; the canvas backing store has
  the device resolution and follows changes of the ratio.
- Overlays and handles stay Canvas 2D paths in the same transform.

WebGL is deferred, not rejected: it is the step to take when a measured case
(overlay counts, display look-up tables on large tiles) shows Canvas 2D too
slow. The raster layer (`viewer/raster.ts`) keeps tiles as plain RGBA, so a
WebGL renderer could upload the same tiles as textures.

## Consequences

- No full-resolution transfer of a whole image; the first frame of any image
  costs at most a 1024-pixel overview. Zooming in fetches 256 KiB (grey) or
  768 KiB (RGB) per level-0 tile.
- The viewer's memory is bounded by the cache budget plus one overview per
  shown image, independent of image size.
- Display is level-averaged at zoom levels below 100 %, not subsampled, so
  thin features do not flicker in and out as the view zooms.
- A region request is one HTTP-like request per tile; many small requests at
  once are bounded by the four-request limit.
- Pixel values shown are source values, so 16-bit and float images (when the
  engine has them) need their own region encoding; today the engine's image
  formats are 8-bit grey and RGB.

## Open questions

- A minimap, display look-up tables and contrast adjustment (M5 criteria).
- Whether to keep tiles of an image across runs when the image is unchanged
  (needs a content identity for images; handles are per run).
- WebGL for overlay counts beyond what Canvas 2D sustains: to be measured.
