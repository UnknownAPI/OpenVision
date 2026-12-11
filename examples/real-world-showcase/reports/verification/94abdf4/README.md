# Independent verification of 94abdf4 (G1, G2, G6, G12; D6 follow-ups)

Release build of `94abdf4` with OpenCV and ONNX Runtime, in a separate
detached worktree. The checks are at application level: each new utility
replaces a workaround in a showcase workflow, and the result is compared
on the held-out images. The variants are generated from the unchanged
originals by `scripts/build-utility-variants.mjs` into
[../../repro/utilities](../../repro/utilities). The originals and their
recorded results are not changed.

## Replacing the workarounds

| Utility | Workaround it replaces | Variant | Held-out result |
| --- | --- | --- | --- |
| G1 `std.image.info` | image size through `std.tensor.from_image` → `std.tensor.shape` | hybrid: aligned board 1000 × 640, frame `board`, origin (−500, −380) | — |
| G6 `magnitude` + D1 | resize the 55 × 55 mask to source size and rule on `pixel_count` | hybrid: label the placed mask directly, rule on `magnitude(area)` | **100 of 100 outcomes and scores identical** to the original hybrid ([hybrid-utilities-pcb1-evaluation.json](hybrid-utilities-pcb1-evaluation.json)) |
| G6 `replace`, `upper`, `trim` | O/0 confusion could not be normalised | identification: `replace(upper(trim(text)), "O", "0")` beside the raw `text` | 87 of 89 localised boards match, which is exactly the count established offline before. The two others are real misreads ("HC-SRO04", "HC.-SRO4"). Outcomes unchanged, 100 of 100 ([ocr-normalized-pcb1-evaluation.json](ocr-normalized-pcb1-evaluation.json)) |
| G6 `count` | per-capsule 0/1 outputs and `sum` | capsules: `count($capsules.status, "defect")` | equal to the sum on 100 of 100 images; outcomes unchanged ([capsules-utilities-evaluation.json](capsules-utilities-evaluation.json)) |
| G2 `std.image.to_gray8` | Otsu refused gray32f; a fixed in-range limit (38) was tuned by hand | capsules: Lab colour distance → `to_gray8` → Otsu | runs on 100 of 100; limits used 1.0 to about 123; 0 NaN; Otsu at 89–104 of 255, i.e. 43.6–51.1 distance units (median 48.0), against the hand-tuned 38 |

The normalisation is a decision of this workflow, made for a marking known
to contain no letter O, and the raw reading stays an output. The automatic
threshold is not adopted. It differs from the tuned value, so adopting it
would be a rule change to evaluate on the unused `extended` subset, not on
these held-out images.

## G12: `save_workflow` into new folders (MCP)

[save-folders.json](save-folders.json), from `scripts/verify-save-folders.mjs`:

| Path | Result |
| --- | --- |
| missing folder, no option | refused `not-found`, nothing created |
| missing nested folders, `create_folders: true` | saved, folders created |
| absolute path outside the root | refused `path-outside-roots`, nothing created |
| `cache/../../…` and `cache/proto/../../../…` (leave the root) | refused `path-outside-roots`, nothing created |
| `cache/proto/g12/x/../../g12-escape/a.ovflow.json` (stays inside the root) | **saved**, and created `cache/proto/g12-escape` |
| `cache/proto/g12/./dot/a.ovflow.json` | **saved** |

The root boundary holds. The M6.5 owner's message said that `..` is
refused and that only plain names are created. Paths with `..` or `.` that
stay inside the root are accepted and their folders created. This is not
an escape, but the behaviour and the stated contract disagree: either
refuse non-plain components as stated, or document that paths are
normalised inside the root.

## D6 follow-ups

- The CLI now reports the refused sample-input override as `run-input`,
  like MCP. Not re-run here. The change is documented in the owner's
  `docs/machine-interface.md`.
- `counts.accepted` and `counts.rejected` stay verdict counts in outcome
  mode, by decision, and are now documented as such. This answers the
  observation.

## Not checked here

`to_string` on enums: the D4 probe could now publish the status as text,
but it was left as the enum. Also not checked: `concat`, `lower` and
`unit`; NaN and infinity inputs to `to_gray8` (no real image here
contains them); the type-system investigation document (item 12).
