# Image viewer

The desktop's image viewer (`apps/desktop/src/lib/panels/ImageViewer.svelte`,
`src/lib/viewer/`) shows the images of the last run, draws overlays over
them and edits values with handles. The rendering decision is
[ADR 0027](adr/0027-viewer-rendering.md); the transport is described in
[desktop.md](desktop.md#image-transport); overlays and handles in
[ADR 0025](adr/0025-overlays-and-handles.md).

## Status

Implemented and covered by component tests, and run in the built
application on Windows by the end-to-end scenarios named below:

- **Tiled raster.** An overview of at most 1024 pixels, then 512-pixel tiles
  of the visible area at the level of detail the zoom needs, from a bounded
  LRU cache (256 MiB). No request transfers the whole image at full
  resolution unless the image is smaller than a tile.
- **Navigation.** Wheel zooms about the pointer; dragging the background
  pans; double-click or **Fit** fits; **1:1** shows one source pixel per
  device pixel. Keyboard, with the viewer focused (click it): arrows pan
  40 px (Shift: 200 px), `+`/`=` and `-` zoom about the centre, `0` fits,
  `1` shows 100 %, `Esc` cancels a handle drag and restores the value shown
  before it.
- **Drawing values.** While a value is edited in the image (or an input
  without a constant is chosen with *Draw in image*), the draw tool creates
  a new value with the gesture its type declares (`TypeDefinition.creation`):
  a click for a point; a drag for a segment, circle (centre to edge),
  rectangle and rotated rectangle (corner to corner) and the example
  annulus; clicks for a polygon, finished with Enter or a double-click.
  Every preview is the backend's `create_geometry` answer for the points so
  far, drawn through the value's own overlay; a value the type refuses is
  reported, not applied. The finished value is applied as one edit (one
  undo step); `Esc` cancels. Through a placement (a fixture) the value is
  created in the placement's own frame.
- **HiDPI.** The canvas has the device resolution and follows changes of the
  device-pixel ratio (moving the window to another screen, browser zoom).
  The zoom label is relative to device pixels.
- **Pixel readout.** Coordinates in source pixels and the exact source value
  under the pointer (`I` for grey, `R G B A` otherwise), read from level-0
  data; "…" while the tile holding it is being fetched.
- **Handles.** As in M4, plus Escape-to-cancel. Grabbing or clicking a
  handle selects it (drawn ringed); its position is shown in the status
  line as two number fields, and typing a coordinate moves it there. With
  the viewer focused the arrow keys move the selected handle by one image
  pixel (Shift: ten) and `Esc` lets it go; `[` and `]` choose one handle after another, and presses in a row are one change when they rest for 350 ms. With Shift held during a drag a
  handle is constrained by its role (`HandleRole`, see extension-sdk.md):
  axis, proportions or 15° steps; a drawing drag snaps to 0°/45°/90° (a
  rectangle drawn on the diagonal is a square). Typed, nudged and dragged
  positions all go through the same `move_handle` of the backend and are
  applied as one edit each (one undo step). A polygon has a hollow handle
  in the middle of each edge; dragging it inserts a vertex. *Delete* with a
  vertex selected, or *Remove* beside its position, takes it out
  (`Session::remove_handle`).
- **The whole of a value** is taken by its outline and moved, also when it
  has no handle for all of it, such as a polygon (`Session::move_shape`).
  A handle keeps its distance from the pointer: nothing jumps when it is
  taken. Sizes, angles and lengths are said beside the pointer while a
  value is drawn or changed. With *Ctrl* held the pointer holds on to points
  of the results drawn and to the corners and the middle of the picture.
- **Tools** float over the foot of the picture and fade while a value is
  drawn or changed: hand (`V`), draw (`D`), measure (`M`), profile (`P`),
  layers, histogram, and the zoom. The space bar or the middle button moves
  the picture with any tool. Layers, measurements and the histogram open
  beside the picture, or below it when the pane is narrow, and never move
  the picture. `pnpm check:window` drives all of this in a page with test
  answers (`bench/viewer.mjs`), which is not the application.
- **As large as the window** (`F`) shows the same part of the picture,
  larger; going back restores the view when it was not changed meanwhile.
- **Histogram.** The *Histogram* button shows the histogram of every channel
  of the visible part of the image (min, max, mean, σ), recomputed 120 ms
  after the view settles. The backend counts the source pixels
  (`Session::image_histogram`, `ov_session::histogram`), never the display.
- **Intensity profile.** With the *Profile tool* on, dragging over the image
  draws a segment; on release the backend returns the source values along
  it, one sample per pixel of length, nearest pixel, no interpolation
  (`Session::image_profile`). The caption gives the end points in the
  image's frame and the length in pixels. `Esc` clears the segment; the
  segment is cleared when another image is shown.
- **Diagnostic plots.** An output whose type registers a plot (ADR 0043;
  a caliper profile, one per caliper of a find tool) has a *Plot* button
  in the inspector. The generic chart shows the series on a left and a
  right axis with units, the levels, markers told apart by glyph and word
  (▲ accepted, ✕ rejected with the reason, ◇ expected, ○ candidate), a
  legend that shows and hides series, a readout under the pointer and x
  zoom (wheel; double-click resets). When the plot lies along an image,
  the position under the cursor and the selected marker are drawn in the
  viewer over an image of that frame (the caliper's axis, a line across
  its band and, for a marker, a circle and its label).

- **Pinned images.** *Pin* keeps the shown run image after later runs
  (backend `pin_image`: a new handle, no pixel copy, at most 16 images and
  1 GiB); pinned images are listed under *Pinned* in the image list and
  *Unpin* releases them. A pinned image is shown without the current run's
  overlays and cannot be edited over: it belongs to an earlier run.
- **Comparison.** *Compare* shows a second pane beside the viewer with its
  own image choice (by default the latest pinned image). With *Link views*
  on, panes whose images have the same size, frame and origin pan and zoom
  together; images of another geometry keep their own view. Only the main
  pane edits values.

- **Overlay layers.** The eye button of an output in the inspector adds
  that run value as a layer; the *Overlay layers* button of the viewer
  lists the layers top first. Each layer has visibility, colour, line width
  (screen pixels, independent of zoom), line style (solid, dashed,
  dotted), fill (closed shapes, translucent), opacity and an order (raise,
  lower); *hide all* and a global opacity apply to every layer. A layer is
  one line of the list; its style, opacity and group fold out of its name.
  *Alt* and a click on its eye shows it alone until the next click on an eye. A layer can
  belong to a group (any name): a group is shown or hidden as a whole and
  each layer keeps its own visibility. A locked layer is drawn but never
  picked. With more than three layers a filter narrows the list by name or
  group. A click on an overlay picks its layer (and selects its node);
  Ctrl+click (Cmd on macOS) adds or removes a layer from the picked ones.
  The selected node's outputs are drawn on top in the default style unless
  they are a layer. Layers are presentation state of the window
  (`viewer/layers.ts`): they are never saved and never sent to the backend,
  so they cannot change a workflow. `layers.test.ts` (components) and, in
  the built app, `vision-studio.mjs` (grouping, style, lock, multi-pick,
  revision unchanged).
- **Presets.** One choice in the *Preset* line of the layer list sets every
  layer at once: *Everything* (every layer and group drawn, with text),
  *Shapes only* (the same without text), or a preset saved for this workflow
  with *+* (its layers, their visibility and style, the hidden groups, text
  and opacity, e.g. *Inspection*). The line names the preset the overlays look
  like now, *Custom* otherwise; a saved one can be deleted. Saved presets are
  kept with the workflow's place in this window (`openvision.places`,
  `shell/kept.ts`), never in the workflow file or its layout.
  `viewer/presets.test.ts`, `panels/layers.test.ts`; in the built app
  `rasters.mjs`.
