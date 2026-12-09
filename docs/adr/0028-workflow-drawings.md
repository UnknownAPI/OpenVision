# ADR 0028: Drawings made in workflows

Status: accepted (Milestone 5)

## Context

Overlays came only from a value's type (ADR 0025): a circle is drawn as a
circle, always in the viewer's colour. An inspection wants to say how its
results look — the measured circle green when the part passed and red when
it failed, with the measured diameter next to it — and to publish that as an
output, without frontend code per workflow or per type. The specification
asks for overlay construction nodes with generic contracts, conditional
styling through the expression language, and extension-defined
visualisations.

## Alternatives

1. **A style per frontend layer only** (M5 layer manager). Presentation,
   not semantics: a workflow cannot say "red when it failed".
2. **One node per primitive** (draw circle, draw rectangle, …) building a
   shape list. Duplicates every type's overlay, and an extension's types
   would need their own draw nodes.
3. **Nodes that compute overlays** in the workflow. Nodes cannot reach the
   registry's overlay functions (`ExecContext` has no registry), and
   overlays are not values.
4. **A composite overlay kind in the SDK** (chosen): a type declares
   *which values* it is drawn as and *with which style*; the registry draws
   those values through their own overlays and applies the style.

## Decision

- `ov-core`: `Overlay` gains an optional `style: OverlayStyle { color,
  label }`, omitted when absent (run views stay as they were).
  `OverlayDefinition::composite(ty, parts)` registers a type drawn as other
  values; `Registry::overlays_of` resolves composites recursively (bounded
  by `MAX_OVERLAYS` and the type depth), applies `OverlayStyle::over` (the
  outer style wins field by field) and drops handles: a drawing is not
  edited through its parts. Nothing in core knows a drawing type.
- `ov-std`: `std.drawing`, an opaque value holding parts and a style;
  `std.draw` (generic in the value drawn; colour and label inputs, so an
  expression gives conditional styling) and `std.draw.merge`. Colours are
  checked (`#rgb`, `#rrggbb`, twelve names): a wrong one is an invalid input.
- Frontends draw a workflow's colour in place of their layer's, after
  checking it again; layer width and opacity still apply. Labels are drawn
  next to the first shape.
- The example extension proves the SDK path with `example.ring_check`.

## Consequences

- Drawings are published and inspected like any value; MCP and the CLI see
  them as overlays in run views with a style.
- Overlays stay data: nothing renders into pixels.
- A drawing of a value in another frame is drawn through a placement like
  any overlay (layers of other frames, row 15).

## Amendment (M5): line, fill, text and dimensions

`OverlayStyle` gained `line` (`LineStyle`: solid, dashed, dotted) and
`fill`, set by the `line` and `fill` inputs of every Draw node and merged
like colour and label (an outer drawing's wins). Text and dimension lines
are nodes (`std.draw.text`, `std.draw.dimension`) that make a
`std.sketch`: shapes in a frame, drawn as they are and held by a drawing,
so they are styled and published like any drawing. The example extension
dashes a failed ring. Frontends treat a style the workflow sets as winning
over a layer's.

## Open questions

- Opacity and visibility as workflow style fields.
- Mask and heatmap primitives (raster overlays); transforming, filtering
  and rendering overlays into an image.
- Whether `std.drawing` should become a structured type that can be
  written as a constant.
