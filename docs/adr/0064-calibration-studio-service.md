# ADR 0064 — The calibration studio as a headless service

Status: accepted (M7-J, M7-K).

## Context

Calibrating is work with state: a target, views, what was found in them, what
a person corrected, an estimate and its validation. The desktop, the command
line and agents all need it. The engine must not know calibration, and no
second engine may compute it (M7, section 2).

## Alternatives

1. **In the desktop.** The command line and agents would have to repeat it.
2. **In `ov-session`.** It would depend on an extension, against its
   invariant.
3. **Only as workflows.** A workflow has no memory of what a person left out
   and why, and no undo.
4. **A service crate beside the session** (chosen).

## Decision

`ov-calib-studio` depends on `ov-engine` and `ov-calib`. The command line, the
MCP server and the desktop depend on it.

- A `Studio` holds one project. Changes are `StudioCommand`s with a revision,
  undo and redo, like `EditCommand`s of a workflow. Several are applied as
  one or not at all.
- What takes time is a `Task` (add views, detect, estimate), cancellable.
  Each task builds a workflow and runs it on the ordinary engine. The studio
  computes nothing itself.
- Frontends show the `StudioView` that comes back and keep no model.
- **Methods are found by signature**, not by name: a node that takes one
  image and one target and gives an observation is a detector; one that takes
  views and gives a calibration is an estimator. Nothing registers a method
  as such. An extension's methods, and OpenCV's, appear by themselves.
- The project is an `*.ovobservations.json` file. `ov calibration workflow`
  writes the estimation as an ordinary workflow.
- A calibration is out of date as soon as something it was computed from
  changes. It is then not saved (`calibration-out-of-date`).

## Consequences

- The three applications give the same numbers; a desktop scenario compares
  them over the whole region (below 10⁻⁹ mm).
- A node that happens to have the signature of a detector is offered as one.
- The desktop has one studio at a time.

## Open questions

- Live images from a camera (with acquisition, after M7).
- Several people working on one project.