- **Styles from the workflow.** A drawing made with `std.draw` (or an
  extension's composite overlay) carries a colour and a label: the colour
  replaces the layer's (checked against the same list the backend
  accepts), the label is drawn next to the first shape, and a line style or
  fill the workflow sets wins over the layer's; the layer's width and
  opacity still apply ([ADR 0028](adr/0028-workflow-drawings.md)).
- **Picking.** A click (a press and release without panning) on an overlay
  picks the topmost layer with a shape within 5 screen pixels: its lines are
  drawn thicker, its row is marked in the layer list, and the node that
  produced it is selected when it is in the graph shown. Only overlays drawn
  over the shown image can be picked.
- **Instances.** A click on an item of a list drawn over the image (a blob, a
  detection, a component: `OutputView.overlay_items`) emphasises it, selects
  its row in the results (`inspectors/ValueView.svelte` for any list, the AI
  result tables) and shows a card with which item of how many it is and its
  values. Where several overlap, a click again at the same place takes the
  next of them, topmost first, and the card says *2 of 3 here*. A row chosen
  in the results is emphasised in the image the same way
  (`viewer/instances.ts`, `panels/instances.test.ts`; in the built app
  `segmentation.mjs`).
- **Calipers.** A rotated rectangle (the search region of a caliper) has a
  handle for its position (centre), its size (corner), its angle (with the
  width, on the middle of the far edge), and one each for its width alone
  (the near edge) and its height alone (the long edge). They snap with Shift
  as every handle does, show the dimensions beside the hand while dragged, and
  a drag is one edit and one undo step (`measurement.mjs`).
