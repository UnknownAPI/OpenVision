# ADR 0033: Raster overlays

Status: accepted (Milestone 5, criterion 17)

## Context

Overlays were vector shapes only (ADR 0025, 0028). Inspections also
produce images of values that people need to see over the image they came
from: a segmentation mask, class labels, an anomaly or confidence field, a
distance map. Criterion 17 asks for programmable raster overlays with
explicit semantics (identity, frame, mapping, colour mapping, value range,
invalid values, interpolation, opacity, lifetime), binary transport only,
bounded retention, colour maps chosen by the workflow, the value at the
pointer, vector and raster layers drawn together, an explicit and
deterministic way to render overlays into an image, an extension
contribution, and access for programs and agents without full-resolution
JSON.

## Alternatives

1. **A raster as an ordinary image output, coloured by the viewer.** No
   semantics: the viewer cannot tell a mask from labels from a field, so it
   cannot choose interpolation or a colour map, and a workflow cannot say
   how its result should look.
2. **Rasters coloured by the node that made them** (an RGBA image as the
   overlay). Loses the values: the pointer cannot read the anomaly score,
   and re-colouring needs a rerun.
3. **Pixels in the overlay JSON** (base64). Breaks invariant 6 and does not
   scale.
4. **A raster primitive in `Overlay` that keeps the values and the colour
   map apart, with pixels held in memory only and stored by the host under
   handles** (chosen).

## Decision

- **`ov-core`** (`raster.rs`): `RasterOverlay` — the values as an `Image`
  (in memory only, `#[serde(skip)]`), `kind` (`mask`, `categories`,
  `field`), size, format, `to_frame` (raster pixels to the overlay's frame,
  from the image's spatial metadata), `source` (acquisition identity),
  `color_map`, `range`, `opacity`, `interpolation`, and the handles
  `values`/`display` filled in by a host. `Overlay.rasters` holds them,
  drawn below the overlay's shapes. `ColorMap` is `single` (binary),
  `palette` (classes with names; unlisted values in `other` or
  transparent), or `gradient` (named stops: `gray`, `heat` sequential,
  `diverging`, or any stops an extension defines). Invalid values (NaN) are
  transparent. Masks and categories are never interpolated: bilinear is a
  `problem()`, so no class value can be invented. `colorize()` is the one
  colouring function, deterministic, used by hosts and the renderer alike.
- **Placement**: a raster is placed by its own pixel mapping, so a mask at
  half resolution or of a crop lines up with the full image.
  `Placement::place` maps rasters with shapes (only `to_frame` changes; the
  pixels stay). `OverlayStyle.opacity` sets the opacity of rasters and fills.
- **Composed overlays**: `OverlayDefinition::composed` returns a
  `Composition` (parts, style, an optional placement, which kinds to keep).
  Transform Overlay and Filter Overlays are drawings built on it; nothing in
  core knows a drawing type.
- **Resolving overlays during a run**: the registry's overlay definitions
  are snapshotted into an `OverlayResolver` that the compiled plan carries
  and the executor hands to nodes (`ExecContext::overlays_of`). The engine
  still knows no node or type; a node can draw any value as a frontend
  would, which *Render Overlays into Image* needs.
- **Rendering** (`render.rs`): `render_overlays(image, overlays, colour)`
  returns a new RGB image of the same size and pixel mapping. Rasters are
  sampled through `image.to_frame ∘ raster.to_frame⁻¹` (nearest, or
  bilinear for fields), shapes are drawn one pixel wide, dashed and dotted
  as styled, closed shapes filled translucent. What cannot be rendered is
  listed in `omitted`, never dropped: text (labels, axis names: there is no
  text renderer), an overlay in another frame, a raster of another
  acquisition in the default frame. The node fails with
  `overlay-not-renderable` unless the only omissions are text and *Omit
  text* is on.
- **Transport, ownership and lifetime** (`ov-session`): when a run (or a
  debugger pause) is presented, each raster's values and its coloured RGBA
  raster are stored with the run's images and the overlay carries their
  handles. They are released with the run (or the next pause), exactly like
  the run's images: a stale handle is refused (`stale-image`), never
  answered with pixels of another run. Pinning works on them as on any
  image. Retention is bounded per run: at most `MAX_RASTER_OVERLAYS` (32)
  rasters and `MAX_RASTER_BYTES` (256 MiB); beyond that, a raster is listed
  with `problem: "raster-overlay-limit: …"` and no handles. Loop and
  sample results only become overlays when their values are kept in the
  report, which `Host::record` bounds already.
- **Values at the pointer**: `Session::sample_values(handle, x, y)` (Tauri
  `sample_values`, MCP `sample_values`) returns the exact value per channel
  (NaN as no value; null in MCP JSON).
- **Standard library**: `std.color_map.make`, `std.draw.mask`,
  `std.draw.heatmap`, `std.draw.raster`, `std.draw.opacity`,
  `std.draw.transform`, `std.draw.filter`, `std.draw.render`; Set Overlay
  Style is the existing `std.draw`, Merge Overlays the existing
  `std.draw.merge`. Errors: `invalid-raster-overlay`,
  `overlay-not-renderable`.
- **Example extension**: `example.contrast_map` is a type of the extension
  drawn as a field raster through a colour map the extension defines
  (`example.ice`); `example.count_drawn` uses `ExecContext::overlays_of`.
- **Agents**: the run summary lists every raster's description (kind, size,
  mapping, colour map, range, opacity, handles, problem), never its pixels;
  `get_image` gives a bounded preview of the values or the coloured raster,
  `sample_values` the value at a point, `relate_images` how the raster's
  grid relates to an image.

## Consequences

- A frontend draws a raster by fetching the `display` handle as it fetches
  any image and placing it with `to_frame`; it reads values through
  `values`. Re-colouring a raster in the editor without a rerun is not
  offered yet: the colour map is the workflow's.
- `OverlayStyle` lost `Eq` (opacity is a float).
- A run with many large rasters holds them twice (values and colours) until
  the next run; the byte bound caps this.

## Open questions

- A text renderer for headless rendering (fonts, licences).
- Re-colouring and value-range changes in the viewer without a rerun.
- Rasters in more than one channel (vector fields, RGB masks).
