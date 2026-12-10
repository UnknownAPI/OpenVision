# ADR 0037: OpenCV node generation from curated specifications

Status: accepted (M6-C)

## Context

M6 asks for broad OpenCV coverage through generated nodes, a
machine-readable inventory per OpenCV version, deterministic generation
checked in CI, custom adapters and overrides, and nothing unsafe or
meaningless generated because a signature parses. OpenCV's API has
hundreds of functions with overloads, output arrays, in-place variants,
masks, flags and algorithm objects.

## Alternatives

1. **Generate from the bindings alone** (every `pub fn` of the `opencv`
   crate a node). Maximal coverage on paper, but parameter meanings,
   ranges, accepted depths and spatial behaviour are not in the signatures;
   many nodes would accept inputs OpenCV then rejects, or be meaningless.
2. **Hand-write every node.** Accurate, but repetitive, inconsistent and
   hard to keep complete.
3. **Curated specifications plus a generator**, with the bindings as the
   inventory that specifications are checked against.
4. A build-time generator (`build.rs`) instead of checked-in output.

## Decision

Option 3, generated ahead of time and checked in (not 4: generated code is
reviewed like other code, core-only builds need no generator run, and a
test shows the files are current).

- The inventory is extracted from the binding sources the `opencv` crate
  generates (an example program; the C++ name of every function is in its
  `sys` symbol). Unique operations are counted by C++ name.
- `nodes.json` specifies each generated node; `coverage.json` records
  custom adapters and exclusions with reasons. The generator
  (`tools/codegen.rs`, run as a test) checks every specification against
  the inventory and generates adapters, definitions, enum types,
  registration, behaviour tests, the merged coverage report and its
  document.
- Generated nodes use only the public extension contracts (`Registrar`,
  `NodeDefinition`, `ExecContext`) and the extension's own helpers.
- Inputs get two SDK fields for this, usable by every extension:
  `advanced` and a numeric `range`, the latter checked by the engine for
  constants (`value-out-of-range`).

## Consequences

- Adding a typical operation is a reviewed JSON entry; the generator and
  its tests guarantee consistent ports, checks, codes, spatial behaviour
  and tests.
- The first template is the pixel-preserving image operation. Geometry
  results, multiple outputs, stateful algorithms and native resources are
  custom adapters until a template exists for them.
- The generated tests found a real defect at once: region-of-interest views
  leak row padding into neighbourhood operations (ADR 0036 amended).
- The inventory covers only modules enabled in the `opencv` crate; others
  are recorded at module level until they are bound.

## Open questions

- Templates for operations returning geometry (contours, keypoints, lines)
  in the source frame, and for algorithm objects (CLAHE, background
  subtractors) as typed resources.
- Whether to bind more modules early just to inventory them, given the
  build cost of binding generation.
