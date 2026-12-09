# ADR 0030: Creating values by drawing them over an image

Status: accepted (Milestone 5)

## Context

Since M4 a value with an editable overlay is changed by dragging its
handles. The M5 specification asks for creation tools (rectangle, rotated
rectangle, circle, polygon, line, point) with previews that never bypass
backend validation, one transaction per gesture, undo/redo, and tools
reusable for later annotation and metrology. The frontend must not know
geometry types (invariant 3), and an extension's types must be drawable
like the standard library's.

## Alternatives

1. **Frontend tools per type** (a rectangle tool builds a rectangle
   literal). Per-type frontend code, and extension types left out.
2. **Create a default value, then drag its handles.** Generic, but a
   rectangle is not drawn by moving a centre and then a corner; polygons
   need a variable number of points.
3. **A creation function with a declared gesture** (chosen). The type's
   overlay declares how a person points (`Click`, `Drag`, `Clicks { min,
   max }`) and a pure function makes the value from those points in a
   frame. The frontend implements three gestures, not one tool per type.

## Decision

`OverlayDefinition::with_creation(gesture, create)` in `ov-core`; the
registry lists the gesture in `TypeDefinition::creation` and creates
through `Registry::create_value`, which checks the point count and
finiteness first, contains panics and checks the type's invariants after.
`Session::create_geometry(ty, frame, points, placement)` maps the points
through a placement (image frame → the placement's own frame) and returns
a literal; it changes nothing. The viewer asks it for every preview and
applies the final literal with the ordinary edit of the target
(`set_binding` or `set_variable`): one revision, one undo step.

The standard library registers point (click), segment, circle, rectangle
and rotated rectangle (drag; a rotated rectangle starts at angle 0) and
polygon (3 to 10 000 clicks); the example extension registers its annulus
(drag from the centre; inner radius half the outer).

## Consequences

- New gestures are a frontend change once, not per type.
- A preview is a round trip per pointer move (one outstanding request at a
  time, as handle drags).
- Infinite lines have no creation gesture; a region (`std.region`) is
  created as one of its shapes and converted.

## Open questions

- Constrained drawing (aspect ratio, angle snapping with modifiers) and
  numeric entry during a gesture.
- Creating a value where no input or variable exists yet (adding the node
  and the value in one edit).
