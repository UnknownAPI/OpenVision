# ADR 0054 — Keypoints, embeddings and text recognition

Status: accepted (2026-12-11, M6.5-I). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§9. Builds on ADR 0050 and 0051.

## Context

Three more kinds of model output need typed results:
- **keypoints**: heatmaps or regressed coordinates, named, with scores and
  visibility;
- **embeddings**: vectors that mean something only for the model and
  version that made them, compared with a stated metric;
- **text recognition**: per-step character scores decoded with an alphabet
  and a blank (CTC).

Each must work with the existing spatial and outcome tools and must not
hide its assumptions: which alphabet, which metric, which convention.

## Decision

- **`ai.keypoint`**: index, name, a `std.point2d` in the reference
  image's frame, score, and `visible` (the score reaches a threshold).
  - **`ai.keypoints.decode`** reads either:
    - heatmaps `[K, H, W]`: the best cell per keypoint (the first in
      row-major order on ties), at the cell's centre scaled onto the
      reference and mapped through its placement. Sub-cell refinement is
      not applied, and it says so;
    - regressed points `[K, 2]` or `[K, 3]` (x, y and a score) in the
      reference's pixels.
  - Names come from a list; a keypoint is never named by guessing.
  - A pose or fixture from keypoints uses the existing
    `std.transform.from_points`. Keypoints are model estimates, not
    calibrated measurements (M7).
- **`ai.embedding`** is a structure holding:
  - the vector (a `core.tensor`, 1-D `f32`);
  - the producing model's identity and version (text);
  - its dimension;
  - whether it is L2-normalised.

  The nodes:
  - **`ai.embedding.from_tensor`** flattens a tensor into an embedding, optionally
    normalising it.
  - **`ai.embedding.compare`** applies a metric: `cosine`, `euclidean` or
    `dot`. It refuses embeddings of different models or dimensions
    (`incompatible-embeddings`): a matching length is not enough.
  - **`ai.embedding.nearest`** ranks a list of references by a metric. It
    returns the best index, label and value, and the values of all
    references.

  No vector database and no clustering.
- **`ai.ocr.ctc_decode`** performs greedy CTC decoding.
  - Input: per-step class scores `[T, C]` (a leading batch of 1
    allowed).
  - Steps: an optional softmax; the best class per step; repeats
    collapsed; blanks removed. The alphabet is given as text, one
    character per class after the blank, and the blank's index is given.
    Nothing is assumed.
  - Outputs:
    - the text;
    - the time step of each character;
    - a score: the mean of the chosen classes' values over the emitted
      steps, not a probability unless the model was trained for it.
  - An alphabet whose length does not match the classes is refused
    (`label-mismatch`), so every emitted class has a character.

  Recognised text is untrusted data. Detection of text regions is
  `ai.detect` followed by crops.

## Consequences

- **Real inference, constructed model.** A constructed keypoint model
  (heatmaps from cell means, one masked half per keypoint) runs on ONNX
  Runtime. Its two keypoints give a part pose through
  `std.transform.from_points`.
- **Embeddings** come from the constructed cell-mean extractor; distances
  between good and defect images are worked out by hand.
- **OCR is verified on hand-made score sequences only.** No recognition
  model is available in this environment, and the roadmap says so.

## Open questions

- Beam-search CTC and lexicons.
- Sub-cell refinement of heatmap peaks (quadratic fit), as an option.
- Collections of reference embeddings as resources, with their model
  identity checked when opened.
