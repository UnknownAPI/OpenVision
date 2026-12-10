# ADR 0041: Pattern models are prepared values; matching is a separate node

Status: accepted (M6-F, pattern matching, first part)

## Context

Industrial localisation trains a pattern once and searches for it in many
images. The M6 brief asks that pattern models have an identity, version,
algorithm, source, region, mask, origin, frame, parameters and checksum;
that preparation is separate from matching; that no native pointer is
held; that the resource contracts are reused; and that a match can create
a dynamic fixture.

## Alternatives

1. **A host resource** (`RunOptions::resources`), loaded by the host from a
   model file. This fits models trained outside the workflow. It needs a
   model file format and a store, and no reader or writer exists yet.
   Resources are also, so far, what effects act on (CLAUDE.md), and a
   pattern model is not an effect target.
2. **An opaque native object** (a prepared OpenCV template pyramid). This
   breaks ADR 0034.
3. **A standard structure value**, `std.pattern_model`, made by a training
   node and consumed by matching nodes. Its template and mask are
   immutable images in the model's own frame, whose origin is the
   pattern's origin.

## Decision

Option 3 for M6.

- `std.pattern.train` prepares the model:
  - It cuts the region and refuses templates under 8 × 8 pixels
    (`pattern-too-small`) or without contrast (`pattern-without-contrast`).
  - It places the template in the model frame.
  - It records the origin, region and source, and a checksum (FNV-1a 64 of
    pixels, mask, placement, algorithm, version and frame).
- `opencv.imgproc.find_pattern` matches by masked normalised
  cross-correlation over a bounded grid of angles and scales
  (`too-many-poses`). It applies non-maximum suppression and refines
  position and angle to subpixel. Each match has a score that is not a
  probability, and a pose `std.transform2d` (model frame → image frame)
  that `std.fixture.make` turns into a fixture.
- Finding nothing is a result (`found` false), not an error.
- The Rust training node works in every build. Matching needs OpenCV.

## Consequences

- The model is recomputed when its training node reruns (each run, unless
  the workflow trains in a separate step). A model file and a resource
  loader are the next step. The checksum already lets a host tell whether
  a stored model is the one it expects.
- The per-pose rotated templates are derived at matching time. That is
  cheap next to the correlation itself.
- A geometric (edge-based) matcher can produce the same `std.pattern_match`.
  It is evaluated separately (roadmap M6 row 38).

## Open questions

- The model file format and whether loading it is a resource or a node.
- Coarse-to-fine search over an image pyramid for large images and wide
  angle ranges. Today every pose correlates the full image.
