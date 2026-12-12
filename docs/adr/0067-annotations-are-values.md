# ADR 0067 — Annotations are values of registered types

Status: accepted (M8-D to M8-G, M8-O).

## Context

Annotation programs usually have a list of shapes with a format and an editor
for each. OpenVision already has geometry: registered types with a
definition, an overlay, handles and creation gestures, used by workflows and
by extensions. A workflow's result and a person's annotation of the same hole
should be the same kind of thing, or they cannot be compared without
conversion.

## Alternatives

1. **An enumeration of annotation kinds.** Simple, but closed, and a second
   geometry system beside the one of the workflows.
2. **One common shape (polygon) for everything.** A circle or a rotated box
   loses what it is.
3. **A value of any registered type** (chosen).

## Decision

**An annotation** has an identity, a class, a revision, a source, a review
state and provenance, and optionally a geometry, a text, a measurement and
attributes. Its geometry is `{type, value}` of a registered type in the
pixels of one image of the sample. A label of the whole sample is an
annotation without geometry.

**Types need no registration as annotation types.** A type with an overlay is
drawn, created and edited through it. Four optional functions of the overlay
say the rest: the area covered, how a value follows a change of the plane,
how it is made from painted pixels, and what removing a handle does. The
editor of the desktop knows no geometry type.

**Masks** are run-length encoded (`std.mask`), one per annotation. Instances
that overlap stay apart. They become a label image only in a format that has
nothing else, and the export says so.

**Classes** have a stable id; name and colour can change. Their role says
what they are for: `label`, `object`, `region`, `ignore`, `background`. What
to do with the part is said by the class (`accept`, `reject`, `review`,
`undecided`), not by its name.

**Ground truth and predictions are the same record** with another source and
state. One function, `Annotation::is_truth`, tells them apart. What a person,
an import or an instrument said is ground truth unless it was rejected or
sent back. What a workflow or model finds is `proposed` and becomes ground
truth only when a person accepts it; an agent asking gets `person-required`.

**A workflow proposes by rules**: "output `blobs` becomes annotations of
class `dirt`". Rules name outputs and fields, never nodes, so every workflow
can propose, the classical, the learned and an extension's. The proposal
records the workflow, its checksum, the models and the settings. Interactive
assistance is the same workflow with inputs for what a person points at;
`ai.prompts.to_tensors` gives them to a model.

**What cannot be kept is listed.** An importer or exporter reports every loss
with a code and a place. Nothing is dropped in silence, and ambiguous files
are asked about, not guessed.

## Consequences

- A new type of an extension can be annotated, checked, evaluated and
  exported as a package without a change elsewhere. Formats of other programs
  only know their own shapes.
- A class may allow several types. Comparing a mask with a box counts pixels.
- An annotation is checked when it is made (`invalid-annotation`) and by
  rules people can switch off. Nothing is repaired by itself.

## Open questions

- Tracks over several pictures and annotations on videos. Neither is
  supported.
- Assigning work to several annotators. Their agreement can be computed; who
  does what is not managed.