- **Overlays of other frames.** A layer's overlays of another frame than the
  image's (a measurement in the part frame) are drawn through the placement
  the run found for that frame (`placements_for`: a fixture, a transform)
  when exactly one fits the image; the backend maps them
  (`place_overlays`) and the status line says "frame part through
  locate.fixture". With none or several the frame is listed as not drawn,
  as before.

The same histograms and profiles are offered to agents as the MCP tools
`image_histogram` and `image_profile` ([mcp.md](mcp.md)).

Not implemented yet (Milestone 5 roadmap rows): minimap, coordinates in
frames other than the image's, display look-up tables and contrast,
more than two panes; for layers: grouping, locking, purposes (debug,
diagnostic, operator …), filters, styles that come from the
workflow, a choice among several fitting placements for run overlays.

## Coordinates

`view = { scale, x, y }` maps *source* pixels to CSS pixels of the viewer:
`screen = source · scale + (x, y)`. The overview and every tile are drawn
into source coordinates, whatever their own resolution. The canvas backing
store is `width · devicePixelRatio` device pixels and the context is scaled
by the ratio. Zoom percentage = `scale · devicePixelRatio · 100`. Smoothing
is enabled only when the view shrinks the image (`scale · ratio < 1`), so
magnified pixels stay square.

## Linked views

How two panes follow each other is decided by the backend
(`relate_images`, ADR 0032), not by comparing sizes. Images of one
acquisition (a crop, resize, rotation, threshold, calibrated copy) relate
through the acquisition's pixels; different acquisitions only through a
shared named frame (each placed in a part's frame through its fixture with
`std.image.map_frame`). A pane publishes the image point at the centre of
its view and its zoom; the other maps the point through `a_to_b` and
divides the zoom by the relation's scale, so both show the same place at
the same **spatial scale** (a half-resolution image is shown twice as
magnified). The pointer in one pane is a dashed cyan crosshair in the other,
mapped exactly. Views are never rotated: a turned image is shown turned and
the comparison pane says "approximate" with the reason. Unrelated images
are not linked; the pane names the code (`images-not-registered`,
`no-frame-relationship`) and offers *Align by pixel*, which compares by
pixel position and says "not registered".

Images of different acquisitions and frames also relate through a pose
of the last run that places one frame in the other and was found in the
image it maps into: a pattern match places the model's template over the
searched image (kind `placed`, "Linked (through find.matches[0])"). Poses
that agree (the best match, the first of the list, the fixture made from
it) are one; when they disagree (two matches), the panes stay unlinked
(`ambiguous-placement`) and the status line offers *Relate the images
through* with each candidate; the choice is shared by both panes
(`AppModel.linkThrough`) and dropped when the run no longer has it. A
pose found in another acquisition is never used (`stale-fixture`). A pose
with no source (a configured transform) applies to every image of its
frame, as for overlays.

## Raster overlays

A layer's raster overlays (ADR 0033: masks, class labels, fields) are drawn
below its shapes. The backend stores each raster's values and its coloured
RGBA raster with the run and sends handles only; the viewer fetches the
coloured raster like an image (`fetchPreview`, at most 2048 pixels on its
longer edge) and places it with `viewer/rasters.ts`: preview pixels to
raster pixels, `to_frame` into the frame, the shown image's `to_frame`
inverse to its pixels, then the view. A mask at half resolution, of a crop
or moved into a fixture's frame therefore lines up without resampling.
Masks and class labels are drawn without smoothing (no class is invented);
fields are smoothed only if the workflow asked for bilinear. The layer's
visibility and opacity (and the opacity of all overlays) apply; the colours
are the workflow's colour map and are not changed in the viewer. Under the
pointer, the topmost raster's exact value is read from its `values` handle
(`sample_values`) and shown in the status line: a class name for a palette,
inside/outside for a mask, the number for a field, "no value" for NaN. A
raster the backend did not store (`raster-overlay-limit`) is counted in the
status line with the reason, never dropped silently. The bitmaps are
released with the run.

## Measurements

The measure tool (ruler button) makes temporary measurements of the image
shown: distance and angle (a dragged segment), circle (centre, then
radius), rectangle (two corners) and polygon (clicked points; Enter or a
double click ends it). They are not part of the workflow, are never saved
and are not workflow outputs; the panel says so. Each pane keeps the
measurements of each image output (`node.port`) while the session runs,
so they stay on that image when the workflow runs again and are measured
again on the new pixels.

- **Interaction:** a press on an outline selects a measurement and drags it;
  the selected one shows handles (end points, corners, vertices, the
  radius) that resize it. Delete removes it, Esc cancels a shape being
  drawn or deselects, Ctrl+Z / Ctrl+Y undo and redo (200 steps per image,
  `MeasureHistory`). A measurement can carry a note, drawn beside it.
