# ADR 0056 — AI result overlays and bounded tensor inspection

Status: accepted (2026-12-11, M6.5-K). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§10, "Tensor inspector", "Overlays", "CLI" and "MCP". Builds on ADR 0046
(tensors), 0038 (raster overlays) and 0045 (diagnostic levels).

## Context

M6.5-A to J produce AI results as typed values (`ai.detection`,
`ai.instance`, `ai.keypoint`, tensors) that the engine, tests and tools
read. People and agents could not yet *see* them: a detection had no
drawing, and a tensor was only a summary (shape, type, a few elements).
The specification asks for overlays through the existing overlay
contract, and for tensor inspection that never materialises or transfers
a tensor eagerly, in the desktop, the CLI and MCP alike.

## Alternatives

- **Draw AI results in the frontend.** Per-type frontend code is
  forbidden (invariant 3) and the CLI and MCP would not see the drawings.
  Rejected: the extension registers overlays, as ov-std does for its
  geometry.
- **Send whole tensors to frontends.** Simple, but a [1, 3, 640, 640]
  tensor is 4.9 MB of JSON per look, and agents must never receive raw
  tensors. Rejected.
- **A tensor slicing language (NumPy-like strings).** Powerful but a
  parser of its own. Rejected for now: fixing leading axes by index plus
  an element range covers batch, channel and feature-map selection.

## Decision

- **Overlays.** `openvision.ai` registers overlays for `ai.detection`
  (closed polygon of the box, rotated or not, and "label score"),
  `ai.instance` (its mask as a raster overlay in the class colour at half
  opacity, its box and label) and `ai.keypoint` (point, label, a circle
  when visible; "(not visible)" otherwise). They are ordinary overlays:
  frame, placement, zoom, linked views and the viewer's raster handling
  apply unchanged, and lists of results are drawn item by item. Semantic
  data stays in the values; the overlays are derived from them.
- **Tensor window.** `Tensor::window(index, offset, limit)` fixes the
  leading axes at `index` and returns a `TensorWindow`: the summary, the
  shape that remains, statistics of the selection (count, min, max, mean,
  standard deviation, NaN and infinity counts), and at most `limit` (≤
  `MAX_WINDOW` = 4096) elements from `offset` in C order, with `total`
  and `truncated`. A tensor on a device is copied for this and the copy
  is reported as `transferred_bytes`; nothing is copied otherwise.
- **One service, three frontends.** `Session::tensor_window` reads a
  tensor output of the last run (`tensor-unavailable` otherwise). The
  desktop calls it through the `tensor_window` command (an "Elements"
  toggle in the inspector: axis selectors, statistics, values in rows of
  the last axis, paging); MCP through `inspect_tensor`; `ov tensor FILE
  --index --offset --limit [--json]` applies the same window to a
  `.npy` or `*.ovtensor.json` file (schema `openvision.tensor-window`).
  Values are numbers, never drawn as an image.

## Consequences

- Detections, instances and keypoints appear over images in the desktop
  and in `get_output` / `literal_overlays` for agents, with no frontend
  code per type.
- An agent can look into any tensor output with a bounded answer: the
  window's size does not depend on the tensor's.
- Statistics cover the whole selection, so computing them reads every
  element of it once (on the CPU); for very large selections that is
  the cost of the look, not of the run.

## Open questions

Resolved by ADR 0059: histograms, feature maps, result inspectors and
linked selection. Still open below where ADR 0059 says so.


- Histograms and feature-map images of a selection (specified) are not
  provided yet.
- Classification and anomaly results have no dedicated inspector beyond
  the generic value view and the existing raster overlays of score maps.
- Linked selection between an inspector row and its overlay, and
  separate visibility of raw, accepted and rejected candidates, are not
  implemented.
