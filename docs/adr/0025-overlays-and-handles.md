# ADR 0025 — Overlays and handles

Status: accepted (milestone 4, increment M4.V).

## Context

Spatial values are only useful in a vision tool when they can be seen on
the image they refer to and changed there: an ROI is placed by dragging it
over the part, a fixture is checked by looking at its axes. Criteria
(roadmap M4 rows 29–36): rectangles, rotated rectangles and circles are
edited interactively with undo and redo; overlays stay separate from
pixels and are drawn in the right frame; frames and fixtures can be
inspected; images and spatial results of nested runs can be inspected.

Invariants constrain the design: the frontend has no per-type code and
keeps no workflow model (CLAUDE.md, invariants 2–3); every operation exists
headless first (invariant 10); images never pass through JSON (6).

## Alternatives

**Who knows how a value looks**

1. *The type's extension, through `Registrar::register_overlay`* (chosen):
   a draw function from a value to primitives in the value's frame and,
   optionally, a move function for handles. The frontend draws primitives
   and knows no type. An extension's ROI is drawn and edited like the
   standard ones.
2. *Frontend renderers per type* (like the editors of `ValueField`):
   breaks "no per-node-type frontend code" for every new spatial type, and
   AI agents and the CLI would not know what a value looks like.
3. *Burning overlays into a rendered image:* mixes results with pixels,
   loses frames and cannot be edited.

**What a drag changes**

1. *The backend computes the moved value; the frontend applies it with the
   existing `SetBinding` command* (chosen): a drag is one revision and one
   undo step, validated by the type's invariants like any constant; no new
   edit command exists only for the viewer.
2. *A new `MoveHandle` edit command:* would duplicate `SetBinding` and give
   patches an operation of their own for a UI gesture.
3. *The frontend moving numbers itself:* per-type logic in the frontend.

**Values inside subgraph runs**

`TraceOptions::keep_nested_values` keeps the output values of nested nodes
in `NodeReport::values` (never serialized), only for runs the report keeps,
so their number is bounded by the trace bounds. The session moves them out
into `RunView::nested_outputs`, keyed by the path through
`NodeReport::nested` (`call/0/load`), and gives images handles there as for
top-level values. The alternative, an observer call per nested node,
would need the observer inside node execution, which structured
operations do not have.

## Decision

- `ov-core`: `Shape` (point, polyline, circle, line, axes, label),
  `Handle`, `Overlay { frame, shapes, handles }`, `OverlayDefinition`
  (draw, optional move) registered by the extension that owns the type, at
  most one per type, contained with `catch_unwind`. `TypeDefinition.overlay`
  says `drawn` or `editable` in the catalog. `Registry::overlays_of`
  descends into lists, optionals and structures without an overlay of
  their own (at most 1000 overlays); `Registry::move_handle` checks the
  result against the type's shape and invariants.
- `ov-std`: overlays for points, segments, lines, circles, rectangles,
  rotated rectangles, polygons, regions, transforms and fixtures (axes of
  the `from` frame drawn in the `to` frame). Handles for points, segments,
  circles (`center`, `radius`), rectangles (`center`, `corner`), rotated
  rectangles (plus `rotate`) and polygons (`v0`…).
- `ov-session`: `OutputView.overlays` for every run value,
  `RunView.nested_outputs`, `Session::literal_overlays` and
  `Session::move_handle`, which change nothing.
- Desktop: the viewer draws overlays in screen space over images of the
  same frame (through the image's pixel origin and preview scale) and says
  which frames it left out; the inspector toggles overlays of outputs and
  starts handle editing of constants whose type is `editable`; a drag asks
  the backend for each position and sends one `set_binding` at the end.

## Consequences

- Overlays are derived data like value summaries; nothing about them is
  stored in workflow files.
- A value in another frame is not drawn over an image unless a placement
  of the last run maps its frame to the image's (addendum below); what is
  measured is still placed by the workflow (`std.transform.apply_*`,
  `std.roi.place`).
- A drag of a constant typed as a whole shape works; a shape built from
  fields (`std.circle.make`) is edited through its point input.
- Rotated rectangles moved by the `rotate` handle get their angle in
  degrees, whatever unit they had.
- Every drag step is a backend round trip; fine locally, and the viewer
  keeps at most one request in flight.

## Addendum: editing through a placement (M4 closure)

A region is usually defined in the part frame and placed by a fixture the
run finds. Drawing it only over images of the part frame made it
uneditable in practice, and converting it to an image constant would lose
what it means. So a type can declare its values *poses*:
`OverlayDefinition::with_placement(f)` returns a `Placement { from, to, x,
y, angle, scale, source }` — a similarity taking `from` into `to`, with the
acquisition it was found in. It is part of the overlay registration so it
inherits its rules: only the type's own extension registers it, at most one
per type, contained with `catch_unwind`, listed in the catalog
(`TypeDefinition.placement`). std registers it for `std.transform2d` and
`std.fixture`, the example extension for `example.shift`.

The session puts the placement of every run value on its `OutputView`, and
`placements_for(image, frame)` lists the run's poses from `frame` to the
image's frame (a fixture of another acquisition is listed with
`stale-fixture`, not left out, so the editor can say why it is not used).
`literal_overlays` and `move_handle` take an optional placement: the value
is drawn in the `to` frame, and a dragged point is mapped back into `from`
before the type's own move function sees it. The constant never leaves its
frame or type, and a drag is still one edit. Because a placement is a
similarity, every shape keeps its kind when drawn and every edit is made in
the original frame, so no edit needs a geometry class the type does not
have; a placement that is not invertible (scale ≤ 0, not finite) is refused
when it is worked out. A shape of another frame than the placement's
`from` is `frame-mismatch` (`SessionError::Placement`, kind `placement`).

The desktop asks for the placements of the edited constant's frame over
the shown image, uses the only usable one or lets the person choose among
several, and shows the transform it uses in the status line.

Rejected: a separate `register_placement` (a second registration with the
same ownership rules); doing the mapping in the frontend (the engine owns
spatial semantics, and agents need the same operation headless); finding
placements by node type (no type ids in the session).

## Open questions

- Overlays of workflow inputs. (Handles of variables' values were added
  in M4.7: the Variables panel starts editing, a drag ends in one
  `set_variable`.)
- Styles (colour by validity, labels with measurements) as part of
  `Overlay`.

## Amendment (M5): handle roles

A handle may say what dragging it does (`HandleRole`: move, resize,
rotate, vertex, insert). Frontends derive modifier constraints from the
role alone (axis lock, kept proportions, angle steps) and never from the
type, so every type, including an extension's, gets the same behaviour.
A constraint changes only the point given to the type's move function;
the value is still computed and checked by the registry. Alternatives
considered: constraint functions registered per type (more power, but a
second code path per type and nothing a frontend could explain), and
constraints in the frontend per type id (violates invariant 3). Inserting
a polygon vertex is a handle like the others (`e<i>`), so it needs no new
operation; removing a vertex has no handle form and is still open.