- **Values:** every measurement goes to the backend's `measure_image`, the
  same service as the MCP tool, never computed in the viewer: segment
  length and angle (counter-clockwise from +x as the image is read),
  circle radius, diameter, circumference and area, rectangle width,
  height and area, polygon area and perimeter. Pixels are always given;
  physical values only where the image's calibration query
  (`image_calibration`, ADR 0032) allows them, in the unit chosen in the
  panel (the calibration's own by default). Without a calibration, with
  an invalid one, in a frame the calibration does not belong to, or
  through a mapping that does not keep distances (shear, non-uniform
  scale for areas), the value is in pixels and the limitation the backend
  names is shown under it. There is no global px/mm factor.
- **Drawing:** dashed magenta, the selected one yellow, labelled with its
  number, note and main value (length, diameter or area).

The controller is `viewer/measure-tool.svelte.ts`; the shapes, hit
testing and history are `viewer/measure.ts`. Both have unit tests
(`measure.test.ts`); `e2e/rasters.mjs` drags a segment on the desktop,
reads its value and limitation and undoes and redoes it.

## Raster

`viewer/raster.ts`:

- `levelFor(deviceScale)`: the deepest level whose output pixels are no
  smaller than a device pixel (`floor(log2(1 / deviceScale))`, 0 when
  magnified, at most 12).
- `visibleSource(view, size, source)`: the source rectangle in view.
- `tilesCovering(level, rect, source)`: tiles of `512 · 2^level` source
  pixels (512 output pixels) aligned on that grid, clipped at the image edge.
- `TileCache`: LRU by bytes (each tile's drawn RGBA surface plus its source
  bytes: 1.25 MiB for a grey 512 × 512 tile), `retain(handles)` drops tiles
  of images no longer shown.

The viewer asks for tiles only when the overview is too coarse for the
view, 30 ms after the view last moved, at most four requests in flight, and
paints coarse to fine so that a tile still loading leaves the coarser image
visible. A response for an image that is no longer shown is dropped.

## Test interface

Debug builds started with `OV_E2E_DEVTOOLS_PORT` (the end-to-end scenarios)
install `window.__openvisionTest`, a frozen object with `version: 1` and
`viewers()`, which returns copies of each viewer's state: readiness
(`ready`: image loaded, nothing pending; `drawn`: pixels painted), the view
transform, device-pixel ratio, canvas size, interaction mode (`idle`, `pan`,
`drag-handle`, `commit`, `draw-line`, `create`), the analysis (tool, drawn segment,
histogram and profile summaries), the value being edited and its handles with their
image and screen positions, the overlays drawn and the frames left out, what
a diagnostic plot points at (`focus`: frame, drawn or not, shapes), the
overview and tile cache state and the last pixel sample. It changes nothing:
the scenarios still move the mouse and press keys through the web view's
debugging protocol, and read results from the saved workflow file and from
canvas pixels. Release builds and builds started without the variable do not
have it (`test_interface` command, `probe.test.ts`).

## Verification

- Component tests (vitest): `raster.test.ts` (levels, visibility, tiles,
  cache eviction, exact pixel reads), `probe.test.ts` (test interface,
  snapshots, drag mode, ratio change), `spatial.test.ts`, `overlays.test.ts`.
- Backend: `ov-session` region encoding tests and the shell's
  `a_region_is_served_at_full_resolution_in_its_own_channels`.
- End-to-end on Windows CI ([testing.md](testing.md#end-to-end-test-of-the-application)):
  `roi-editing.mjs` drags handles of a rectangle, a rotated rectangle, a
  circle and a variable, draws a new circle with the draw tool, with undo/redo, after wheel zoom and pan and at a
  device-pixel ratio of 2; `spatial.mjs` drags a region placed by a fixture;
  `foreground-ratio.mjs` reads pixels and zooms; `large-image.mjs` shows a
  6000 × 4000 image from an overview and tiles, reads exact values at 100 %,
  and compares the histogram and a profile drawn with the mouse with the
  image's known pixel values.
- Component tests: `analysis.test.ts` (histogram of the visible part,
  profile tool, refusals), `compare.test.ts` (pin, a second run, show and
  unpin a pinned image; a comparison pane linked and unlinked).
- Measurements: [benchmark-results.md](benchmark-results.md#milestone-5-image-viewer).

### Looking at it yourself

The end-to-end scenarios save screenshots next to their logs, uploaded by CI
as the `e2e-screenshots` artifact. Automated checks read canvas pixels; they
do not replace a person looking. To review by eye: build a debug binary
(`pnpm tauri build --debug --no-bundle`), open
`apps/desktop/e2e/workflows/roi_editing.ovflow.json`, run it, choose
`load.image`, press **Edit in image** on `box.region` in the inspector and
drag its handles at several zoom levels; then open a large image (for
example a 6000 × 4000 PGM) and zoom from **Fit** to **1:1** while watching
for blank tiles and seams.
