# ADR 0005 — Image ownership

Status: accepted (2026-12-08)

## Context

Images are the largest values in a workflow. They fan out to several nodes,
must not be copied needlessly, and will later come from camera buffers and
GPU memory. The brief asks for a simple, correct, measurable model first.

## Alternatives

1. Owned buffers moved along edges — no sharing, forces copies on fan-out.
2. Shared mutable buffers with locking — in-place operations, but aliasing
   makes results depend on execution order.
3. Immutable reference-counted buffers.
4. Copy-on-write buffers (`Arc::make_mut`).

## Decision

Option 3. `Image` wraps `Arc<Buffer>`; the buffer holds width, height,
pixel format, stride and a `Vec<u8>`. There is no mutable access. A node that
changes pixels allocates a new buffer; a node that does not (e.g. grayscale
conversion of a gray image) returns the same `Image`.

Guarantees:

- Cloning never copies pixels.
- A buffer lives exactly as long as some `Image` refers to it.
- Pixels reachable from an `Image` never change, so sharing across threads
  and reordering of pure nodes are safe.

## Consequences

- One allocation per pixel-changing node. This is measurable with `ov bench`
  and is the motivation for later buffer pooling.
- In-place optimisation needs a deliberate mechanism (option 4 as an opt-in
  when the engine can prove unique ownership).
- External buffers require replacing `Vec<u8>` with an owner abstraction;
  the public API (`data()`, `rows()`) does not expose the `Vec`.

## Open questions

- Views/regions sharing a parent buffer.
- Additional pixel formats and bit depths; GPU-resident images.
- Coordinate-frame metadata on images.
