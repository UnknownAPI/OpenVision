# ADR 0022 — Coordinate frames and transforms

Status: accepted (milestone 4, increment M4.2).

## Context

M4.1 gave geometry plain float coordinates "in the units of the coordinate
system". Before fixtures and regions of interest can exist, a value must say
**which** coordinate system it is in, and the platform must convert between
systems without ambiguity about direction — the classic source of spatial
bugs is applying a transform the wrong way round or to coordinates of the
wrong frame. Criteria: frame identity where required, validated frame
relationships, nested frames, unambiguous direction, composition,
inversion, structured errors (roadmap M4 rows 11–17).

Constraints: no spatial type in `ov-core`/`ov-engine`; spatial values are
ordinary values (literals, lists, subgraphs, patches); failures have stable
codes; M4.1 workflows keep working.

## Alternatives

**Where the frame lives**

1. *A `frame` field on every point and vector* (chosen). Composite shapes
   are in the frame of their points; an invariant requires them to agree.
   Literals stay short because the field defaults to `image`.
2. *A `frame` field on each top-level shape and none on points.* Points
   inside a segment would carry no frame, but a free point needs one, so
   `std.point2d` would need two variants.
3. *A generic wrapper `framed<T>`.* Struct types cannot have parameters in
   the current type system, and every node would have to unwrap.
4. *Frames as types* (`point<part>`): checked at compile time, but frames
   are found at run time (a located part), so the type system would need
   dependent types.

Frames are therefore **checked at run time** with a stable error code,
not by the compiler.

**Frame names**: plain strings validated by invariant (1–64 ASCII letters,
digits, `_`, `-`, `.`), rather than a dedicated type: literals stay
readable (`"frame": "part"`) and expressions can compare them.

**Transform model**: similarity transforms (rotation, translation, uniform
positive scale). Rigid transforms alone cannot relate pixels to
millimetres; full affine or projective transforms belong to calibration
(Milestone 7) and would make "angle" and "radius" meaningless for mapped
shapes.

**Direction**: a transform names both frames (`from`, `to`) instead of
being "a pose" or "a transform" by convention. Applying it to a shape not
in `from` fails; composing two that do not chain fails.

## Decision

- `std.point2d` and `std.vector2d` gain `frame: string = "image"`. Every
  composite std shape has the invariant "all its points are in one frame".
  Std geometry operations check their inputs share a frame
  (`frame-mismatch`) and give results in it.
- `std.transform2d { from, to, x, y, angle, scale }` maps coordinates in
  `from` to coordinates in `to`: `p_to = scale · R(angle) · p_from + (x, y)`
  — the pose of `from` in `to`. Invariants: valid names, finite numbers,
  positive scale, and a transform from a frame to itself is the identity.
- Nodes: `std.transform.compose(first, second)` (first, then second;
  `frame-mismatch` if they do not chain; a round trip is snapped to the
  exact identity or fails with `inconsistent-frames`),
  `std.transform.invert`, `std.transform.from_points`, and
  `std.transform.apply_{point,vector,segment,line,circle,rotated_rectangle,polygon}`.
  An axis-aligned rectangle converts implicitly to a rotated rectangle.
- `std.frame_tree { transforms }` holds child→parent transforms; its
  invariant rejects two parents and cycles, so a constant tree is checked
  when the workflow is compiled. `std.frames.resolve(tree, from, to)`
  composes through the nearest common ancestor (`frame-unknown`,
  `frame-unreachable`).
- `NodeError` gains an optional stable `code` (`with_code`), serialized,
  kept through subgraph calls, printed by the CLI, shown by the desktop and
  checkable by test suites (`error_code`). Codes are listed in
  [execution-model.md](../execution-model.md#node-error-codes).

## Consequences

- Every geometry value is self-describing; a point from a fixture frame
  cannot be measured against an image point by accident.
- Composite shapes repeat the frame in each point. Constructors and
  transforms keep them consistent; the invariant catches hand-written
  literals that do not.
- Frame errors are run-time errors. A constant shape in the wrong frame is
  detected when the node runs, not when the workflow compiles.
- M4.1 literals without frames decode unchanged into the `image` frame.

## Open questions

- Should frame consistency of constants be diagnosed at compile time when
  both inputs are constants?
- Should the frame tree become a first-class part of the workflow (for
  example declared frames that the desktop can list) rather than a value?
- Non-uniform scale and shear, for pixels that are not square.
